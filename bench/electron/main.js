const path = require("node:path");
const { app, BrowserWindow, ipcMain } = require("electron");

ipcMain.handle("greet", (_event, { name }) => {
  // measure.py waits for this line: the page has loaded and IPC works.
  console.error(`BENCH_GREET ${name}`);
  return `Hello, ${name}!`;
});

app.whenReady().then(() => {
  const win = new BrowserWindow({
    width: 800,
    height: 600,
    title: "bench",
    webPreferences: { preload: path.join(__dirname, "preload.js") },
  });
  win.loadFile(path.join(__dirname, "ui", "index.html"));
});

app.on("window-all-closed", () => app.quit());
