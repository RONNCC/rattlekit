// The bridge between the webview and the Rust host.
// The host injects this file as an initialization script and answers
// messages with window.__RATTLER__.resolve(id, ok, payload).
(function () {
  var pending = new Map();
  var listeners = new Map();
  // Monotonic from a random start, so ids do not repeat across page loads.
  var nextId = crypto.getRandomValues(new Uint32Array(1))[0];

  function newId() {
    // Numeric id, matching the host's {id: u32, command, payload} envelope.
    // A counter never reuses a live id (a random one could overwrite a
    // pending entry and hang its promise); skipping pending covers wrap.
    do {
      nextId = (nextId + 1) >>> 0;
    } while (pending.has(nextId));
    return nextId;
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
      if (subs) subs.forEach(function (cb) {
        try {
          cb(payload);
        } catch (e) {
          // Rethrow asynchronously so one listener's throw does not abort the rest.
          setTimeout(function () { throw e; }, 0);
        }
      });
    }
  };

  // The host injects a script before this one setting the window's label;
  // it is null when that script is absent (for example an older host).
  var windowLabel =
    (window.__RATTLER_WINDOW__ && window.__RATTLER_WINDOW__.label) || null;

  window.rattler = {
    windowLabel: windowLabel,
    invoke: function (command, payload, options) {
      var timeoutMs = options && options.timeoutMs !== undefined ? options.timeoutMs : 30000;
      return new Promise(function (resolve, reject) {
        var id = newId();
        var timer = null;
        // Clear the timer and the pending entry on either outcome.
        function settle(fn, value) {
          if (timer !== null) clearTimeout(timer);
          pending.delete(id);
          fn(value);
        }
        pending.set(id, {
          resolve: function (value) { settle(resolve, value); },
          reject: function (error) { settle(reject, error); }
        });
        if (timeoutMs > 0) {
          timer = setTimeout(function () {
            if (!pending.has(id)) return;
            settle(reject, { error: "invoke timed out", code: "timeout", command: command });
          }, timeoutMs);
        }
        var message;
        try {
          message = JSON.stringify({
            id: id,
            command: command,
            payload: payload === undefined ? null : payload
          });
        } catch (e) {
          // A circular value or BigInt: settle now, or the entry and its
          // timer would stay pending until the timeout.
          settle(reject, { error: "payload is not serializable", code: "bad payload", command: command });
          return;
        }
        window.ipc.postMessage(message);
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
