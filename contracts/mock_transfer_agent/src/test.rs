extern crate std;

use super::*;
use ed25519_dalek::{Signer, SigningKey};
use nav_attestor::{NavAttestor, NavAttestorClient, Sig};
use soroban_sdk::{
    testutils::{Address as _, IssuerFlags, Ledger},
    token::{StellarAssetClient, TokenClient},
    vec, Address, BytesN, Env,
};

const ONE: i128 = 10_000_000; // 1.0 with 7 decimals
/// Mon 2027-01-04 09:00:00 UTC.
const MONDAY_9AM: u64 = 1_799_053_200;
const CUTOFF_OFFSET: u64 = 9 * 3600 + 30 * 60; // 09:30 UTC

struct T {
    env: Env,
    agent: MockTransferAgentClient<'static>,
    nav: NavAttestorClient<'static>,
    keys: [SigningKey; 3],
    seq: core::cell::Cell<u64>,
    fund: TokenClient<'static>,
    usdc: TokenClient<'static>,
    usdc_admin: StellarAssetClient<'static>,
    operator: Address,
}

fn signing_key(i: u8) -> SigningKey {
    SigningKey::from_bytes(&[i + 1; 32])
}

impl T {
    fn publish_nav(&self, price: i128) {
        let ts = self.env.ledger().timestamp();
        let seq = self.seq.get() + 1;
        self.seq.set(seq);
        let msg = self.nav.message(&price, &ts, &seq);
        let mut buf = std::vec![0u8; msg.len() as usize];
        msg.copy_into_slice(&mut buf);
        let mut sigs = Vec::new(&self.env);
        for i in [0u32, 1] {
            sigs.push_back(Sig {
                signer: i,
                signature: BytesN::from_array(
                    &self.env,
                    &self.keys[i as usize].sign(&buf).to_bytes(),
                ),
            });
        }
        self.nav.submit(&price, &ts, &seq, &sigs);
    }

    fn approved_holder(&self, usdc: i128) -> Address {
        let h = Address::generate(&self.env);
        self.agent.set_authorized(&h, &true);
        if usdc > 0 {
            self.usdc_admin.mint(&h, &usdc);
        }
        h
    }

    fn at(&self, ts: u64) {
        self.env.ledger().set_timestamp(ts);
    }
}

fn setup_with(calendar: Calendar) -> T {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(MONDAY_9AM);

    // Gated fund token: auth required, revocable, clawback enabled.
    let issuer = Address::generate(&env);
    let fund_sac = env.register_stellar_asset_contract_v2(issuer);
    fund_sac.issuer().set_flag(IssuerFlags::RequiredFlag);
    fund_sac.issuer().set_flag(IssuerFlags::RevocableFlag);
    fund_sac.issuer().set_flag(IssuerFlags::ClawbackEnabledFlag);
    let fund_addr = fund_sac.address();

    let usdc_sac = env.register_stellar_asset_contract_v2(Address::generate(&env));
    let usdc_addr = usdc_sac.address();

    let keys = [signing_key(0), signing_key(1), signing_key(2)];
    let pubs = vec![
        &env,
        BytesN::from_array(&env, &keys[0].verifying_key().to_bytes()),
        BytesN::from_array(&env, &keys[1].verifying_key().to_bytes()),
        BytesN::from_array(&env, &keys[2].verifying_key().to_bytes()),
    ];
    let nav_id = env.register(NavAttestor, (fund_addr.clone(), pubs, 2u32));

    let operator = Address::generate(&env);
    let agent_id = env.register(
        MockTransferAgent,
        (
            operator.clone(),
            fund_addr.clone(),
            usdc_addr.clone(),
            nav_id.clone(),
            26 * 3600u64,
            calendar,
        ),
    );
    // Hand the fund token's admin role to the agent, as setup does on testnet.
    StellarAssetClient::new(&env, &fund_addr).set_admin(&agent_id);

    let t = T {
        agent: MockTransferAgentClient::new(&env, &agent_id),
        nav: NavAttestorClient::new(&env, &nav_id),
        keys,
        seq: core::cell::Cell::new(0),
        fund: TokenClient::new(&env, &fund_addr),
        usdc: TokenClient::new(&env, &usdc_addr),
        usdc_admin: StellarAssetClient::new(&env, &usdc_addr),
        operator,
        env,
    };
    t.publish_nav(ONE);
    t
}

fn daily() -> Calendar {
    Calendar {
        period: DAY,
        offset: CUTOFF_OFFSET,
        skip_weekends: true,
    }
}

fn setup() -> T {
    setup_with(daily())
}

#[test]
fn subscribe_mints_shares_at_nav() {
    let t = setup();
    let h = t.approved_holder(1_000 * ONE);
    let shares = t.agent.subscribe(&h, &(1_000 * ONE));
    assert_eq!(shares, 1_000 * ONE);
    assert_eq!(t.fund.balance(&h), 1_000 * ONE);
    assert_eq!(t.usdc.balance(&h), 0);
}

#[test]
fn unauthorized_holder_cannot_subscribe() {
    let t = setup();
    let h = Address::generate(&t.env);
    t.usdc_admin.mint(&h, &ONE);
    assert_eq!(
        t.agent.try_subscribe(&h, &ONE),
        Err(Ok(Error::NotAuthorized))
    );
}

#[test]
fn unauthorized_holder_cannot_redeem() {
    let t = setup();
    let h = t.approved_holder(10 * ONE);
    t.agent.subscribe(&h, &(10 * ONE));
    t.agent.set_authorized(&h, &false);
    assert_eq!(
        t.agent.try_request_redeem(&h, &h, &ONE),
        Err(Ok(Error::NotAuthorized))
    );
}

#[test]
fn frozen_holder_cannot_transfer() {
    let t = setup();
    let a = t.approved_holder(10 * ONE);
    let b = t.approved_holder(0);
    t.agent.subscribe(&a, &(10 * ONE));
    t.agent.set_authorized(&a, &false);
    assert!(t.fund.try_transfer(&a, &b, &ONE).is_err());
}

#[test]
fn transfer_to_unapproved_wallet_fails() {
    let t = setup();
    let a = t.approved_holder(10 * ONE);
    t.agent.subscribe(&a, &(10 * ONE));
    let stranger = Address::generate(&t.env);
    assert!(t.fund.try_transfer(&a, &stranger, &ONE).is_err());
}

#[test]
fn clawback_removes_shares() {
    let t = setup();
    let h = t.approved_holder(10 * ONE);
    t.agent.subscribe(&h, &(10 * ONE));
    t.agent.clawback(&h, &(4 * ONE));
    assert_eq!(t.fund.balance(&h), 6 * ONE);
}

#[test]
fn redeem_settles_at_cutoff_for_nav() {
    let t = setup();
    let h = t.approved_holder(100 * ONE);
    t.agent.subscribe(&h, &(100 * ONE)); // agent now holds 100 USDC
    let payee = Address::generate(&t.env);
    let id = t.agent.request_redeem(&h, &payee, &(40 * ONE));
    let tk = t.agent.ticket(&id);
    assert_eq!(tk.settle_after, MONDAY_9AM + 30 * 60);
    assert_eq!(tk.status, TicketStatus::Pending);
    assert_eq!(t.fund.balance(&h), 60 * ONE);

    t.at(tk.settle_after);
    let paid = t.agent.settle(&id);
    assert_eq!(paid, 40 * ONE);
    assert_eq!(t.usdc.balance(&payee), 40 * ONE);
    assert_eq!(t.agent.ticket(&id).status, TicketStatus::Settled);
    // Redeemed shares are burned, not held.
    assert_eq!(t.fund.balance(&t.agent.address), 0);
}

#[test]
fn redeem_pays_current_nav() {
    let t = setup();
    let h = t.approved_holder(100 * ONE);
    t.agent.subscribe(&h, &(100 * ONE));
    t.usdc_admin.mint(&t.agent.address, &(10 * ONE));
    let id = t.agent.request_redeem(&h, &h, &(100 * ONE));
    t.at(t.agent.ticket(&id).settle_after);
    t.publish_nav(ONE + ONE / 100); // NAV 1.01
    assert_eq!(t.agent.settle(&id), 101 * ONE);
}

#[test]
fn settle_before_cutoff_is_too_early() {
    let t = setup();
    let h = t.approved_holder(10 * ONE);
    t.agent.subscribe(&h, &(10 * ONE));
    let id = t.agent.request_redeem(&h, &h, &ONE);
    assert_eq!(t.agent.try_settle(&id), Err(Ok(Error::TooEarly)));
}

#[test]
fn settle_twice_rejected() {
    let t = setup();
    let h = t.approved_holder(10 * ONE);
    t.agent.subscribe(&h, &(10 * ONE));
    let id = t.agent.request_redeem(&h, &h, &ONE);
    t.at(t.agent.ticket(&id).settle_after);
    t.agent.settle(&id);
    assert_eq!(t.agent.try_settle(&id), Err(Ok(Error::AlreadySettled)));
}

#[test]
fn late_settlement_delays_but_does_not_lose() {
    let t = setup();
    let h = t.approved_holder(10 * ONE);
    t.agent.subscribe(&h, &(10 * ONE));
    let id = t.agent.request_redeem(&h, &h, &(10 * ONE));
    // Back office is two days late; ticket is still pending and still pays.
    t.at(t.agent.ticket(&id).settle_after + 2 * DAY);
    assert_eq!(t.agent.ticket(&id).status, TicketStatus::Pending);
    t.publish_nav(ONE);
    assert_eq!(t.agent.settle(&id), 10 * ONE);
}

#[test]
fn insufficient_cash_delays_until_topped_up() {
    let t = setup();
    let h = t.approved_holder(10 * ONE);
    t.agent.subscribe(&h, &(10 * ONE));
    // Back office moved the float away.
    let elsewhere = Address::generate(&t.env);
    t.usdc.transfer(&t.agent.address, &elsewhere, &(10 * ONE));
    let id = t.agent.request_redeem(&h, &h, &(10 * ONE));
    t.at(t.agent.ticket(&id).settle_after);
    assert_eq!(t.agent.try_settle(&id), Err(Ok(Error::InsufficientCash)));
    t.agent.fund_cash(&elsewhere, &(10 * ONE));
    assert_eq!(t.agent.settle(&id), 10 * ONE);
}

#[test]
fn stale_nav_blocks_settlement() {
    let t = setup();
    let h = t.approved_holder(10 * ONE);
    t.agent.subscribe(&h, &(10 * ONE));
    let id = t.agent.request_redeem(&h, &h, &ONE);
    t.at(MONDAY_9AM + 27 * 3600);
    assert!(t.agent.try_settle(&id).is_err());
}

#[test]
fn only_operator_can_settle() {
    let t = setup();
    let h = t.approved_holder(10 * ONE);
    t.agent.subscribe(&h, &(10 * ONE));
    let id = t.agent.request_redeem(&h, &h, &ONE);
    t.at(t.agent.ticket(&id).settle_after);
    t.env.set_auths(&[]);
    assert!(t.agent.try_settle(&id).is_err());
    let _ = &t.operator;
}

#[test]
fn only_operator_can_approve_wallets() {
    let t = setup();
    t.env.set_auths(&[]);
    let h = Address::generate(&t.env);
    assert!(t.agent.try_set_authorized(&h, &true).is_err());
}

#[test]
fn dividend_mints_pro_rata_and_skips_frozen() {
    let t = setup();
    let a = t.approved_holder(1_000 * ONE);
    let b = t.approved_holder(500 * ONE);
    let c = t.approved_holder(200 * ONE);
    t.agent.subscribe(&a, &(1_000 * ONE));
    t.agent.subscribe(&b, &(500 * ONE));
    t.agent.subscribe(&c, &(200 * ONE));
    t.agent.set_authorized(&c, &false);
    let stranger = Address::generate(&t.env);
    // 0.01% for the day.
    let minted = t.agent.pay_dividend(
        &vec![&t.env, a.clone(), b.clone(), c.clone(), stranger],
        &100_000,
    );
    assert_eq!(t.fund.balance(&a), 1_000 * ONE + ONE / 10);
    assert_eq!(t.fund.balance(&b), 500 * ONE + ONE / 20);
    assert_eq!(t.fund.balance(&c), 200 * ONE);
    assert_eq!(minted, ONE / 10 + ONE / 20);
}

#[test]
fn calendar_skips_weekends() {
    let cal = daily();
    let mon = MONDAY_9AM;
    let fri = mon + 4 * DAY;
    // Before Monday's cutoff → Monday 09:30.
    assert_eq!(next_cutoff(&cal, mon), mon + 30 * 60);
    // After Friday's cutoff → Monday 09:30, not Saturday.
    assert_eq!(next_cutoff(&cal, fri + 3600), mon + 7 * DAY + 30 * 60);
    // Saturday and Sunday → Monday.
    assert_eq!(next_cutoff(&cal, fri + DAY), mon + 7 * DAY + 30 * 60);
    assert_eq!(next_cutoff(&cal, fri + 2 * DAY), mon + 7 * DAY + 30 * 60);
    // Exactly at a cutoff → the next one.
    assert_eq!(next_cutoff(&cal, mon + 30 * 60), mon + DAY + 30 * 60);
}

#[test]
fn demo_calendar_ten_minute_windows() {
    let cal = Calendar {
        period: 600,
        offset: 0,
        skip_weekends: false,
    };
    assert_eq!(next_cutoff(&cal, 1_000), 1_200);
    assert_eq!(next_cutoff(&cal, 1_200), 1_800);
}

#[test]
#[should_panic]
fn weekend_skip_requires_daily_period() {
    setup_with(Calendar {
        period: 600,
        offset: 0,
        skip_weekends: true,
    });
}

#[test]
fn zero_amounts_rejected() {
    let t = setup();
    let h = t.approved_holder(10 * ONE);
    assert_eq!(
        t.agent.try_subscribe(&h, &0),
        Err(Ok(Error::NonPositiveAmount))
    );
    assert_eq!(
        t.agent.try_request_redeem(&h, &h, &-1),
        Err(Ok(Error::NonPositiveAmount))
    );
}

// ---- Testnet faucet ----

fn with_float(t: &T) {
    t.usdc_admin.mint(&t.agent.address, &(10 * FAUCET_USDC));
}

#[test]
fn faucet_approves_wallet_and_sends_test_assets() {
    let t = setup();
    with_float(&t);
    let w = Address::generate(&t.env);
    assert_eq!(t.agent.faucet_wait(&w), 0);
    t.agent.faucet(&w);
    // Only the wallet itself can claim for itself.
    let auths = t.env.auths();
    assert_eq!(auths.len(), 1);
    assert_eq!(auths[0].0, w);
    assert_eq!(t.fund.balance(&w), FAUCET_SHARES);
    assert_eq!(t.usdc.balance(&w), FAUCET_USDC);
    // Approved: it can now use the shares like any approved holder.
    let h = t.approved_holder(0);
    t.fund.transfer(&w, &h, &ONE);
    assert_eq!(t.fund.balance(&h), ONE);
    assert_eq!(t.agent.faucet_wait(&w), FAUCET_COOLDOWN);
}

#[test]
fn faucet_once_per_wallet_per_day() {
    let t = setup();
    with_float(&t);
    let w = Address::generate(&t.env);
    t.agent.faucet(&w);
    t.at(MONDAY_9AM + FAUCET_COOLDOWN - 1);
    assert_eq!(t.agent.try_faucet(&w), Err(Ok(Error::FaucetCooldown)));
    assert_eq!(t.agent.faucet_wait(&w), 1);
    // Another wallet is not blocked.
    t.agent.faucet(&Address::generate(&t.env));
    t.at(MONDAY_9AM + FAUCET_COOLDOWN);
    t.agent.faucet(&w);
    assert_eq!(t.fund.balance(&w), 2 * FAUCET_SHARES);
}

#[test]
fn faucet_stops_when_float_runs_out() {
    let t = setup();
    t.usdc_admin.mint(&t.agent.address, &(FAUCET_USDC - 1));
    let w = Address::generate(&t.env);
    assert_eq!(t.agent.try_faucet(&w), Err(Ok(Error::FaucetEmpty)));
    assert_eq!(t.fund.balance(&w), 0);
}

#[test]
fn faucet_does_not_unfreeze_a_frozen_wallet() {
    let t = setup();
    with_float(&t);
    let w = Address::generate(&t.env);
    t.agent.faucet(&w);
    t.agent.set_authorized(&w, &false); // the issuer freezes it
    t.at(MONDAY_9AM + FAUCET_COOLDOWN);
    assert_eq!(t.agent.try_faucet(&w), Err(Ok(Error::NotAuthorized)));
    assert_eq!(t.fund.balance(&w), FAUCET_SHARES);
    let h = t.approved_holder(0);
    assert!(t.fund.try_transfer(&w, &h, &ONE).is_err());
}
