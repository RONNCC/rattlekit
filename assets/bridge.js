// The bridge between the webview and the Rust host.
// The host injects this file as an initialization script and answers
// messages with window.__RATTLER__.resolve(id, ok, payload).
(function () {
  var pending = new Map();
  var listeners = new Map();

  function newId() {
    // Numeric id, matching the host's {id: u32, command, payload} envelope.
    return crypto.getRandomValues(new Uint32Array(1))[0];
  }

  window.__RATTLER__ = {
    resolve: function (id, ok, payload) {
      var entry = pending.get(id);
      if (!entry) return;
      pending.delete(id);
      if (ok) entry.resolve(payload);
      else entry.reject(payload);
    },
    emit: function (name, payload) {
      var subs = listeners.get(name);
      if (subs) subs.forEach(function (cb) { cb(payload); });
    }
  };

  window.rattler = {
    invoke: function (command, payload) {
      return new Promise(function (resolve, reject) {
        var id = newId();
        pending.set(id, { resolve: resolve, reject: reject });
        window.ipc.postMessage(JSON.stringify({
          id: id,
          command: command,
          payload: payload === undefined ? null : payload
        }));
      });
    },
    listen: function (name, cb) {
      var subs = listeners.get(name) || new Set();
      subs.add(cb);
      listeners.set(name, subs);
      return function () { subs.delete(cb); };
    }
  };
})();
