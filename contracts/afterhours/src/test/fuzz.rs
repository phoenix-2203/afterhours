//! Randomised operation sequences with invariants checked after every step.
//!
//! Each seed runs a different mix of deposits, bridges, standby lines,
//! draws, partial and full repayments, dividends, time jumps, maturities,
//! redemptions, settlements and withdrawals across several windows.
//!
//! Invariants:
//! 1. Share books: the pool's recorded fund shares equal its real balance.
//! 2. Cash cover: the pool holds at least the USDC its windows and reserve
//!    claim.
//! 3. Lenders whole: with a steady NAV, every lender gets back at least
//!    what they put into each window once everything has settled.

extern crate std;

use super::*;
use std::collections::BTreeMap;
use std::vec::Vec as StdVec;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> Option<&'a T> {
        if v.is_empty() {
            None
        } else {
            Some(&v[self.below(v.len() as u64) as usize])
        }
    }
}

struct World {
    h: H,
    lps: StdVec<Address>,
    holders: StdVec<Address>,
    advances: StdVec<u64>,
    lines: StdVec<(u64, Address)>,
    windows: StdVec<u64>,
    deposited: BTreeMap<(usize, u64), i128>,
    withdrawn: BTreeMap<(usize, u64), i128>,
    /// Issuer and oracle misbehave too: NAV moves and goes silent, shares
    /// are clawed back, wallets frozen, the admin pauses.
    hostile: bool,
}

impl World {
    fn new(hostile: bool) -> Self {
        let h = setup_custom(LpMode::Open, 60);
        let lps = (0..4)
            .map(|_| {
                let lp = Address::generate(&h.env);
                h.usdc_admin.mint(&lp, &(1_000_000 * ONE));
                lp
            })
            .collect();
        let holders = (0..4)
            .map(|_| {
                let x = h.holder(20_000 * ONE);
                h.usdc_admin.mint(&x, &(100_000 * ONE));
                x
            })
            .collect();
        World {
            h,
            lps,
            holders,
            advances: StdVec::new(),
            lines: StdVec::new(),
            windows: StdVec::new(),
            deposited: BTreeMap::new(),
            withdrawn: BTreeMap::new(),
            hostile,
        }
    }

    fn note_window(&mut self, w: u64) {
        if !self.windows.contains(&w) {
            self.windows.push(w);
        }
    }

    fn step(&mut self, r: &mut Rng) {
        if self.hostile && r.below(6) == 0 {
            self.hostile_step(r);
            return;
        }
        let h = &self.h;
        match r.below(10) {
            0 | 1 => {
                let i = r.below(self.lps.len() as u64) as usize;
                let w = if r.below(4) == 0 {
                    h.current_window() + PERIOD
                } else {
                    h.current_window()
                };
                let amount = (50 + r.below(3_000) as i128) * ONE;
                if h.pool.try_lp_deposit(&self.lps[i], &w, &amount).is_ok() {
                    *self.deposited.entry((i, w)).or_default() += amount;
                    self.note_window(w);
                }
            }
            2 => {
                let who = r.pick(&self.holders).unwrap().clone();
                let bal = h.fund.balance(&who);
                if bal < 10 * ONE {
                    return;
                }
                let shares = (bal / ONE).min(2_000) as u64;
                let shares = (10 + r.below(shares.max(11) - 10)) as i128 * ONE;
                let amount = shares * (5 + r.below(90) as i128) / 100;
                if let Ok(Ok(id)) = h.pool.try_bridge(&who, &shares, &amount, &who) {
                    self.advances.push(id);
                    self.note_window(h.pool.advance(&id).window);
                }
            }
            3 => {
                let who = r.pick(&self.holders).unwrap().clone();
                let bal = h.fund.balance(&who);
                if bal < 10 * ONE {
                    return;
                }
                let shares = (bal / ONE).min(3_000) * ONE;
                let limit = shares * (5 + r.below(60) as i128) / 100;
                let Ok(Ok(max_fee)) = h.pool.try_line_fee(&limit) else {
                    return;
                };
                let payee = Address::generate(&h.env);
                if let Ok(Ok(id)) = h.pool.try_open_line(
                    &who,
                    &shares,
                    &limit,
                    &Address::generate(&h.env),
                    &vec![&h.env, payee.clone()],
                    &max_fee,
                ) {
                    self.lines.push((id, payee));
                    self.note_window(h.pool.line(&id).window);
                }
            }
            4 => {
                if let Some((id, payee)) = r.pick(&self.lines).cloned() {
                    let line = h.pool.line(&id);
                    let room = line.limit - line.drawn;
                    if room > 0 {
                        let amount = 1 + (r.next() as i128).rem_euclid(room);
                        if let Ok(Ok(a)) = h.pool.try_draw(&id, &amount, &payee) {
                            if !self.advances.contains(&a) {
                                self.advances.push(a);
                            }
                        }
                    }
                }
            }
            5 => {
                if let Some(&id) = r.pick(&self.advances) {
                    let a = h.pool.advance(&id);
                    if a.status == AdvanceStatus::Active {
                        let owed = h.pool.owed(&id);
                        let amount = match r.below(3) {
                            0 => owed / 3 + 1,
                            1 => owed,
                            _ => owed + ONE,
                        };
                        let _ = h.pool.try_repay(&a.holder, &id, &amount);
                    }
                }
            }
            6 => {
                let mut list = vec![&h.env, h.pool.address.clone()];
                for x in &self.holders {
                    list.push_back(x.clone());
                }
                let _ = h
                    .agent
                    .try_pay_dividend(&list, &(1 + r.below(2_000_000) as i128));
            }
            7 => {
                let _ = h.pool.try_sync();
            }
            _ => {
                let jump = 1 + r.below(250);
                h.at(h.now() + jump);
                if !self.hostile {
                    h.publish_nav(ONE);
                } else if r.below(5) != 0 {
                    // NAV wanders within ±2%; sometimes the signers are silent.
                    h.publish_nav(ONE * (98 + r.below(5) as i128) / 100);
                }
                self.housekeeping();
            }
        }
    }

    fn hostile_step(&mut self, r: &mut Rng) {
        let h = &self.h;
        let pool = h.pool.address.clone();
        match r.below(8) {
            0 => {
                // Issuer claws back up to 5% of the pool's shares.
                let bal = h.fund.balance(&pool);
                if bal > 0 {
                    let amt = 1 + (r.next() as i128).rem_euclid(bal / 20 + 1);
                    let _ = h.agent.try_clawback(&pool, &amt.min(bal));
                }
            }
            1 => {
                let who = r.pick(&self.holders).unwrap().clone();
                h.agent.set_authorized(&who, &false);
            }
            2 => {
                let who = r.pick(&self.holders).unwrap().clone();
                h.agent.set_authorized(&who, &true);
                let _ = h.pool.try_claim_shares(&who);
            }
            3 => {
                let _ = h.pool.try_pause();
            }
            4..=6 => {
                let _ = h.pool.try_unpause();
            }
            _ => {
                // Signers go silent for most of a day.
                h.at(h.now() + 20_000 + r.below(80_000));
                self.housekeeping();
            }
        }
    }

    /// Anyone-can-call maintenance: mature, settle, close and withdraw.
    fn housekeeping(&mut self) {
        let h = &self.h;
        let now = h.now();
        for &id in &self.advances {
            let a = h.pool.advance(&id);
            match a.status {
                AdvanceStatus::Active if now >= a.maturity => {
                    let _ = h.pool.try_mature(&id);
                }
                AdvanceStatus::Redeeming => {
                    let t = h.agent.ticket(&a.ticket);
                    if t.status == mock_transfer_agent_status_pending() && now >= t.settle_after {
                        let _ = h.agent.try_settle(&a.ticket);
                    }
                    let _ = h.pool.try_settle(&id);
                }
                _ => {}
            }
        }
        for (id, _) in &self.lines {
            let line = h.pool.line(id);
            if line.open && now >= line.maturity {
                let _ = h.pool.try_close_line(id);
            }
        }
        for &w in &self.windows {
            if now < w || h.pool.window(&w).open > 0 {
                continue;
            }
            for (i, lp) in self.lps.iter().enumerate() {
                let units = h.pool.lp_units(&w, lp);
                if units > 0 {
                    let out = h.pool.lp_withdraw(lp, &w, &units);
                    *self.withdrawn.entry((i, w)).or_default() += out;
                }
            }
        }
    }

    fn check_invariants(&self, seed: u64, step: usize) {
        let h = &self.h;
        let pool = &h.pool.address;
        let book = h.pool.book_shares();
        let balance = h.fund.balance(pool);
        // An issuer clawback leaves the books above the balance until
        // someone calls sync(); they must never go negative.
        let top = if self.hostile { i128::MAX } else { balance };
        assert!(
            (0..=top).contains(&book),
            "seed {seed} step {step}: books {book} vs balance {balance}"
        );
        let sol = h.pool.solvency();
        assert!(
            sol.usdc_surplus >= 0,
            "seed {seed} step {step}: pool short of USDC"
        );
        let mut collateral = 0;
        for wh in sol.windows.iter() {
            collateral += wh.collateral_shares;
            if wh.lent > 0 && !self.hostile {
                assert!(
                    wh.coverage_bps >= 10_000,
                    "seed {seed} step {step}: window {} coverage {}",
                    wh.cutoff,
                    wh.coverage_bps
                );
            }
        }
        let unclaimed: i128 = self.holders.iter().map(|x| h.pool.unclaimed(x)).sum();
        // The index values pledged shares at the real balance (dividends
        // included even before they are booked). Rounding leaves a few
        // stroops of dust per pledge, always in the pool's favour.
        assert!(
            (balance - unclaimed - collateral).abs()
                <= 2 * (self.advances.len() + self.lines.len()) as i128 + 2,
            "seed {seed} step {step}: per-window collateral {collateral} vs pledged {}",
            balance - unclaimed
        );
        let mut claimed = h.pool.reserve();
        for &w in &self.windows {
            claimed += h.pool.window(&w).cash;
        }
        assert!(
            h.usdc.balance(pool) >= claimed,
            "seed {seed} step {step}: pool holds {} USDC but windows+reserve claim {claimed}",
            h.usdc.balance(pool)
        );
    }

    fn wind_down(&mut self) {
        // Run the clock past every window and let everything settle.
        for x in self.holders.clone() {
            self.h.agent.set_authorized(&x, &true);
            let _ = self.h.pool.try_claim_shares(&x);
        }
        for _ in 0..12 {
            self.h.at(self.h.now() + PERIOD);
            self.h.publish_nav(ONE);
            self.housekeeping();
        }
    }
}

fn mock_transfer_agent_status_pending() -> afterhours_interfaces::TicketStatus {
    afterhours_interfaces::TicketStatus::Pending
}

fn run(seed: u64, steps: usize, hostile: bool) -> (usize, usize, usize) {
    let mut w = World::new(hostile);
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    for i in 0..steps {
        w.step(&mut r);
        w.check_invariants(seed, i);
    }
    w.wind_down();
    w.check_invariants(seed, steps);
    w.h.pool.sync();
    assert_eq!(
        w.h.pool.book_shares(),
        w.h.fund.balance(&w.h.pool.address),
        "seed {seed}: books differ from balance after sync"
    );
    for a in &w.advances {
        let s = w.h.pool.advance(a).status;
        assert!(
            matches!(s, AdvanceStatus::Repaid | AdvanceStatus::Settled),
            "seed {seed}: advance {a} left {s:?}"
        );
    }
    for (key, put_in) in &w.deposited {
        let out = w.withdrawn.get(key).copied().unwrap_or(0);
        if hostile {
            // Losses are possible, but no lender is ever locked in.
            assert_eq!(
                w.h.pool.lp_units(&key.1, &w.lps[key.0]),
                0,
                "seed {seed}: lender {} still locked in window {}",
                key.0,
                key.1
            );
            continue;
        }
        assert!(
            out >= put_in - 10,
            "seed {seed}: lender {} in window {} put in {put_in}, got {out}",
            key.0,
            key.1
        );
    }
    let settled = w
        .advances
        .iter()
        .filter(|a| w.h.pool.advance(a).status == AdvanceStatus::Settled)
        .count();
    (w.advances.len(), w.lines.len(), settled)
}

#[test]
fn fuzz_invariants_hold_across_random_sequences() {
    let seeds: u64 = std::env::var("FUZZ_SEEDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(12);
    let (mut advances, mut lines, mut defaults) = (0, 0, 0);
    for seed in 1..=seeds {
        let (a, l, d) = run(seed, 120, false);
        advances += a;
        lines += l;
        defaults += d;
    }
    std::println!(
        "{seeds} seeds: {advances} advances, {lines} lines, {defaults} settled by redemption"
    );
    assert!(defaults > 0, "no default path exercised");
    // The generator must actually exercise the protocol.
    assert!(advances > seeds as usize * 2, "only {advances} advances");
    assert!(lines > seeds as usize, "only {lines} lines");
}

#[test]
fn fee_never_decreases_with_time() {
    for principal in [1, 7, ONE, 123_456_789, 1_000_000 * ONE] {
        let mut last = 0;
        for secs in (0..200_000u64).step_by(997) {
            let f = math::fee(principal, 400, secs).unwrap();
            assert!(f >= last, "fee dropped at {secs}s for {principal}");
            last = f;
        }
    }
}

#[test]
fn fuzz_hostile_issuer_and_oracle_never_lock_funds() {
    let seeds: u64 = std::env::var("FUZZ_SEEDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(12);
    let (mut advances, mut defaults) = (0, 0);
    for seed in 1..=seeds {
        let (a, _, d) = run(seed + 10_000, 150, true);
        advances += a;
        defaults += d;
    }
    std::println!("hostile {seeds} seeds: {advances} advances, {defaults} settled by redemption");
    assert!(defaults > 0, "no default path exercised");
    assert!(advances > seeds as usize * 2, "only {advances} advances");
}
