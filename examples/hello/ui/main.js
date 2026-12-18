const output = document.getElementById("output");
const events = document.getElementById("events");

document.getElementById("greet").addEventListener("click", () => {
  window.rattler
    .invoke("greet", { name: "world" })
    .then((reply) => {
      output.textContent = reply && reply.error ? `error: ${reply.error}` : reply.message;
    })
    .catch((err) => {
      output.textContent = `error: ${err}`;
    });
});

window.rattler.listen("tick", (payload) => {
  const line = document.createElement("p");
  line.textContent = `tick ${JSON.stringify(payload)}`;
  events.append(line);
});
