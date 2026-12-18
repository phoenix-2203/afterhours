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
    vec,
    xdr::ToXdr,
    Address, Bytes, BytesN, Env, IntoVal, Vec,
};

const DAY: u64 = 86_400;
const DAY_LEDGERS: u32 = 17_280;
const TTL_THRESHOLD: u32 = 30 * DAY_LEDGERS;
const TTL_EXTEND_TO: u32 = 120 * DAY_LEDGERS;
/// Virtual units for LP and pledge share maths (blunts donation/inflation
/// attacks on the first depositor).
const VIRTUAL_UNITS: i128 = 1_000;
const MAX_PAYEES: u32 = 5;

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
    NoSuchLine = 24,
    LineClosed = 25,
    PayeeNotAllowed = 26,
    OverLimit = 27,
    TooManyPayees = 28,
    LineExpired = 29,
    NotYourLine = 30,
    FeeAboveMax = 31,
    GuardianRequired = 32,
    GuardianAlreadySet = 33,
    NoGuardian = 34,
    NavAboveCeiling = 35,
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
    /// Highest NAV the pool will lend against. A money-market fund's NAV
    /// barely moves, so a price above this is treated as a bad attestation.
    pub nav_ceiling: i128,
    pub nav_age_weekday: u64,
    pub nav_age_weekend: u64,
    pub borrower_cap_bps: i128,
    pub min_deposit: i128,
    pub lp_mode: LpMode,
    /// Commitment fee (APR, bps) on a standby line's limit, paid upfront.
    pub commitment_bps: i128,
    /// Share of commitment fees kept as a first-loss reserve (bps).
    pub reserve_bps: i128,
    /// Delay before a newly proposed payee can receive draws.
    pub payee_delay_secs: u64,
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
    /// Undrawn standby-line limits; this cash is reserved for those lines.
    pub reserved: i128,
    /// Pledge units backing this window's active advances and open lines.
    pub pledged_units: i128,
}

/// Health of one window, for monitoring.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowHealth {
    pub cutoff: u64,
    pub cash: i128,
    pub reserved: i128,
    pub lent: i128,
    pub fees_accrued: i128,
    pub pending_redemptions: i128,
    pub value: i128,
    pub open: u32,
    pub loss: i128,
    /// Fund shares backing the window's active advances and lines.
    pub collateral_shares: i128,
    /// Those shares at the latest attested NAV (USDC).
    pub collateral_value: i128,
    /// Collateral value / (lent + fees), in bps; -1 when nothing is owed.
    pub coverage_bps: i128,
}

/// Whole-pool solvency: what the pool holds against what it owes.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Solvency {
    pub usdc_held: i128,
    /// USDC the windows and the first-loss reserve are entitled to.
    pub usdc_claimed: i128,
    pub usdc_surplus: i128,
    pub reserve: i128,
    pub shares_held: i128,
    pub shares_booked: i128,
    pub nav: i128,
    pub nav_timestamp: u64,
    pub paused: bool,
    pub windows: Vec<WindowHealth>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SyncReport {
    pub dividend: i128,
    pub clawback: i128,
    pub frozen: bool,
    pub paused: bool,
}

/// ML-DSA-65 (FIPS 204) key that alone can add payees to a line.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Guardian {
    pub public_key: BytesN<1952>,
    pub nonce: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingPayee {
    pub payee: Address,
    pub effective: u64,
}

/// A standby line: shares pledged and capacity reserved before the window,
/// drawable in seconds by a separate drawer key to pre-approved payees.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Line {
    pub holder: Address,
    pub drawer: Address,
    pub window: u64,
    pub maturity: u64,
    /// Pledge units held by the line until the first draw moves them into
    /// the line's advance.
    pub units: i128,
    pub limit: i128,
    pub drawn: i128,
    /// Advance id once drawn (0 = none).
    pub advance: u64,
    pub payees: Vec<Address>,
    /// At most one payee waiting out the delay.
    pub pending: Vec<PendingPayee>,
    pub open: bool,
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
    /// Fund shares the pool's books say it holds (pledged + unclaimed).
    BookShares,
    Window(u64),
    Advance(u64),
    LpUnits(u64, Address),
    Borrowed(u64, Address),
    /// Pledge units kept for a holder whose wallet was frozen when shares
    /// were due. They stay in the index, so dividends and clawbacks reach
    /// them pro rata like every other share in the pool.
    Unclaimed(Address),
    NextLine,
    Line(u64),
    /// First-loss reserve (USDC) funded by commitment fees.
    Reserve,
    /// Windows that still hold cash, loans, lines or claims.
    Windows,
    /// Post-quantum guardian of a standby line.
    Guardian(u64),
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
    pub covered: i128,
    pub loss: i128,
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
pub struct LineOpened {
    #[topic]
    pub id: u64,
    #[topic]
    pub holder: Address,
    pub window: u64,
    pub shares: i128,
    pub limit: i128,
    pub commitment_fee: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LineDrawn {
    #[topic]
    pub id: u64,
    pub advance: u64,
    pub amount: i128,
    pub payee: Address,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayeeProposed {
    #[topic]
    pub id: u64,
    pub payee: Address,
    pub effective: u64,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuardianSet {
    #[topic]
    pub id: u64,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayeeAddedByGuardian {
    #[topic]
    pub id: u64,
    pub payee: Address,
    pub nonce: u64,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayeeRemoved {
    #[topic]
    pub id: u64,
    pub payee: Address,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DrawerChanged {
    #[topic]
    pub id: u64,
    pub drawer: Address,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LineClosed {
    #[topic]
    pub id: u64,
    pub released: i128,
    pub shares_returned: i128,
}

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
            && cfg.nav_ceiling >= cfg.nav_floor
            && cfg.borrower_cap_bps > 0
            && cfg.borrower_cap_bps <= BPS
            && cfg.min_deposit > 0
            && cfg.grace_secs > 0
            && cfg.nav_age_weekday > 0
            && cfg.nav_age_weekend >= cfg.nav_age_weekday
            && cfg.commitment_bps >= 0
            && cfg.commitment_bps <= BPS
            && cfg.reserve_bps >= 0
            && cfg.reserve_bps <= BPS;
        if !ok {
            return Err(Error::BadConfig);
        }
        let s = env.storage().instance();
        s.set(&Key::Config, &cfg);
        s.set(&Key::Paused, &false);
        s.set(&Key::NextAdvance, &1u64);
        s.set(&Key::PledgeUnits, &0i128);
        s.set(&Key::BookShares, &0i128);
        s.set(&Key::NextLine, &1u64);
        s.set(&Key::Reserve, &0i128);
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
        if amount > free_cash(&w) {
            return Err(Error::OverCapacity);
        }
        let bkey = Key::Borrowed(window, holder.clone());
        let borrowed: i128 = env.storage().persistent().get(&bkey).unwrap_or(0);
        let cap = mul_div_floor(w.deposits, cfg.borrower_cap_bps, BPS)?;
        if add(borrowed, amount)? > cap {
            return Err(Error::OverBorrowerCap);
        }

        check_collateral(&cfg, shares, nav, amount, window - now)?;
        let units = pledge(&env, &cfg, &holder, shares)?;

        TokenClient::new(&env, &cfg.usdc).transfer(&pool, &payee, &amount);

        w.cash = sub(w.cash, amount)?;
        w.principal_out = add(w.principal_out, amount)?;
        w.principal_time = add(w.principal_time, amount * now as i128)?;
        w.open += 1;
        w.pledged_units = add(w.pledged_units, units)?;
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
        // Pull exactly what the payer signed for, then refund any excess:
        // the amount owed grows every second, so a signed transfer of
        // "what is owed" would never match by the time it lands.
        let usdc = TokenClient::new(&env, &cfg.usdc);
        let pool = env.current_contract_address();
        usdc.transfer(&payer, &pool, &amount);
        if amount > pay {
            usdc.transfer(&pool, &payer, &(amount - pay));
        }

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
            w.pledged_units = sub(w.pledged_units, a.units)?;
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
        // Without a usable price (signers silent, or a price outside the
        // floor/ceiling band) the pool redeems the whole pledge rather than
        // wait: settlement refunds anything above the debt in USDC.
        let nav = fresh_nav(&env, &cfg, now).ok();
        let mut w = existing_window(&env, a.window)?;
        checkpoint(&cfg, &mut a, &mut w, now)?;

        let to_settle = fee(a.principal, cfg.rate_bps, settles_at - now)?;
        let fees = add(a.fee_due, to_settle)?;
        let top_up = (a.min_fee - (a.fee_paid + fees)).max(0);
        let owed = add(add(a.principal, fees)?, top_up)?;

        absorb_dividends(&env, &cfg);
        let fund = TokenClient::new(&env, &cfg.fund);
        let entitlement = units_to_shares(&env, &fund, a.units)?;
        let needed = match nav {
            Some(nav) => {
                let buffered_nav = mul_div_floor(nav, BPS - cfg.haircut_bps, BPS)?;
                mul_div_ceil(owed, SCALE, buffered_nav)?.min(entitlement)
            }
            None => entitlement,
        };
        let rest = entitlement - needed;

        let total_units: i128 = env.storage().instance().get(&Key::PledgeUnits).unwrap();
        env.storage()
            .instance()
            .set(&Key::PledgeUnits, &sub(total_units, a.units)?);

        w.principal_out = sub(w.principal_out, a.principal)?;
        w.principal_time = sub(w.principal_time, a.principal * now as i128)?;
        w.fee_due = sub(w.fee_due, a.fee_due)?;
        w.pledged_units = sub(w.pledged_units, a.units)?;
        a.owed_at_settlement = owed;
        a.redeemed_shares = needed;

        if needed == 0 {
            // Nothing left to redeem (the issuer clawed the pledge back):
            // close the advance now so the window isn't locked forever.
            w.pending = add(w.pending, owed)?;
            let credited = credit_settlement(&env, &mut w, &a, id, 0)?;
            save_window(&env, &w);
            a.status = AdvanceStatus::Settled;
            save_advance(&env, id, &a);
            RedeemSettled {
                id,
                received: 0,
                credited,
                refunded: 0,
            }
            .publish(&env);
            return Ok(0);
        }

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

        w.pending = add(w.pending, owed)?;
        save_window(&env, &w);

        a.status = AdvanceStatus::Redeeming;
        a.ticket = ticket;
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
        let credited = credit_settlement(&env, &mut w, &a, id, received)?;
        let refunded = received - credited;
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
        let units: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        if units == 0 {
            return Err(Error::NothingToClaim);
        }
        if !fund_authorized(&env, &cfg, &holder) {
            return Err(Error::NotAuthorizedHolder);
        }
        env.storage().persistent().remove(&key);
        release_units(&env, &cfg, units, &holder)
    }

    // ---- Standby lines ----

    /// Pledge shares and reserve `limit` USDC of the coming window for this
    /// holder, paying the commitment fee upfront. `drawer` is a separate key
    /// (e.g. an agent) that can draw only to `payees`.
    pub fn open_line(
        env: Env,
        holder: Address,
        shares: i128,
        limit: i128,
        drawer: Address,
        payees: Vec<Address>,
        max_fee: i128,
    ) -> Result<u64, Error> {
        holder.require_auth();
        let cfg = config(&env);
        not_paused(&env)?;
        positive(shares)?;
        positive(limit)?;
        if payees.is_empty() || payees.len() > MAX_PAYEES {
            return Err(Error::TooManyPayees);
        }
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
        let mut w = load_window(&env, window);
        if limit > free_cash(&w) {
            return Err(Error::OverCapacity);
        }
        let bkey = Key::Borrowed(window, holder.clone());
        let borrowed: i128 = env.storage().persistent().get(&bkey).unwrap_or(0);
        let cap = mul_div_floor(w.deposits, cfg.borrower_cap_bps, BPS)?;
        if add(borrowed, limit)? > cap {
            return Err(Error::OverBorrowerCap);
        }
        check_collateral(&cfg, shares, nav, limit, window - now)?;

        // Commitment fee: paid now for the guarantee, whether drawn or not.
        // The holder authorizes `max_fee` (a fixed amount, so the signed
        // transfer can't drift with the clock) and gets the excess back.
        let commitment = commitment_fee(&cfg, limit, window - now)?;
        if commitment > max_fee {
            return Err(Error::FeeAboveMax);
        }
        if max_fee > 0 {
            let usdc = TokenClient::new(&env, &cfg.usdc);
            usdc.transfer(&holder, &pool, &max_fee);
            if max_fee > commitment {
                usdc.transfer(&pool, &holder, &(max_fee - commitment));
            }
            let to_reserve = mul_div_floor(commitment, cfg.reserve_bps, BPS)?;
            let r: i128 = env.storage().instance().get(&Key::Reserve).unwrap_or(0);
            env.storage()
                .instance()
                .set(&Key::Reserve, &add(r, to_reserve)?);
            w.cash = add(w.cash, commitment - to_reserve)?;
        }

        let units = pledge(&env, &cfg, &holder, shares)?;
        w.reserved = add(w.reserved, limit)?;
        w.pledged_units = add(w.pledged_units, units)?;
        save_window(&env, &w);
        env.storage()
            .persistent()
            .set(&bkey, &add(borrowed, limit)?);
        bump_persistent(&env, &bkey);

        let id: u64 = env.storage().instance().get(&Key::NextLine).unwrap();
        env.storage().instance().set(&Key::NextLine, &(id + 1));
        let line = Line {
            holder: holder.clone(),
            drawer,
            window,
            maturity: window - cfg.grace_secs,
            units,
            limit,
            drawn: 0,
            advance: 0,
            payees,
            pending: Vec::new(&env),
            open: true,
        };
        save_line(&env, id, &line);
        bump(&env);
        LineOpened {
            id,
            holder,
            window,
            shares,
            limit,
            commitment_fee: commitment,
        }
        .publish(&env);
        Ok(id)
    }

    /// Draw from a standby line. Only the drawer key; only to an allowed
    /// payee; capacity was reserved when the line opened.
    pub fn draw(env: Env, line_id: u64, amount: i128, payee: Address) -> Result<u64, Error> {
        let cfg = config(&env);
        let mut line = load_line(&env, line_id)?;
        line.drawer.require_auth();
        not_paused(&env)?;
        positive(amount)?;
        if !line.open {
            return Err(Error::LineClosed);
        }
        let now = env.ledger().timestamp();
        if now >= line.maturity {
            return Err(Error::LineExpired);
        }
        promote_pending(&mut line, now);
        if !line.payees.contains(&payee) {
            return Err(Error::PayeeNotAllowed);
        }
        if add(line.drawn, amount)? > line.limit {
            return Err(Error::OverLimit);
        }
        let nav = fresh_nav(&env, &cfg, now)?;
        let mut w = existing_window(&env, line.window)?;
        let fund = TokenClient::new(&env, &cfg.fund);

        let id = if line.advance == 0 {
            let shares = units_to_shares(&env, &fund, line.units)?;
            check_collateral(&cfg, shares, nav, amount, line.window - now)?;
            let id: u64 = env.storage().instance().get(&Key::NextAdvance).unwrap();
            env.storage().instance().set(&Key::NextAdvance, &(id + 1));
            let a = Advance {
                holder: line.holder.clone(),
                window: line.window,
                units: line.units,
                principal: amount,
                fee_due: 0,
                fee_paid: 0,
                min_fee: fee(amount, cfg.rate_bps, cfg.min_fee_secs)?,
                checkpoint: now,
                opened: now,
                maturity: line.maturity,
                status: AdvanceStatus::Active,
                ticket: 0,
                owed_at_settlement: 0,
                redeemed_shares: 0,
            };
            save_advance(&env, id, &a);
            line.units = 0;
            line.advance = id;
            w.open += 1;
            id
        } else {
            let id = line.advance;
            let mut a = load_advance(&env, id)?;
            if a.status != AdvanceStatus::Active {
                return Err(Error::LineClosed);
            }
            checkpoint(&cfg, &mut a, &mut w, now)?;
            let shares = units_to_shares(&env, &fund, a.units)?;
            let total = add(add(a.principal, a.fee_due)?, amount)?;
            check_collateral(&cfg, shares, nav, total, line.window - now)?;
            a.principal = add(a.principal, amount)?;
            a.min_fee = add(a.min_fee, fee(amount, cfg.rate_bps, cfg.min_fee_secs)?)?;
            save_advance(&env, id, &a);
            id
        };

        w.cash = sub(w.cash, amount)?;
        w.reserved = sub(w.reserved, amount)?;
        w.principal_out = add(w.principal_out, amount)?;
        w.principal_time = add(w.principal_time, amount * now as i128)?;
        save_window(&env, &w);
        line.drawn = add(line.drawn, amount)?;
        save_line(&env, line_id, &line);
        TokenClient::new(&env, &cfg.usdc).transfer(
            &env.current_contract_address(),
            &payee,
            &amount,
        );
        LineDrawn {
            id: line_id,
            advance: id,
            amount,
            payee,
        }
        .publish(&env);
        Ok(id)
    }

    /// Holder proposes a new payee; it becomes usable after the delay. A
    /// stolen drawer key cannot do this.
    pub fn propose_payee(env: Env, line_id: u64, payee: Address) -> Result<u64, Error> {
        let cfg = config(&env);
        let mut line = load_line(&env, line_id)?;
        line.holder.require_auth();
        if !line.open {
            return Err(Error::LineClosed);
        }
        if env.storage().persistent().has(&Key::Guardian(line_id)) {
            return Err(Error::GuardianRequired);
        }
        let now = env.ledger().timestamp();
        promote_pending(&mut line, now);
        if line.payees.len() >= MAX_PAYEES {
            return Err(Error::TooManyPayees);
        }
        let effective = now + cfg.payee_delay_secs;
        line.pending = vec![
            &env,
            PendingPayee {
                payee: payee.clone(),
                effective,
            },
        ];
        save_line(&env, line_id, &line);
        PayeeProposed {
            id: line_id,
            payee,
            effective,
        }
        .publish(&env);
        Ok(effective)
    }

    /// Holder attaches a post-quantum guardian key to a line (once). From
    /// then on only an ML-DSA-65 signature by that key can add payees, so
    /// no classical key, not even the holder's own, can add a destination.
    pub fn set_guardian(env: Env, line_id: u64, public_key: BytesN<1952>) -> Result<(), Error> {
        let mut line = load_line(&env, line_id)?;
        line.holder.require_auth();
        if !line.open {
            return Err(Error::LineClosed);
        }
        let key = Key::Guardian(line_id);
        if env.storage().persistent().has(&key) {
            return Err(Error::GuardianAlreadySet);
        }
        env.storage().persistent().set(
            &key,
            &Guardian {
                public_key,
                nonce: 0,
            },
        );
        bump_persistent(&env, &key);
        // A payee proposed with the classical key but not yet effective is
        // cancelled: from now on only the guardian adds destinations.
        promote_pending(&mut line, env.ledger().timestamp());
        if !line.pending.is_empty() {
            line.pending = Vec::new(&env);
            save_line(&env, line_id, &line);
        }
        GuardianSet { id: line_id }.publish(&env);
        Ok(())
    }

    /// The exact bytes the guardian signs to add `payee` to the line next.
    pub fn payee_message(env: Env, line_id: u64, payee: Address) -> Result<Bytes, Error> {
        let g: Guardian = env
            .storage()
            .persistent()
            .get(&Key::Guardian(line_id))
            .ok_or(Error::NoGuardian)?;
        Ok(payee_message(&env, line_id, &payee, g.nonce))
    }

    /// Add a payee with the guardian's ML-DSA-65 signature. Takes effect at
    /// once; anyone may submit it (the signature is the authorization).
    pub fn add_payee_pq(
        env: Env,
        line_id: u64,
        payee: Address,
        signature: BytesN<3309>,
    ) -> Result<u64, Error> {
        let mut line = load_line(&env, line_id)?;
        if !line.open {
            return Err(Error::LineClosed);
        }
        let key = Key::Guardian(line_id);
        let mut g: Guardian = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(Error::NoGuardian)?;
        let msg = payee_message(&env, line_id, &payee, g.nonce);
        // Traps on a bad signature (FIPS 204, empty context).
        env.crypto()
            .ml_dsa_65_verify(&g.public_key, &msg, &signature, &Bytes::new(&env));
        promote_pending(&mut line, env.ledger().timestamp());
        if !line.payees.contains(&payee) {
            if line.payees.len() >= MAX_PAYEES {
                return Err(Error::TooManyPayees);
            }
            line.payees.push_back(payee.clone());
        }
        let nonce = g.nonce;
        g.nonce += 1;
        env.storage().persistent().set(&key, &g);
        bump_persistent(&env, &key);
        save_line(&env, line_id, &line);
        PayeeAddedByGuardian {
            id: line_id,
            payee,
            nonce,
        }
        .publish(&env);
        Ok(g.nonce)
    }

    /// Holder removes a payee (or cancels a pending one) immediately.
    pub fn remove_payee(env: Env, line_id: u64, payee: Address) -> Result<(), Error> {
        let mut line = load_line(&env, line_id)?;
        line.holder.require_auth();
        if let Some(i) = line.payees.first_index_of(&payee) {
            line.payees.remove(i);
        }
        if matches!(line.pending.first(), Some(p) if p.payee == payee) {
            line.pending = Vec::new(&env);
        }
        save_line(&env, line_id, &line);
        PayeeRemoved { id: line_id, payee }.publish(&env);
        Ok(())
    }

    /// Holder rotates the drawer key immediately (e.g. after a compromise).
    pub fn set_drawer(env: Env, line_id: u64, drawer: Address) -> Result<(), Error> {
        let mut line = load_line(&env, line_id)?;
        line.holder.require_auth();
        line.drawer = drawer.clone();
        save_line(&env, line_id, &line);
        DrawerChanged {
            id: line_id,
            drawer,
        }
        .publish(&env);
        Ok(())
    }

    /// Close a line: releases its unused reservation and, if never drawn,
    /// returns the pledged shares. The holder may close any time; anyone may
    /// close it once it has expired.
    pub fn close_line(env: Env, line_id: u64) -> Result<i128, Error> {
        let cfg = config(&env);
        let mut line = load_line(&env, line_id)?;
        if !line.open {
            return Err(Error::LineClosed);
        }
        let now = env.ledger().timestamp();
        if now < line.maturity {
            line.holder.require_auth();
        }
        let mut w = existing_window(&env, line.window)?;
        let released = line.limit - line.drawn;
        w.reserved = sub(w.reserved, released)?;
        if line.advance == 0 {
            w.pledged_units = sub(w.pledged_units, line.units)?;
        }
        save_window(&env, &w);
        let mut returned = 0;
        if line.advance == 0 && line.units > 0 {
            returned = release_units(&env, &cfg, line.units, &line.holder)?;
            line.units = 0;
        }
        line.open = false;
        save_line(&env, line_id, &line);
        LineClosed {
            id: line_id,
            released,
            shares_returned: returned,
        }
        .publish(&env);
        Ok(returned)
    }

    // ---- Views ----

    /// USDC available to new advances in the window right now (cash not
    /// reserved for standby lines).
    pub fn capacity(env: Env, window: u64) -> i128 {
        free_cash(&load_window(&env, window))
    }

    /// USDC guaranteed to standby lines in the window (their undrawn limits).
    pub fn reserved(env: Env, window: u64) -> i128 {
        load_window(&env, window).reserved
    }

    pub fn line(env: Env, id: u64) -> Result<Line, Error> {
        load_line(&env, id)
    }

    /// Commitment fee for a standby line of `limit` opened now.
    pub fn line_fee(env: Env, limit: i128) -> Result<i128, Error> {
        let cfg = config(&env);
        let now = env.ledger().timestamp();
        let window =
            TransferAgentClient::new(&env, &cfg.agent).next_settlement(&(now + cfg.grace_secs));
        commitment_fee(&cfg, limit, window - now)
    }

    /// First-loss reserve balance (USDC).
    pub fn reserve(env: Env) -> i128 {
        env.storage().instance().get(&Key::Reserve).unwrap_or(0)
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

    /// Everything a risk desk checks on Monday morning, in one call.
    pub fn solvency(env: Env) -> Result<Solvency, Error> {
        let cfg = config(&env);
        let now = env.ledger().timestamp();
        let pool = env.current_contract_address();
        let fund = TokenClient::new(&env, &cfg.fund);
        let (nav, nav_timestamp) = match NavClient::new(&env, &cfg.nav).try_price(&u64::MAX) {
            Ok(Ok(n)) => (n.price, n.timestamp),
            _ => (0, 0),
        };
        let reserve: i128 = env.storage().instance().get(&Key::Reserve).unwrap_or(0);
        let list: Vec<u64> = env
            .storage()
            .instance()
            .get(&Key::Windows)
            .unwrap_or(Vec::new(&env));
        let mut windows = Vec::new(&env);
        let mut claimed = reserve;
        for cutoff in list.iter() {
            let w = load_window(&env, cutoff);
            claimed = add(claimed, w.cash)?;
            let value = window_value(&cfg, &w, now)?;
            let fees = sub(sub(sub(value, w.cash)?, w.principal_out)?, w.pending)?;
            let collateral_shares = units_to_shares(&env, &fund, w.pledged_units)?;
            let collateral_value = mul_div_floor(collateral_shares, nav, SCALE)?;
            let debt = add(w.principal_out, fees)?;
            let coverage_bps = if debt > 0 {
                mul_div_floor(collateral_value, BPS, debt)?
            } else {
                -1
            };
            windows.push_back(WindowHealth {
                cutoff,
                cash: w.cash,
                reserved: w.reserved,
                lent: w.principal_out,
                fees_accrued: fees,
                pending_redemptions: w.pending,
                value,
                open: w.open,
                loss: w.loss,
                collateral_shares,
                collateral_value,
                coverage_bps,
            });
        }
        let usdc_held = TokenClient::new(&env, &cfg.usdc).balance(&pool);
        Ok(Solvency {
            usdc_held,
            usdc_claimed: claimed,
            usdc_surplus: sub(usdc_held, claimed)?,
            reserve,
            shares_held: fund.balance(&pool),
            shares_booked: env.storage().instance().get(&Key::BookShares).unwrap_or(0),
            nav,
            nav_timestamp,
            paused: env.storage().instance().get(&Key::Paused).unwrap_or(false),
            windows,
        })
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

    /// Fund shares waiting for a holder whose wallet was frozen.
    pub fn unclaimed(env: Env, holder: Address) -> Result<i128, Error> {
        let cfg = config(&env);
        let units: i128 = env
            .storage()
            .persistent()
            .get(&Key::Unclaimed(holder))
            .unwrap_or(0);
        units_to_shares(&env, &TokenClient::new(&env, &cfg.fund), units)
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
    if nav.price > cfg.nav_ceiling {
        return Err(Error::NavAboveCeiling);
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
    // Keep the list of live windows that solvency() reports on.
    let live = w.cash > 0
        || w.units > 0
        || w.open > 0
        || w.reserved > 0
        || w.pending > 0
        || w.pledged_units > 0;
    let mut list: Vec<u64> = env
        .storage()
        .instance()
        .get(&Key::Windows)
        .unwrap_or(Vec::new(env));
    let at = list.first_index_of(w.cutoff);
    match (live, at) {
        (true, None) => list.push_back(w.cutoff),
        (false, Some(i)) => {
            list.remove(i);
        }
        _ => return,
    }
    env.storage().instance().set(&Key::Windows, &list);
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

/// Book a finished redemption against its window: credit up to what was
/// owed, let the first-loss reserve cover any shortfall before lenders do,
/// and close the advance in the window's count. Returns USDC credited.
fn credit_settlement(
    env: &Env,
    w: &mut Window,
    a: &Advance,
    id: u64,
    received: i128,
) -> Result<i128, Error> {
    let credited = received.min(a.owed_at_settlement);
    w.pending = sub(w.pending, a.owed_at_settlement)?;
    w.cash = add(w.cash, credited)?;
    if credited < a.owed_at_settlement {
        let short = a.owed_at_settlement - credited;
        let reserve: i128 = env.storage().instance().get(&Key::Reserve).unwrap_or(0);
        let covered = short.min(reserve);
        env.storage()
            .instance()
            .set(&Key::Reserve, &(reserve - covered));
        w.cash = add(w.cash, covered)?;
        let loss = short - covered;
        w.loss = add(w.loss, loss)?;
        Shortfall {
            window: a.window,
            id,
            amount: short,
            covered,
            loss,
        }
        .publish(env);
    }
    w.open -= 1;
    Ok(credited)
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

/// Fund shares in the pool. Every one of them backs pledge units: pledges,
/// open lines and shares kept for frozen holders.
fn pledged_balance(env: &Env, fund: &TokenClient) -> Result<i128, Error> {
    Ok(fund.balance(&env.current_contract_address()).max(0))
}

fn units_to_shares(env: &Env, fund: &TokenClient, units: i128) -> Result<i128, Error> {
    let total: i128 = env.storage().instance().get(&Key::PledgeUnits).unwrap();
    let bal = pledged_balance(env, fund)?;
    mul_div_floor(units, bal + 1, total + VIRTUAL_UNITS)
}

/// Domain tag for guardian-signed payee additions.
const PAYEE_DOMAIN: &[u8] = b"AFTERHOURS_PAYEE_V1";

fn payee_message(env: &Env, line_id: u64, payee: &Address, nonce: u64) -> Bytes {
    let mut m = Bytes::from_slice(env, PAYEE_DOMAIN);
    m.append(&env.current_contract_address().to_xdr(env));
    m.extend_from_array(&line_id.to_be_bytes());
    m.append(&payee.clone().to_xdr(env));
    m.extend_from_array(&nonce.to_be_bytes());
    m
}

fn commitment_fee(cfg: &Config, limit: i128, secs: u64) -> Result<i128, Error> {
    mul_div_ceil(
        limit
            .checked_mul(cfg.commitment_bps)
            .ok_or(Error::MathOverflow)?,
        secs as i128,
        BPS * math::YEAR,
    )
}

fn free_cash(w: &Window) -> i128 {
    (w.cash - w.reserved).max(0)
}

fn load_line(env: &Env, id: u64) -> Result<Line, Error> {
    env.storage()
        .persistent()
        .get(&Key::Line(id))
        .ok_or(Error::NoSuchLine)
}

fn save_line(env: &Env, id: u64, l: &Line) {
    let key = Key::Line(id);
    env.storage().persistent().set(&key, l);
    bump_persistent(env, &key);
}

fn promote_pending(line: &mut Line, now: u64) {
    if let Some(p) = line.pending.first() {
        if now >= p.effective {
            if !line.payees.contains(&p.payee) {
                line.payees.push_back(p.payee);
            }
            line.pending.pop_front();
        }
    }
}

/// Collateral after haircut must cover principal plus fee to settlement.
fn check_collateral(
    cfg: &Config,
    shares: i128,
    nav: i128,
    principal: i128,
    secs_to_settle: u64,
) -> Result<(), Error> {
    let fee_to_settle = fee(principal, cfg.rate_bps, secs_to_settle)?.max(fee(
        principal,
        cfg.rate_bps,
        cfg.min_fee_secs,
    )?);
    let value = mul_div_floor(shares, nav, SCALE)?;
    let lendable = mul_div_floor(value, BPS - cfg.haircut_bps, BPS)?;
    if add(principal, fee_to_settle)? > lendable {
        return Err(Error::HaircutBreached);
    }
    Ok(())
}

/// Move `shares` from the holder into the pooled index; returns units.
fn pledge(env: &Env, cfg: &Config, holder: &Address, shares: i128) -> Result<i128, Error> {
    absorb_dividends(env, cfg);
    let fund = TokenClient::new(env, &cfg.fund);
    let bal = pledged_balance(env, &fund)?;
    let total: i128 = env.storage().instance().get(&Key::PledgeUnits).unwrap();
    let units = mul_div_floor(shares, total + VIRTUAL_UNITS, bal + 1)?;
    positive(units)?;
    fund.transfer(holder, env.current_contract_address(), &shares);
    book_add(env, shares)?;
    env.storage()
        .instance()
        .set(&Key::PledgeUnits, &add(total, units)?);
    Ok(units)
}

/// Record any fund shares that arrived since the books were last updated
/// (dividends). Called before every share movement so the books never go
/// negative. Missing shares (clawback) are left for `sync()` to report.
fn absorb_dividends(env: &Env, cfg: &Config) {
    let balance = TokenClient::new(env, &cfg.fund).balance(&env.current_contract_address());
    let book: i128 = env.storage().instance().get(&Key::BookShares).unwrap_or(0);
    if balance > book {
        env.storage().instance().set(&Key::BookShares, &balance);
        DividendSynced {
            shares: balance - book,
            balance,
        }
        .publish(env);
    }
}

fn book_add(env: &Env, delta: i128) -> Result<(), Error> {
    let b: i128 = env.storage().instance().get(&Key::BookShares).unwrap_or(0);
    env.storage()
        .instance()
        .set(&Key::BookShares, &add(b, delta)?);
    Ok(())
}

/// Hand the shares behind `units` to the holder, burning the units. If the
/// holder's wallet is frozen, the units are kept for them instead (see
/// `claim_shares`). Returns the shares sent or set aside.
fn release_units(env: &Env, cfg: &Config, units: i128, holder: &Address) -> Result<i128, Error> {
    absorb_dividends(env, cfg);
    let fund = TokenClient::new(env, &cfg.fund);
    let shares = units_to_shares(env, &fund, units)?;
    if !fund_authorized(env, cfg, holder) {
        keep_for(env, holder, units)?;
        return Ok(shares);
    }
    let total: i128 = env.storage().instance().get(&Key::PledgeUnits).unwrap();
    env.storage()
        .instance()
        .set(&Key::PledgeUnits, &sub(total, units)?);
    if shares > 0 {
        fund.transfer(&env.current_contract_address(), holder, &shares);
        book_add(env, -shares)?;
    }
    Ok(shares)
}

/// Send `shares` that sit in the pool but back no units (their units were
/// just burned) to the holder; if the holder is frozen, mint units for them
/// and keep those. Returns the shares sent or set aside.
fn give_shares(env: &Env, cfg: &Config, holder: &Address, shares: i128) -> Result<i128, Error> {
    if shares <= 0 {
        return Ok(0);
    }
    let fund = TokenClient::new(env, &cfg.fund);
    if fund_authorized(env, cfg, holder) {
        fund.transfer(&env.current_contract_address(), holder, &shares);
        book_add(env, -shares)?;
        return Ok(shares);
    }
    let backed = sub(pledged_balance(env, &fund)?, shares)?;
    let total: i128 = env.storage().instance().get(&Key::PledgeUnits).unwrap();
    let units = mul_div_floor(shares, total + VIRTUAL_UNITS, backed + 1)?;
    env.storage()
        .instance()
        .set(&Key::PledgeUnits, &add(total, units)?);
    keep_for(env, holder, units)?;
    Ok(shares)
}

fn keep_for(env: &Env, holder: &Address, units: i128) -> Result<(), Error> {
    let key = Key::Unclaimed(holder.clone());
    let held: i128 = env.storage().persistent().get(&key).unwrap_or(0);
    env.storage().persistent().set(&key, &add(held, units)?);
    bump_persistent(env, &key);
    Ok(())
}

#[cfg(test)]
mod test;
