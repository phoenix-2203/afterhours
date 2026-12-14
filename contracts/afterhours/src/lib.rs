//! Afterhours: 24/7 USDC advances against permissioned money-market fund
//! shares, repaid either by the holder or, if they miss the deadline, by
//! redeeming only what is owed through the fund's own transfer agent.
//!
//! Design in one paragraph: lenders commit USDC to a *window* that ends at
//! one of the fund's settlement cutoffs. An advance drawn in that window
//! matures `grace` seconds before the cutoff, so if it isn't repaid the pool
//! can file a redemption that settles at that same cutoff, and every dollar
//! lent in the window comes back when the window ends. Nothing is ever
//! liquidated or sold on a market.
//!
//! Pledged fund shares sit in one pool balance tracked by an index, so
//! dividends the fund mints to the pool (as new shares) are shared pro rata
//! across open advances.
//!
//! Testnet prototype; unaudited.
#![no_std]

mod math;

use afterhours_interfaces::{NavClient, TicketStatus, TransferAgentClient, SCALE};
use math::{add, fee, mul_div_ceil, mul_div_floor, sub, BPS};
use soroban_sdk::{
    auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation},
    contract, contracterror, contractevent, contractimpl, contracttype, symbol_short,
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env, IntoVal,
};

const DAY: u64 = 86_400;
const DAY_LEDGERS: u32 = 17_280;
const TTL_THRESHOLD: u32 = 30 * DAY_LEDGERS;
const TTL_EXTEND_TO: u32 = 120 * DAY_LEDGERS;
/// Virtual units for LP and pledge share maths (blunts donation/inflation
/// attacks on the first depositor).
const VIRTUAL_UNITS: i128 = 1_000;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    BadConfig = 1,
    NotAuthorizedHolder = 2,
    PoolNotApproved = 3,
    OverCapacity = 4,
    OverBorrowerCap = 5,
    HaircutBreached = 6,
    NavStale = 7,
    NavBelowFloor = 8,
    Paused = 9,
    WindowLocked = 10,
    NotMatured = 11,
    AlreadyClosed = 12,
    MathOverflow = 13,
    NonPositiveAmount = 14,
    NoSuchAdvance = 15,
    NoSuchWindow = 16,
    NotACutoff = 17,
    WindowClosedForDeposits = 18,
    BelowMinimumDeposit = 19,
    LpNotAllowed = 20,
    InsufficientUnits = 21,
    RedemptionPending = 22,
    NothingToClaim = 23,
}

#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LpMode {
    /// Any address may deposit USDC.
    Open,
    /// Only wallets the fund issuer has approved may deposit.
    Allowlisted,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Config {
    /// May pause new deposits and advances. Can never move funds.
    pub admin: Address,
    /// The fund token's Stellar Asset Contract.
    pub fund: Address,
    pub usdc: Address,
    pub nav: Address,
    pub agent: Address,
    pub haircut_bps: i128,
    pub rate_bps: i128,
    pub min_fee_secs: u64,
    /// Advances mature this long before their window's cutoff.
    pub grace_secs: u64,
    pub nav_floor: i128,
    pub nav_age_weekday: u64,
    pub nav_age_weekend: u64,
    pub borrower_cap_bps: i128,
    pub min_deposit: i128,
    pub lp_mode: LpMode,
}

/// A lending window ending at the fund cutoff `cutoff`.
#[contracttype]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Window {
    pub cutoff: u64,
    /// Total USDC ever deposited (basis for the per-borrower cap).
    pub deposits: i128,
    /// USDC held for this window right now.
    pub cash: i128,
    /// LP units outstanding.
    pub units: i128,
    /// Principal of active advances.
    pub principal_out: i128,
    /// Sum of principal × fee checkpoint over active advances.
    pub principal_time: i128,
    /// Fees checkpointed but unpaid on active advances.
    pub fee_due: i128,
    /// USDC owed by advances whose redemption is in flight.
    pub pending: i128,
    /// Advances not yet closed.
    pub open: u32,
    /// Realised shortfalls.
    pub loss: i128,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SyncReport {
    pub dividend: i128,
    pub clawback: i128,
    pub frozen: bool,
    pub paused: bool,
}

#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdvanceStatus {
    Active,
    Redeeming,
    Repaid,
    Settled,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Advance {
    pub holder: Address,
    pub window: u64,
    /// Pledge units in the pooled fund-share index.
    pub units: i128,
    pub principal: i128,
    pub fee_due: i128,
    pub fee_paid: i128,
    pub min_fee: i128,
    pub checkpoint: u64,
    pub opened: u64,
    pub maturity: u64,
    pub status: AdvanceStatus,
    pub ticket: u64,
    pub owed_at_settlement: i128,
    pub redeemed_shares: i128,
}

#[contracttype]
enum Key {
    Config,
    Paused,
    NextAdvance,
    /// Total pledge units across all active advances.
    PledgeUnits,
    /// Fund shares held for holders whose wallets were frozen when owed.
    UnclaimedTotal,
    /// Fund shares the pool's books say it holds (pledged + unclaimed).
    BookShares,
    Window(u64),
    Advance(u64),
    LpUnits(u64, Address),
    Borrowed(u64, Address),
    Unclaimed(Address),
}

// ---- Events ----

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Deposit {
    #[topic]
    pub window: u64,
    #[topic]
    pub lp: Address,
    pub amount: i128,
    pub units: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Withdraw {
    #[topic]
    pub window: u64,
    #[topic]
    pub lp: Address,
    pub units: i128,
    pub amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Draw {
    #[topic]
    pub id: u64,
    #[topic]
    pub holder: Address,
    pub window: u64,
    pub shares: i128,
    pub amount: i128,
    pub payee: Address,
    pub maturity: u64,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Repay {
    #[topic]
    pub id: u64,
    pub paid: i128,
    pub closed: bool,
    pub shares_returned: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RedeemFiled {
    #[topic]
    pub id: u64,
    pub ticket: u64,
    pub owed: i128,
    pub shares_redeemed: i128,
    pub shares_returned: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RedeemSettled {
    #[topic]
    pub id: u64,
    pub received: i128,
    pub credited: i128,
    pub refunded: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Shortfall {
    #[topic]
    pub window: u64,
    pub id: u64,
    pub amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DividendSynced {
    pub shares: i128,
    pub balance: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClawbackDetected {
    pub shares: i128,
    pub balance: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PoolFrozen {}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PausedChanged {
    pub paused: bool,
}

#[contract]
pub struct Afterhours;

#[contractimpl]
impl Afterhours {
    pub fn __constructor(env: Env, cfg: Config) -> Result<(), Error> {
        let ok = cfg.haircut_bps >= 0
            && cfg.haircut_bps < BPS
            && cfg.rate_bps > 0
            && cfg.rate_bps <= BPS
            && cfg.nav_floor > 0
            && cfg.borrower_cap_bps > 0
            && cfg.borrower_cap_bps <= BPS
            && cfg.min_deposit > 0
            && cfg.grace_secs > 0
            && cfg.nav_age_weekday > 0
            && cfg.nav_age_weekend >= cfg.nav_age_weekday;
        if !ok {
            return Err(Error::BadConfig);
        }
        let s = env.storage().instance();
        s.set(&Key::Config, &cfg);
        s.set(&Key::Paused, &false);
        s.set(&Key::NextAdvance, &1u64);
        s.set(&Key::PledgeUnits, &0i128);
        s.set(&Key::UnclaimedTotal, &0i128);
        s.set(&Key::BookShares, &0i128);
        bump(&env);
        Ok(())
    }

    // ---- Admin (pause only) ----

    pub fn pause(env: Env) {
        set_paused(&env, true);
    }

    pub fn unpause(env: Env) {
        set_paused(&env, false);
    }

    // ---- Lenders ----

    /// Commit USDC to the window ending at `window` (a fund cutoff).
    pub fn lp_deposit(env: Env, lp: Address, window: u64, amount: i128) -> Result<i128, Error> {
        lp.require_auth();
        let cfg = config(&env);
        not_paused(&env)?;
        positive(amount)?;
        if amount < cfg.min_deposit {
            return Err(Error::BelowMinimumDeposit);
        }
        if cfg.lp_mode == LpMode::Allowlisted && !fund_authorized(&env, &cfg, &lp) {
            return Err(Error::LpNotAllowed);
        }
        let agent = TransferAgentClient::new(&env, &cfg.agent);
        if window == 0 || agent.next_settlement(&(window - 1)) != window {
            return Err(Error::NotACutoff);
        }
        let now = env.ledger().timestamp();
        if now.saturating_add(cfg.grace_secs) >= window {
            return Err(Error::WindowClosedForDeposits);
        }
        let mut w = load_window(&env, window);
        let value = window_value(&cfg, &w, now)?;
        let units = mul_div_floor(amount, w.units + VIRTUAL_UNITS, value + 1)?;
        positive(units)?;
        TokenClient::new(&env, &cfg.usdc).transfer(&lp, env.current_contract_address(), &amount);
        w.cash = add(w.cash, amount)?;
        w.deposits = add(w.deposits, amount)?;
        w.units = add(w.units, units)?;
        save_window(&env, &w);
        let key = Key::LpUnits(window, lp.clone());
        let held: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        env.storage().persistent().set(&key, &add(held, units)?);
        bump_persistent(&env, &key);
        Deposit {
            window,
            lp,
            amount,
            units,
        }
        .publish(&env);
        Ok(units)
    }

    /// Withdraw after the window's cutoff once every advance in it is closed.
    pub fn lp_withdraw(env: Env, lp: Address, window: u64, units: i128) -> Result<i128, Error> {
        lp.require_auth();
        let cfg = config(&env);
        positive(units)?;
        let mut w = existing_window(&env, window)?;
        if env.ledger().timestamp() < window || w.open > 0 {
            return Err(Error::WindowLocked);
        }
        let key = Key::LpUnits(window, lp.clone());
        let held: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        if units > held {
            return Err(Error::InsufficientUnits);
        }
        let amount = mul_div_floor(units, w.cash, w.units)?;
        w.cash = sub(w.cash, amount)?;
        w.units = sub(w.units, units)?;
        save_window(&env, &w);
        env.storage().persistent().set(&key, &(held - units));
        bump_persistent(&env, &key);
        if amount > 0 {
            TokenClient::new(&env, &cfg.usdc).transfer(
                &env.current_contract_address(),
                &lp,
                &amount,
            );
        }
        Withdraw {
            window,
            lp,
            units,
            amount,
        }
        .publish(&env);
        Ok(amount)
    }

    // ---- Borrowers ----

    /// One-shot advance: pledge `shares`, receive `amount` USDC at `payee`.
    /// Matures `grace` before the next cutoff that is at least `grace` away.
    pub fn bridge(
        env: Env,
        holder: Address,
        shares: i128,
        amount: i128,
        payee: Address,
    ) -> Result<u64, Error> {
        holder.require_auth();
        let cfg = config(&env);
        not_paused(&env)?;
        positive(shares)?;
        positive(amount)?;
        if !fund_authorized(&env, &cfg, &holder) {
            return Err(Error::NotAuthorizedHolder);
        }
        let pool = env.current_contract_address();
        if !fund_authorized(&env, &cfg, &pool) {
            return Err(Error::PoolNotApproved);
        }
        let now = env.ledger().timestamp();
        let nav = fresh_nav(&env, &cfg, now)?;

        let window =
            TransferAgentClient::new(&env, &cfg.agent).next_settlement(&(now + cfg.grace_secs));
        let maturity = window - cfg.grace_secs;
        let mut w = load_window(&env, window);
        if amount > w.cash {
            return Err(Error::OverCapacity);
        }
        let bkey = Key::Borrowed(window, holder.clone());
        let borrowed: i128 = env.storage().persistent().get(&bkey).unwrap_or(0);
        let cap = mul_div_floor(w.deposits, cfg.borrower_cap_bps, BPS)?;
        if add(borrowed, amount)? > cap {
            return Err(Error::OverBorrowerCap);
        }

        // Collateral must cover principal plus the fee through settlement.
        let fee_to_settle = fee(amount, cfg.rate_bps, window - now)?.max(fee(
            amount,
            cfg.rate_bps,
            cfg.min_fee_secs,
        )?);
        let value = mul_div_floor(shares, nav, SCALE)?;
        let lendable = mul_div_floor(value, BPS - cfg.haircut_bps, BPS)?;
        if add(amount, fee_to_settle)? > lendable {
            return Err(Error::HaircutBreached);
        }

        // Pledge into the pooled index at the current share-per-unit rate.
        let fund = TokenClient::new(&env, &cfg.fund);
        let pledged_balance = pledged_balance(&env, &fund)?;
        let total_units: i128 = env.storage().instance().get(&Key::PledgeUnits).unwrap();
        let units = mul_div_floor(shares, total_units + VIRTUAL_UNITS, pledged_balance + 1)?;
        positive(units)?;
        fund.transfer(&holder, &pool, &shares);
        book_add(&env, shares)?;
        env.storage()
            .instance()
            .set(&Key::PledgeUnits, &add(total_units, units)?);

        TokenClient::new(&env, &cfg.usdc).transfer(&pool, &payee, &amount);

        w.cash = sub(w.cash, amount)?;
        w.principal_out = add(w.principal_out, amount)?;
        w.principal_time = add(w.principal_time, amount * now as i128)?;
        w.open += 1;
        save_window(&env, &w);
        env.storage()
            .persistent()
            .set(&bkey, &add(borrowed, amount)?);
        bump_persistent(&env, &bkey);

        let id: u64 = env.storage().instance().get(&Key::NextAdvance).unwrap();
        env.storage().instance().set(&Key::NextAdvance, &(id + 1));
        let a = Advance {
            holder: holder.clone(),
            window,
            units,
            principal: amount,
            fee_due: 0,
            fee_paid: 0,
            min_fee: fee(amount, cfg.rate_bps, cfg.min_fee_secs)?,
            checkpoint: now,
            opened: now,
            maturity,
            status: AdvanceStatus::Active,
            ticket: 0,
            owed_at_settlement: 0,
            redeemed_shares: 0,
        };
        save_advance(&env, id, &a);
        bump(&env);
        Draw {
            id,
            holder,
            window,
            shares,
            amount,
            payee,
            maturity,
        }
        .publish(&env);
        Ok(id)
    }

    /// Pay down an active advance (anyone may pay). Fees are paid first.
    /// On full repayment the holder gets back the advance's share of the
    /// pooled fund balance, dividends included.
    pub fn repay(env: Env, payer: Address, id: u64, amount: i128) -> Result<i128, Error> {
        payer.require_auth();
        let cfg = config(&env);
        positive(amount)?;
        let mut a = load_advance(&env, id)?;
        if a.status != AdvanceStatus::Active {
            return Err(Error::AlreadyClosed);
        }
        let now = env.ledger().timestamp();
        let mut w = existing_window(&env, a.window)?;
        checkpoint(&cfg, &mut a, &mut w, now)?;

        let top_up = (a.min_fee - (a.fee_paid + a.fee_due)).max(0);
        let fees = add(a.fee_due, top_up)?;
        let owed = add(fees, a.principal)?;
        let pay = amount.min(owed);
        TokenClient::new(&env, &cfg.usdc).transfer(&payer, env.current_contract_address(), &pay);

        // Order: checkpointed fees, then principal, then any minimum-fee top-up.
        let fee_part = pay.min(a.fee_due);
        a.fee_due -= fee_part;
        a.fee_paid += fee_part;
        w.fee_due = sub(w.fee_due, fee_part)?;
        let mut rest = pay - fee_part;
        let principal_part = rest.min(a.principal);
        rest -= principal_part;
        a.principal -= principal_part;
        w.principal_out = sub(w.principal_out, principal_part)?;
        w.principal_time = sub(w.principal_time, principal_part * now as i128)?;
        let top_up_part = rest.min(top_up);
        a.fee_paid += top_up_part;
        w.cash = add(w.cash, pay)?;

        let mut returned = 0;
        let closed = a.principal == 0 && a.fee_due == 0 && a.fee_paid >= a.min_fee;
        if closed {
            returned = release_units(&env, &cfg, a.units, &a.holder)?;
            a.status = AdvanceStatus::Repaid;
            w.open -= 1;
        }
        save_window(&env, &w);
        save_advance(&env, id, &a);
        Repay {
            id,
            paid: pay,
            closed,
            shares_returned: returned,
        }
        .publish(&env);
        Ok(pay)
    }

    /// After maturity, file a redemption for just enough shares to cover
    /// what is owed at settlement (plus the haircut as a price buffer) and
    /// return the rest to the holder. Anyone may call.
    pub fn mature(env: Env, id: u64) -> Result<u64, Error> {
        let cfg = config(&env);
        let mut a = load_advance(&env, id)?;
        if a.status != AdvanceStatus::Active {
            return Err(Error::AlreadyClosed);
        }
        let now = env.ledger().timestamp();
        if now < a.maturity {
            return Err(Error::NotMatured);
        }
        let agent_addr = cfg.agent.clone();
        let agent = TransferAgentClient::new(&env, &agent_addr);
        // Normally the window's own cutoff; if nobody called mature() before
        // it, the redemption settles a cutoff later and fees run until then.
        let settles_at = agent.next_settlement(&now);
        let nav = fresh_nav(&env, &cfg, now)?;
        let mut w = existing_window(&env, a.window)?;
        checkpoint(&cfg, &mut a, &mut w, now)?;

        let to_settle = fee(a.principal, cfg.rate_bps, settles_at - now)?;
        let fees = add(a.fee_due, to_settle)?;
        let top_up = (a.min_fee - (a.fee_paid + fees)).max(0);
        let owed = add(add(a.principal, fees)?, top_up)?;

        let fund = TokenClient::new(&env, &cfg.fund);
        let entitlement = units_to_shares(&env, &fund, a.units)?;
        let buffered_nav = mul_div_floor(nav, BPS - cfg.haircut_bps, BPS)?;
        let needed = mul_div_ceil(owed, SCALE, buffered_nav)?.min(entitlement);
        let rest = entitlement - needed;

        let total_units: i128 = env.storage().instance().get(&Key::PledgeUnits).unwrap();
        env.storage()
            .instance()
            .set(&Key::PledgeUnits, &sub(total_units, a.units)?);

        let pool = env.current_contract_address();
        env.authorize_as_current_contract(vec![
            &env,
            InvokerContractAuthEntry::Contract(SubContractInvocation {
                context: ContractContext {
                    contract: cfg.fund.clone(),
                    fn_name: symbol_short!("transfer"),
                    args: (pool.clone(), agent_addr.clone(), needed).into_val(&env),
                },
                sub_invocations: vec![&env],
            }),
        ]);
        let ticket = agent.request_redeem(&pool, &pool, &needed);
        book_add(&env, -needed)?;
        let returned = give_shares(&env, &cfg, &a.holder, rest)?;

        w.principal_out = sub(w.principal_out, a.principal)?;
        w.principal_time = sub(w.principal_time, a.principal * now as i128)?;
        w.fee_due = sub(w.fee_due, a.fee_due)?;
        w.pending = add(w.pending, owed)?;
        save_window(&env, &w);

        a.status = AdvanceStatus::Redeeming;
        a.ticket = ticket;
        a.owed_at_settlement = owed;
        a.redeemed_shares = needed;
        save_advance(&env, id, &a);
        RedeemFiled {
            id,
            ticket,
            owed,
            shares_redeemed: needed,
            shares_returned: returned,
        }
        .publish(&env);
        Ok(ticket)
    }

    /// Once the transfer agent has paid a redemption, credit the window and
    /// refund any excess to the holder. Anyone may call.
    pub fn settle(env: Env, id: u64) -> Result<i128, Error> {
        let cfg = config(&env);
        let mut a = load_advance(&env, id)?;
        if a.status != AdvanceStatus::Redeeming {
            return Err(Error::AlreadyClosed);
        }
        let t = TransferAgentClient::new(&env, &cfg.agent).ticket(&a.ticket);
        if t.status != TicketStatus::Settled {
            return Err(Error::RedemptionPending);
        }
        let mut w = existing_window(&env, a.window)?;
        let received = t.paid;
        let credited = received.min(a.owed_at_settlement);
        let refunded = received - credited;
        w.pending = sub(w.pending, a.owed_at_settlement)?;
        w.cash = add(w.cash, credited)?;
        if credited < a.owed_at_settlement {
            let short = a.owed_at_settlement - credited;
            w.loss = add(w.loss, short)?;
            Shortfall {
                window: a.window,
                id,
                amount: short,
            }
            .publish(&env);
        }
        w.open -= 1;
        save_window(&env, &w);
        if refunded > 0 {
            TokenClient::new(&env, &cfg.usdc).transfer(
                &env.current_contract_address(),
                &a.holder,
                &refunded,
            );
        }
        a.status = AdvanceStatus::Settled;
        save_advance(&env, id, &a);
        RedeemSettled {
            id,
            received,
            credited,
            refunded,
        }
        .publish(&env);
        Ok(credited)
    }

    /// Reconcile the pool's fund-share balance with its books. Anyone may
    /// call. New shares (dividends) are recorded; they already raise every
    /// advance's entitlement through the index. Missing shares (issuer
    /// clawback) or a frozen pool wallet pause new deposits and advances.
    pub fn sync(env: Env) -> Result<SyncReport, Error> {
        let cfg = config(&env);
        let pool = env.current_contract_address();
        let balance = TokenClient::new(&env, &cfg.fund).balance(&pool);
        let book: i128 = env.storage().instance().get(&Key::BookShares).unwrap_or(0);
        let frozen = !fund_authorized(&env, &cfg, &pool);
        let mut report = SyncReport {
            dividend: 0,
            clawback: 0,
            frozen,
            paused: false,
        };
        if balance > book {
            report.dividend = balance - book;
            DividendSynced {
                shares: report.dividend,
                balance,
            }
            .publish(&env);
        } else if balance < book {
            report.clawback = book - balance;
            ClawbackDetected {
                shares: report.clawback,
                balance,
            }
            .publish(&env);
        }
        env.storage().instance().set(&Key::BookShares, &balance);
        if frozen {
            PoolFrozen {}.publish(&env);
        }
        if (frozen || report.clawback > 0)
            && !env.storage().instance().get(&Key::Paused).unwrap_or(false)
        {
            env.storage().instance().set(&Key::Paused, &true);
            PausedChanged { paused: true }.publish(&env);
        }
        report.paused = env.storage().instance().get(&Key::Paused).unwrap_or(false);
        bump(&env);
        Ok(report)
    }

    /// Collect fund shares that couldn't be returned because the holder's
    /// wallet was frozen at the time.
    pub fn claim_shares(env: Env, holder: Address) -> Result<i128, Error> {
        holder.require_auth();
        let cfg = config(&env);
        let key = Key::Unclaimed(holder.clone());
        let amount: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        if amount == 0 {
            return Err(Error::NothingToClaim);
        }
        if !fund_authorized(&env, &cfg, &holder) {
            return Err(Error::NotAuthorizedHolder);
        }
        env.storage().persistent().remove(&key);
        let total: i128 = env.storage().instance().get(&Key::UnclaimedTotal).unwrap();
        env.storage()
            .instance()
            .set(&Key::UnclaimedTotal, &sub(total, amount)?);
        TokenClient::new(&env, &cfg.fund).transfer(
            &env.current_contract_address(),
            &holder,
            &amount,
        );
        book_add(&env, -amount)?;
        Ok(amount)
    }

    // ---- Views ----

    /// USDC available to lend in the window right now.
    pub fn capacity(env: Env, window: u64) -> i128 {
        load_window(&env, window).cash
    }

    /// Fee on `amount` borrowed now and repaid at `until` (minimum applies).
    pub fn quote(env: Env, amount: i128, until: u64) -> Result<i128, Error> {
        let cfg = config(&env);
        let now = env.ledger().timestamp();
        let secs = until.saturating_sub(now).max(cfg.min_fee_secs);
        fee(amount, cfg.rate_bps, secs)
    }

    /// What it takes to close an advance right now.
    pub fn owed(env: Env, id: u64) -> Result<i128, Error> {
        let cfg = config(&env);
        let a = load_advance(&env, id)?;
        if a.status != AdvanceStatus::Active {
            return Ok(0);
        }
        let now = env.ledger().timestamp();
        let accrued = fee(a.principal, cfg.rate_bps, now - a.checkpoint)?;
        let fees = add(a.fee_due, accrued)?;
        let top_up = (a.min_fee - (a.fee_paid + fees)).max(0);
        add(add(a.principal, fees)?, top_up)
    }

    /// Fund shares currently backing an advance (grows with dividends).
    pub fn pledged_shares(env: Env, id: u64) -> Result<i128, Error> {
        let cfg = config(&env);
        let a = load_advance(&env, id)?;
        if a.status != AdvanceStatus::Active {
            return Ok(0);
        }
        units_to_shares(&env, &TokenClient::new(&env, &cfg.fund), a.units)
    }

    pub fn window(env: Env, window: u64) -> Window {
        load_window(&env, window)
    }

    pub fn window_value(env: Env, window: u64) -> Result<i128, Error> {
        let cfg = config(&env);
        window_value(&cfg, &load_window(&env, window), env.ledger().timestamp())
    }

    pub fn advance(env: Env, id: u64) -> Result<Advance, Error> {
        load_advance(&env, id)
    }

    pub fn lp_units(env: Env, window: u64, lp: Address) -> i128 {
        env.storage()
            .persistent()
            .get(&Key::LpUnits(window, lp))
            .unwrap_or(0)
    }

    pub fn unclaimed(env: Env, holder: Address) -> i128 {
        env.storage()
            .persistent()
            .get(&Key::Unclaimed(holder))
            .unwrap_or(0)
    }

    pub fn book_shares(env: Env) -> i128 {
        env.storage().instance().get(&Key::BookShares).unwrap_or(0)
    }

    pub fn is_paused(env: Env) -> bool {
        env.storage().instance().get(&Key::Paused).unwrap_or(false)
    }

    pub fn config(env: Env) -> Config {
        config(&env)
    }
}

// ---- Internals ----

fn config(env: &Env) -> Config {
    env.storage().instance().get(&Key::Config).unwrap()
}

fn bump(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);
}

fn bump_persistent(env: &Env, key: &Key) {
    env.storage()
        .persistent()
        .extend_ttl(key, TTL_THRESHOLD, TTL_EXTEND_TO);
}

fn set_paused(env: &Env, paused: bool) {
    config(env).admin.require_auth();
    env.storage().instance().set(&Key::Paused, &paused);
    bump(env);
    PausedChanged { paused }.publish(env);
}

fn not_paused(env: &Env) -> Result<(), Error> {
    if env.storage().instance().get(&Key::Paused).unwrap_or(false) {
        Err(Error::Paused)
    } else {
        Ok(())
    }
}

fn positive(x: i128) -> Result<(), Error> {
    if x > 0 {
        Ok(())
    } else {
        Err(Error::NonPositiveAmount)
    }
}

/// `authorized()` traps when the address has no trustline; treat as false.
fn fund_authorized(env: &Env, cfg: &Config, addr: &Address) -> bool {
    matches!(
        StellarAssetClient::new(env, &cfg.fund).try_authorized(addr),
        Ok(Ok(true))
    )
}

fn is_weekend_period(now: u64) -> bool {
    // 0 = Sunday ... 6 = Saturday. Monday counts until the price refreshes.
    matches!((now / DAY + 4) % 7, 6 | 0 | 1)
}

fn fresh_nav(env: &Env, cfg: &Config, now: u64) -> Result<i128, Error> {
    let max_age = if is_weekend_period(now) {
        cfg.nav_age_weekend
    } else {
        cfg.nav_age_weekday
    };
    let nav = match NavClient::new(env, &cfg.nav).try_price(&max_age) {
        Ok(Ok(n)) => n,
        _ => return Err(Error::NavStale),
    };
    if nav.price < cfg.nav_floor {
        return Err(Error::NavBelowFloor);
    }
    Ok(nav.price)
}

fn load_window(env: &Env, cutoff: u64) -> Window {
    env.storage()
        .persistent()
        .get(&Key::Window(cutoff))
        .unwrap_or(Window {
            cutoff,
            ..Default::default()
        })
}

fn existing_window(env: &Env, cutoff: u64) -> Result<Window, Error> {
    env.storage()
        .persistent()
        .get(&Key::Window(cutoff))
        .ok_or(Error::NoSuchWindow)
}

fn save_window(env: &Env, w: &Window) {
    let key = Key::Window(w.cutoff);
    env.storage().persistent().set(&key, w);
    bump_persistent(env, &key);
}

fn load_advance(env: &Env, id: u64) -> Result<Advance, Error> {
    env.storage()
        .persistent()
        .get(&Key::Advance(id))
        .ok_or(Error::NoSuchAdvance)
}

fn save_advance(env: &Env, id: u64, a: &Advance) {
    let key = Key::Advance(id);
    env.storage().persistent().set(&key, a);
    bump_persistent(env, &key);
}

/// Value of a window: cash, principal and fees on active advances, and USDC
/// expected from redemptions in flight. Minimum-fee top-ups are left out,
/// which undervalues the window slightly (safe for existing LPs' claims only
/// in the depositor's favour by at most one hour of fees).
fn window_value(cfg: &Config, w: &Window, now: u64) -> Result<i128, Error> {
    let accrued_num = (w.principal_out)
        .checked_mul(now as i128)
        .and_then(|x| x.checked_sub(w.principal_time))
        .ok_or(Error::MathOverflow)?;
    let accrued = mul_div_floor(accrued_num, cfg.rate_bps, BPS * math::YEAR)?;
    add(
        add(add(w.cash, w.principal_out)?, add(w.fee_due, accrued)?)?,
        w.pending,
    )
}

/// Move accrued fee into `fee_due` and reset the checkpoint to `now`.
fn checkpoint(cfg: &Config, a: &mut Advance, w: &mut Window, now: u64) -> Result<(), Error> {
    let secs = now - a.checkpoint;
    if secs == 0 {
        return Ok(());
    }
    let accrued = fee(a.principal, cfg.rate_bps, secs)?;
    a.fee_due = add(a.fee_due, accrued)?;
    w.fee_due = add(w.fee_due, accrued)?;
    w.principal_time = add(w.principal_time, a.principal * secs as i128)?;
    a.checkpoint = now;
    Ok(())
}

/// Fund shares in the pool that back pledge units (excludes shares held for
/// frozen holders).
fn pledged_balance(env: &Env, fund: &TokenClient) -> Result<i128, Error> {
    let unclaimed: i128 = env.storage().instance().get(&Key::UnclaimedTotal).unwrap();
    Ok(sub(fund.balance(&env.current_contract_address()), unclaimed)?.max(0))
}

fn units_to_shares(env: &Env, fund: &TokenClient, units: i128) -> Result<i128, Error> {
    let total: i128 = env.storage().instance().get(&Key::PledgeUnits).unwrap();
    let bal = pledged_balance(env, fund)?;
    mul_div_floor(units, bal + 1, total + VIRTUAL_UNITS)
}

fn book_add(env: &Env, delta: i128) -> Result<(), Error> {
    let b: i128 = env.storage().instance().get(&Key::BookShares).unwrap_or(0);
    env.storage()
        .instance()
        .set(&Key::BookShares, &add(b, delta)?);
    Ok(())
}

/// Burn pledge units and hand the corresponding shares to the holder.
fn release_units(env: &Env, cfg: &Config, units: i128, holder: &Address) -> Result<i128, Error> {
    let fund = TokenClient::new(env, &cfg.fund);
    let shares = units_to_shares(env, &fund, units)?;
    let total: i128 = env.storage().instance().get(&Key::PledgeUnits).unwrap();
    env.storage()
        .instance()
        .set(&Key::PledgeUnits, &sub(total, units)?);
    give_shares(env, cfg, holder, shares)
}

/// Send shares to the holder, or hold them as claimable if the holder's
/// wallet is frozen. Returns shares sent or set aside.
fn give_shares(env: &Env, cfg: &Config, holder: &Address, shares: i128) -> Result<i128, Error> {
    if shares <= 0 {
        return Ok(0);
    }
    if fund_authorized(env, cfg, holder) {
        TokenClient::new(env, &cfg.fund).transfer(&env.current_contract_address(), holder, &shares);
        book_add(env, -shares)?;
    } else {
        let key = Key::Unclaimed(holder.clone());
        let held: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        env.storage().persistent().set(&key, &add(held, shares)?);
        bump_persistent(env, &key);
        let total: i128 = env.storage().instance().get(&Key::UnclaimedTotal).unwrap();
        env.storage()
            .instance()
            .set(&Key::UnclaimedTotal, &add(total, shares)?);
    }
    Ok(shares)
}

#[cfg(test)]
mod test;
