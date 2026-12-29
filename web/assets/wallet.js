/* "Try it" tab: the whole Afterhours loop from a browser wallet on testnet.
 *
 * Connect Varial (formerly Freighter) -> free test XLM (Friendbot) -> trustlines + test assets
 * (the mock transfer agent's faucet) -> lend into the coming window -> open
 * a standby line against your shares -> draw -> repay and get every share
 * back -> withdraw your loan plus fees after the cutoff.
 *
 * Every step builds the transaction, simulates it, and shows what it does
 * and the network fee BEFORE the wallet opens. After signing we submit and
 * poll the chain for the result ourselves, with time limits, so a wallet
 * that never answers can't leave the page stuck.
 *
 * "Try it without a wallet" runs the same steps with a throwaway testnet key
 * made in this browser. It lives in sessionStorage: this tab only, gone when
 * the tab closes, never sent anywhere. It signs only after the same review.
 */
(function () {
  const $ = (id) => document.getElementById(id);
  const S = () => window.StellarSdk;
  const RPC = "https://soroban-testnet.stellar.org";
  const HZ = "https://horizon-testnet.stellar.org";
  const FRIENDBOT = "https://friendbot.stellar.org";
  const EXPERT = "https://stellar.expert/explorer/testnet";
  const U = 10000000n;
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  const POOL_ERR = {
    1: "BadConfig", 2: "NotAuthorizedHolder", 3: "PoolNotApproved", 4: "OverCapacity",
    5: "OverBorrowerCap", 6: "HaircutBreached", 7: "NavStale", 8: "NavBelowFloor",
    9: "Paused", 10: "WindowLocked", 11: "NotMatured", 12: "AlreadyClosed",
    13: "MathOverflow", 14: "NonPositiveAmount", 15: "NoSuchAdvance", 16: "NoSuchWindow",
    17: "NotACutoff", 18: "WindowClosedForDeposits", 19: "BelowMinimumDeposit",
    20: "LpNotAllowed", 21: "InsufficientUnits", 22: "RedemptionPending",
    23: "NothingToClaim", 24: "NoSuchLine", 25: "LineClosed", 26: "PayeeNotAllowed",
    27: "OverLimit", 28: "TooManyPayees", 29: "LineExpired", 30: "NotYourLine",
    31: "FeeAboveMax", 32: "GuardianRequired", 33: "GuardianAlreadySet", 34: "NoGuardian",
    35: "NavAboveCeiling",
  };
  const AGENT_ERR = {
    1: "BadCalendar", 2: "NonPositiveAmount", 3: "NotAuthorized", 4: "NoSuchTicket",
    5: "AlreadySettled", 6: "TooEarly", 7: "InsufficientCash", 8: "FaucetCooldown", 9: "FaucetEmpty",
  };
  const PLAIN = {
    OverCapacity: "There isn't enough lender money in this window yet. Lend first (step 4), in the same window.",
    OverBorrowerCap: "That's more than 25% of this window's lender money, the per-borrower cap. Lower the amount.",
    HaircutBreached: "Your pledged shares don't cover that amount after the haircut. Lower the amount.",
    NavStale: "The signed fund price is too old, so the contract refuses new loans until the price is signed again.",
    NavBelowFloor: "The signed fund price is below the floor, so new loans are refused.",
    NavAboveCeiling: "The signed fund price is above the ceiling, so new loans are refused.",
    Paused: "New lending is paused (the pool detected an issuer action). Repaying still works.",
    WindowClosedForDeposits: "This window closes to new money 2 minutes before its cutoff. Wait for the next one.",
    LineExpired: "The line has matured: draws stop 2 minutes before the window's cutoff. Repay, then open a new one in the next window.",
    FaucetCooldown: "This wallet already claimed test assets in the last 24 hours.",
    FaucetEmpty: "The test faucet is empty. Please tell the builder.",
    NotAuthorized: "The issuer froze this wallet, so the faucet won't re-approve it.",
    WindowLocked: "Lenders can withdraw only after the cutoff, once every loan in the window is closed.",
    FeeAboveMax: "The fee moved while you were signing. Try again.",
  };

  let dep, cfg, server, addr = null;
  let busy = false;

  // ---------- throwaway key (no wallet) ----------
  const GUEST = "ah-guest-testnet-key";
  let guest = null;
  function loadGuest() {
    try { const s = sessionStorage.getItem(GUEST); if (s) guest = S().Keypair.fromSecret(s); } catch (e) { guest = null; }
  }
  function makeGuest() {
    guest = S().Keypair.random();
    try { sessionStorage.setItem(GUEST, guest.secret()); } catch (e) {} // blocked storage: it lasts until a reload
  }
  function dropGuest() {
    try { sessionStorage.removeItem(GUEST); sessionStorage.removeItem(memKey()); } catch (e) {}
    guest = null;
    addr = null;
  }
  function paintGuest() {
    $("try-guest-bar").hidden = !guest;
    $("try-who").textContent = guest ? "Throwaway key · testnet" : "Your wallet";
    if (guest) { if (!$("try-bal").querySelector(".bal")) $("try-bal").innerHTML = '<p class="muted small">Fund the key in step 2 to see its test balances.</p>'; $("try-guest-addr").textContent = AH.short(addr, 6, 6); $("try-guest-addr").href = `${EXPERT}/account/${addr}`; }
    else if (!addr) $("try-bal").innerHTML = '<p class="muted small">Connect a wallet, or try it without one, to see your test balances.</p>';
  }

  // ---------- wallet adapter ----------
  // Varial (formerly Freighter; same browser API, global `freighterApi`) by default. A test harness may set window.__AH_TEST_WALLET__
  // ({connect, sign}) to drive the same code with a throwaway testnet key.
  const wallet = {
    async connect() {
      const t = window.__AH_TEST_WALLET__;
      if (t) return t.connect();
      const f = window.freighterApi;
      if (!f) throw new Error("NO_WALLET");
      const c = await withTimeout(f.isConnected(), 4000, "NO_WALLET");
      if (!c || !c.isConnected) throw new Error("NO_WALLET");
      const r = await withTimeout(f.requestAccess(), 120000, "The wallet didn't answer. Open it and try again.");
      if (r.error) throw new Error(r.error.message || String(r.error));
      const n = await f.getNetworkDetails();
      if (n && n.networkPassphrase && n.networkPassphrase !== S().Networks.TESTNET) throw new Error("WRONG_NETWORK");
      return r.address;
    },
    async sign(xdr) {
      if (guest) {
        const tx = S().TransactionBuilder.fromXDR(xdr, S().Networks.TESTNET);
        tx.sign(guest); // the signature is only valid on testnet
        return tx.toXDR();
      }
      const t = window.__AH_TEST_WALLET__;
      if (t) return t.sign(xdr);
      const r = await window.freighterApi.signTransaction(xdr, { networkPassphrase: S().Networks.TESTNET, address: addr });
      if (r.error) throw new Error(r.error.message || String(r.error));
      return r.signedTxXdr;
    },
  };

  function withTimeout(p, ms, msg) {
    return Promise.race([p, new Promise((_, rej) => setTimeout(() => rej(new Error(msg)), ms))]);
  }

  // ---------- chain helpers ----------
  const units = (v, dp = 2) => AH.units(v, dp);
  const toUnits = (s) => {
    const m = String(s).trim().match(/^(\d{1,12})(?:\.(\d{1,7}))?$/);
    if (!m) throw new Error("Enter an amount like 250 or 250.5");
    return BigInt(m[1]) * U + BigInt((m[2] || "").padEnd(7, "0"));
  };
  const A = (a) => new (S().Address)(a).toScVal();
  const I = (v) => S().nativeToScVal(BigInt(v), { type: "i128" });
  const U64 = (v) => S().nativeToScVal(BigInt(v), { type: "u64" });
  const now = () => Math.floor(Date.now() / 1000);

  function contractError(text, contract) {
    const m = String(text).match(/Error\(Contract, #(\d+)\)/);
    if (!m) {
      if (/trustline|TrustLine|MissingValue/i.test(text)) return new Error("Your wallet is missing a trustline for a test asset. Run step 3 again.");
      if (/balance|insufficient/i.test(text)) return new Error("Not enough balance for that. Check the amounts above.");
      return new Error(String(text).split("\n")[0].slice(0, 220));
    }
    const code = Number(m[1]);
    const name = (contract === dep.contracts.mock_transfer_agent ? AGENT_ERR : POOL_ERR)[code] || "#" + code;
    return new Error((PLAIN[name] || "The contract refused it.") + ` (${name}, #${code})`);
  }

  async function read(contract, fn, args = []) {
    // Read-only simulation from our own account (or the operator's, before connecting).
    const src = addr && (await accountExists(addr)) ? addr : dep.accounts.operator.address;
    const acc = await server.getAccount(src);
    const tx = new (S().TransactionBuilder)(acc, { fee: "100", networkPassphrase: S().Networks.TESTNET })
      .addOperation(new (S().Contract)(contract).call(fn, ...args)).setTimeout(30).build();
    const sim = await server.simulateTransaction(tx);
    if (S().rpc.Api.isSimulationError(sim)) throw contractError(sim.error, contract);
    return S().scValToNative(sim.result.retval);
  }

  async function build(contract, fn, args) {
    const acc = await server.getAccount(addr);
    const tx = new (S().TransactionBuilder)(acc, { fee: S().BASE_FEE, networkPassphrase: S().Networks.TESTNET })
      .addOperation(new (S().Contract)(contract).call(fn, ...args)).setTimeout(300).build();
    const sim = await server.simulateTransaction(tx);
    if (S().rpc.Api.isSimulationError(sim)) throw contractError(sim.error, contract);
    return { tx: S().rpc.assembleTransaction(tx, sim).build(), ret: sim.result ? S().scValToNative(sim.result.retval) : null };
  }

  async function send(tx) {
    const signedXdr = await withTimeout(wallet.sign(tx.toXDR()), 180000, "The wallet didn't answer within 3 minutes. Nothing was sent.");
    const signed = S().TransactionBuilder.fromXDR(signedXdr, S().Networks.TESTNET);
    const res = await server.sendTransaction(signed);
    if (res.status === "ERROR") throw new Error("The network refused the transaction: " + (res.errorResult ? res.errorResult.result().switch().name : "error"));
    for (let i = 0; i < 45; i++) {
      await sleep(i < 4 ? 1000 : 2000);
      const g = await server.getTransaction(res.hash);
      if (g.status === "SUCCESS") return { hash: res.hash, ret: g.returnValue ? S().scValToNative(g.returnValue) : null };
      if (g.status === "FAILED") {
        const err = new Error("The transaction failed on chain.");
        err.hash = res.hash;
        throw err;
      }
    }
    const e = new Error("No result after 80 seconds. It may still land: check the link.");
    e.hash = res.hash;
    throw e;
  }

  const existsCache = {};
  async function accountExists(a) {
    if (existsCache[a]) return true;
    const r = await fetch(`${HZ}/accounts/${a}`);
    if (r.ok) existsCache[a] = true;
    return r.ok;
  }

  async function balances() {
    const r = await fetch(`${HZ}/accounts/${addr}`);
    if (!r.ok) return null;
    const j = await r.json();
    const [fc, fi] = dep.assets.fund.split(":");
    const [uc, ui] = dep.assets.usdc.split(":");
    const out = { xlm: 0n, fund: null, usdc: null, fundAuth: false };
    for (const b of j.balances) {
      const v = BigInt(b.balance.replace(".", ""));
      if (b.asset_type === "native") out.xlm = v;
      else if (b.asset_code === fc && b.asset_issuer === fi) { out.fund = v; out.fundAuth = !!b.is_authorized; }
      else if (b.asset_code === uc && b.asset_issuer === ui) out.usdc = v;
    }
    return out;
  }

  // ---------- local memory (per wallet) ----------
  const memKey = () => "ah-try-" + addr;
  const store = () => (guest ? sessionStorage : localStorage); // a throwaway key leaves nothing behind
  function mem() { try { return JSON.parse(store().getItem(memKey()) || "{}"); } catch (e) { return {}; } }
  function forget() { try { store().removeItem(memKey()); } catch (e) {} ["try-limit", "try-draw"].forEach((id) => delete $(id).dataset.touched); }
  function remember(patch) {
    const m = Object.assign(mem(), patch);
    try { store().setItem(memKey(), JSON.stringify(m)); } catch (e) {}
    return m;
  }

  // ---------- UI ----------
  function log(label, hash) {
    const li = document.createElement("li");
    li.innerHTML = `<span>${label}</span><a class="mono" href="${EXPERT}/tx/${hash}" target="_blank" rel="noopener">${hash.slice(0, 10)}…</a>`;
    $("try-log").prepend(li);
    $("try-log-wrap").hidden = false;
  }
  function setStep(n, state, note) {
    const el = $("ts-" + n);
    el.dataset.state = state; // locked | active | done
    el.querySelector(".ts-note").innerHTML = note === undefined ? "" : note;
    progress();
  }
  function progress() {
    const states = [1, 2, 3, 4, 5, 6, 7, 8].map((i) => $("ts-" + i).dataset.state);
    const bars = $("try-prog").children;
    states.forEach((st, i) => { bars[i].className = st === "done" ? "d" : st === "active" ? "n" : ""; });
    const done = states.filter((x) => x === "done").length;
    const cur = states.indexOf("active");
    $("try-prog-txt").textContent = done === 8 ? "All 8 steps done" : cur >= 0 ? `Step ${cur + 1} of 8 · ${done} done` : `${done} of 8 done`;
  }

  const COIN = { fund: '<span class="coin f">TM</span>', usdc: '<span class="coin u">$</span>', xlm: '<span class="coin x">✦</span>' };
  function renderBalances(b) {
    const row = (coin, v, code, note) => `<div class="bal">${coin}<div><b>${v}</b> <span class="muted">${code}</span>${note ? `<div class="muted">${note}</div>` : ""}</div></div>`;
    const m = mem();
    $("try-bal").innerHTML =
      row(COIN.fund, b.fund === null ? "—" : units(b.fund), "TMMF", b.fund === null ? "no trustline yet" : b.fundAuth ? (b.fund === 0n && m.line ? "all pledged in your line" : "test fund shares · approved holder") : '<span class="warn">not approved yet</span>') +
      row(COIN.usdc, b.usdc === null ? "—" : units(b.usdc), "TUSDC", "test stand-in for USDC") +
      row(COIN.xlm, units(b.xlm, 2), "XLM", "test XLM for network fees");
  }

  // The window card: a live countdown and a timeline from the window's
  // start to its cutoff, with the line's deadline and now marked.
  let winState = null, winTimer = null;
  function renderWindow(m, line, adv, st) {
    winState = m.window ? { lentAt: m.lentAt, cutoff: m.window, maturity: line ? Number(line.maturity) : m.window - Number(cfg.grace_secs), open: adv && st === "Active" } : null;
    clearInterval(winTimer);
    paintWindow();
    winTimer = setInterval(paintWindow, 1000);
  }
  function paintWindow() {
    const el = $("try-win");
    if (!winState) { el.innerHTML = '<p class="muted small">After you lend, the countdown to the window\'s cutoff appears here.</p>'; return; }
    const t = now(), start = Math.min(winState.lentAt || winState.cutoff - 900, winState.cutoff - 600), period = winState.cutoff - start;
    const pos = (x) => Math.max(0, Math.min(100, ((x - start) / period) * 100));
    const closeAt = winState.cutoff - Number(cfg.grace_secs);
    const target = t < closeAt ? closeAt : winState.cutoff;
    const left = Math.max(0, target - t);
    const mmss = `${String(Math.floor(left / 60)).padStart(2, "0")}:${String(left % 60).padStart(2, "0")}`;
    const label = t < closeAt ? "until new loans close" : t < winState.cutoff ? "until the cutoff" : "the window has closed";
    el.innerHTML = `<div class="cd">${t < winState.cutoff ? mmss : "Closed"}</div><div class="muted small">${label} · cutoff ${AH.utc(winState.cutoff).slice(11)}</div>
      <div class="track"><div class="fill" style="width:${pos(t)}%"></div><i class="mk g" style="left:0"></i><i class="mk" style="left:${pos(winState.maturity)}%"></i><i class="mk end" style="left:100%"></i><i class="mk now" style="left:${pos(t)}%"></i></div>
      <div class="tl"><span class="l" style="left:0">${winState.lentAt ? "you lent" : "opened"}</span><span class="up" style="left:${pos(winState.maturity)}%">${AH.utc(winState.maturity).slice(11, 16)} line deadline</span><span class="r" style="left:100%">${AH.utc(winState.cutoff).slice(11, 16)} cutoff</span></div>`;
  }
  function msg(n, html, kind = "") {
    const m = $("ts-" + n).querySelector(".ts-msg");
    m.className = "ts-msg " + kind;
    m.innerHTML = html || "";
  }

  // Show what will be signed and the fee, then sign on confirm.
  async function review(n, title, lines, makeTx, after) {
    if (busy) return;
    busy = true;
    msg(n, '<span class="spin"></span> Building and simulating the transaction…');
    try {
      const { tx, ret } = await makeTx();
      const fee = (Number(tx.fee) / 1e7).toFixed(4);
      const box = $("ts-" + n).querySelector(".ts-msg");
      box.className = "ts-msg review";
      box.innerHTML = `<b>What happens when you sign<span class="t">${title.charAt(0).toUpperCase() + title.slice(1)}</span></b><ul>${lines.map((l) => `<li>${l}</li>`).join("")}</ul>
        <p class="muted">Network fee: up to ${fee} XLM (test XLM, from Friendbot). Testnet only: no real money moves.</p>
        <div class="btns"><button class="btn solid" type="button" data-go>${guest ? "Sign with the throwaway key" : "Sign in wallet"}</button><button class="btn ghost" type="button" data-cancel>Cancel</button></div>`;
      busy = false;
      box.querySelector("[data-cancel]").onclick = () => msg(n, "");
      box.querySelector("[data-go]").onclick = async () => {
        if (busy) return;
        busy = true;
        msg(n, `<span class="spin"></span> ${guest ? "Signing with the throwaway key, then waiting for the network (a few seconds)…" : "Waiting for you to approve it in Varial, then for the network. No pop-up? Open the Varial extension."}`);
        try {
          const r = await send(tx);
          log(title, r.hash);
          msg(n, `Done. <a href="${EXPERT}/tx/${r.hash}" target="_blank" rel="noopener">See it on StellarExpert</a>.`, "ok");
          busy = false; // let a follow-up step (trustlines -> faucet) open its own review
          if (after) await after(r.ret !== null ? r.ret : ret, r.hash);
        } catch (e) {
          msg(n, e.message + (e.hash ? ` <a href="${EXPERT}/tx/${e.hash}" target="_blank" rel="noopener">Transaction</a>.` : ""), "bad");
        } finally {
          busy = false;
          refresh();
        }
      };
    } catch (e) {
      busy = false;
      msg(n, e.message, "bad");
    }
  }

  // ---------- steps ----------
  async function connect() {
    msg(1, '<span class="spin"></span> Asking your wallet…');
    try {
      const a = await wallet.connect();
      if (guest) return; // they chose the throwaway key while the wallet was asking
      addr = a;
      $("try-addr").textContent = AH.short(addr, 6, 6);
      $("try-addr").href = `${EXPERT}/account/${addr}`;
      msg(1, "");
      refresh();
    } catch (e) {
      if (e.message === "NO_WALLET") {
        msg(1, 'No wallet found. You can <b>try it without a wallet</b> instead. Or install the Varial browser extension (formerly Freighter) from <a href="https://varialwallet.com/" target="_blank" rel="noopener">varialwallet.com</a>, create a wallet, set its network to <b>Testnet</b>, then reload this page.', "bad");
      } else if (e.message === "WRONG_NETWORK") {
        msg(1, "Your wallet is on the wrong network. Switch it to <b>Testnet</b> in the wallet's network settings, then connect again.", "bad");
      } else msg(1, e.message, "bad");
    }
  }

  // Switching between Varial and the throwaway key: nothing of one may show under the other.
  function clearRound() {
    clearTimeout(tick);
    clearInterval(winTimer);
    winState = null;
    ["try-limit", "try-draw"].forEach((id) => delete $(id).dataset.touched);
    $("try-log").innerHTML = "";
    $("try-log-wrap").hidden = true;
    $("try-again").hidden = true;
    for (let n = 1; n <= 8; n++) msg(n, "");
    paintWindow();
  }

  function withoutWallet() {
    if (guest) return;
    if (busy) {
      const el = $("ts-1").querySelector("[data-guest-wait]");
      if (el) el.textContent = " Finish or cancel the open wallet request first.";
      return;
    }
    clearRound();
    makeGuest();
    addr = guest.publicKey();
    msg(1, "");
    paintGuest();
    refresh();
  }

  let sure = false;
  async function leaveGuest() {
    if (busy) return;
    const m = mem();
    let open = false;
    try { open = !!m.advance && String((await read(dep.contracts.afterhours, "advance", [U64(m.advance)])).status) === "Active"; } catch (e) {}
    if (open && !sure) {
      sure = true;
      $("try-guest-msg").textContent = "Your loan is still open. Repay it in step 7 to get your shares back, or press again to leave it: the pool will close it after its deadline.";
      return;
    }
    sure = false;
    $("try-guest-msg").textContent = "";
    clearRound();
    dropGuest();
    paintGuest();
    refresh();
  }

  async function friendbot() {
    if (busy) return;
    busy = true;
    msg(2, '<span class="spin"></span> Asking Friendbot for 10,000 test XLM…');
    try {
      const r = await fetch(`${FRIENDBOT}?addr=${encodeURIComponent(addr)}`);
      if (!r.ok && !(await accountExists(addr))) throw new Error("Friendbot didn't fund the account. Try again in a minute.");
      for (let i = 0; i < 10 && !(await accountExists(addr)); i++) await sleep(1500);
      msg(2, "Funded with test XLM.", "ok");
    } catch (e) { msg(2, e.message, "bad"); }
    busy = false;
    refresh();
  }

  async function trustlines(b) {
    const ops = [];
    for (const [key, code] of [["fund", "TMMF"], ["usdc", "TUSDC"]]) {
      if (b[key] === null) {
        const [, issuer] = dep.assets[key].split(":");
        ops.push({ code, op: S().Operation.changeTrust({ asset: new (S().Asset)(code, issuer) }) });
      }
    }
    return ops;
  }

  async function getAssets() {
    const b = await balances();
    const ops = await trustlines(b);
    if (ops.length) {
      await review(3, "add trustlines for the test assets",
        ops.map((o) => `Let your wallet hold <b>${o.code}</b> (a ${o.code === "TMMF" ? "permissioned test fund share" : "test stand-in for USDC"}).`),
        async () => {
          const acc = await server.getAccount(addr);
          const tb = new (S().TransactionBuilder)(acc, { fee: String(100 * ops.length), networkPassphrase: S().Networks.TESTNET });
          ops.forEach((o) => tb.addOperation(o.op));
          return { tx: tb.setTimeout(300).build(), ret: null };
        },
        () => sleep(1500).then(claim));
    } else claim();
  }
  function claim() {
    return review(3, "claim test assets from the faucet",
      ["The test transfer agent approves your wallet as a fund holder (the issuer's KYC step, automated on testnet).",
        "You receive <b>1,000 TMMF</b> fund shares and <b>2,000 TUSDC</b>. Once per wallet per day."],
      () => build(dep.contracts.mock_transfer_agent, "faucet", [A(addr)]));
  }

  async function lend() {
    let amt;
    try { amt = toUnits($("try-lend").value); } catch (e) { return msg(4, e.message, "bad"); }
    const w = await targetWindow();
    if (w.wait > 0) return msg(4, `This window closes to new money in under 2.5 minutes, too close to finish. The next one opens in ${w.wait} s.`, "bad");
    await review(4, `lend ${units(amt)} TUSDC into the window ending ${AH.utc(w.cutoff).slice(11)}`,
      [`<b>${units(amt)} TUSDC</b> goes from your wallet into the pool's window that ends at its fund cutoff, <b>${AH.utc(w.cutoff)}</b>.`,
        "Borrowers in this window pay interest per second to the window's lenders.",
        "You can withdraw (with your share of fees) after the cutoff, once every loan in the window is closed."],
      () => build(dep.contracts.afterhours, "lp_deposit", [A(addr), U64(w.cutoff), I(amt)]),
      () => remember({ window: w.cutoff, lentAt: now() }));
  }

  // The window a loan taken now would land in, and whether there's time left
  // to lend AND borrow in it (we want 150 s before it closes to new money).
  async function targetWindow() {
    const grace = Number(cfg.grace_secs);
    const t = now();
    const cutoff = Number(await read(dep.contracts.mock_transfer_agent, "next_settlement", [U64(t + grace)]));
    const left = cutoff - grace - t;
    return { cutoff, left, wait: left < 150 ? left + 1 : 0 };
  }

  async function openLine(b) {
    let limit;
    try { limit = toUnits($("try-limit").value); } catch (e) { return msg(5, e.message, "bad"); }
    const m = mem();
    const shares = b.fund;
    let fee;
    try { fee = BigInt(await read(dep.contracts.afterhours, "line_fee", [I(limit)])); } catch (e) { return msg(5, e.message, "bad"); }
    const maxFee = fee + fee / 10n + 1n; // room for a few seconds of drift; any excess comes straight back
    await review(5, `open a standby line of ${units(limit)} TUSDC`,
      [`Pledge all <b>${units(shares)} TMMF</b> into the pool. You still own them: dividends stay yours, and they all come back when you repay.`,
        `The pool reserves <b>${units(limit)} TUSDC</b> for you until the window's cutoff ${m.window ? AH.utc(m.window) : ""}.`,
        `Commitment fee about <b>${units(fee, 7)} TUSDC</b> (${Number(cfg.commitment_bps) / 100}% a year of the limit, for the time left in the window), paid now. You sign for up to ${units(maxFee, 7)}; the contract refunds the rest.`,
        "Drawer: this wallet. Allowed payee: this wallet only. An agent key could hold the draw right instead, and still only pay addresses you approved."],
      () => build(dep.contracts.afterhours, "open_line", [A(addr), I(shares), I(limit), A(addr), S().nativeToScVal([new (S().Address)(addr)]), I(maxFee)]),
      (id) => remember({ line: Number(id) }));
  }

  async function draw() {
    let amt;
    try { amt = toUnits($("try-draw").value); } catch (e) { return msg(6, e.message, "bad"); }
    const m = mem();
    await review(6, `draw ${units(amt)} TUSDC from line #${m.line}`,
      [`<b>${units(amt)} TUSDC</b> comes from the reserved money to your wallet (an allowed payee).`,
        `Interest runs per second at ${Number(cfg.rate_bps) / 100}% a year, with a ${Number(cfg.min_fee_secs) / 3600}-hour minimum fee.`,
        "Repay any time before the line matures. If you don't, the pool redeems just enough shares at the cutoff to cover it, and the rest come back to you."],
      () => build(dep.contracts.afterhours, "draw", [U64(m.line), I(amt), A(addr)]),
      (adv) => remember({ advance: Number(adv) }));
  }

  async function repay() {
    const m = mem();
    let owed;
    try { owed = BigInt(await read(dep.contracts.afterhours, "owed", [U64(m.advance)])); } catch (e) { return msg(7, e.message, "bad"); }
    const pay = owed + U; // owed grows every second; the contract refunds any excess
    await review(7, `repay advance #${m.advance}`,
      [`You owe about <b>${units(owed, 4)} TUSDC</b> right now (it grows each second).`,
        `You sign for <b>${units(pay, 4)} TUSDC</b>; whatever isn't owed when it lands is refunded in the same transaction.`,
        "The loan closes and <b>every pledged TMMF share comes back</b> to your wallet, dividends included."],
      () => build(dep.contracts.afterhours, "repay", [A(addr), U64(m.advance), I(pay)]),
      () => remember({ repaid: true }));
  }

  async function withdraw() {
    const m = mem();
    let u;
    try { u = BigInt(await read(dep.contracts.afterhours, "lp_units", [U64(m.window), A(addr)])); } catch (e) { return msg(8, e.message, "bad"); }
    await review(8, `withdraw from the window that ended ${AH.utc(m.window).slice(11)}`,
      ["Redeem all your lender units in this window.", "You get your money back plus your share of the interest and commitment fees the window earned, less the slice kept for the first-loss reserve."],
      () => build(dep.contracts.afterhours, "lp_withdraw", [A(addr), U64(m.window), I(u)]),
      () => remember({ withdrawn: true }));
  }

  // ---------- state ----------
  let tick;
  function again() {
    clearTimeout(tick);
    tick = setTimeout(() => (busy ? again() : refresh()), 5000);
  }
  async function refresh() {
    clearTimeout(tick);
    try { await paint(); } catch (e) { again(); } // one failed read must not stop the updates
  }
  async function paint() {
    const who = addr, gone = () => addr !== who; // switched key while we were reading: that screen is not ours
    if (!addr) {
      setStep(1, "active");
      [2, 3, 4, 5, 6, 7, 8].forEach((n) => setStep(n, "locked"));
      return;
    }
    setStep(1, "done", `${guest ? "Throwaway testnet key" : "Connected"}: <a id="try-addr2" class="mono" href="${EXPERT}/account/${addr}" target="_blank" rel="noopener">${AH.short(addr, 6, 6)}</a>` +
      (guest ? "" : ' · <button class="linkbtn" type="button" data-guest>Try it without a wallet instead</button><span data-guest-wait></span>'));
    const exists = await accountExists(addr);
    if (gone()) return;
    if (!exists) {
      setStep(2, "active");
      [3, 4, 5, 6, 7, 8].forEach((n) => setStep(n, "locked"));
      return;
    }
    const b = await balances();
    if (gone()) return;
    setStep(2, "done", `${units(b.xlm, 2)} test XLM`);
    renderBalances(b);

    const m = mem();
    const hasAssets = b.fundAuth && b.fund !== null && b.usdc !== null && (b.fund > 0n || m.line) && (b.usdc > 0n || m.window);
    if (!hasAssets) {
      let wait = 0;
      try { wait = Number(await read(dep.contracts.mock_transfer_agent, "faucet_wait", [A(addr)])); } catch (e) {}
      setStep(3, "active", wait ? `Faucet used: next claim in ${Math.ceil(wait / 3600)} h` : "");
      [4, 5, 6, 7, 8].forEach((n) => setStep(n, "locked"));
      return;
    }
    setStep(3, "done", "Approved holder with test assets");

    const t = now();
    const w = await targetWindow();
    const lentHere = m.window && m.window === w.cutoff;
    const myUnits = m.window ? BigInt(await read(dep.contracts.afterhours, "lp_units", [U64(m.window), A(addr)])) : 0n;

    if (gone()) return;
    // Step 4: lend
    if (m.window && (myUnits > 0n || m.withdrawn)) {
      setStep(4, "done", `Lent into the window ending ${AH.utc(m.window)}`);
    } else {
      setStep(4, "active", w.wait ? `Next window opens to new loans in ${w.wait} s` : `Window ends ${AH.utc(w.cutoff)}: ${Math.floor(w.left / 60)} min ${w.left % 60} s left to lend and borrow`);
    }
    $("try-lend-btn").disabled = !!w.wait || !!(m.window && (myUnits > 0n || m.withdrawn));

    // Step 5: open a line in the same window
    let line = null;
    if (m.line) { try { line = await read(dep.contracts.afterhours, "line", [U64(m.line)]); } catch (e) {} }
    const lineLive = line && line.open && Number(line.window) === m.window;
    if (lineLive) setStep(5, "done", `Line #${m.line}: ${units(line.limit)} TUSDC reserved, matures ${AH.utc(line.maturity).slice(11)}`);
    else if (m.window && myUnits > 0n && lentHere && t < m.window - Number(cfg.grace_secs)) {
      setStep(5, "active");
      if (!$("try-limit").dataset.touched) {
        const win = await read(dep.contracts.afterhours, "window", [U64(m.window)]);
        const cap = (BigInt(win.deposits) * BigInt(cfg.borrower_cap_bps)) / 10000n;
        const coll = (b.fund * 9n) / 10n;
        const lim = [cap, coll, BigInt(win.cash) - BigInt(win.reserved)].reduce((a, c) => (c < a ? c : a));
        $("try-limit").value = lim > 0n ? (lim / U).toString() : "0";
        $("try-limit-note").textContent = `Up to ${units(cap)} here: 25% of this window's ${units(win.deposits)} TUSDC of lender money.`;
      }
    } else setStep(5, "locked", m.window && !lentHere && !(m.line) ? "That window has closed to new loans. Lend into the next one (step 4)." : "");

    if (gone()) return;
    // Step 6: draw
    const drawn = line ? BigInt(line.drawn) : 0n;
    if (lineLive && m.advance) setStep(6, "done", `Drew ${units(drawn)} of ${units(line.limit)} TUSDC · advance #${m.advance}${drawn >= BigInt(line.limit) ? " · line fully used" : ""}`);
    else if (lineLive) {
      setStep(6, t < Number(line.maturity) ? "active" : "locked", t < Number(line.maturity) ? "" : "Line matured before a draw.");
      if (!$("try-draw").dataset.touched) $("try-draw").value = (BigInt(line.limit) / U).toString();
    } else setStep(6, "locked");

    // Step 7: repay
    let adv = null;
    if (m.advance) { try { adv = await read(dep.contracts.afterhours, "advance", [U64(m.advance)]); } catch (e) {} }
    // A unit enum variant comes back as ["Active"].
    const st = adv ? (Array.isArray(adv.status) ? adv.status[0] : String(adv.status)) : null;
    if (adv && st === "Repaid") setStep(7, "done", "Repaid. Every pledged share is back in your wallet.");
    else if (adv && st === "Active") {
      const late = t >= Number(adv.maturity);
      setStep(7, "active", late ? '<span class="warn">Past the deadline.</span> Repay now: until someone triggers the redemption, repaying still closes the loan and returns every share.' : `Repay before ${AH.utc(adv.maturity).slice(11)} to keep every share`);
      try { $("try-owed").textContent = units(await read(dep.contracts.afterhours, "owed", [U64(m.advance)]), 4) + " TUSDC"; } catch (e) {}
    } else setStep(7, "locked", adv ? `Advance is ${st}` : "");

    // Step 8: withdraw after the cutoff
    if (m.withdrawn && myUnits === 0n) setStep(8, "done", "Withdrawn with fees.");
    else if (m.window && myUnits > 0n) {
      const left = m.window - t;
      let open = 0;
      try { open = Number((await read(dep.contracts.afterhours, "window", [U64(m.window)])).open); } catch (e) {}
      if (left > 0) setStep(8, "locked", `Opens after the cutoff, in ${Math.floor(left / 60)} min ${left % 60} s, once every loan in the window is closed.`);
      else if (open > 0) setStep(8, "locked", `The cutoff has passed, but ${open === 1 ? "a loan in this window is" : open + " loans in this window are"} still open${adv && st === "Active" ? " (yours: repay it in step 7)" : ""}. Lenders can withdraw once it closes.`);
      else setStep(8, "active");
    } else setStep(8, "locked");

    if (gone()) return;
    // A finished round (or one whose window has passed): offer a fresh start.
    const finished = (m.withdrawn && myUnits === 0n) || (m.window && t >= m.window && (!adv || st !== "Active") && myUnits === 0n);
    $("try-again").hidden = !finished;
    renderWindow(m, line, adv, st);

    again();
  }

  async function init() {
    if (!$("try")) return;
    dep = await AH.data("testnet");
    server = new (S().rpc.Server)(RPC);
    try { cfg = await read(dep.contracts.afterhours, "config"); } catch (e) {
      msg(1, "Couldn't reach Soroban testnet RPC. Reload in a moment.", "bad");
      return;
    }
    $("try-connect").onclick = connect;
    $("try-guest").onclick = withoutWallet;
    // This link is redrawn on every refresh, so listen on the step itself.
    $("ts-1").addEventListener("click", (e) => { if (e.target.closest("[data-guest]")) withoutWallet(); });
    $("try-guest-leave").onclick = leaveGuest;
    $("try-fund").onclick = friendbot;
    $("try-assets").onclick = async () => getAssets();
    $("try-lend-btn").onclick = lend;
    $("try-open").onclick = async () => openLine(await balances());
    $("try-draw-btn").onclick = draw;
    $("try-repay").onclick = repay;
    $("try-withdraw").onclick = withdraw;
    ["try-limit", "try-draw"].forEach((id) => $(id).addEventListener("input", () => { $(id).dataset.touched = "1"; }));
    $("try-again-btn").onclick = () => { forget(); refresh(); };
    $("try-reset").onclick = () => { forget(); refresh(); };
    // A reload in the same tab keeps the throwaway key.
    loadGuest();
    if (guest) { addr = guest.publicKey(); paintGuest(); return refresh(); }
    // Reconnect silently if this site was already allowed in Freighter.
    try {
      const f = window.freighterApi;
      if (!window.__AH_TEST_WALLET__ && f) {
        const ok = await withTimeout(f.isAllowed(), 3000, "x");
        if (ok && ok.isAllowed) {
          const a = await withTimeout(f.getAddress(), 3000, "x");
          // They may have pressed a button while the wallet was still answering.
          if (a && a.address && !guest && !addr) addr = a.address;
        }
      }
    } catch (e) {}
    if (!guest) refresh();
  }

  window.AHTry = { init };
  document.addEventListener("DOMContentLoaded", init);
})();
