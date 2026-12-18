/* Shared helpers for the Afterhours pages: theme, data files, RPC reads. */
(function () {
  const script = document.currentScript || document.querySelector('script[src$="common.js"]');
  const BASE = script ? script.src.replace(/assets\/common\.js.*$/, "") : "./";
  const RPC = "https://soroban-testnet.stellar.org";
  const HORIZON = "https://horizon.stellar.org";
  const UNIT = 10000000n;

  // ---- theme ----
  function applyMark() {
    const dark = document.documentElement.dataset.theme === "dark";
    document.querySelectorAll("img[data-mark]").forEach((img) => {
      img.src = BASE + (dark ? "assets/wordmark-dark.svg" : "assets/wordmark-light.svg");
    });
  }
  function toggleTheme() {
    const next = document.documentElement.dataset.theme === "dark" ? "light" : "dark";
    document.documentElement.dataset.theme = next;
    try { localStorage.setItem("ah-theme", next); } catch (e) {}
    applyMark();
  }
  document.addEventListener("DOMContentLoaded", () => {
    applyMark();
    const b = document.getElementById("theme");
    if (b) b.addEventListener("click", toggleTheme);
  });

  // ---- formatting ----
  function units(v, dp = 2) {
    // 7-decimal integer (string, number or bigint) -> "1,234.56"
    const n = typeof v === "bigint" ? v : BigInt(String(v).split(".")[0]);
    const neg = n < 0n; const a = neg ? -n : n;
    const whole = a / UNIT; const frac = a % UNIT;
    let s = whole.toLocaleString("en-US");
    if (dp > 0) s += "." + frac.toString().padStart(7, "0").slice(0, dp);
    return (neg ? "-" : "") + s;
  }
  const num = (n, dp = 0) => Number(n).toLocaleString("en-US", { minimumFractionDigits: dp, maximumFractionDigits: dp });
  const short = (s, a = 6, b = 4) => (s && s.length > a + b + 1 ? s.slice(0, a) + "…" + s.slice(-b) : s);
  const utc = (t) => new Date(Number(t) * 1000).toISOString().replace("T", " ").slice(0, 16) + " UTC";
  const ago = (t) => {
    const s = Math.max(0, Math.round(Date.now() / 1000 - Number(t)));
    return s < 90 ? s + " s ago" : s < 5400 ? Math.round(s / 60) + " min ago" : Math.round(s / 3600) + " h ago";
  };

  // ---- data ----
  const cache = {};
  async function data(name) {
    if (!cache[name]) {
      cache[name] = fetch(BASE + "data/" + name + ".json", { cache: "no-cache" }).then((r) => {
        if (!r.ok) throw new Error(name + ": " + r.status);
        return r.json();
      });
    }
    return cache[name];
  }
  async function horizon(path) {
    const r = await fetch(HORIZON + path);
    if (!r.ok) throw new Error("horizon " + r.status);
    return r.json();
  }

  // ---- Soroban RPC simulation (read-only, no wallet, no fee) ----
  let server;
  async function simulate(contractId, fn, args = []) {
    const S = window.StellarSdk;
    if (!S) throw new Error("Stellar SDK not loaded");
    server = server || new S.rpc.Server(RPC);
    const dep = await data("testnet");
    const source = dep.accounts.operator.address;
    const account = await server.getAccount(source);
    const tx = new S.TransactionBuilder(account, { fee: "100", networkPassphrase: S.Networks.TESTNET })
      .addOperation(new S.Contract(contractId).call(fn, ...args))
      .setTimeout(30)
      .build();
    const sim = await server.simulateTransaction(tx);
    if (S.rpc.Api.isSimulationError(sim)) throw new Error(sim.error);
    return S.scValToNative(sim.result.retval);
  }
  const u64 = (v) => window.StellarSdk.nativeToScVal(BigInt(v), { type: "u64" });

  window.AH = { BASE, data, horizon, simulate, u64, units, num, short, utc, ago };
})();
