// Instrument demo frontend: every value on screen comes from a real command.
const $ = (id) => document.getElementById(id);

async function call(command, payload) {
  try {
    return await window.rattler.invoke(command, payload);
  } catch (error) {
    return { error: error && error.error ? error.error : String(error) };
  }
}

function fill(id, value) {
  $(id).textContent = value;
}

async function loadHost() {
  const info = await call("system_info");
  if (info.error) return fill("host", info.error);
  fill("host", `${info.os} · ${info.arch}`);
  fill("machine", info.host);
  fill("cpus", info.cpus);
  const ua = navigator.userAgent;
  fill("webview", ua.includes("AppleWebKit") ? "webkit" : ua.includes("Chrome") ? "chromium" : "unknown");
}

let uptimeTimer;
async function tickUptime() {
  const up = await call("uptime");
  const el = $("uptime");
  if (up.error) {
    el.textContent = "—";
    return;
  }
  el.textContent = up.seconds;
  el.classList.add("bump");
  setTimeout(() => el.classList.remove("bump"), 120);
}

$("greet-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const reply = await call("greet", { name: $("name").value });
  const out = $("reply");
  out.classList.toggle("error", Boolean(reply.error));
  out.textContent = reply.error ? reply.error : `“${reply.message}”`;
});

let count = 0;
window.rattler.listen("tick", (payload) => {
  const line = document.createElement("li");
  const at = new Date().toLocaleTimeString([], { hour12: false });
  line.textContent = `tick ${payload.n} · ${at}`;
  line.className = "new";
  const list = $("events");
  list.prepend(line);
  while (list.children.length > 50) list.lastChild.remove();
  fill("count", ++count);
});

loadHost();
tickUptime();
uptimeTimer = setInterval(tickUptime, 1000);
window.addEventListener("beforeunload", () => clearInterval(uptimeTimer));
