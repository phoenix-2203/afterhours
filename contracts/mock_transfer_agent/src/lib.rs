//! Mock transfer agent for a permissioned money-market fund on testnet.
//!
//! **This is a test stand-in, not a real fund.** Real redemptions of funds
//! like BENJI run through the issuer's transfer agent off-chain; this contract
//! models the parts Afterhours depends on so the full flow can run on testnet:
//!
//! - It is the admin of the fund token's Stellar Asset Contract (SAC), so it can
//!   approve or freeze wallets, claw back shares, and mint dividends as new
//!   shares, like an issuer does.
//! - Redemptions are requested any time but settle only at the next cutoff on
//!   its calendar, priced at the attested NAV and paid in USDC.
//!
//! The operator key stands in for the transfer agent's back office.
#![no_std]

use afterhours_interfaces::{NavClient, Ticket, TicketStatus, SCALE};
use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype,
    token::{StellarAssetClient, TokenClient},
    Address, Env, Vec,
};

const DAY: u64 = 86_400;
const DAY_LEDGERS: u32 = 17_280;
const TTL_THRESHOLD: u32 = 30 * DAY_LEDGERS;
const TTL_EXTEND_TO: u32 = 120 * DAY_LEDGERS;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    BadCalendar = 1,
    NonPositiveAmount = 2,
    NotAuthorized = 3,
    NoSuchTicket = 4,
    AlreadySettled = 5,
    TooEarly = 6,
    InsufficientCash = 7,
    FaucetCooldown = 8,
    FaucetEmpty = 9,
}

/// Test faucet: fund shares minted and USDC sent per claim.
pub const FAUCET_SHARES: i128 = 1_000 * SCALE;
pub const FAUCET_USDC: i128 = 2_000 * SCALE;
/// One claim per wallet per day.
pub const FAUCET_COOLDOWN: u64 = DAY;

/// Settlement calendar: cutoffs at `offset + k * period` (seconds since
/// epoch). With `skip_weekends`, a cutoff falling on Saturday or Sunday (UTC)
/// moves to the same time on Monday.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Calendar {
    pub period: u64,
    pub offset: u64,
    pub skip_weekends: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Config {
    pub operator: Address,
    pub fund: Address,
    pub usdc: Address,
    pub nav: Address,
    pub nav_max_age: u64,
    pub calendar: Calendar,
}

#[contracttype]
enum Key {
    Config,
    NextTicket,
    Ticket(u64),
    Faucet(Address),
    FaucetApproved(Address),
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RedeemRequested {
    #[topic]
    pub id: u64,
    #[topic]
    pub holder: Address,
    pub payee: Address,
    pub shares: i128,
    pub settle_after: u64,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RedeemSettled {
    #[topic]
    pub id: u64,
    pub payee: Address,
    pub shares: i128,
    pub nav: i128,
    pub paid: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DividendPaid {
    pub rate_ppb: i128,
    pub holders: u32,
    pub minted: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Subscribed {
    #[topic]
    pub holder: Address,
    pub usdc: i128,
    pub shares: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FaucetClaimed {
    #[topic]
    pub to: Address,
    pub shares: i128,
    pub usdc: i128,
}

#[contract]
pub struct MockTransferAgent;

#[contractimpl]
impl MockTransferAgent {
    pub fn __constructor(
        env: Env,
        operator: Address,
        fund: Address,
        usdc: Address,
        nav: Address,
        nav_max_age: u64,
        calendar: Calendar,
    ) -> Result<(), Error> {
        if calendar.period == 0 || (calendar.skip_weekends && calendar.period != DAY) {
            return Err(Error::BadCalendar);
        }
        env.storage().instance().set(
            &Key::Config,
            &Config {
                operator,
                fund,
                usdc,
                nav,
                nav_max_age,
                calendar,
            },
        );
        env.storage().instance().set(&Key::NextTicket, &1u64);
        bump(&env);
        Ok(())
    }

    // ---- Issuer controls (operator only) ----

    /// Approve (KYC) or freeze a wallet for the fund token.
    pub fn set_authorized(env: Env, addr: Address, authorize: bool) {
        let cfg = operator_auth(&env);
        StellarAssetClient::new(&env, &cfg.fund).set_authorized(&addr, &authorize);
    }

    pub fn clawback(env: Env, from: Address, amount: i128) -> Result<(), Error> {
        let cfg = operator_auth(&env);
        positive(amount)?;
        StellarAssetClient::new(&env, &cfg.fund).clawback(&from, &amount);
        Ok(())
    }

    /// Mint `rate_ppb` (parts per billion) of each listed holder's balance as
    /// new shares, like a daily money-fund dividend. Unapproved or frozen
    /// holders are skipped (the SAC can't credit them).
    pub fn pay_dividend(env: Env, holders: Vec<Address>, rate_ppb: i128) -> Result<i128, Error> {
        let cfg = operator_auth(&env);
        positive(rate_ppb)?;
        let token = TokenClient::new(&env, &cfg.fund);
        let sac = StellarAssetClient::new(&env, &cfg.fund);
        let mut minted = 0i128;
        let mut paid = 0u32;
        for h in holders.iter() {
            if !is_authorized(&sac, &h) {
                continue;
            }
            let amount = token.balance(&h) * rate_ppb / 1_000_000_000;
            if amount > 0 {
                sac.mint(&h, &amount);
                minted += amount;
                paid += 1;
            }
        }
        DividendPaid {
            rate_ppb,
            holders: paid,
            minted,
        }
        .publish(&env);
        Ok(minted)
    }

    /// Fund USDC float for redemptions (anyone may top it up).
    pub fn fund_cash(env: Env, from: Address, amount: i128) -> Result<(), Error> {
        from.require_auth();
        positive(amount)?;
        let cfg = config(&env);
        TokenClient::new(&env, &cfg.usdc).transfer(&from, env.current_contract_address(), &amount);
        Ok(())
    }

    // ---- Testnet faucet ----

    /// TESTNET ONLY. Lets anyone try the product from a browser wallet:
    /// approves `to` as a fund holder (once: a wallet the issuer has since
    /// frozen stays frozen), mints it `FAUCET_SHARES` test shares
    /// and sends `FAUCET_USDC` test USDC from this contract's float. `to`
    /// must sign, so nobody can claim for someone else, and each wallet can
    /// claim once per `FAUCET_COOLDOWN`. `to` needs trustlines for both
    /// assets first. A real transfer agent has no such function.
    pub fn faucet(env: Env, to: Address) -> Result<(), Error> {
        to.require_auth();
        let cfg = config(&env);
        let now = env.ledger().timestamp();
        let key = Key::Faucet(to.clone());
        if let Some(last) = env.storage().temporary().get::<_, u64>(&key) {
            if now < last.saturating_add(FAUCET_COOLDOWN) {
                return Err(Error::FaucetCooldown);
            }
        }
        let me = env.current_contract_address();
        let usdc = TokenClient::new(&env, &cfg.usdc);
        if usdc.balance(&me) < FAUCET_USDC {
            return Err(Error::FaucetEmpty);
        }
        let sac = StellarAssetClient::new(&env, &cfg.fund);
        if !is_authorized(&sac, &to) {
            // Approve a wallet once. If the issuer later froze it, the
            // faucet must not quietly undo that.
            let seen = Key::FaucetApproved(to.clone());
            if env.storage().persistent().has(&seen) {
                return Err(Error::NotAuthorized);
            }
            sac.set_authorized(&to, &true);
            env.storage().persistent().set(&seen, &true);
            env.storage()
                .persistent()
                .extend_ttl(&seen, TTL_THRESHOLD, TTL_EXTEND_TO);
        }
        sac.mint(&to, &FAUCET_SHARES);
        usdc.transfer(&me, &to, &FAUCET_USDC);
        env.storage().temporary().set(&key, &now);
        env.storage()
            .temporary()
            .extend_ttl(&key, DAY_LEDGERS + 100, DAY_LEDGERS + 100);
        bump(&env);
        FaucetClaimed {
            to,
            shares: FAUCET_SHARES,
            usdc: FAUCET_USDC,
        }
        .publish(&env);
        Ok(())
    }

    /// Seconds until `to` may claim again (0 = now).
    pub fn faucet_wait(env: Env, to: Address) -> u64 {
        let now = env.ledger().timestamp();
        match env.storage().temporary().get::<_, u64>(&Key::Faucet(to)) {
            Some(last) => last.saturating_add(FAUCET_COOLDOWN).saturating_sub(now),
            None => 0,
        }
    }

    // ---- Investor flows ----

    /// Buy shares with USDC at the attested NAV. Holder must be approved.
    pub fn subscribe(env: Env, holder: Address, usdc_amount: i128) -> Result<i128, Error> {
        holder.require_auth();
        positive(usdc_amount)?;
        let cfg = config(&env);
        let sac = StellarAssetClient::new(&env, &cfg.fund);
        if !is_authorized(&sac, &holder) {
            return Err(Error::NotAuthorized);
        }
        let nav = NavClient::new(&env, &cfg.nav).price(&cfg.nav_max_age);
        let shares = usdc_amount * SCALE / nav.price;
        positive(shares)?;
        TokenClient::new(&env, &cfg.usdc).transfer(
            &holder,
            env.current_contract_address(),
            &usdc_amount,
        );
        sac.mint(&holder, &shares);
        Subscribed {
            holder,
            usdc: usdc_amount,
            shares,
        }
        .publish(&env);
        Ok(shares)
    }

    /// Hand `shares` to the agent for redemption at the next cutoff. USDC is
    /// paid to `payee` on settlement. Holder must be approved.
    pub fn request_redeem(
        env: Env,
        holder: Address,
        payee: Address,
        shares: i128,
    ) -> Result<u64, Error> {
        holder.require_auth();
        positive(shares)?;
        let cfg = config(&env);
        let sac = StellarAssetClient::new(&env, &cfg.fund);
        if !is_authorized(&sac, &holder) {
            return Err(Error::NotAuthorized);
        }
        let me = env.current_contract_address();
        if !is_authorized(&sac, &me) {
            sac.set_authorized(&me, &true);
        }
        TokenClient::new(&env, &cfg.fund).transfer(&holder, &me, &shares);

        let id: u64 = env.storage().instance().get(&Key::NextTicket).unwrap();
        env.storage().instance().set(&Key::NextTicket, &(id + 1));
        let settle_after = next_cutoff(&cfg.calendar, env.ledger().timestamp());
        let t = Ticket {
            holder: holder.clone(),
            payee: payee.clone(),
            shares,
            settle_after,
            status: TicketStatus::Pending,
            paid: 0,
        };
        env.storage().persistent().set(&Key::Ticket(id), &t);
        env.storage()
            .persistent()
            .extend_ttl(&Key::Ticket(id), TTL_THRESHOLD, TTL_EXTEND_TO);
        bump(&env);
        RedeemRequested {
            id,
            holder,
            payee,
            shares,
            settle_after,
        }
        .publish(&env);
        Ok(id)
    }

    /// Back office settles a ticket after its cutoff at the attested NAV.
    pub fn settle(env: Env, id: u64) -> Result<i128, Error> {
        let cfg = operator_auth(&env);
        let key = Key::Ticket(id);
        let mut t: Ticket = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(Error::NoSuchTicket)?;
        if t.status == TicketStatus::Settled {
            return Err(Error::AlreadySettled);
        }
        if env.ledger().timestamp() < t.settle_after {
            return Err(Error::TooEarly);
        }
        let nav = NavClient::new(&env, &cfg.nav).price(&cfg.nav_max_age);
        let paid = t.shares * nav.price / SCALE;
        let me = env.current_contract_address();
        let usdc = TokenClient::new(&env, &cfg.usdc);
        if usdc.balance(&me) < paid {
            return Err(Error::InsufficientCash);
        }
        TokenClient::new(&env, &cfg.fund).burn(&me, &t.shares);
        usdc.transfer(&me, &t.payee, &paid);
        t.status = TicketStatus::Settled;
        t.paid = paid;
        env.storage().persistent().set(&key, &t);
        RedeemSettled {
            id,
            payee: t.payee,
            shares: t.shares,
            nav: nav.price,
            paid,
        }
        .publish(&env);
        Ok(paid)
    }

    // ---- Views ----

    pub fn next_settlement(env: Env, now: u64) -> u64 {
        next_cutoff(&config(&env).calendar, now)
    }

    pub fn ticket(env: Env, id: u64) -> Result<Ticket, Error> {
        env.storage()
            .persistent()
            .get(&Key::Ticket(id))
            .ok_or(Error::NoSuchTicket)
    }

    pub fn config(env: Env) -> Config {
        config(&env)
    }
}

fn config(env: &Env) -> Config {
    env.storage().instance().get(&Key::Config).unwrap()
}

fn operator_auth(env: &Env) -> Config {
    let cfg = config(env);
    cfg.operator.require_auth();
    bump(env);
    cfg
}

fn bump(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);
}

fn positive(x: i128) -> Result<(), Error> {
    if x > 0 {
        Ok(())
    } else {
        Err(Error::NonPositiveAmount)
    }
}

/// `authorized()` traps for an address with no trustline; treat that as false.
fn is_authorized(sac: &StellarAssetClient, addr: &Address) -> bool {
    matches!(sac.try_authorized(addr), Ok(Ok(true)))
}

/// First cutoff strictly after `now`.
pub fn next_cutoff(cal: &Calendar, now: u64) -> u64 {
    let base = if now < cal.offset {
        cal.offset
    } else {
        let k = (now - cal.offset) / cal.period + 1;
        cal.offset + k * cal.period
    };
    if !cal.skip_weekends {
        return base;
    }
    // 1970-01-01 was a Thursday: (days + 4) % 7 gives 0 = Sunday, 6 = Saturday.
    let dow = (base / DAY + 4) % 7;
    match dow {
        6 => base + 2 * DAY,
        0 => base + DAY,
        _ => base,
    }
}

#[cfg(test)]
mod test;
