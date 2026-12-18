/* App page: live pool, Monday Report, issuer view. All reads are simulations. */
(function () {
  const $ = (id) => document.getElementById(id);
  const HORIZON_TEST = "https://horizon-testnet.stellar.org";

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

  const pct = (bps) => (Number(bps) / 100).toFixed(2) + "%";
  const usdc = (v) => AH.units(v) + " TUSDC";

  function coverageCell(w) {
    if (BigInt(w.coverage_bps) < 0n) return '<span class="muted">nothing owed</span>';
    const c = Number(w.coverage_bps) / 100;
    const cls = c >= 100 ? "good" : "bad";
    return `<b class="mono ${cls}">${c.toFixed(1)}%</b><div class="bar" aria-hidden="true"><i style="width:${Math.min(100, c / 2)}%"></i></div>`;
  }

  function report(dep, s, cfg) {
    const now = new Date();
    const held = BigInt(s.usdc_held), owed = BigInt(s.usdc_claimed);
    const sharesHeld = BigInt(s.shares_held), sharesBooked = BigInt(s.shares_booked);
    const ws = s.windows;
    const lent = ws.reduce((a, w) => a + BigInt(w.lent), 0n);
    const redeeming = ws.reduce((a, w) => a + BigInt(w.pending_redemptions), 0n);
    const reserved = ws.reduce((a, w) => a + BigInt(w.reserved), 0n);
    const loss = ws.reduce((a, w) => a + BigInt(w.loss), 0n);
    const minCov = ws.filter((w) => BigInt(w.coverage_bps) >= 0n).reduce((m, w) => Math.min(m, Number(w.coverage_bps)), Infinity);
    const navAge = s.nav_timestamp ? AH.ago(s.nav_timestamp) : "never";
    const ok = held >= owed && sharesHeld >= sharesBooked && !s.paused && loss === 0n;
    const lines = [];
    lines.push(`<p class="${ok ? "status-ok" : "status-warn"}"><b>${ok ? "All clear." : "Needs attention."}</b> The pool holds ${usdc(held)} against ${usdc(owed)} owed to its lenders and first-loss reserve (${held >= owed ? "fully covered" : "SHORT by " + usdc(owed - held)}).</p>`);
    lines.push(`<p>${ws.length} live window${ws.length === 1 ? "" : "s"}. ${usdc(lent)} is lent out${isFinite(minCov) ? `, with the thinnest collateral coverage at ${(minCov / 100).toFixed(1)}%` : ""}. ${usdc(reserved)} is reserved for standby lines. ${usdc(redeeming)} is on its way back through fund redemptions.</p>`);
    lines.push(`<p>Fund shares: the pool holds ${AH.units(sharesHeld)} TMMF and its books show ${AH.units(sharesBooked)}. ${sharesHeld === sharesBooked ? "They match: no clawback." : sharesHeld > sharesBooked ? `The ${AH.units(sharesHeld - sharesBooked)} extra are dividends waiting to be booked by the next sync().` : `<b class="bad">${AH.units(sharesBooked - sharesHeld)} shares are missing: an issuer clawback. Run sync().</b>`}</p>`);
    const ps = priceState(s, cfg);
    lines.push(`<p>Price: the last signed NAV is ${AH.units(s.nav, 4)}, signed ${navAge}. New lending ${s.paused ? '<b class="bad">is paused</b>' : ps.ok ? "is open" : `<b class="warn">waits for a fresh price</b> (${ps.why}; the contract refuses to lend on it, while repayments and maturities still work)`}. Realised shortfalls to date: ${usdc(loss)}. First-loss reserve: ${usdc(s.reserve)}.</p>`);
    lines.push(`<p class="muted" style="font-size:14px">Parameters (fixed at deploy): ${pct(cfg.rate_bps)} APR per second with a ${Number(cfg.min_fee_secs) / 3600}-hour minimum, ${pct(cfg.haircut_bps)} haircut, NAV band ${AH.units(cfg.nav_floor, 3)}–${cfg.nav_ceiling ? AH.units(cfg.nav_ceiling, 3) : "n/a"}, ${pct(cfg.borrower_cap_bps)} per-borrower cap, ${pct(cfg.commitment_bps)} commitment fee, ${pct(cfg.reserve_bps)} of it to the reserve.</p>`);
    $("report").innerHTML =
      `<p class="kicker" style="margin:0 0 6px">Monday Report · ${now.toISOString().slice(0, 16).replace("T", " ")} UTC</p>` +
      `<h3>Afterhours pool on testnet</h3><p class="mono muted" style="font-size:13px;margin-top:2px">${dep.contracts.afterhours}</p>` +
      lines.join("") +
      `<p class="src">Generated in your browser from the contract's solvency() and config() views. Nothing here is typed by hand.</p>`;
  }

  // Same rule as the contract's fresh_nav(): Saturday to Monday (UTC) allow
  // the weekend age, other days the weekday age; the price must sit in band.
  function priceState(s, cfg) {
    if (!s.nav_timestamp || BigInt(s.nav_timestamp) === 0n) return { ok: false, why: "no signed price yet" };
    const now = Math.floor(Date.now() / 1000);
    const day = (Math.floor(now / 86400) + 4) % 7; // 0 = Sunday
    const weekend = day === 6 || day === 0 || day === 1;
    const maxAge = Number(weekend ? cfg.nav_age_weekend : cfg.nav_age_weekday);
    const age = now - Number(s.nav_timestamp);
    const p = BigInt(s.nav);
    if (age > maxAge) return { ok: false, why: `the signed price is older than ${Math.round(maxAge / 3600)} hours` };
    if (p < BigInt(cfg.nav_floor)) return { ok: false, why: "the signed price is below the floor" };
    if (cfg.nav_ceiling && p > BigInt(cfg.nav_ceiling)) return { ok: false, why: "the signed price is above the ceiling" };
    return { ok: true, why: "" };
  }

  async function issuer(dep, s) {
    const S = window.StellarSdk;
    try {
      const ok = await AH.simulate(dep.contracts.fund_sac, "authorized", [new S.Address(dep.contracts.afterhours).toScVal()]);
      $("i-approved").textContent = ok ? "Yes" : "No (frozen)"; $("i-approved").className = ok ? "good" : "bad";
    } catch (e) { $("i-approved").textContent = "unknown"; }
    const held = BigInt(s.shares_held), booked = BigInt(s.shares_booked);
    $("i-books").textContent = AH.units(held, 0) + " / " + AH.units(booked, 0);
    const hit = held < booked || s.paused; $("i-detect").textContent = hit ? "Yes: see sync()" : "None"; $("i-detect").className = hit ? "bad" : "good";
    try {
      const [code, iss] = dep.assets.fund.split(":");
      const r = await fetch(`${HORIZON_TEST}/assets?asset_code=${code}&asset_issuer=${iss}`).then((x) => x.json());
      const a = r._embedded.records[0];
      $("i-holders").textContent = `${a.accounts.authorized} + ${a.num_contracts} contracts`;
    } catch (e) { $("i-holders").textContent = "unknown"; }
  }

  async function load() {
    const dep = await AH.data("testnet");
    $("pool-link").textContent = AH.short(dep.contracts.afterhours, 8, 6);
    $("pool-link").href = "https://stellar.expert/explorer/testnet/contract/" + dep.contracts.afterhours;
    try {
      const [s, cfg] = await Promise.all([
        AH.simulate(dep.contracts.afterhours, "solvency"),
        AH.simulate(dep.contracts.afterhours, "config"),
      ]);
      $("live-txt").textContent = "live · " + new Date().toISOString().slice(11, 16) + " UTC";
      $("live-txt").parentElement.title = "Read from Soroban testnet RPC at " + new Date().toISOString();
      $("k-held").textContent = AH.units(s.usdc_held);
      $("k-owed").textContent = AH.units(s.usdc_claimed);
      $("k-shares").textContent = AH.units(s.shares_held, 0) + " / " + AH.units(s.shares_booked, 0);
      $("k-nav").innerHTML = s.nav_timestamp ? AH.units(s.nav, 4) + `<span class="muted" style="display:block;font:400 13px var(--font);margin-top:2px">signed ${AH.ago(s.nav_timestamp)} by 2 of 3 keys</span>` : "none";
      $("k-reserve").textContent = AH.units(s.reserve, 7);
      $("k-rate").textContent = pct(cfg.rate_bps) + " · " + pct(cfg.haircut_bps);
      $("k-cap").textContent = pct(cfg.borrower_cap_bps);
      const ps = priceState(s, cfg);
      $("k-paused").textContent = s.paused ? "Paused" : ps.ok ? "Open" : "Needs a fresh price";
      $("k-paused").className = s.paused ? "bad" : ps.ok ? "good" : "warn";
      $("k-paused").title = ps.ok ? "" : `New advances are refused because ${ps.why}. Testnet signers publish on demand (scripts/nav.py).`;
      const tb = $("win-table").querySelector("tbody");
      tb.innerHTML = s.windows.length ? "" : '<tr><td colspan="8" class="muted">No live windows right now: every window has been repaid and withdrawn. Run scripts/demo.sh to open one.</td></tr>';
      s.windows.slice().sort((a, b) => Number(a.cutoff) - Number(b.cutoff)).forEach((w) => {
        const tr = document.createElement("tr");
        tr.innerHTML = `<td class="mono">${AH.utc(w.cutoff)}</td><td class="mono usd">${AH.units(w.cash)}</td><td class="mono">${AH.units(w.reserved)}</td><td class="mono">${AH.units(w.lent)}</td><td class="mono">${AH.units(w.fees_accrued, 4)}</td><td class="mono">${AH.units(w.pending_redemptions)}</td><td class="mono fund">${AH.units(w.collateral_shares, 0)} TMMF</td><td>${coverageCell(w)}</td>`;
        tb.appendChild(tr);
      });
      requestAnimationFrame(() => document.querySelectorAll(".bar i").forEach((i) => { i.style.width = i.style.width; }));
      report(dep, s, cfg);
      issuer(dep, s);
    } catch (e) {
      $("live-dot").style.background = "var(--bad)";
      $("live-txt").textContent = "testnet unreachable";
      $("report").innerHTML = `<p class="bad">Couldn't reach Soroban testnet RPC: ${e.message}</p>`;
    }
  }

  document.addEventListener("DOMContentLoaded", () => { wireTabs(); load(); });
})();
