extern crate std;

use super::*;
use ed25519_dalek::{Signer, SigningKey};
use mock_transfer_agent::{Calendar, MockTransferAgent, MockTransferAgentClient};
use nav_attestor::{NavAttestor, NavAttestorClient, Sig};
use soroban_sdk::{
    testutils::{Address as _, IssuerFlags, Ledger},
    token::{StellarAssetClient, TokenClient},
    vec, Address, BytesN, Env, IntoVal, Vec,
};

const ONE: i128 = 10_000_000;
/// Fri 2027-01-15 08:00:00 UTC, a weekday morning.
const T0: u64 = 1_800_000_000;
const PERIOD: u64 = 600;
const GRACE: u64 = 120;

struct H {
    env: Env,
    pool: AfterhoursClient<'static>,
    agent: MockTransferAgentClient<'static>,
    nav: NavAttestorClient<'static>,
    keys: [SigningKey; 3],
    seq: core::cell::Cell<u64>,
    fund: TokenClient<'static>,
    usdc: TokenClient<'static>,
    usdc_admin: StellarAssetClient<'static>,
    admin: Address,
}

fn key(i: u8) -> SigningKey {
    SigningKey::from_bytes(&[i + 1; 32])
}

fn base_config(env: &Env) -> Config {
    Config {
        admin: Address::generate(env),
        fund: Address::generate(env),
        usdc: Address::generate(env),
        nav: Address::generate(env),
        agent: Address::generate(env),
        haircut_bps: 50,
        rate_bps: 400,
        min_fee_secs: 3_600,
        grace_secs: GRACE,
        nav_floor: 9_950_000,
        nav_ceiling: 10_500_000,
        nav_age_weekday: 26 * 3_600,
        nav_age_weekend: 74 * 3_600,
        borrower_cap_bps: 2_500,
        min_deposit: ONE,
        lp_mode: LpMode::Open,
        commitment_bps: 25,
        reserve_bps: 2_000,
        payee_delay_secs: 86_400,
    }
}

fn setup_with(mode: LpMode) -> H {
    setup_custom(mode, 86_400)
}

fn setup_custom(mode: LpMode, payee_delay: u64) -> H {
    let env = Env::default();
    env.mock_all_auths();
    env.cost_estimate().budget().reset_unlimited();
    env.ledger().set_timestamp(T0);

    let fund_sac = env.register_stellar_asset_contract_v2(Address::generate(&env));
    fund_sac.issuer().set_flag(IssuerFlags::RequiredFlag);
    fund_sac.issuer().set_flag(IssuerFlags::RevocableFlag);
    fund_sac.issuer().set_flag(IssuerFlags::ClawbackEnabledFlag);
    let fund = fund_sac.address();
    let usdc = env
        .register_stellar_asset_contract_v2(Address::generate(&env))
        .address();

    let keys = [key(0), key(1), key(2)];
    let pubs = vec![
        &env,
        BytesN::from_array(&env, &keys[0].verifying_key().to_bytes()),
        BytesN::from_array(&env, &keys[1].verifying_key().to_bytes()),
        BytesN::from_array(&env, &keys[2].verifying_key().to_bytes()),
    ];
    let nav = env.register(NavAttestor, (fund.clone(), pubs, 2u32));
    let agent = env.register(
        MockTransferAgent,
        (
            Address::generate(&env),
            fund.clone(),
            usdc.clone(),
            nav.clone(),
            74 * 3_600u64,
            Calendar {
                period: PERIOD,
                offset: 0,
                skip_weekends: false,
            },
        ),
    );
    StellarAssetClient::new(&env, &fund).set_admin(&agent);

    let mut cfg = base_config(&env);
    cfg.fund = fund.clone();
    cfg.usdc = usdc.clone();
    cfg.nav = nav.clone();
    cfg.agent = agent.clone();
    cfg.lp_mode = mode;
    cfg.payee_delay_secs = payee_delay;
    let admin = cfg.admin.clone();
    let pool = env.register(Afterhours, (cfg,));

    let h = H {
        pool: AfterhoursClient::new(&env, &pool),
        agent: MockTransferAgentClient::new(&env, &agent),
        nav: NavAttestorClient::new(&env, &nav),
        keys,
        seq: core::cell::Cell::new(0),
        fund: TokenClient::new(&env, &fund),
        usdc: TokenClient::new(&env, &usdc),
        usdc_admin: StellarAssetClient::new(&env, &usdc),
        admin,
        env,
    };
    h.agent.set_authorized(&h.pool.address, &true);
    h.publish_nav(ONE);
    // Transfer agent float for redemptions.
    h.usdc_admin.mint(&h.agent.address, &(1_000_000 * ONE));
    h
}

fn setup() -> H {
    setup_with(LpMode::Open)
}

impl H {
    fn now(&self) -> u64 {
        self.env.ledger().timestamp()
    }

    fn at(&self, ts: u64) {
        self.env.ledger().set_timestamp(ts);
    }

    fn publish_nav(&self, price: i128) {
        let ts = self.now();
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

    /// The window an advance drawn now would land in.
    fn current_window(&self) -> u64 {
        self.agent.next_settlement(&(self.now() + GRACE))
    }

    fn lp(&self, amount: i128) -> Address {
        let lp = Address::generate(&self.env);
        self.usdc_admin.mint(&lp, &amount);
        self.pool.lp_deposit(&lp, &self.current_window(), &amount);
        lp
    }

    /// An approved holder owning `shares` fund shares (bought at NAV 1.0).
    fn holder(&self, shares: i128) -> Address {
        let h = Address::generate(&self.env);
        self.agent.set_authorized(&h, &true);
        self.usdc_admin.mint(&h, &shares);
        self.agent.subscribe(&h, &shares);
        // Spare cash for fees.
        self.usdc_admin.mint(&h, &(100 * ONE));
        h
    }
}

// ---------------- Bridge ----------------

#[test]
fn bridge_pays_usdc_and_holds_shares() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let payee = Address::generate(&h.env);
    let id = h.pool.bridge(&holder, &(1_000 * ONE), &(900 * ONE), &payee);

    assert_eq!(h.usdc.balance(&payee), 900 * ONE);
    assert_eq!(h.fund.balance(&holder), 0);
    assert_eq!(h.fund.balance(&h.pool.address), 1_000 * ONE);
    let a = h.pool.advance(&id);
    assert_eq!(a.status, AdvanceStatus::Active);
    assert_eq!(a.window, h.current_window());
    assert_eq!(a.maturity, a.window - GRACE);
    assert_eq!(h.pool.capacity(&a.window), 9_100 * ONE);
    // Holder still owns (economically) about all 1,000 shares.
    assert!(h.pool.pledged_shares(&id) >= 1_000 * ONE - 1);
}

#[test]
fn repay_returns_all_shares_plus_dividends() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(500 * ONE), &holder);

    // A weekend dividend of 0.1% lands on the pool as new shares.
    h.agent
        .pay_dividend(&vec![&h.env, h.pool.address.clone()], &1_000_000);
    assert_eq!(h.fund.balance(&h.pool.address), 1_001 * ONE);

    h.at(T0 + 60);
    let owed = h.pool.owed(&id);
    h.pool.repay(&holder, &id, &owed);
    assert_eq!(h.pool.advance(&id).status, AdvanceStatus::Repaid);
    // All shares and the dividend come back (to within index dust).
    let back = h.fund.balance(&holder);
    assert!(
        (1_001 * ONE - 2..=1_001 * ONE).contains(&back),
        "got {back}"
    );
}

#[test]
fn dividends_split_pro_rata_across_two_advances() {
    let h = setup();
    h.lp(10_000 * ONE);
    let a = h.holder(3_000 * ONE);
    let b = h.holder(1_000 * ONE);
    let ia = h.pool.bridge(&a, &(3_000 * ONE), &(1_000 * ONE), &a);
    let ib = h.pool.bridge(&b, &(1_000 * ONE), &(500 * ONE), &b);
    h.agent
        .pay_dividend(&vec![&h.env, h.pool.address.clone()], &10_000_000); // 1%
    let sa = h.pool.pledged_shares(&ia);
    let sb = h.pool.pledged_shares(&ib);
    assert!((sa - 3_030 * ONE).abs() <= 2, "a {sa}");
    assert!((sb - 1_010 * ONE).abs() <= 2, "b {sb}");
}

#[test]
fn bridge_rejected_over_capacity() {
    let h = setup();
    h.lp(100 * ONE);
    let holder = h.holder(1_000 * ONE);
    assert_eq!(
        h.pool
            .try_bridge(&holder, &(1_000 * ONE), &(101 * ONE), &holder),
        Err(Ok(Error::OverCapacity))
    );
}

#[test]
fn bridge_rejected_over_borrower_cap() {
    let h = setup();
    h.lp(1_000 * ONE); // cap 25% = 250
    let holder = h.holder(1_000 * ONE);
    h.pool.bridge(&holder, &(400 * ONE), &(200 * ONE), &holder);
    assert_eq!(
        h.pool
            .try_bridge(&holder, &(400 * ONE), &(51 * ONE), &holder),
        Err(Ok(Error::OverBorrowerCap))
    );
}

#[test]
fn bridge_rejected_when_haircut_breached() {
    let h = setup();
    h.lp(100_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    // 1,000 shares at 1.00 less 0.5% = 995; fee to settlement must fit too.
    assert_eq!(
        h.pool
            .try_bridge(&holder, &(1_000 * ONE), &(995 * ONE), &holder),
        Err(Ok(Error::HaircutBreached))
    );
    h.pool
        .bridge(&holder, &(1_000 * ONE), &(994 * ONE), &holder);
}

#[test]
fn unauthorized_holder_cannot_bridge() {
    let h = setup();
    h.lp(1_000 * ONE);
    let holder = h.holder(100 * ONE);
    h.agent.set_authorized(&holder, &false);
    assert_eq!(
        h.pool
            .try_bridge(&holder, &(100 * ONE), &(10 * ONE), &holder),
        Err(Ok(Error::NotAuthorizedHolder))
    );
}

#[test]
fn no_trustline_counts_as_unauthorized() {
    let h = setup();
    h.lp(1_000 * ONE);
    let stranger = Address::generate(&h.env);
    assert_eq!(
        h.pool.try_bridge(&stranger, &ONE, &ONE, &stranger),
        Err(Ok(Error::NotAuthorizedHolder))
    );
}

#[test]
fn pool_must_be_approved_by_issuer() {
    let h = setup();
    h.lp(1_000 * ONE);
    let holder = h.holder(100 * ONE);
    h.agent.set_authorized(&h.pool.address, &false);
    assert_eq!(
        h.pool
            .try_bridge(&holder, &(100 * ONE), &(10 * ONE), &holder),
        Err(Ok(Error::PoolNotApproved))
    );
}

#[test]
fn stale_nav_blocks_bridge() {
    let h = setup();
    h.lp(1_000 * ONE);
    let holder = h.holder(100 * ONE);
    // Friday + 27h = Saturday 11:00: weekend allowance (74h) still OK.
    h.at(T0 + 27 * 3_600);
    let w = h.current_window();
    let lp = Address::generate(&h.env);
    h.usdc_admin.mint(&lp, &(1_000 * ONE));
    h.pool.lp_deposit(&lp, &w, &(1_000 * ONE));
    h.pool.bridge(&holder, &(50 * ONE), &(10 * ONE), &holder);
    // Tuesday: beyond both allowances.
    h.at(T0 + 4 * 86_400);
    assert_eq!(
        h.pool
            .try_bridge(&holder, &(50 * ONE), &(10 * ONE), &holder),
        Err(Ok(Error::NavStale))
    );
}

#[test]
fn nav_below_floor_blocks_bridge() {
    let h = setup();
    h.lp(1_000 * ONE);
    let holder = h.holder(100 * ONE);
    h.at(T0 + 1);
    h.publish_nav(9_940_000); // 0.994 < 0.995 floor
    assert_eq!(
        h.pool
            .try_bridge(&holder, &(100 * ONE), &(10 * ONE), &holder),
        Err(Ok(Error::NavBelowFloor))
    );
}

// ---------------- Fees and repayment ----------------

#[test]
fn fee_accrues_per_second_with_minimum() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(2_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(2_000 * ONE), &(1_000 * ONE), &holder);
    // 1 minute in, the 1-hour minimum applies: 1000 × 4% × 3600/yr.
    h.at(T0 + 60);
    let min_fee = math::fee(1_000 * ONE, 400, 3_600).unwrap();
    assert_eq!(h.pool.owed(&id), 1_000 * ONE + min_fee);
    // 2 hours in, the per-second fee is above the minimum.
    h.at(T0 + 7_200);
    let fee_2h = math::fee(1_000 * ONE, 400, 7_200).unwrap();
    assert_eq!(h.pool.owed(&id), 1_000 * ONE + fee_2h);
    assert!(fee_2h > min_fee);
}

#[test]
fn early_repay_pays_less() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(2_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(2_000 * ONE), &(1_000 * ONE), &holder);
    h.at(T0 + 2 * 3_600);
    let early = h.pool.owed(&id);
    h.at(T0 + 5 * 3_600);
    let late = h.pool.owed(&id);
    assert!(early < late);
}

#[test]
fn quote_matches_owed() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(2_000 * ONE);
    let q = h.pool.quote(&(1_000 * ONE), &(T0 + 7_200));
    let id = h
        .pool
        .bridge(&holder, &(2_000 * ONE), &(1_000 * ONE), &holder);
    h.at(T0 + 7_200);
    assert_eq!(h.pool.owed(&id), 1_000 * ONE + q);
}

#[test]
fn partial_repay_then_close() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(2_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(2_000 * ONE), &(1_000 * ONE), &holder);
    h.at(T0 + 7_200);
    h.pool.repay(&holder, &id, &(400 * ONE));
    let a = h.pool.advance(&id);
    assert_eq!(a.status, AdvanceStatus::Active);
    assert!(a.principal < 1_000 * ONE && a.principal > 600 * ONE);
    h.at(T0 + 10_800);
    let owed = h.pool.owed(&id);
    h.pool.repay(&holder, &id, &owed);
    assert_eq!(h.pool.advance(&id).status, AdvanceStatus::Repaid);
    assert!(h.fund.balance(&holder) >= 2_000 * ONE - 2);
}

#[test]
fn minimum_fee_cannot_be_dodged_by_paying_principal_only() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(2_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(2_000 * ONE), &(1_000 * ONE), &holder);
    h.at(T0 + 10);
    // Pays exactly the principal plus the 10s of accrued fee, not the minimum.
    let accrued = math::fee(1_000 * ONE, 400, 10).unwrap();
    h.pool.repay(&holder, &id, &(1_000 * ONE + accrued));
    let a = h.pool.advance(&id);
    assert_eq!(
        a.status,
        AdvanceStatus::Active,
        "must stay open until min fee paid"
    );
    assert_eq!(a.principal, 0);
    let rest = h.pool.owed(&id);
    assert_eq!(rest, math::fee(1_000 * ONE, 400, 3_600).unwrap() - accrued);
    h.pool.repay(&holder, &id, &rest);
    assert_eq!(h.pool.advance(&id).status, AdvanceStatus::Repaid);
}

#[test]
fn overpayment_is_capped_at_owed() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(2_000 * ONE);
    h.usdc_admin.mint(&holder, &(5_000 * ONE));
    let id = h
        .pool
        .bridge(&holder, &(2_000 * ONE), &(1_000 * ONE), &holder);
    h.at(T0 + 7_200);
    let owed = h.pool.owed(&id);
    let before = h.usdc.balance(&holder);
    let paid = h.pool.repay(&holder, &id, &(5_000 * ONE));
    assert_eq!(paid, owed);
    assert_eq!(h.usdc.balance(&holder), before - owed);
}

#[test]
fn anyone_can_repay_for_holder() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(2_000 * ONE);
    let friend = Address::generate(&h.env);
    h.usdc_admin.mint(&friend, &(2_000 * ONE));
    let id = h
        .pool
        .bridge(&holder, &(2_000 * ONE), &(1_000 * ONE), &holder);
    let owed = h.pool.owed(&id);
    h.pool.repay(&friend, &id, &owed);
    assert!(h.fund.balance(&holder) >= 2_000 * ONE - 2);
}

// ---------------- Default by redemption ----------------

#[test]
fn mature_before_maturity_fails() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(500 * ONE), &holder);
    assert_eq!(h.pool.try_mature(&id), Err(Ok(Error::NotMatured)));
}

#[test]
fn mature_redeems_only_debt_plus_fee_and_returns_rest() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(500 * ONE), &holder);
    let a = h.pool.advance(&id);
    h.at(a.maturity);
    h.pool.mature(&id);
    let a = h.pool.advance(&id);
    assert_eq!(a.status, AdvanceStatus::Redeeming);
    // Owed ≈ 500 + fee; shares redeemed = owed / (1.0 × 0.995), rounded up.
    let expected = math::mul_div_ceil(a.owed_at_settlement, SCALE, 9_950_000).unwrap();
    assert_eq!(a.redeemed_shares, expected);
    assert!(a.redeemed_shares < 504 * ONE);
    // Everything else went straight back to the holder.
    let back = h.fund.balance(&holder);
    assert!(
        (back + a.redeemed_shares - 1_000 * ONE).abs() <= 2,
        "back {back}"
    );
    assert_eq!(h.agent.ticket(&a.ticket).shares, a.redeemed_shares);
}

#[test]
fn mature_works_without_mocked_auth() {
    // The pool must authorize its own share transfer to the agent.
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(500 * ONE), &holder);
    h.at(h.pool.advance(&id).maturity);
    h.env.set_auths(&[]);
    h.pool.mature(&id);
    assert_eq!(h.pool.advance(&id).status, AdvanceStatus::Redeeming);
}

#[test]
fn settle_credits_window_and_lps_whole() {
    let h = setup();
    let lp = h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(500 * ONE), &holder);
    let a = h.pool.advance(&id);
    h.at(a.maturity);
    h.pool.mature(&id);
    assert_eq!(h.pool.try_settle(&id), Err(Ok(Error::RedemptionPending)));

    h.at(a.window);
    h.agent.settle(&h.pool.advance(&id).ticket);
    let usdc_before = h.usdc.balance(&holder);
    h.pool.settle(&id);
    let a = h.pool.advance(&id);
    assert_eq!(a.status, AdvanceStatus::Settled);
    // Haircut buffer comes back to the holder in USDC.
    assert!(h.usdc.balance(&holder) > usdc_before);

    let w = h.pool.window(&a.window);
    assert_eq!(w.open, 0);
    assert_eq!(w.loss, 0);
    assert_eq!(w.cash, 10_000 * ONE - 500 * ONE + a.owed_at_settlement);
    let units = h.pool.lp_units(&a.window, &lp);
    let out = h.pool.lp_withdraw(&lp, &a.window, &units);
    assert_eq!(out, w.cash);
    assert!(out > 10_000 * ONE);
}

#[test]
fn late_transfer_agent_settlement_delays_but_does_not_lose() {
    let h = setup();
    let lp = h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(500 * ONE), &holder);
    let a = h.pool.advance(&id);
    h.at(a.maturity);
    h.pool.mature(&id);
    // Back office is a day late; LPs are locked, not lost.
    h.at(a.window + 86_400);
    let units = h.pool.lp_units(&a.window, &lp);
    assert_eq!(
        h.pool.try_lp_withdraw(&lp, &a.window, &units),
        Err(Ok(Error::WindowLocked))
    );
    h.publish_nav(ONE);
    h.agent.settle(&h.pool.advance(&id).ticket);
    h.pool.settle(&id);
    assert!(h.pool.lp_withdraw(&lp, &a.window, &units) > 10_000 * ONE);
}

#[test]
fn default_with_nav_change_uses_attested_nav() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(500 * ONE), &holder);
    let a = h.pool.advance(&id);
    h.at(a.maturity);
    h.publish_nav(ONE + ONE / 50); // NAV 1.02 at maturity: fewer shares needed
    h.pool.mature(&id);
    let a = h.pool.advance(&id);
    let expected = math::mul_div_ceil(
        a.owed_at_settlement,
        SCALE,
        math::mul_div_floor(ONE + ONE / 50, 9_950, 10_000).unwrap(),
    )
    .unwrap();
    assert_eq!(a.redeemed_shares, expected);
}

#[test]
fn nav_drop_beyond_buffer_is_a_recorded_shortfall() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(500 * ONE), &holder);
    let a = h.pool.advance(&id);
    h.at(a.maturity);
    h.pool.mature(&id);
    h.at(a.window);
    h.publish_nav(ONE * 98 / 100); // 2% drop, more than the 0.5% buffer
    h.agent.settle(&h.pool.advance(&id).ticket);
    h.pool.settle(&id);
    let w = h.pool.window(&a.window);
    assert!(w.loss > 0);
}

#[test]
fn frozen_holder_shares_held_for_claim() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(500 * ONE), &holder);
    h.agent.set_authorized(&holder, &false);
    h.at(h.pool.advance(&id).maturity);
    h.pool.mature(&id);
    let held = h.pool.unclaimed(&holder);
    assert!(held > 490 * ONE);
    assert_eq!(
        h.pool.try_claim_shares(&holder),
        Err(Ok(Error::NotAuthorizedHolder))
    );
    h.agent.set_authorized(&holder, &true);
    assert_eq!(h.pool.claim_shares(&holder), held);
    assert_eq!(h.fund.balance(&holder), held);
}

// ---------------- Lenders and windows ----------------

#[test]
fn lp_cannot_withdraw_before_cutoff() {
    let h = setup();
    let lp = h.lp(1_000 * ONE);
    let w = h.current_window();
    let units = h.pool.lp_units(&w, &lp);
    assert_eq!(
        h.pool.try_lp_withdraw(&lp, &w, &units),
        Err(Ok(Error::WindowLocked))
    );
    h.at(w);
    assert_eq!(h.pool.lp_withdraw(&lp, &w, &units), 1_000 * ONE);
}

#[test]
fn lp_cannot_withdraw_while_advances_open() {
    let h = setup();
    let lp = h.lp(1_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(200 * ONE), &holder);
    let w = h.pool.advance(&id).window;
    h.at(w);
    let units = h.pool.lp_units(&w, &lp);
    assert_eq!(
        h.pool.try_lp_withdraw(&lp, &w, &units),
        Err(Ok(Error::WindowLocked))
    );
}

#[test]
fn repaid_window_pays_lps_fees() {
    let h = setup();
    let lp = h.lp(1_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(200 * ONE), &holder);
    h.at(T0 + 300);
    let owed = h.pool.owed(&id);
    h.pool.repay(&holder, &id, &owed);
    let w = h.pool.advance(&id).window;
    h.at(w);
    let units = h.pool.lp_units(&w, &lp);
    assert_eq!(h.pool.lp_withdraw(&lp, &w, &units), 800 * ONE + owed);
}

#[test]
fn two_lps_share_fees_pro_rata() {
    let h = setup();
    let lp1 = h.lp(3_000 * ONE);
    let lp2 = h.lp(1_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(500 * ONE), &holder);
    h.at(T0 + 300);
    let owed = h.pool.owed(&id);
    h.pool.repay(&holder, &id, &owed);
    let w = h.pool.advance(&id).window;
    h.at(w);
    let o1 = h.pool.lp_withdraw(&lp1, &w, &h.pool.lp_units(&w, &lp1));
    let o2 = h.pool.lp_withdraw(&lp2, &w, &h.pool.lp_units(&w, &lp2));
    let fee = owed - 500 * ONE;
    assert!((o1 - (3_000 * ONE + fee * 3 / 4)).abs() <= 2, "o1 {o1}");
    assert!((o2 - (1_000 * ONE + fee / 4)).abs() <= 2, "o2 {o2}");
    // Nothing is left behind beyond rounding dust.
    assert!(h.pool.window(&w).cash <= 2);
}

#[test]
fn late_lp_does_not_dilute_earlier_fees() {
    let h = setup();
    let lp1 = h.lp(1_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(200 * ONE), &holder);
    h.at(T0 + 200);
    let lp2 = h.lp(1_000 * ONE); // joins after fees have accrued
    let owed = h.pool.owed(&id);
    h.pool.repay(&holder, &id, &owed);
    let w = h.pool.advance(&id).window;
    h.at(w);
    let o1 = h.pool.lp_withdraw(&lp1, &w, &h.pool.lp_units(&w, &lp1));
    let o2 = h.pool.lp_withdraw(&lp2, &w, &h.pool.lp_units(&w, &lp2));
    assert!(o1 > o2, "early LP earns more: {o1} vs {o2}");
    assert!(o2 >= 1_000 * ONE - 2);
}

#[test]
fn deposit_must_target_a_real_cutoff() {
    let h = setup();
    let lp = Address::generate(&h.env);
    h.usdc_admin.mint(&lp, &(100 * ONE));
    let w = h.current_window();
    assert_eq!(
        h.pool.try_lp_deposit(&lp, &(w + 1), &(100 * ONE)),
        Err(Ok(Error::NotACutoff))
    );
}

#[test]
fn deposit_closes_at_maturity() {
    let h = setup();
    let w = h.current_window();
    h.at(w - GRACE);
    let lp = Address::generate(&h.env);
    h.usdc_admin.mint(&lp, &(100 * ONE));
    assert_eq!(
        h.pool.try_lp_deposit(&lp, &w, &(100 * ONE)),
        Err(Ok(Error::WindowClosedForDeposits))
    );
}

#[test]
fn deposit_can_commit_to_a_future_window() {
    let h = setup();
    let next = h.current_window() + PERIOD;
    let lp = Address::generate(&h.env);
    h.usdc_admin.mint(&lp, &(100 * ONE));
    h.pool.lp_deposit(&lp, &next, &(100 * ONE));
    assert_eq!(h.pool.capacity(&next), 100 * ONE);
}

#[test]
fn deposit_below_minimum_rejected() {
    let h = setup();
    let lp = Address::generate(&h.env);
    h.usdc_admin.mint(&lp, &ONE);
    assert_eq!(
        h.pool.try_lp_deposit(&lp, &h.current_window(), &(ONE - 1)),
        Err(Ok(Error::BelowMinimumDeposit))
    );
}

#[test]
fn open_lp_mode_accepts_any_usdc_depositor() {
    let h = setup();
    let lp = h.lp(10 * ONE);
    assert!(h.pool.lp_units(&h.current_window(), &lp) > 0);
}

#[test]
fn allowlisted_lp_mode_rejects_unauthorized() {
    let h = setup_with(LpMode::Allowlisted);
    let lp = Address::generate(&h.env);
    h.usdc_admin.mint(&lp, &(10 * ONE));
    let w = h.current_window();
    assert_eq!(
        h.pool.try_lp_deposit(&lp, &w, &(10 * ONE)),
        Err(Ok(Error::LpNotAllowed))
    );
    h.agent.set_authorized(&lp, &true);
    h.pool.lp_deposit(&lp, &w, &(10 * ONE));
}

#[test]
fn first_lp_inflation_attack_fails() {
    // Attacker deposits the minimum, then donates USDC straight to the pool.
    // Donations are not window cash, so the victim's units are unaffected.
    let h = setup();
    let w = h.current_window();
    let attacker = h.lp(ONE);
    h.usdc_admin.mint(&attacker, &(1_000_000 * ONE));
    h.usdc
        .transfer(&attacker, &h.pool.address, &(1_000_000 * ONE));
    let victim = h.lp(1_000 * ONE);
    h.at(w);
    let out = h
        .pool
        .lp_withdraw(&victim, &w, &h.pool.lp_units(&w, &victim));
    assert!(out >= 1_000 * ONE - 1);
}

// ---------------- Pause and admin ----------------

#[test]
fn pause_blocks_new_risk_but_not_repayment() {
    let h = setup();
    h.lp(1_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(100 * ONE), &holder);
    h.pool.pause();
    assert!(h.pool.is_paused());
    assert_eq!(
        h.pool.try_bridge(&holder, &(10 * ONE), &ONE, &holder),
        Err(Ok(Error::Paused))
    );
    let lp = Address::generate(&h.env);
    h.usdc_admin.mint(&lp, &(10 * ONE));
    assert_eq!(
        h.pool.try_lp_deposit(&lp, &h.current_window(), &(10 * ONE)),
        Err(Ok(Error::Paused))
    );
    let owed = h.pool.owed(&id);
    h.pool.repay(&holder, &id, &owed);
    h.pool.unpause();
    assert!(!h.pool.is_paused());
}

#[test]
fn only_admin_can_pause() {
    let h = setup();
    h.env.set_auths(&[]);
    assert!(h.pool.try_pause().is_err());
    let _ = &h.admin;
}

#[test]
fn bad_config_rejected() {
    let env = Env::default();
    let mut cfg = base_config(&env);
    cfg.haircut_bps = 10_000;
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        env.register(Afterhours, (cfg,));
    }));
    assert!(r.is_err());
}

// ---------------- Sync: dividends, freeze, clawback ----------------

#[test]
fn sync_reports_dividend_shares() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    h.pool
        .bridge(&holder, &(1_000 * ONE), &(100 * ONE), &holder);
    h.agent
        .pay_dividend(&vec![&h.env, h.pool.address.clone()], &1_000_000);
    let r = h.pool.sync();
    assert_eq!(r.dividend, ONE);
    assert_eq!(r.clawback, 0);
    assert!(!r.frozen && !r.paused);
    assert_eq!(h.pool.book_shares(), 1_001 * ONE);
}

#[test]
fn issuer_freeze_pauses_pool() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    h.agent.set_authorized(&h.pool.address, &false);
    let r = h.pool.sync();
    assert!(r.frozen && r.paused);
    assert_eq!(
        h.pool
            .try_bridge(&holder, &(100 * ONE), &(10 * ONE), &holder),
        Err(Ok(Error::Paused))
    );
}

#[test]
fn clawback_shortfall_written_down() {
    let h = setup();
    h.lp(10_000 * ONE);
    let a = h.holder(1_000 * ONE);
    let b = h.holder(1_000 * ONE);
    let ia = h.pool.bridge(&a, &(1_000 * ONE), &(100 * ONE), &a);
    let ib = h.pool.bridge(&b, &(1_000 * ONE), &(100 * ONE), &b);
    // Issuer claws back 200 shares from the pool.
    h.agent.clawback(&h.pool.address, &(200 * ONE));
    let r = h.pool.sync();
    assert_eq!(r.clawback, 200 * ONE);
    assert!(r.paused);
    // Loss is shared pro rata; both advances now back 900 shares.
    assert!((h.pool.pledged_shares(&ia) - 900 * ONE).abs() <= 2);
    assert!((h.pool.pledged_shares(&ib) - 900 * ONE).abs() <= 2);
    // Repayment still works while paused and returns the reduced shares.
    let owed = h.pool.owed(&ia);
    h.pool.repay(&a, &ia, &owed);
    assert!((h.fund.balance(&a) - 900 * ONE).abs() <= 2);
}

#[test]
fn share_conservation_through_full_cycle() {
    let h = setup();
    h.lp(10_000 * ONE);
    let a = h.holder(1_000 * ONE);
    let b = h.holder(500 * ONE);
    let ia = h.pool.bridge(&a, &(1_000 * ONE), &(200 * ONE), &a);
    let ib = h.pool.bridge(&b, &(500 * ONE), &(100 * ONE), &b);
    h.agent
        .pay_dividend(&vec![&h.env, h.pool.address.clone()], &5_000_000);
    h.pool.sync();
    let owed = h.pool.owed(&ia);
    h.pool.repay(&a, &ia, &owed);
    h.at(h.pool.advance(&ib).maturity);
    h.pool.mature(&ib);
    // Books always match the real balance; only index dust remains.
    assert_eq!(h.pool.book_shares(), h.fund.balance(&h.pool.address));
    assert_eq!(h.pool.sync().dividend, 0);
    assert!(h.fund.balance(&h.pool.address) <= 4);
}

// ---------------- Standby lines ----------------

fn open_line(h: &H, holder: &Address, shares: i128, limit: i128) -> (u64, Address, Address) {
    let drawer = Address::generate(&h.env);
    let payee = Address::generate(&h.env);
    let max_fee = h.pool.line_fee(&limit);
    let id = h.pool.open_line(
        holder,
        &shares,
        &limit,
        &drawer,
        &vec![&h.env, payee.clone()],
        &max_fee,
    );
    (id, drawer, payee)
}

#[test]
fn open_line_reserves_capacity_and_charges_commitment_fee() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let w = h.current_window();
    let usdc_before = h.usdc.balance(&holder);
    let (id, _, _) = open_line(&h, &holder, 5_000 * ONE, 2_000 * ONE);
    let line = h.pool.line(&id);
    assert_eq!(line.window, w);
    assert_eq!(h.pool.reserved(&w), 2_000 * ONE);
    let fee = usdc_before - h.usdc.balance(&holder);
    let expected =
        math::mul_div_ceil(2_000 * ONE * 25, (w - T0) as i128, 10_000 * math::YEAR).unwrap();
    assert_eq!(fee, expected);
    assert!(fee > 0);
    // 20% of it seeds the first-loss reserve, the rest goes to lenders.
    assert_eq!(h.pool.reserve(), fee * 2_000 / 10_000);
    assert_eq!(
        h.pool.capacity(&w),
        10_000 * ONE + fee - fee / 5 - 2_000 * ONE
    );
}

#[test]
fn line_capacity_is_guaranteed_against_other_borrowers() {
    let h = setup();
    h.lp(4_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let other = h.holder(5_000 * ONE);
    let (id, drawer, payee) = open_line(&h, &holder, 5_000 * ONE, 1_000 * ONE);
    // Others can borrow only the unreserved cash.
    let cap = h.pool.capacity(&h.current_window());
    h.pool
        .bridge(&other, &(5_000 * ONE), &(cap.min(1_000 * ONE)), &other);
    let _ = drawer;
    // The line can still draw its full limit.
    h.pool.draw(&id, &(1_000 * ONE), &payee);
    assert_eq!(h.usdc.balance(&payee), 1_000 * ONE);
}

#[test]
fn draw_only_to_allowed_payee() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let (id, _, payee) = open_line(&h, &holder, 5_000 * ONE, 2_000 * ONE);
    let thief = Address::generate(&h.env);
    assert_eq!(
        h.pool.try_draw(&id, &(100 * ONE), &thief),
        Err(Ok(Error::PayeeNotAllowed))
    );
    h.pool.draw(&id, &(100 * ONE), &payee);
}

#[test]
fn only_drawer_key_authorizes_draws() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let (id, drawer, payee) = open_line(&h, &holder, 5_000 * ONE, 2_000 * ONE);
    h.pool.draw(&id, &(100 * ONE), &payee);
    let auths = h.env.auths();
    assert_eq!(auths.len(), 1);
    assert_eq!(auths[0].0, drawer);
}

#[test]
fn draw_rejected_over_limit() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let (id, _, payee) = open_line(&h, &holder, 5_000 * ONE, 2_000 * ONE);
    h.pool.draw(&id, &(1_500 * ONE), &payee);
    assert_eq!(
        h.pool.try_draw(&id, &(501 * ONE), &payee),
        Err(Ok(Error::OverLimit))
    );
    h.pool.draw(&id, &(500 * ONE), &payee);
}

#[test]
fn stolen_drawer_key_cannot_add_payee() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let (id, _, _) = open_line(&h, &holder, 5_000 * ONE, 2_000 * ONE);
    let thief = Address::generate(&h.env);
    h.pool.propose_payee(&id, &thief);
    // The call needed the holder's signature, not the drawer's.
    let auths = h.env.auths();
    assert_eq!(auths[0].0, holder);
    h.env.set_auths(&[]);
    assert!(h.pool.try_propose_payee(&id, &thief).is_err());
}

#[test]
fn new_payee_waits_out_the_delay() {
    // Demo windows are 10 minutes, so this pool uses a 3-minute delay;
    // production config uses 24 hours (weekend windows are ~72 hours).
    let h = setup_custom(LpMode::Open, 180);
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let (id, _, _) = open_line(&h, &holder, 5_000 * ONE, 1_000 * ONE);
    let newcomer = Address::generate(&h.env);
    let effective = h.pool.propose_payee(&id, &newcomer);
    assert_eq!(effective, T0 + 180);
    h.at(T0 + 179);
    assert_eq!(
        h.pool.try_draw(&id, &(10 * ONE), &newcomer),
        Err(Ok(Error::PayeeNotAllowed))
    );
    h.at(T0 + 180);
    h.pool.draw(&id, &(10 * ONE), &newcomer);
    assert_eq!(h.usdc.balance(&newcomer), 10 * ONE);
    assert!(h.pool.line(&id).payees.contains(&newcomer));
}

#[test]
fn default_payee_delay_is_24h() {
    let h = setup();
    assert_eq!(h.pool.config().payee_delay_secs, 86_400);
}

#[test]
fn holder_can_remove_payee_and_rotate_drawer_instantly() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let (id, _, payee) = open_line(&h, &holder, 5_000 * ONE, 2_000 * ONE);
    h.pool.remove_payee(&id, &payee);
    assert_eq!(
        h.pool.try_draw(&id, &(10 * ONE), &payee),
        Err(Ok(Error::PayeeNotAllowed))
    );
    let new_drawer = Address::generate(&h.env);
    h.pool.set_drawer(&id, &new_drawer);
    assert_eq!(h.pool.line(&id).drawer, new_drawer);
}

#[test]
fn repeated_draws_accumulate_on_one_advance() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let (id, _, payee) = open_line(&h, &holder, 5_000 * ONE, 2_000 * ONE);
    let a1 = h.pool.draw(&id, &(500 * ONE), &payee);
    h.at(T0 + 60);
    let a2 = h.pool.draw(&id, &(700 * ONE), &payee);
    assert_eq!(a1, a2);
    let adv = h.pool.advance(&a1);
    assert_eq!(adv.principal, 1_200 * ONE);
    assert_eq!(h.pool.reserved(&adv.window), 800 * ONE);
    let owed = h.pool.owed(&a1);
    h.usdc_admin.mint(&holder, &owed);
    h.pool.repay(&holder, &a1, &owed);
    assert!(h.fund.balance(&holder) >= 5_000 * ONE - 2);
}

#[test]
fn draw_after_maturity_rejected() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let (id, _, payee) = open_line(&h, &holder, 5_000 * ONE, 2_000 * ONE);
    h.at(h.pool.line(&id).maturity);
    assert_eq!(
        h.pool.try_draw(&id, &(10 * ONE), &payee),
        Err(Ok(Error::LineExpired))
    );
}

#[test]
fn undrawn_line_close_returns_shares_and_releases_capacity() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let (id, _, _) = open_line(&h, &holder, 5_000 * ONE, 2_000 * ONE);
    let w = h.pool.line(&id).window;
    let back = h.pool.close_line(&id);
    assert!(back >= 5_000 * ONE - 2);
    assert_eq!(h.pool.reserved(&w), 0);
    assert_eq!(
        h.pool.try_draw(&id, &ONE, &Address::generate(&h.env)),
        Err(Ok(Error::LineClosed))
    );
}

#[test]
fn anyone_can_close_an_expired_line() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let (id, _, _) = open_line(&h, &holder, 5_000 * ONE, 2_000 * ONE);
    h.at(h.pool.line(&id).maturity);
    h.env.set_auths(&[]);
    h.pool.close_line(&id);
    assert!(h.fund.balance(&holder) >= 5_000 * ONE - 2);
}

#[test]
fn unpaid_line_draw_matures_through_redemption() {
    let h = setup();
    let lp = h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let (id, _, payee) = open_line(&h, &holder, 5_000 * ONE, 2_000 * ONE);
    let adv = h.pool.draw(&id, &(1_000 * ONE), &payee);
    let line = h.pool.line(&id);
    h.at(line.maturity);
    h.pool.close_line(&id); // release the unused 1,000
    h.pool.mature(&adv);
    h.at(line.window);
    h.agent.settle(&h.pool.advance(&adv).ticket);
    h.pool.settle(&adv);
    let units = h.pool.lp_units(&line.window, &lp);
    let out = h.pool.lp_withdraw(&lp, &line.window, &units);
    assert!(out > 10_000 * ONE, "lenders earn fee and commitment: {out}");
    // Holder kept everything except what was redeemed.
    let a = h.pool.advance(&adv);
    assert!((h.fund.balance(&holder) + a.redeemed_shares - 5_000 * ONE).abs() <= 2);
}

#[test]
fn reserve_absorbs_shortfall_before_lenders() {
    let h = setup();
    h.lp(100_000 * ONE);
    // A big line funds the reserve through its commitment fee.
    let big = h.holder(30_000 * ONE);
    open_line(&h, &big, 30_000 * ONE, 20_000 * ONE);
    let reserve = h.pool.reserve();
    assert!(reserve > 0);
    let holder = h.holder(1_000 * ONE);
    let id = h.pool.bridge(&holder, &(1_000 * ONE), &(10 * ONE), &holder);
    let a = h.pool.advance(&id);
    h.at(a.maturity);
    h.pool.mature(&id);
    h.at(a.window);
    // NAV drops 1% after filing, beyond the 0.5% buffer.
    h.publish_nav(ONE * 99 / 100);
    let ticket = h.pool.advance(&id).ticket;
    h.agent.settle(&ticket);
    h.pool.settle(&id);
    let a = h.pool.advance(&id);
    let short = a.owed_at_settlement - h.agent.ticket(&ticket).paid;
    assert!(short > 0);
    let covered = short.min(reserve);
    assert_eq!(h.pool.reserve(), reserve - covered);
    assert_eq!(h.pool.window(&a.window).loss, short - covered);
}

#[test]
fn line_over_haircut_rejected() {
    let h = setup();
    h.lp(100_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let drawer = Address::generate(&h.env);
    assert_eq!(
        h.pool.try_open_line(
            &holder,
            &(1_000 * ONE),
            &(995 * ONE),
            &drawer,
            &vec![&h.env, drawer.clone()],
            &(100 * ONE)
        ),
        Err(Ok(Error::HaircutBreached))
    );
}

#[test]
fn line_needs_a_payee_and_at_most_five() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let d = Address::generate(&h.env);
    assert_eq!(
        h.pool.try_open_line(
            &holder,
            &(1_000 * ONE),
            &(100 * ONE),
            &d,
            &Vec::new(&h.env),
            &ONE
        ),
        Err(Ok(Error::TooManyPayees))
    );
    let mut six = Vec::new(&h.env);
    for _ in 0..6 {
        six.push_back(Address::generate(&h.env));
    }
    assert_eq!(
        h.pool
            .try_open_line(&holder, &(1_000 * ONE), &(100 * ONE), &d, &six, &ONE),
        Err(Ok(Error::TooManyPayees))
    );
}

// ---------------- Signed amounts never depend on the clock ----------------

#[test]
fn repay_signs_exact_amount_and_refunds_excess() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(2_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(2_000 * ONE), &(1_000 * ONE), &holder);
    // Quote, then let time pass before the payment lands.
    let quoted = h.pool.owed(&id);
    h.at(T0 + 5_000);
    let before = h.usdc.balance(&holder);
    let buffer = quoted + ONE;
    let paid = h.pool.repay(&holder, &id, &buffer);
    // The signed transfer was exactly `buffer`; the excess came back.
    let auths = h.env.auths();
    let sub = &auths[0].1.sub_invocations[0];
    assert_eq!(
        sub.function,
        soroban_sdk::testutils::AuthorizedFunction::Contract((
            h.usdc.address.clone(),
            soroban_sdk::symbol_short!("transfer"),
            (holder.clone(), h.pool.address.clone(), buffer).into_val(&h.env),
        ))
    );
    assert_eq!(h.usdc.balance(&holder), before - paid);
    assert_eq!(h.pool.advance(&id).status, AdvanceStatus::Repaid);
}

#[test]
fn line_fee_quote_is_a_safe_max_after_time_passes() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let quote = h.pool.line_fee(&(2_000 * ONE));
    h.at(T0 + 30); // lands later: the true fee is a little lower
    let before = h.usdc.balance(&holder);
    h.pool.open_line(
        &holder,
        &(5_000 * ONE),
        &(2_000 * ONE),
        &Address::generate(&h.env),
        &vec![&h.env, Address::generate(&h.env)],
        &quote,
    );
    let charged = before - h.usdc.balance(&holder);
    assert!(charged <= quote && charged > 0);
}

#[test]
fn line_fee_above_max_rejected() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let quote = h.pool.line_fee(&(2_000 * ONE));
    assert_eq!(
        h.pool.try_open_line(
            &holder,
            &(5_000 * ONE),
            &(2_000 * ONE),
            &Address::generate(&h.env),
            &vec![&h.env, Address::generate(&h.env)],
            &(quote - 1),
        ),
        Err(Ok(Error::FeeAboveMax))
    );
}

#[test]
fn books_absorb_dividends_before_shares_move() {
    // Found by the fuzzer: a dividend followed by a repayment, with no
    // sync() in between, used to push the books below zero.
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(100 * ONE), &holder);
    h.agent
        .pay_dividend(&vec![&h.env, h.pool.address.clone()], &10_000_000);
    let owed = h.pool.owed(&id);
    h.pool.repay(&holder, &id, &owed);
    let book = h.pool.book_shares();
    assert!(book >= 0);
    assert_eq!(book, h.fund.balance(&h.pool.address));
}

// ---------------- Solvency view (G6) ----------------

#[test]
fn solvency_reports_each_window() {
    let h = setup();
    h.lp(10_000 * ONE);
    let a = h.holder(1_000 * ONE);
    let b = h.holder(2_000 * ONE);
    h.pool.bridge(&a, &(1_000 * ONE), &(500 * ONE), &a);
    open_line(&h, &b, 2_000 * ONE, 1_000 * ONE);
    h.at(T0 + 60);
    let s = h.pool.solvency();
    assert_eq!(s.usdc_held, s.usdc_claimed);
    assert_eq!(s.usdc_surplus, 0);
    assert_eq!(s.shares_held, 3_000 * ONE);
    assert_eq!(s.shares_booked, 3_000 * ONE);
    assert_eq!(s.nav, ONE);
    assert_eq!(s.windows.len(), 1);
    let w = s.windows.get(0).unwrap();
    assert_eq!(w.cutoff, h.current_window());
    assert_eq!(w.lent, 500 * ONE);
    assert_eq!(w.reserved, 1_000 * ONE);
    assert!(w.fees_accrued > 0);
    assert!((w.collateral_shares - 3_000 * ONE).abs() <= 3);
    // 3,000 of collateral against ~500 owed.
    assert!(w.coverage_bps > 59_000, "coverage {}", w.coverage_bps);
}

#[test]
fn closed_window_drops_off_solvency_report() {
    let h = setup();
    let lp = h.lp(1_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(100 * ONE), &holder);
    let owed = h.pool.owed(&id);
    h.pool.repay(&holder, &id, &owed);
    let w = h.pool.advance(&id).window;
    assert_eq!(h.pool.solvency().windows.len(), 1);
    h.at(w);
    h.pool.lp_withdraw(&lp, &w, &h.pool.lp_units(&w, &lp));
    let s = h.pool.solvency();
    assert_eq!(s.windows.len(), 0);
    assert_eq!(s.usdc_held, 0);
}

// ---------------- Post-quantum line guardian (G4) ----------------

mod pq {
    use super::*;
    use fips204::ml_dsa_65;
    use fips204::traits::{SerDes, Signer};

    pub struct Guard {
        pub sk: ml_dsa_65::PrivateKey,
        pub pk: [u8; 1952],
    }

    pub fn guard() -> Guard {
        let (pk, sk) = ml_dsa_65::try_keygen().unwrap();
        Guard {
            sk,
            pk: pk.into_bytes(),
        }
    }

    pub fn sign(h: &H, g: &Guard, line: u64, payee: &Address) -> BytesN<3309> {
        let msg = h.pool.payee_message(&line, payee);
        let mut buf = std::vec![0u8; msg.len() as usize];
        msg.copy_into_slice(&mut buf);
        let sig = g.sk.try_sign(&buf, &[]).unwrap();
        BytesN::from_array(&h.env, &sig)
    }
}

fn guarded_line(h: &H) -> (u64, pq::Guard, Address) {
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let (id, _, _) = open_line(h, &holder, 5_000 * ONE, 2_000 * ONE);
    let g = pq::guard();
    h.pool.set_guardian(&id, &BytesN::from_array(&h.env, &g.pk));
    (id, g, holder)
}

#[test]
fn pq_signed_payee_change_accepted() {
    let h = setup();
    let (id, g, _) = guarded_line(&h);
    let supplier = Address::generate(&h.env);
    let sig = pq::sign(&h, &g, id, &supplier);
    h.pool.add_payee_pq(&id, &supplier, &sig);
    // Usable at once: no 24-hour wait.
    h.pool.draw(&id, &(100 * ONE), &supplier);
    assert_eq!(h.usdc.balance(&supplier), 100 * ONE);
}

#[test]
fn pq_tampered_signature_rejected() {
    let h = setup();
    let (id, g, _) = guarded_line(&h);
    let supplier = Address::generate(&h.env);
    let mut raw = pq::sign(&h, &g, id, &supplier).to_array();
    raw[100] ^= 1;
    let bad = BytesN::from_array(&h.env, &raw);
    assert!(h.pool.try_add_payee_pq(&id, &supplier, &bad).is_err());
    assert!(!h.pool.line(&id).payees.contains(&supplier));
}

#[test]
fn pq_signature_cannot_be_replayed_or_redirected() {
    let h = setup();
    let (id, g, _) = guarded_line(&h);
    let a = Address::generate(&h.env);
    let thief = Address::generate(&h.env);
    let sig_a = pq::sign(&h, &g, id, &a);
    // A signature for payee A can't add someone else.
    assert!(h.pool.try_add_payee_pq(&id, &thief, &sig_a).is_err());
    h.pool.add_payee_pq(&id, &a, &sig_a);
    // Removing A and replaying the old signature fails (nonce moved on).
    h.pool.remove_payee(&id, &a);
    assert!(h.pool.try_add_payee_pq(&id, &a, &sig_a).is_err());
}

#[test]
fn pq_signature_for_another_line_rejected() {
    let h = setup();
    let (id, g, _) = guarded_line(&h);
    let supplier = Address::generate(&h.env);
    let sig = pq::sign(&h, &g, id, &supplier);
    // Same guardian key on a second line: line 1's signature doesn't work there.
    let line2 = {
        let more = h.holder(2_000 * ONE);
        let (l2, _, _) = open_line(&h, &more, 2_000 * ONE, 100 * ONE);
        h.pool.set_guardian(&l2, &BytesN::from_array(&h.env, &g.pk));
        l2
    };
    assert!(h.pool.try_add_payee_pq(&line2, &supplier, &sig).is_err());
}

#[test]
fn guardian_blocks_classical_payee_proposals() {
    let h = setup();
    let (id, _, _) = guarded_line(&h);
    let thief = Address::generate(&h.env);
    // Even the holder's own key can no longer add a destination.
    assert_eq!(
        h.pool.try_propose_payee(&id, &thief),
        Err(Ok(Error::GuardianRequired))
    );
}

#[test]
fn guardian_is_set_once() {
    let h = setup();
    let (id, _, _) = guarded_line(&h);
    let other = pq::guard();
    assert_eq!(
        h.pool
            .try_set_guardian(&id, &BytesN::from_array(&h.env, &other.pk)),
        Err(Ok(Error::GuardianAlreadySet))
    );
}

#[test]
fn pq_payee_add_cost_fits_a_transaction() {
    let h = setup();
    let (id, g, _) = guarded_line(&h);
    let supplier = Address::generate(&h.env);
    let sig = pq::sign(&h, &g, id, &supplier);
    h.env.cost_estimate().budget().reset_default();
    h.pool.add_payee_pq(&id, &supplier, &sig);
    let cpu = h.env.cost_estimate().budget().cpu_instruction_cost();
    std::println!("add_payee_pq cpu instructions: {cpu}");
    assert!(cpu < 20_000_000, "cpu {cpu}");
}

// ---------------- Liveness and adversarial cases (audit round 1) ----------------

#[test]
fn guardian_cancels_payee_proposed_before_it() {
    let h = setup_custom(LpMode::Open, 180);
    h.lp(10_000 * ONE);
    let holder = h.holder(5_000 * ONE);
    let (id, _, _) = open_line(&h, &holder, 5_000 * ONE, 1_000 * ONE);
    let sneaky = Address::generate(&h.env);
    h.pool.propose_payee(&id, &sneaky);
    let g = pq::guard();
    h.pool.set_guardian(&id, &BytesN::from_array(&h.env, &g.pk));
    h.at(T0 + 181);
    assert_eq!(
        h.pool.try_draw(&id, &(10 * ONE), &sneaky),
        Err(Ok(Error::PayeeNotAllowed))
    );
}

#[test]
fn mature_after_total_clawback_closes_advance() {
    let h = setup();
    let lp = h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(500 * ONE), &holder);
    h.agent.clawback(&h.pool.address, &(1_000 * ONE));
    h.pool.sync();
    let a = h.pool.advance(&id);
    h.at(a.maturity);
    h.pool.mature(&id);
    let a = h.pool.advance(&id);
    assert_eq!(a.status, AdvanceStatus::Settled);
    let w = h.pool.window(&a.window);
    assert_eq!(w.open, 0);
    assert!(w.loss > 0);
    h.at(a.window);
    let units = h.pool.lp_units(&a.window, &lp);
    assert!(h.pool.lp_withdraw(&lp, &a.window, &units) > 0);
}

#[test]
fn mature_without_fresh_nav_still_closes() {
    let h = setup();
    let lp = h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&holder, &(1_000 * ONE), &(500 * ONE), &holder);
    let a = h.pool.advance(&id);
    // Signers go quiet for over three days.
    h.at(T0 + 80 * 3_600);
    let ticket = h.pool.mature(&id);
    let a2 = h.pool.advance(&id);
    assert_eq!(a2.status, AdvanceStatus::Redeeming);
    // Without a price the pool redeems the whole pledge; settlement refunds
    // the excess to the holder in USDC.
    assert!(a2.redeemed_shares > 990 * ONE);
    h.at(h.agent.ticket(&ticket).settle_after);
    h.publish_nav(ONE);
    h.agent.settle(&ticket);
    let before = h.usdc.balance(&holder);
    h.pool.settle(&id);
    assert!(h.usdc.balance(&holder) - before > 400 * ONE);
    let units = h.pool.lp_units(&a.window, &lp);
    assert!(h.pool.lp_withdraw(&lp, &a.window, &units) > 10_000 * ONE);
}

#[test]
fn nav_above_ceiling_blocks_lending() {
    let h = setup();
    h.lp(10_000 * ONE);
    let holder = h.holder(1_000 * ONE);
    // A compromised signer majority posts a 3x price to over-borrow.
    h.at(T0 + 1);
    h.publish_nav(3 * ONE);
    assert_eq!(
        h.pool
            .try_bridge(&holder, &(1_000 * ONE), &(2_000 * ONE), &holder),
        Err(Ok(Error::NavAboveCeiling))
    );
}

#[test]
fn frozen_holders_kept_shares_share_dividends_and_clawbacks() {
    let h = setup();
    h.lp(10_000 * ONE);
    let frozen = h.holder(1_000 * ONE);
    let other = h.holder(1_000 * ONE);
    let id = h
        .pool
        .bridge(&frozen, &(1_000 * ONE), &(100 * ONE), &frozen);
    h.pool.bridge(&other, &(1_000 * ONE), &(100 * ONE), &other);
    // Repaid while frozen: the shares are kept for the holder.
    h.agent.set_authorized(&frozen, &false);
    let owed = h.pool.owed(&id);
    h.pool.repay(&frozen, &id, &owed);
    let kept = h.pool.unclaimed(&frozen);
    assert!((kept - 1_000 * ONE).abs() <= 2, "kept {kept}");
    // A 1% dividend reaches the kept shares too.
    h.agent
        .pay_dividend(&vec![&h.env, h.pool.address.clone()], &10_000_000);
    let kept2 = h.pool.unclaimed(&frozen);
    assert!((kept2 - 1_010 * ONE).abs() <= 2, "kept {kept2}");
    // A clawback of 10% of the pool is shared pro rata, not dumped on one side.
    let bal = h.fund.balance(&h.pool.address);
    h.agent.clawback(&h.pool.address, &(bal / 10));
    h.pool.sync();
    let kept3 = h.pool.unclaimed(&frozen);
    assert!((kept3 - 909 * ONE).abs() <= ONE, "kept {kept3}");
    // Claiming pays exactly what the view shows and leaves nothing behind.
    h.agent.set_authorized(&frozen, &true);
    assert_eq!(h.pool.claim_shares(&frozen), kept3);
    assert_eq!(h.pool.unclaimed(&frozen), 0);
}

mod fuzz;

// ---------------- A browser wallet's whole journey ----------------

/// What a judge does from the website with nothing but a fresh wallet:
/// claim test assets, lend into the coming window, open a standby line
/// against the faucet shares, draw, repay, get every share back, and
/// withdraw the loan plus fees after the cutoff. No other lender needed.
#[test]
fn faucet_wallet_can_lend_borrow_repay_and_withdraw_alone() {
    let h = setup();
    h.usdc_admin
        .mint(&h.agent.address, &(10 * mock_transfer_agent::FAUCET_USDC));
    let w = Address::generate(&h.env);
    h.agent.faucet(&w);
    let shares = mock_transfer_agent::FAUCET_SHARES;
    let start_usdc = mock_transfer_agent::FAUCET_USDC;

    let window = h.current_window();
    h.pool.lp_deposit(&w, &window, &(1_000 * ONE));
    // Borrower cap is 25% of the window's deposits: 250 here.
    let limit = 250 * ONE;
    let fee = h.pool.line_fee(&limit);
    let id = h
        .pool
        .open_line(&w, &shares, &limit, &w, &vec![&h.env, w.clone()], &fee);
    h.pool.draw(&id, &(200 * ONE), &w);
    assert_eq!(h.fund.balance(&w), 0);

    h.at(h.now() + 60);
    let adv = h.pool.line(&id).advance;
    let owed = h.pool.owed(&adv);
    h.pool.repay(&w, &adv, &(owed + ONE)); // a little extra is refunded
    assert_eq!(h.fund.balance(&w), shares);
    assert_eq!(h.pool.advance(&adv).status, AdvanceStatus::Repaid);

    h.at(window);
    let units = h.pool.lp_units(&window, &w);
    h.pool.lp_withdraw(&w, &window, &units);
    // Fees went round in a circle (borrower and lender are the same
    // wallet), less the slice kept in the pool's loss reserve.
    let end = h.usdc.balance(&w);
    assert!(end <= start_usdc && end > start_usdc - ONE, "end {end}");
}
