// The same page in all three apps; only the call into the host differs.
const greet = (args) =>
  window.rattlekit ? window.rattlekit.invoke("greet", args)
  : window.__TAURI__ ? window.__TAURI__.core.invoke("greet", args)
  : window.bench.greet(args);

greet({ name: "world" }).then((reply) => {
  document.getElementById("output").textContent = reply;
});
