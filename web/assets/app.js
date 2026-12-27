/* App page: Live pool, Monday Report, Issuer view. Every number comes from
   simulating the contract's own views against Soroban testnet RPC, or from
   its events; nothing is typed by hand. */
(function () {
  const $ = (id) => document.getElementById(id);
  const HORIZON_TEST = "https://horizon-testnet.stellar.org";
  const RPC = "https://soroban-testnet.stellar.org";
  const EXPERT = "https://stellar.expert/explorer/testnet";

  // Lucide icons (ISC licence), inlined so the page needs no icon font.
  const P = {
    in: '<path d="M12 17V3"/><path d="m6 11 6 6 6-6"/><path d="M19 21H5"/>',
    out: '<path d="M12 3v14"/><path d="m18 9-6-6-6 6"/><path d="M5 21h14"/>',
    link: '<path d="M9 17H7A5 5 0 0 1 7 7h2"/><path d="M15 7h2a5 5 0 1 1 0 10h-2"/><line x1="8" x2="16" y1="12" y2="12"/>',
    cash: '<rect width="20" height="12" x="2" y="6" rx="2"/><circle cx="12" cy="12" r="2"/><path d="M6 12h.01M18 12h.01"/>',
    back: '<path d="M9 14 4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11"/>',
    check: '<circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/>',
    x: '<circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/>',
    hour: '<path d="M5 22h14"/><path d="M5 2h14"/><path d="M17 22v-4.172a2 2 0 0 0-.586-1.414L12 12l-4.414 4.414A2 2 0 0 0 7 17.828V22"/><path d="M7 2v4.172a2 2 0 0 0 .586 1.414L12 12l4.414-4.414A2 2 0 0 0 17 6.172V2"/>',
    bank: '<line x1="3" x2="21" y1="22" y2="22"/><line x1="6" x2="6" y1="18" y2="11"/><line x1="10" x2="10" y1="18" y2="11"/><line x1="14" x2="14" y1="18" y2="11"/><line x1="18" x2="18" y1="18" y2="11"/><polygon points="12 2 20 7 4 7"/>',
    sync: '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
    coins: '<circle cx="8" cy="8" r="6"/><path d="M18.09 10.37A6 6 0 1 1 10.34 18"/><path d="M7 6h1v4"/><path d="m16.71 13.88.7.71-2.82 2.82"/>',
    pause: '<rect x="14" y="4" width="4" height="16" rx="1"/><rect x="6" y="4" width="4" height="16" rx="1"/>',
    scissors: '<circle cx="6" cy="6" r="3"/><path d="M8.12 8.12 12 12"/><path d="M20 4 8.12 15.88"/><circle cx="6" cy="18" r="3"/><path d="M14.8 14.8 20 20"/>',
    shield: '<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/>',
    alert: '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>',
    clock: '<circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16.5 12"/>',
    cal: '<path d="M21 7.5V6a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h3.5"/><path d="M16 2v4"/><path d="M8 2v4"/><path d="M3 10h5"/><path d="M17.5 17.5 16 16.3V14"/><circle cx="16" cy="16" r="6"/>',
    timer: '<line x1="10" x2="14" y1="2" y2="2"/><line x1="12" x2="15" y1="14" y2="11"/><circle cx="12" cy="14" r="8"/>',
    gauge: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>',
    users: '<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/>',
    lock: '<rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
  };
  const ic = (k, s = 16) => `<svg class="ic" xmlns="http://www.w3.org/2000/svg" width="${s}" height="${s}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${P[k]}</svg>`;

  // ---- tabs ----
  const tabs = ["try", "pool", "report", "issuer", "agents"];
  function show(name) {
    tabs.forEach((t) => {
      $("b-" + t).setAttribute("aria-selected", t === name);
      $("t-" + t).hidden = t !== name;
    });
    history.replaceState(null, "", "#" + name);
  }
  function wireTabs() {
    tabs.forEach((t, i) => {
      $("b-" + t).addEventListener("click", () => show(t));
      $("b-" + t).addEventListener("keydown", (e) => {
        if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
          const n = tabs[(i + (e.key === "ArrowRight" ? 1 : tabs.length - 1)) % tabs.length];
          show(n); $("b-" + n).focus();
        }
      });
    });
    const h = location.hash.slice(1);
    if (tabs.includes(h)) show(h);
  }

  const pct = (bps, dp = 2) => (Number(bps) / 100).toFixed(dp).replace(/\.?0+$/, "") + "%";
  const u = (v, dp = 2) => AH.units(v, dp);
  const sum = (ws, k) => ws.reduce((a, w) => a + BigInt(w[k]), 0n);
  const now = () => Math.floor(Date.now() / 1000);
  const mmss = (s) => { s = Math.max(0, s); const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), x = s % 60; return h ? `${h} h ${m} min` : `${m}:${String(x).padStart(2, "0")}`; };

  // Same rule as the contract's fresh_nav().
  function priceState(s, cfg) {
    if (!s.nav_timestamp || BigInt(s.nav_timestamp) === 0n) return { ok: false, why: "no signed price yet" };
    const t = now();
    const day = (Math.floor(t / 86400) + 4) % 7;
    const weekend = day === 6 || day === 0 || day === 1;
    const maxAge = Number(weekend ? cfg.nav_age_weekend : cfg.nav_age_weekday);
    const age = t - Number(s.nav_timestamp);
    const p = BigInt(s.nav);
    if (age > maxAge) return { ok: false, why: `the signed price is older than ${Math.round(maxAge / 3600)} hours` };
    if (p < BigInt(cfg.nav_floor)) return { ok: false, why: "the signed price is below the floor" };
    if (cfg.nav_ceiling && p > BigInt(cfg.nav_ceiling)) return { ok: false, why: "the signed price is above the ceiling" };
    return { ok: true, why: "" };
  }

  function facts(s, cfg) {
    const ws = s.windows.slice().sort((a, b) => Number(a.cutoff) - Number(b.cutoff));
    const held = BigInt(s.usdc_held), owed = BigInt(s.usdc_claimed);
    const sh = BigInt(s.shares_held), sb = BigInt(s.shares_booked);
    const lent = sum(ws, "lent"), reserved = sum(ws, "reserved"), cash = sum(ws, "cash");
    const redeeming = sum(ws, "pending_redemptions"), loss = sum(ws, "loss"), fees = sum(ws, "fees_accrued");
    const covs = ws.filter((w) => BigInt(w.coverage_bps) >= 0n).map((w) => Number(w.coverage_bps));
    const minCov = covs.length ? Math.min(...covs) : null;
    const ps = priceState(s, cfg);
    return { ws, held, owed, sh, sb, lent, reserved, cash, redeeming, loss, fees, minCov, ps, solvent: held >= owed, booksOk: sh >= sb };
  }

  // ---------------- Live pool ----------------
  function pool(dep, s, cfg, f) {
    const ratio = f.owed > 0n ? Number((f.held * 10000n) / f.owed) / 100 : 100;
    const C = 2 * Math.PI * 38;
    $("p-ring").style.strokeDasharray = `${(C * Math.min(1, ratio / 100)).toFixed(1)} ${C.toFixed(1)}`;
    $("p-ring").style.stroke = f.solvent ? "var(--good)" : "var(--bad)";
    $("p-solv").textContent = (f.solvent ? Math.min(100, ratio) : ratio).toFixed(ratio >= 100 ? 0 : 1) + "%";
    $("p-solv-t").textContent = f.solvent ? `covered · holds ${u(f.held)} against ${u(f.owed)} owed` : `SHORT by ${u(f.owed - f.held)}`;

    $("k-held").textContent = u(f.held);
    const tot = f.lent + f.cash > 0n ? f.lent + f.cash : 1n;
    const free = f.cash - f.reserved > 0n ? f.cash - f.reserved : 0n;
    const w = (x) => (Number((x * 10000n) / tot) / 100).toFixed(2) + "%";
    $("p-bar").innerHTML = `<i style="width:${w(f.lent)};background:var(--usdc)"></i><i style="width:${w(f.reserved)};background:var(--amber)"></i>`;
    $("p-lg").innerHTML = `<span><i style="background:var(--usdc)"></i>Lent ${u(f.lent)}</span><span><i style="background:var(--amber)"></i>Reserved ${u(f.reserved)}</span><span><i style="background:var(--line)"></i>Free ${u(free)}</span>`;

    $("k-shares").textContent = u(f.sh);
    $("p-books").textContent = f.sh === f.sb ? `Books match the chain: no clawback. Worth ${u((f.sh * BigInt(s.nav)) / 10000000n)} at the signed price.` : f.sh > f.sb ? `${u(f.sh - f.sb)} more than the books: a dividend waiting for sync().` : `${u(f.sb - f.sh)} shares missing: an issuer clawback. Anyone can run sync().`;
    $("p-cov").className = "chip2 " + (f.minCov === null ? "" : f.minCov >= 10000 ? "good" : "bad");
    $("p-cov").innerHTML = f.minCov === null ? "nothing owed right now" : `${ic("check", 12)}Coverage ${(f.minCov / 10000).toFixed(2)}× at the thinnest window`;

    $("k-nav").textContent = s.nav_timestamp ? u(s.nav, 4) : "none";
    const lo = Number(cfg.nav_floor), hi = Number(cfg.nav_ceiling || cfg.nav_floor * 1.06), p = Number(s.nav);
    $("p-band").querySelector(".bm").style.left = Math.max(0, Math.min(100, ((p - lo) / (hi - lo)) * 100)) + "%";
    $("p-floor").textContent = u(cfg.nav_floor, 3); $("p-ceil").textContent = u(cfg.nav_ceiling, 3);
    $("p-fresh").className = "chip2 " + (f.ps.ok ? "good" : "warn");
    $("p-fresh").innerHTML = `${ic("timer", 12)}${s.nav_timestamp ? (f.ps.ok ? "Fresh · " : "Stale · ") + AH.ago(s.nav_timestamp) : "not signed yet"}`;

    $("p-lending").className = "chip2 " + (s.paused ? "bad" : f.ps.ok ? "good" : "warn");
    $("p-lending").innerHTML = `${ic(s.paused ? "pause" : f.ps.ok ? "check" : "timer", 13)}${s.paused ? "New lending paused" : f.ps.ok ? "New lending open" : "Waiting for a fresh price"}`;
    $("p-lending").title = f.ps.ok ? "" : f.ps.why;

    flow(f);
    windows(f.ws, cfg);
    guards(cfg);
  }

  function flow(f) {
    const box = (x, y, w, label, val, cls, sub) => `<g><rect x="${x}" y="${y}" width="${w}" height="${sub ? 74 : 62}" rx="16" class="fb ${cls || ""}"/><text x="${x + 18}" y="${y + 25}" class="fl">${label}</text><text x="${x + 18}" y="${y + 49}" class="fv">${val}</text>${sub ? `<text x="${x + 18}" y="${y + 66}" class="fs">${sub}</text>` : ""}</g>`;
    $("p-flow").innerHTML = `<svg viewBox="0 0 860 220" role="img" aria-label="Money flow: lenders to the pool to borrowers; redemptions only if a loan is unpaid at the cutoff">
      <defs><linearGradient id="gU" x1="0" x2="1"><stop offset="0" stop-color="var(--usdc)" stop-opacity=".95"/><stop offset="1" stop-color="var(--usdc)" stop-opacity=".25"/></linearGradient>
      <linearGradient id="gF" x1="1" x2="0"><stop offset="0" stop-color="#E6B866" stop-opacity=".95"/><stop offset="1" stop-color="#E6B866" stop-opacity=".2"/></linearGradient></defs>
      <path d="M160 72 C 260 72, 260 110, 340 110" stroke="url(#gU)" stroke-width="9" fill="none"/>
      <path d="M520 98 C 600 98, 600 62, 690 62" stroke="url(#gU)" stroke-width="${f.lent > 0n ? 5 : 2}" fill="none"/>
      <path d="M690 160 C 600 160, 600 124, 520 124" stroke="url(#gF)" stroke-width="4" fill="none" stroke-dasharray="2 8" stroke-linecap="round"/>
      <path d="M340 132 C 260 132, 260 168, 160 168" stroke="var(--good)" stroke-opacity=".55" stroke-width="3" fill="none"/>
      <circle r="5" fill="#9cc4ff"><animateMotion dur="2.6s" repeatCount="indefinite" path="M160 72 C 260 72, 260 110, 340 110"/></circle>
      ${f.lent > 0n ? '<circle r="4" fill="#9cc4ff"><animateMotion dur="2.2s" repeatCount="indefinite" path="M520 98 C 600 98, 600 62, 690 62"/></circle>' : ""}
      ${box(10, 42, 150, "Lenders", u(f.cash + f.lent))}
      ${box(10, 140, 150, "Fees so far", u(f.fees, 4))}
      ${box(340, 76, 180, `Pool · ${f.ws.length} window${f.ws.length === 1 ? "" : "s"}`, u(f.held), "hub", f.solvent ? "fully covered" : "short")}
      ${box(690, 30, 160, "Borrowers", u(f.lent) + " lent")}
      ${box(690, 128, 160, "Fund redemptions", u(f.redeeming) + " due")}
      <text x="220" y="64" class="fs">deposit</text><text x="585" y="52" class="fs">draw</text><text x="548" y="186" class="fs">only if unpaid at the cutoff</text><text x="190" y="194" class="fs">withdraw + fees</text>
    </svg>`;
  }

  function windows(ws, cfg) {
    const el = $("p-wins");
    if (!ws.length) { el.innerHTML = '<div class="card"><p class="muted" style="margin:0">No live windows right now: every window has been repaid and withdrawn. Lend into one from the Try it tab.</p></div>'; return; }
    const t = now(), grace = Number(cfg.grace_secs);
    // Newest first. Closed windows whose lenders never came back would pile up, so keep the last few.
    const live = (w) => t < Number(w.cutoff) || BigInt(w.lent) > 0n || BigInt(w.pending_redemptions) > 0n;
    const recent = ws.slice().reverse(), shown = recent.filter((w, i) => live(w) || i < 6), older = recent.length - shown.length;
    el.innerHTML = shown.map((w) => {
      const cut = Number(w.cutoff), lent = BigInt(w.lent), res = BigInt(w.reserved), cash = BigInt(w.cash);
      const tot = lent + cash > 0n ? lent + cash : 1n;
      const pc = (x) => (Number((x * 10000n) / tot) / 100).toFixed(2) + "%";
      const cov = BigInt(w.coverage_bps) < 0n ? "—" : (Number(w.coverage_bps) / 10000).toFixed(2) + "×";
      const busy = lent > 0n || BigInt(w.pending_redemptions) > 0n;
      const state = t < cut - grace ? ["warn", "hour", "Open"] : t < cut ? ["warn", "timer", "Closing"] : BigInt(w.pending_redemptions) > 0n ? ["bad", "bank", "Redeeming"] : busy ? ["warn", "clock", "Loan still open"] : ["", "check", "Closed"];
      const foot = t < cut - grace ? `New loans close in ${mmss(cut - grace - t)} · cutoff in ${mmss(cut - t)}` : t < cut ? `Cutoff in ${mmss(cut - t)}` : busy ? `Cut off ${AH.ago(cut)} · lenders withdraw once its loans close` : `Cut off ${AH.ago(cut)} · lenders can withdraw`;
      return `<div class="card win"><div class="wh"><div><div class="k">Window ends</div><div class="wt">${AH.utc(cut).slice(11)}</div><div class="muted small">${AH.utc(cut).slice(0, 10)}</div></div><span class="chip2 ${state[0]}">${ic(state[1], 12)}${state[2]}</span></div>
        <div class="sbar"><i style="width:${pc(lent)};background:var(--usdc)"></i><i style="width:${pc(res)};background:var(--amber)"></i></div>
        <div class="wg"><div><span>Lent</span><b>${u(lent)}</b></div><div><span>Reserved</span><b>${u(res)}</b></div><div><span>Free</span><b>${u(cash - res > 0n ? cash - res : 0n)}</b></div><div><span>Coverage</span><b>${cov}</b></div></div>
        <div class="wfoot">${ic("clock", 14)}${foot}</div></div>`;
    }).join("") + (older ? `<p class="muted small" style="margin:0">And ${older} older window${older === 1 ? "" : "s"}, closed: lenders can withdraw.</p>` : "");
  }

  function guards(cfg) {
    const g = [["coins", pct(cfg.rate_bps) + " a year", `interest, charged per second, ${Number(cfg.min_fee_secs) / 3600}-hour minimum`],
      ["scissors", pct(cfg.haircut_bps) + " haircut", "pledged shares count at " + pct(10000 - Number(cfg.haircut_bps)) + " of the price"],
      ["gauge", `${u(cfg.nav_floor, 3)} – ${u(cfg.nav_ceiling, 3)}`, "price band; outside it, no new loans"],
      ["users", pct(cfg.borrower_cap_bps) + " per borrower", "of a window's lender money"],
      ["shield", pct(cfg.reserve_bps) + " of fees", "go to the first-loss reserve"],
      ["pause", "Auto-pause", "if the issuer freezes the pool or claws back shares"]];
    $("p-guards").innerHTML = g.map(([i, a, b]) => `<div class="gd">${ic(i, 18)}<div><b>${a}</b><span>${b}</span></div></div>`).join("");
  }

  // Live activity: the pool's own events from the last few hours.
  const EV = {
    deposit: ["in", "var(--usdc)", (d) => `Lent ${u(d.amount)} TUSDC`, (d, t) => `window ${AH.utc(t[1]).slice(11, 16)} · ${AH.short(String(t[2]), 4, 4)}`],
    withdraw: ["out", "var(--good)", (d) => `Lender withdrew ${u(d.amount)}`, (d, t) => `window ${AH.utc(t[1]).slice(11, 16)}`],
    line_opened: ["link", "var(--amber)", (d) => `Opened a standby line · ${u(d.limit)}`, (d, t) => `line #${t[1]} · ${u(d.shares)} shares pledged`],
    draw: ["cash", "var(--usdc)", (d) => `Drew ${u(d.amount)} TUSDC`, (d, t) => `advance #${t[1]} · ${u(d.shares)} shares pledged`],
    repay: ["back", "var(--good)", (d) => `Repaid ${u(d.paid)}`, (d, t) => `advance #${t[1]}${d.closed ? ` · ${u(d.shares_returned)} shares back` : ""}`],
    redeem_filed: ["hour", "var(--bad)", (d) => `Deadline missed: redemption filed`, (d, t) => `advance #${t[1]} · ${u(d.shares_redeemed)} shares for ${u(d.owed)} owed`],
    redeem_settled: ["bank", "var(--usdc)", () => "Redemption settled", (d, t) => `advance #${t[1]}`],
    dividend_synced: ["coins", "var(--good)", () => "Dividend credited to borrowers", () => "sync()"],
    clawback_detected: ["scissors", "var(--bad)", () => "Clawback detected", () => "sync(): lending paused"],
    paused_changed: ["pause", "var(--amber)", (d) => (d.paused ? "New lending paused" : "Lending resumed"), () => ""],
    line_closed: ["check", "var(--sub)", (d) => "Line closed", (d, t) => `line #${t[1]}${BigInt(d.shares_returned || 0) > 0n ? " · " + u(d.shares_returned) + " shares back" : ""}`],
  };
  async function feed(dep) {
    const el = $("p-feed");
    try {
      const S = window.StellarSdk;
      const server = new S.rpc.Server(RPC);
      const latest = (await server.getLatestLedger()).sequence;
      const r = await server.getEvents({ startLedger: latest - 4000, filters: [{ type: "contract", contractIds: [dep.contracts.afterhours] }], limit: 200 });
      const rows = r.events.slice(-9).reverse().map((e) => {
        const t = e.topic.map((x) => { try { return S.scValToNative(x); } catch (_) { return ""; } });
        let d = {}; try { d = S.scValToNative(e.value) || {}; } catch (_) {}
        const k = EV[String(t[0])];
        if (!k) return "";
        const when = Math.floor(new Date(e.ledgerClosedAt).getTime() / 1000);
        return `<li><span class="fic" style="color:${k[1]}">${ic(k[0], 16)}</span><div><b>${k[2](d, t)}</b><div class="sm">${k[3](d, t)}</div></div><a class="t" href="${EXPERT}/tx/${e.txHash}" target="_blank" rel="noopener">${AH.ago(when).replace(" ago", "")} ↗</a></li>`;
      }).filter(Boolean);
      if (rows.length) { el.innerHTML = rows.join(""); return; }
      throw new Error("quiet");
    } catch (e) {
      // Quiet hours (or RPC trouble): show the recorded runs instead.
      const demo = await AH.data("testnet.demo").catch(() => null);
      const pick = demo ? demo.steps.filter((x) => /repay|draw|bridge|settle|mature|lp_withdraw|sync|dividend/.test(x.step)).slice(-7).reverse() : [];
      el.innerHTML = `<li class="muted small" style="border:0;padding-bottom:0">No pool events in the last few hours. From the recorded run:</li>` + pick.map((x) => `<li><span class="fic">${ic("check", 16)}</span><div><b>${x.step}</b><div class="sm">${x.note || "recorded on testnet"}</div></div><a class="t" href="${EXPERT}/tx/${x.tx}" target="_blank" rel="noopener">tx ↗</a></li>`).join("");
    }
  }

  // ---------------- Monday Report (one A4 page) ----------------
  function report(dep, s, cfg, f) {
    const at = new Date();
    const ok = f.solvent && f.booksOk && !s.paused && f.loss === 0n;
    const C = 2 * Math.PI * 36, ratio = f.owed > 0n ? Math.min(1, Number((f.held * 10000n) / f.owed) / 10000) : 1;
    const ring = `<svg width="88" height="88" viewBox="0 0 88 88" aria-hidden="true"><circle cx="44" cy="44" r="36" fill="none" stroke="#E6E2D8" stroke-width="9"/><circle cx="44" cy="44" r="36" fill="none" stroke="${f.solvent ? "#0F7A55" : "#B4302C"}" stroke-width="9" stroke-linecap="round" stroke-dasharray="${(C * ratio).toFixed(1)} ${C.toFixed(1)}" transform="rotate(-90 44 44)"/><text x="44" y="49" text-anchor="middle" font-family="Clash Display, Geist, sans-serif" font-weight="500" font-size="17" fill="#121316">${Math.round(ratio * 100)}%</text></svg>`;
    const checks = [
      [f.solvent, "Every lender is covered", f.solvent ? `holds ${u(f.held)} against ${u(f.owed)} owed` : `short by ${u(f.owed - f.held)}`],
      [f.minCov === null || f.minCov >= 10000, "Every loan is backed", f.minCov === null ? "nothing lent right now" : `thinnest coverage ${(f.minCov / 10000).toFixed(2)}×`],
      [f.booksOk, "Books match the chain", `the pool holds ${u(f.sh)} TMMF; its books say ${u(f.sb)}`],
      [f.ps.ok, "Price is fresh and in band", s.nav_timestamp ? `${u(s.nav, 4)} signed ${AH.ago(s.nav_timestamp)} by 2 of 3 keys; band ${u(cfg.nav_floor, 3)}–${u(cfg.nav_ceiling, 3)}` : "no signed price yet"],
      [!s.paused, "No issuer action", s.paused ? "new lending is paused" : "lending not paused; nothing to sync"],
      [f.loss === 0n, "No shortfalls to date", `realised losses ${u(f.loss)}; first-loss reserve ${u(s.reserve, 7)}`],
    ];
    const rows = f.ws.length ? f.ws.map((w) => `<tr><td class="mono">${AH.utc(w.cutoff).slice(0, 16)}</td><td class="n">${u(BigInt(w.cash) + BigInt(w.lent))}</td><td class="n">${u(w.lent)}</td><td class="n">${u(w.reserved)}</td><td class="n">${u(w.fees_accrued, 4)}</td><td class="n">${BigInt(w.coverage_bps) < 0n ? "—" : (Number(w.coverage_bps) / 10000).toFixed(2) + "×"}</td></tr>`).join("") : '<tr><td colspan="6" class="sub">No live windows.</td></tr>';
    const pm = [[pct(cfg.rate_bps) + " a year", `interest, per second, ${Number(cfg.min_fee_secs) / 3600} h minimum`], [pct(cfg.haircut_bps) + " haircut", "on pledged shares"], [`${u(cfg.nav_floor, 3)} – ${u(cfg.nav_ceiling, 3)}`, "price band for new loans"], [pct(cfg.borrower_cap_bps), "of a window, per borrower"], [pct(cfg.commitment_bps) + " a year", "commitment fee on lines"], [pct(cfg.reserve_bps) + " of fees", "to the first-loss reserve"]];
    $("report").innerHTML = `
      <div class="rp-hd"><div><img src="../assets/wordmark-light.svg" alt="afterhours"><div class="sub" style="font-size:12px;margin-top:8px">Pool on Stellar testnet · ${AH.short(dep.contracts.afterhours, 8, 6)} · release v0.1.2</div></div>
      <div style="text-align:right"><div class="k">Monday Report</div><div class="mono" style="font-size:13px;margin-top:6px">${at.toISOString().slice(0, 16).replace("T", " · ")} UTC</div><div class="sub" style="font-size:11px;margin-top:2px">read from the contract at this moment</div></div></div>
      <div class="rp-v"><h3>${ok ? "All clear." : "Needs attention."}</h3><span class="stamp ${ok ? "" : "bad"}">${ic(ok ? "check" : "alert", 16)}${f.solvent ? "Fully covered" : "Short"}</span></div>
      <p class="rp-lead">The pool holds <b>${u(f.held)} TUSDC</b> against <b>${u(f.owed)} TUSDC</b> owed to its lenders and first-loss reserve. <b>${u(f.lent)}</b> is lent out against <b>${u(f.sh)}</b> pledged fund shares; <b>${u(f.redeeming)}</b> is waiting on fund redemptions.</p>
      <div class="rp-figs"><div>${ring}</div><div><span class="k">Lent out</span><b>${u(f.lent)}</b><span class="s">${f.ws.length} live window${f.ws.length === 1 ? "" : "s"}</span></div><div><span class="k">Shares pledged</span><b>${u(f.sh)}</b><span class="s">worth ${u((f.sh * BigInt(s.nav)) / 10000000n)} at ${u(s.nav, 4)}</span></div><div><span class="k">Reserved for lines</span><b>${u(f.reserved)}</b><span class="s">set aside for standby lines</span></div></div>
      <div class="rp-sec"><div class="k">Checks</div><div class="rp-chk">${checks.map(([good, a, b]) => `<div class="${good ? "ok" : "no"}">${ic(good ? "check" : "x", 15)}<div><b style="font-weight:500">${a}.</b> <span class="sub">${b}</span></div></div>`).join("")}</div></div>
      <div class="rp-sec"><div class="k">Windows</div><div class="rp-tbl"><table><thead><tr><th>Ends (UTC)</th><th class="n">Lender money</th><th class="n">Lent</th><th class="n">Reserved</th><th class="n">Fees</th><th class="n">Coverage</th></tr></thead><tbody>${rows}</tbody></table></div></div>
      <div class="rp-sec"><div class="k">Rules, fixed at deploy</div><div class="rp-pm">${pm.map(([a, b]) => `<div><b>${a}</b>${b}</div>`).join("")}</div></div>
      <div class="rp-ft"><span>Generated in the browser from the contract's own views: solvency() and config(). Nothing is typed by hand.</span><span class="mono rp-url">phoenix-2203.github.io/afterhours · page 1 of 1</span></div>`;
  }

  // ---------------- Issuer view ----------------
  async function issuer(dep, s, f) {
    const S = window.StellarSdk;
    let approved = null;
    try { approved = await AH.simulate(dep.contracts.fund_sac, "authorized", [new S.Address(dep.contracts.afterhours).toScVal()]); } catch (e) {}
    const chip = (id, cls, icon, txt) => { $(id).className = "chip2 " + cls; $(id).innerHTML = ic(icon, 12) + txt; };
    chip("i-c1", approved === false ? "bad" : approved ? "good" : "", approved === false ? "x" : "check", approved === false ? "Pool not approved" : approved ? "Pool approved" : "unknown");
    chip("i-c2", approved === false ? "bad" : "good", approved === false ? "alert" : "check", approved === false ? "Pool frozen" : "Pool not frozen");
    chip("i-c3", f.booksOk ? "good" : "bad", f.booksOk ? "check" : "scissors", f.booksOk ? "Books match" : `${u(f.sb - f.sh)} shares missing`);
    chip("i-c4", f.redeeming > 0n ? "warn" : "good", f.redeeming > 0n ? "bank" : "check", f.redeeming > 0n ? `${u(f.redeeming)} being redeemed` : "No redemptions open");
    const alert = approved === false || !f.booksOk || s.paused;
    $("i-status").className = "card status " + (alert ? "alert" : "ok");
    $("i-status").querySelector(".st-i").innerHTML = ic(alert ? "alert" : "shield", 26);
    $("i-status-h").textContent = alert ? "An issuer action affects the pool." : "No issuer action affecting the pool right now.";
    $("i-status-t").textContent = `Pool wallet ${approved === false ? "frozen" : "approved"} · ${f.booksOk ? "books match the chain" : "shares missing from the pool"} · lending ${s.paused ? "paused" : "open"}. Read from the chain ${new Date().toISOString().slice(11, 19)} UTC.`;
    try {
      const [code, iss] = dep.assets.fund.split(":");
      const r = await fetch(`${HORIZON_TEST}/assets?asset_code=${code}&asset_issuer=${iss}`).then((x) => x.json());
      const a = r._embedded.records[0];
      $("i-holders").textContent = `Approved TMMF holders right now: ${a.accounts.authorized} wallets and ${a.num_contracts} contracts.`;
    } catch (e) {}
    // Recorded fund events from the demo run, with their transactions.
    const demo = await AH.data("testnet.demo").catch(() => null);
    const want = [["pay_dividend", "coins", "var(--good)", "The fund paid a dividend in new shares", "pledged shares grew with everyone else's"],
      ["sync", "sync", "var(--amber)", "Anyone called sync()", "the dividend was credited to the borrowers whose shares earned it"],
      ["mature B", "hour", "var(--bad)", "Borrower B missed the deadline: mature()", "the pool filed a redemption for only what B owed"],
      ["transfer agent settles", "bank", "var(--usdc)", "The transfer agent paid the redemption at the cutoff", "cash arrived the normal way: no fire sale"],
      ["settle B", "back", "var(--good)", "settle(): the loan closed and leftover shares went back to B", "no liquidation, no discount"]];
    $("i-events").innerHTML = demo ? want.map(([k, i, c, a, b]) => { const x = demo.steps.find((y) => y.step.startsWith(k)); return x ? `<li><span class="fic" style="color:${c}">${ic(i, 16)}</span><div><b>${a}</b><div class="sm">${b}</div></div><a class="t" href="${EXPERT}/tx/${x.tx}" target="_blank" rel="noopener">tx ↗</a></li>` : ""; }).join("") : '<li class="muted">Recorded run not found.</li>';
  }

  async function load() {
    const dep = await AH.data("testnet");
    $("pool-link").textContent = AH.short(dep.contracts.afterhours, 8, 6);
    $("pool-link").href = EXPERT + "/contract/" + dep.contracts.afterhours;
    try {
      const [s, cfg] = await Promise.all([AH.simulate(dep.contracts.afterhours, "solvency"), AH.simulate(dep.contracts.afterhours, "config")]);
      $("live-txt").textContent = "live · " + new Date().toISOString().slice(11, 16) + " UTC";
      const f = facts(s, cfg);
      pool(dep, s, cfg, f);
      report(dep, s, cfg, f);
      issuer(dep, s, f);
      feed(dep);
    } catch (e) {
      $("live-dot").style.background = "var(--bad)";
      $("live-txt").textContent = "testnet unreachable";
      $("report").innerHTML = `<p style="color:#B4302C">Couldn't reach Soroban testnet RPC: ${e.message}</p>`;
    }
  }

  document.addEventListener("DOMContentLoaded", () => { wireTabs(); load(); setInterval(load, 30000); });
})();
