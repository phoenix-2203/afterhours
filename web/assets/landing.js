/* Landing page: live mainnet meter, calculator, testnet replay, live solvency. */
(function () {
  const $ = (id) => document.getElementById(id);
  const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const BENJI = "GBHNGLLIE3KWGKCHIKMHJ5HVZHYIK7WTBE4QF5PLAKL4CJGSEU7HZIW5";

  function countUp(el, to, fmt) {
    if (!el) return;
    if (reduce) { el.textContent = fmt(to); return; }
    const t0 = performance.now(), dur = 1100;
    const step = (t) => {
      const p = Math.min(1, (t - t0) / dur);
      el.textContent = fmt(to * (1 - Math.pow(1 - p, 3)));
      if (p < 1) requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  }

  // ---- 1. Mainnet meter ----
  async function meter() {
    const snap = await AH.data("mainnet-proof").catch(() => null);
    if (snap) {
      countUp($("m-weekend"), snap.weekend.issuer_payments, (v) => AH.num(Math.round(v)));
      $("p-weekend").textContent = AH.num(snap.weekend.issuer_payments);
      $("m-weekdate").textContent = "weekend of " + snap.weekend.from.slice(0, 10);
      $("m-weekend-label").textContent =
        `BENJI payouts to ${AH.num(snap.weekend.holders_paid)} holders last weekend (${AH.num(Math.round(snap.weekend.benji_paid))} BENJI) that nobody could cash before Monday`;
    }
    let a, live = true;
    try {
      const r = await AH.horizon(`/assets?asset_code=BENJI&asset_issuer=${BENJI}`);
      a = r._embedded.records[0];
    } catch (e) {
      live = false;
      if (snap) a = { accounts: { authorized: snap.authorized_holders }, balances: { authorized: snap.authorized_supply }, contracts_amount: snap.held_in_contracts, flags: snap.flags };
    }
    if (!a) { $("m-asof").textContent = "unavailable"; return; }
    countUp($("m-holders"), a.accounts.authorized, (v) => AH.num(Math.round(v)));
    const big = (v) => v >= 1e9 ? (v / 1e9).toFixed(2) + "bn" : v >= 1e6 ? (v / 1e6).toFixed(1) + "m" : AH.num(Math.round(v));
    countUp($("m-supply"), Number(a.balances.authorized), big);
    $("m-supply").title = AH.num(Math.round(Number(a.balances.authorized))) + " BENJI";
    $("m-contracts").textContent = AH.num(Number(a.contracts_amount));
    $("p-holders").textContent = AH.num(a.accounts.authorized);
    $("p-contracts").textContent = AH.num(Number(a.contracts_amount));
    const f = a.flags || {};
    $("m-flags").textContent = [f.auth_required && "approval", f.auth_revocable && "freeze", f.auth_clawback_enabled && "clawback"].filter(Boolean).join(" · ");
    $("m-asof").textContent = live ? "live · " + new Date().toISOString().slice(11, 16) + " UTC" : "snapshot " + (snap ? snap.as_of.slice(0, 10) : "");
  }

  // ---- 2. Calculator (same formulas as the contract) ----
  const RATE = 0.04, HAIRCUT = 0.005, COMMIT = 0.0025, MIN_H = 1;
  let kind = "bridge";
  function calc() {
    const amt = Math.max(0, Number($("c-amt").value) || 0);
    const shares = Math.max(0, Number($("c-sh").value) || 0);
    const hrs = Number($("c-hrs").value);
    const fee = amt * RATE * Math.max(hrs, MIN_H) / 8760;
    const commit = kind === "line" ? amt * COMMIT * hrs / 8760 : 0;
    const owed = amt + fee;
    const needed = Math.ceil(owed / (1 - HAIRCUT)); // NAV 1.00
    const usd = (v) => "$" + v.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
    $("o-amt").textContent = usd(amt);
    $("o-sh").textContent = AH.num(shares) + " shares";
    $("o-hrs").textContent = hrs + (hrs === 1 ? " hour" : " hours") + (hrs >= 60 ? " (Fri → Mon)" : "");
    $("r-usd").textContent = usd(amt);
    $("r-shares").textContent = AH.num(needed);
    $("r-fee").textContent = usd(fee);
    $("r-commit-row").hidden = kind !== "line";
    $("r-commit").textContent = usd(commit);
    $("r-repay").textContent = usd(owed);
    const short = shares < needed;
    $("r-warn").hidden = !short;
    $("r-redeem").textContent = short ? "—" : AH.num(needed);
    $("r-back").textContent = short ? "—" : AH.num(shares - needed);
    $("c-kind").textContent = kind === "line" ? "standby line" : "one-off bridge";
  }
  function setKind(k) {
    kind = k;
    $("c-bridge").setAttribute("aria-pressed", k === "bridge");
    $("c-line").setAttribute("aria-pressed", k === "line");
    calc();
  }

  // ---- 3. Replay of the real testnet run ----
  const LABELS = [
    [/^lp_deposit$/, "Lender commits 10,000 TUSDC to the window"],
    [/^bridge$/, "Bridge: 1,000 TMMF pledged, 500 TUSDC paid out"],
    [/^open_line$/, "Standby line: 1,500 TMMF, 600 TUSDC guaranteed"],
    [/^draw \(agent key\)$/, "Agent key draws 400 TUSDC to the approved payee"],
    [/unapproved payee/, "Agent tries an unapproved payee"],
    [/^pay_dividend/, "Weekend dividend lands as new shares"],
    [/^sync$/, "Pool books the dividend"],
    [/^repay A$/, "Bridge repaid: every share back, dividend included"],
    [/^close_line/, "Unused line capacity released"],
    [/^mature B/, "Deadline missed: redeem only what is owed"],
    [/^transfer agent settles/, "Transfer agent pays at the cutoff"],
    [/^settle B$/, "Pool collects; holder refunded the buffer"],
    [/^lp_withdraw$/, "Lender withdraws principal plus fees"],
  ];
  let timers = [];
  async function replay() {
    timers.forEach(clearTimeout); timers = [];
    const demo = await AH.data("testnet.demo").catch(() => null);
    const box = $("rc-lines"); box.innerHTML = ""; $("rc-stamp").classList.remove("on");
    if (!demo) { box.textContent = "Run scripts/demo.sh to record a run."; return; }
    if (demo.window) $("rc-when").textContent = "window ending " + AH.utc(demo.window);
    let n = 0;
    demo.steps.forEach((s) => {
      const hit = LABELS.find(([re]) => re.test(s.step));
      if (!hit) return;
      n += 1;
      const div = document.createElement("div");
      div.className = "line";
      const right = s.rejected
        ? `<span class="rej">rejected ${s.rejected.replace("Error(Contract, ", "").replace(")", "")}</span>`
        : `<a href="${s.explorer}" target="_blank" rel="noopener">${s.tx.slice(0, 8)}</a>`;
      div.innerHTML = `<span class="n">${String(n).padStart(2, "0")}</span><span>${hit[1]}</span>${right}`;
      box.appendChild(div);
      timers.push(setTimeout(() => div.classList.add("on"), reduce ? 0 : 250 + n * 380));
    });
    timers.push(setTimeout(() => $("rc-stamp").classList.add("on"), reduce ? 0 : 450 + (n + 1) * 380));
  }

  // ---- 4. Live solvency ----
  async function solvency() {
    try {
      const dep = await AH.data("testnet");
      $("f-pool").href = "https://stellar.expert/explorer/testnet/contract/" + dep.contracts.afterhours;
      const s = await AH.simulate(dep.contracts.afterhours, "solvency");
      const held = BigInt(s.usdc_held), owed = BigInt(s.usdc_claimed);
      $("pf-solv").textContent = owed > 0n ? (Number((held * 10000n) / owed) / 100).toFixed(2) + "%" : "100%";
      $("pf-solv").title = `holds ${AH.units(held)} TUSDC against ${AH.units(owed)} owed`;
    } catch (e) {
      $("pf-solv").textContent = "offline";
    }
  }

  async function stats() {
    const st = await AH.data("stats").catch(() => null);
    if (!st) return;
    $("s-tests").textContent = st.tests;
    $("s-checks").textContent = `${st.onchain_ok}/${st.onchain_total}`;
  }

  document.addEventListener("DOMContentLoaded", () => {
    meter(); stats(); calc(); replay(); solvency();
    $("c-amt").addEventListener("input", calc);
    $("c-sh").addEventListener("input", calc);
    $("c-hrs").addEventListener("input", calc);
    $("c-bridge").addEventListener("click", () => setKind("bridge"));
    $("c-line").addEventListener("click", () => setKind("line"));
    $("rc-replay").addEventListener("click", replay);
  });
})();
