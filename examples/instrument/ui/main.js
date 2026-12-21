// Instrument demo frontend: every value on screen comes from a real command.
const $ = (id) => document.getElementById(id);

const ERROR = "backend unreachable";

async function call(command, payload) {
  try {
    return await window.rattlekit.invoke(command, payload);
  } catch (error) {
    return { error: error && error.error ? error.error : String(error) };
  }
}

function fill(id, value) {
  $(id).textContent = value;
}

function webviewName() {
  const ua = navigator.userAgent;
  const chromium = ua.match(/(Edg|Chrome)\/([\d.]+)/);
  if (chromium) return `chromium ${chromium[2]}`;
  const webkit = ua.match(/AppleWebKit\/([\d.]+)/);
  if (webkit) {
    const version = ua.match(/Version\/([\d.]+)/);
    return `webkit ${version ? version[1] : webkit[1]}`;
  }
  return "unknown";
}

async function init() {
  try {
    if (!window.rattlekit) return showNotice();
    const info = await call("system_info");
    if (info.error) return showNotice();
    fill("host", `${info.os} · ${info.arch}`);
    fill("machine", info.host);
    fill("cpus", info.cpus);
    fill("webview", webviewName());
    startUptime();
    startFeed();
  } catch {
    showNotice();
  }
}

function showNotice() {
  const notice = $("notice");
  notice.textContent = ERROR;
  notice.hidden = false;
  for (const id of ["host", "machine", "cpus", "webview"]) fill(id, ERROR);
}

// Uptime: one fetch, then render locally from performance.now().
let base = null;
let inFlight = false;
let errors = 0;
let resyncTimer;
let stale = false;

function format(seconds) {
  const s = Math.max(0, Math.floor(seconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = String(s % 60).padStart(2, "0");
  return h
    ? `${h}:${String(m).padStart(2, "0")}:${sec}`
    : `${m}:${sec}`;
}

function renderNumeral(seconds) {
  const el = $("uptime");
  el.replaceChildren();
  for (const ch of format(seconds)) {
    const cell = document.createElement("i");
    if (ch === ":") cell.className = "colon";
    cell.textContent = ch;
    el.append(cell);
  }
  el.classList.toggle("stale", stale);
  $("scale").style.setProperty("--s", Math.floor(seconds) % 60);
}

async function resync() {
  if (inFlight) return;
  inFlight = true;
  const up = await call("uptime");
  inFlight = false;
  if (up.error) {
    errors += 1;
    if (errors >= 3 && !stale) {
      stale = true;
      clearInterval(resyncTimer);
      $("uptime").classList.add("stale");
    }
    return;
  }
  errors = 0;
  base = up.seconds * 1000 - performance.now();
  if (!resyncTimer || stale) {
    stale = false;
    clearInterval(resyncTimer);
    resyncTimer = setInterval(resync, 30_000);
  }
}

function startUptime() {
  resync();
  setInterval(() => {
    if (base === null || stale) return;
    renderNumeral((performance.now() + base) / 1000);
  }, 1000);
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") resync();
  });
}

// Event feed.
const tickAt = new Intl.DateTimeFormat(undefined, { hourCycle: "h23" });
let count = 0;

function startFeed() {
  window.rattlekit.listen("tick", (payload) => {
    const line = document.createElement("li");
    const at = tickAt.format(new Date());
    line.textContent = `tick ${payload.n} · ${at}`;
    line.className = "new";
    const list = $("events");
    $("empty")?.remove();
    const pinned = list.scrollTop > 0;
    const fromTop = list.scrollTop;
    list.prepend(line);
    if (pinned) list.scrollTop = fromTop + line.offsetHeight;
    while (list.children.length > 50) list.lastChild.remove();
    fill("count", `${++count} / 50`);
  });
}

$("greet-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const reply = await call("greet", { name: $("name").value });
  const out = $("reply");
  out.classList.toggle("error", Boolean(reply.error));
  out.textContent = reply.error ? reply.error : `“${reply.message}”`;
});

init();

$("list-dir").addEventListener("click", async () => {
  const dir = await call("read_dir", { path: "." });
  const out = $("dir");
  out.classList.toggle("error", Boolean(dir.error));
  out.textContent = dir.error ? dir.error : `${dir.path}: ${dir.entries.join(", ")}`;
});
