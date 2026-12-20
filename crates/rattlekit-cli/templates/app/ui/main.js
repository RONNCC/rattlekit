document.getElementById("greet").addEventListener("click", async () => {
  const name = document.getElementById("name").value;
  const result = await window.rattlekit.invoke("greet", { name });
  document.getElementById("result").textContent = JSON.stringify(result);
});
