document.getElementById("ping").addEventListener("click", () => {
  window.rattlekit
    .invoke("ping", { at: Date.now() })
    .then((reply) => {
      document.getElementById("output").textContent = JSON.stringify(reply);
    })
    .catch((err) => {
      document.getElementById("output").textContent = `error: ${err}`;
    });
});
