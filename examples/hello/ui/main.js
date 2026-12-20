const output = document.getElementById("output");
const events = document.getElementById("events");

document.getElementById("greet").addEventListener("click", () => {
  window.rattlekit
    .invoke("greet", { name: "world" })
    .then((reply) => {
      output.textContent = reply.message;
    })
    .catch((error) => {
      // The bridge rejects with the host's error payload:
      // {error: message} or {error, code, data} for app errors.
      output.textContent = `error: ${error.error || error}`;
    });
});

window.rattlekit.listen("tick", (payload) => {
  const line = document.createElement("p");
  line.textContent = `tick ${JSON.stringify(payload)}`;
  events.append(line);
});
