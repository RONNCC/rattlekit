const { contextBridge, ipcRenderer } = require("electron");

contextBridge.exposeInMainWorld("bench", {
  greet: (args) => ipcRenderer.invoke("greet", args),
});
