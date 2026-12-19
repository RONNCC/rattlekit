// Behavioral tests for bridge.js, run with Node's built-in test runner:
//   node --test assets/
// bridge.js is an initialization script, so each test loads it fresh into a
// minimal fake window and drives it the way the host does.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = readFileSync(new URL("./bridge.js", import.meta.url), "utf8");

function load({ label, captureTimers } = {}) {
  const sent = [];
  const scheduled = [];
  const window = {
    ipc: { postMessage: (message) => sent.push(JSON.parse(message)) },
    __RATTLER_WINDOW__: label === undefined ? undefined : { label },
  };
  const setTimeout = captureTimers
    ? (fn) => scheduled.push(fn)
    : (fn, ms) => globalThis.setTimeout(fn, ms);
  new Function("window", "crypto", "setTimeout", source)(window, globalThis.crypto, setTimeout);
  return { window, rattler: window.rattler, host: window.__RATTLER__, sent, scheduled };
}

test("invoke posts the envelope and resolves on the host reply", async () => {
  const { rattler, host, sent } = load();
  const reply = rattler.invoke("greet", { name: "Ada" });
  assert.equal(sent.length, 1);
  assert.deepEqual(sent[0], { id: sent[0].id, command: "greet", payload: { name: "Ada" } });
  host.resolve(sent[0].id, true, { hello: "Ada" });
  assert.deepEqual(await reply, { hello: "Ada" });
});

test("an undefined payload is sent as null", async () => {
  const { rattler, host, sent } = load();
  const reply = rattler.invoke("ping");
  assert.equal(sent[0].payload, null);
  host.resolve(sent[0].id, true, null);
  await reply;
});

test("a failed reply rejects the promise", async () => {
  const { rattler, host, sent } = load();
  const reply = rattler.invoke("boom", null);
  host.resolve(sent[0].id, false, { error: "nope", code: "app" });
  await assert.rejects(reply, (error) => error.code === "app");
});

test("a reply for an unknown id is ignored", async () => {
  const { rattler, host, sent } = load();
  const reply = rattler.invoke("greet", null);
  host.resolve(sent[0].id + 1000, true, "wrong");
  host.resolve(sent[0].id, true, "right");
  assert.equal(await reply, "right");
});

test("invoke times out and rejects with code timeout", async () => {
  const { rattler, host, sent } = load();
  const reply = rattler.invoke("slow", null, { timeoutMs: 20 });
  await assert.rejects(reply, (error) => error.code === "timeout" && error.command === "slow");
  // A late reply after the timeout finds no pending entry and is dropped.
  host.resolve(sent[0].id, true, "late");
});

test("timeoutMs 0 disables the timeout", async () => {
  const { rattler, host, sent } = load();
  const reply = rattler.invoke("slow", null, { timeoutMs: 0 });
  await new Promise((resolve) => setTimeout(resolve, 40));
  host.resolve(sent[0].id, true, "eventually");
  assert.equal(await reply, "eventually");
});

test("an unserializable payload rejects without posting", async () => {
  const { rattler, sent } = load();
  const circular = {};
  circular.self = circular;
  await assert.rejects(rattler.invoke("bad", circular), (error) => error.code === "bad payload");
  assert.equal(sent.length, 0);
});

test("ids are not reused while pending", async () => {
  const { rattler, host, sent } = load();
  const first = rattler.invoke("a", null);
  const second = rattler.invoke("b", null);
  assert.notEqual(sent[0].id, sent[1].id);
  host.resolve(sent[0].id, true, null);
  host.resolve(sent[1].id, true, null);
  await Promise.all([first, second]);
});

test("listen delivers events and the returned function unsubscribes", () => {
  const { rattler, host } = load();
  const seen = [];
  const off = rattler.listen("tick", (payload) => seen.push(payload));
  host.emit("tick", 1);
  off();
  host.emit("tick", 2);
  assert.deepEqual(seen, [1]);
});

test("a throwing listener does not stop the others", () => {
  const { rattler, host, scheduled } = load({ captureTimers: true });
  const seen = [];
  rattler.listen("tick", () => { throw new Error("boom"); });
  rattler.listen("tick", (payload) => seen.push(payload));
  host.emit("tick", 7);
  assert.deepEqual(seen, [7]);
  // The throw is deferred, not swallowed: one rethrow was scheduled.
  assert.equal(scheduled.length, 1);
  assert.throws(() => scheduled[0](), /boom/);
});

test("windowLabel comes from the injected script, or null without it", () => {
  assert.equal(load({ label: "settings" }).rattler.windowLabel, "settings");
  assert.equal(load().rattler.windowLabel, null);
});
