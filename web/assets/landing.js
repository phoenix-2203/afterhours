/* Landing page: live mainnet meter, calculator, testnet replay, live solvency. */
(function () {
  const $ = (id) => document.getElementById(id);
  const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const BENJI = "GBHNGLLIE3KWGKCHIKMHJ5HVZHYIK7WTBE4QF5PLAKL4CJGSEU7HZIW5";

  // Run fn once, the first time el scrolls into view.
  function onView(el, fn, threshold = 0.25) {
    if (!el) return;
    if (reduce || !("IntersectionObserver" in window)) { fn(); return; }
    const io = new IntersectionObserver((es) => {
      if (es.some((e) => e.isIntersecting)) { io.disconnect(); fn(); }
    }, { threshold });
    io.observe(el);
  }

  function countUp(el, to, fmt) {
    if (!el) return;
    if (reduce) { el.textContent = fmt(to); return; }
    el.textContent = fmt(to * 0.5);
    onView(el, () => run());
    function run() {
    const t0 = performance.now(), dur = 1300;
    const step = (t) => {
      const p = Math.min(1, (t - t0) / dur);
      el.textContent = fmt(to * (1 - Math.pow(1 - p, 3)));
      if (p < 1) requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
    }
  }

  // ---- 1. Mainnet meter ----
  async function meter() {
    const snap = await AH.data("mainnet-proof").catch(() => null);
    if (snap) {
      countUp($("m-weekend"), snap.weekend.issuer_payments, (v) => AH.num(Math.round(v)));
      $("p-weekend").textContent = AH.num(snap.weekend.issuer_payments);
      const day = new Date(snap.weekend.from).toLocaleDateString("en-GB", { day: "numeric", month: "long", timeZone: "UTC" });
      $("m-weekdate").textContent = "weekend of " + snap.weekend.from.slice(0, 10);
      $("p-weekdate").textContent = day;
      $("m-weekend-label").textContent =
        `BENJI payouts to ${AH.num(snap.weekend.holders_paid)} holders over the weekend of ${day} (${AH.num(Math.round(snap.weekend.benji_paid))} BENJI) that nobody could cash before Monday`;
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
      const pct = owed > 0n ? Number((held * 10000n) / owed) / 100 : 100;
      $("pf-solv").textContent = pct.toFixed(2) + "%";
      if ($("b-solv")) {
        $("b-solv").textContent = pct.toFixed(2) + "%";
        const off = (314 * (1 - Math.min(pct, 100) / 100)).toFixed(1);
        $("ring-fg").style.setProperty("--off", off);
        onView($("ring-fg"), () => { $("ring-fg").style.strokeDashoffset = off; });
        if (pct < 100) $("ring-fg").style.stroke = "var(--bad)";
      }
      $("pf-solv").title = `holds ${AH.units(held)} TUSDC against ${AH.units(owed)} owed`;
    } catch (e) {
      $("pf-solv").textContent = "offline"; if ($("b-solv")) $("b-solv").textContent = "offline";
    }
  }

  async function stats() {
    const st = await AH.data("stats").catch(() => null);
    if (!st) return;
    countUp($("s-tests"), st.tests, (v) => String(Math.round(v)));
    $("s-checks").textContent = `${st.onchain_ok}/${st.onchain_total}`;
  }

  // ---- 5. Reveal sections as they scroll in ----
  function reveals() {
    document.querySelectorAll("[data-stagger]").forEach((g) => {
      [...g.children].forEach((c, i) => c.style.setProperty("--d", (i * 0.09).toFixed(2) + "s"));
    });
    document.querySelectorAll("[data-reveal], [data-stagger], .steps, .stage, .week").forEach((el) => onView(el, () => el.classList.add("in"), 0.15));
  }

  // ---- 6. Live testnet ledger ----
  async function ledger() {
    try {
      const r = await fetch("https://soroban-testnet.stellar.org", { method: "POST", headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "getLatestLedger" }) }).then((x) => x.json());
      const el = $("ledger"), txt = "ledger " + AH.num(r.result.sequence);
      if (el.textContent !== txt) { el.textContent = txt; el.classList.remove("flash"); void el.offsetWidth; el.classList.add("flash"); }
    } catch (e) { $("ledger").textContent = "testnet"; }
  }

  // ---- 7. The week, drawn from the clock: the fund's cash desk against every hour ----
  function week() {
    const g = $("week-grid"); if (!g) return;
    const days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    // Business hours in New York, 09:00-16:00 ET, as UTC hours (EST, UTC-5).
    const open = 14, close = 21;
    g.innerHTML = days.map((d, i) => {
      const we = i > 4;
      const desk = we ? '<span class="closed">closed</span>' : `<span class="fill" style="left:${(open / 24) * 100}%;width:${((close - open) / 24) * 100}%;--d:${(0.1 + i * 0.08).toFixed(2)}s"></span>`;
      return `<div class="wd${we ? " we" : ""}"><b>${d}</b><div class="lane desk">${desk}</div><div class="lane ah"><span class="fill" style="--d:${(0.5 + i * 0.08).toFixed(2)}s"></span></div></div>`;
    }).join("") + '<span class="nowline" id="nowline"></span>';
    const tick = () => {
      const n = new Date();
      const dow = (n.getUTCDay() + 6) % 7; // Mon = 0
      const h = n.getUTCHours() + n.getUTCMinutes() / 60;
      const frac = (dow + h / 24) / 7;
      const nl = $("nowline");
      if (nl) nl.style.left = `calc(${(frac * 100).toFixed(3)}% - 1px)`;
      const openNow = dow < 5 && h >= open && h < close;
      $("week-now").textContent = `Now: ${days[dow]} ${String(n.getUTCHours()).padStart(2, "0")}:${String(n.getUTCMinutes()).padStart(2, "0")} UTC · fund cash desk ${openNow ? "open" : "closed"} · Afterhours open`;
    };
    tick(); setInterval(tick, 30000);
  }

  // ---- 7b. Dashboard rows in the hero, from the real testnet run ----
  async function dashRows() {
    const demo = await AH.data("testnet.demo").catch(() => null), box = $("dash-rows");
    if (!demo || !box) return;
    const pick = [[/^bridge$/, "Bridge · 500 USDC paid out", ""], [/^draw \(agent key\)$/, "Agent draws 400 to an approved payee", ""],
      [/unapproved payee/, "Agent tries an unknown address", "r"], [/^repay A$/, "Repaid · every share back, plus dividend", "f"]];
    box.innerHTML = pick.map(([re, label, cls]) => {
      const st = demo.steps.find((x) => re.test(x.step));
      if (!st) return "";
      const right = st.rejected ? '<b class="bad">refused #26</b>' : `<b>${st.tx.slice(0, 8)}</b>`;
      return `<div><i class="${cls}"></i><span>${label}</span>${right}</div>`;
    }).join("");
  }

  // ---- 8. Hero: the quote card plays once, then shows a real testnet draw ----
  async function heroIntro() {
    const demo = await AH.data("testnet.demo").catch(() => null);
    const draw = demo && demo.steps.find((x) => /^draw \(agent key\)$/.test(x.step));
    if (draw) { $("q-tx").textContent = draw.tx.slice(0, 8); $("q-tx").href = draw.explorer; }
    const card = document.querySelector(".quote-wrap .card");
    if (reduce) { if (draw) $("q-toast").classList.add("on"); return; }
    const inp = $("c-amt"), target = Number(inp.value) || 250000, t0 = performance.now(), dur = 1400;
    const step = (t) => {
      const p = Math.min(1, (t - t0) / dur), e = 1 - Math.pow(1 - p, 3);
      inp.value = Math.round((target * e) / 1000) * 1000 || 1000;
      calc();
      if (p < 1) requestAnimationFrame(step);
      else { inp.value = target; calc(); card.classList.add("sweep"); setTimeout(() => draw && $("q-toast").classList.add("on"), 900); }
    };
    setTimeout(() => requestAnimationFrame(step), 350);
  }

  document.addEventListener("DOMContentLoaded", () => {
    meter(); stats(); calc(); solvency(); reveals(); week(); heroIntro(); dashRows();
    onView($("receipt"), replay, 0.3);
    ledger(); setInterval(ledger, 6000);
    $("c-amt").addEventListener("input", calc);
    $("c-sh").addEventListener("input", calc);
    $("c-hrs").addEventListener("input", calc);
    $("c-bridge").addEventListener("click", () => setKind("bridge"));
    $("c-line").addEventListener("click", () => setKind("line"));
    $("rc-replay").addEventListener("click", replay);
  });
})();
