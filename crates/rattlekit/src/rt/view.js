// Draws the screen a Rattle app renders with rattlekit::rt::View, and sends
// each user action back as a command. The HTML arrives already escaped.
(() => {
  "use strict";
  const root = document.getElementById("rk-root");
  if (!root) return;

  let revision = -1;
  let shortcuts = {};
  // Field name -> the render from which its rendered value wins over typing.
  let resets = {};

  const isField = (node) => node.matches("input, textarea, select");
  const fieldValue = (node) => (node.type === "checkbox" ? node.checked : node.value);

  // ---- drawing ----

  const sameKind = (a, b) =>
    a.nodeType === b.nodeType &&
    a.nodeName === b.nodeName &&
    (a.nodeType !== 1 ||
      (a.getAttribute("data-key") === b.getAttribute("data-key") &&
        a.getAttribute("name") === b.getAttribute("name") &&
        a.getAttribute("type") === b.getAttribute("type")));

  // What the app last asked a field to hold, kept apart from what is typed.
  function declared(node) {
    if (node.type === "checkbox") return node.hasAttribute("checked");
    if (node.tagName === "TEXTAREA") return node.textContent;
    if (node.tagName === "SELECT") {
      const chosen = node.querySelector("option[selected]") || node.querySelector("option");
      return chosen ? chosen.getAttribute("value") : "";
    }
    return node.getAttribute("value") ?? "";
  }

  function write(node, value) {
    if (node.type === "checkbox") node.checked = value;
    else if (node.value !== value) node.value = value;
  }

  // Changes `old` into `next` in place, so focus, the caret, scrolling and
  // half-typed text survive a render.
  function patch(old, next, previous) {
    if (old.nodeType !== 1) {
      if (old.nodeValue !== next.nodeValue) old.nodeValue = next.nodeValue;
      return;
    }
    const field = isField(old);
    const before = field ? declared(old) : null;
    for (const { name } of [...old.attributes]) {
      if (!next.hasAttribute(name)) old.removeAttribute(name);
    }
    for (const { name, value } of next.attributes) {
      if (old.getAttribute(name) !== value) old.setAttribute(name, value);
    }
    children(old, next, previous);
    applyColumns(old);
    if (!field) return;
    const after = declared(old);
    // A control that sends on change shows the app's state, so a change the
    // app turned down is undone. Text stays as typed until the app changes
    // or resets it.
    const committed =
      old.hasAttribute("data-change") && (old.type === "checkbox" || old.type === "range" || old.tagName === "SELECT");
    if (committed || before !== after || resets[old.getAttribute("name")] > previous) {
      write(old, after);
    }
  }

  function children(old, next, previous) {
    const wanted = [...next.childNodes];
    wanted.forEach((node, index) => {
      let current = old.childNodes[index];
      if (current && !sameKind(current, node)) {
        // A keyed node further on is moved here rather than rebuilt.
        const later = [...old.childNodes].slice(index + 1).find((other) => sameKind(other, node));
        if (later && node.nodeType === 1 && node.hasAttribute("data-key")) {
          current = old.insertBefore(later, current);
        }
      }
      if (!current) old.appendChild(create(node));
      else if (sameKind(current, node)) patch(current, node, previous);
      else old.replaceChild(create(node), current);
    });
    while (old.childNodes.length > wanted.length) old.lastChild.remove();
  }

  function create(node) {
    const copy = document.importNode(node, true);
    if (copy.nodeType === 1) {
      applyColumns(copy);
      copy.querySelectorAll("[data-cols]").forEach(applyColumns);
    }
    return copy;
  }

  // Set from script because the CSP keeps widgets free of style attributes.
  function applyColumns(node) {
    const columns = node.getAttribute?.("data-cols");
    if (columns) node.style.setProperty("--rk-cols", columns);
  }

  function apply(doc) {
    if (!doc || doc.revision <= revision) return;
    const previous = revision;
    revision = doc.revision;
    shortcuts = doc.shortcuts || {};
    resets = doc.resets || {};
    // Boxes that stay at their end: where each was before the change.
    const before = new Map();
    root.querySelectorAll("[data-follow]").forEach((node) => {
      const atEnd = node.scrollHeight - node.scrollTop - node.clientHeight < 40;
      before.set(node, { mark: node.getAttribute("data-follow"), atEnd });
    });
    const focused = new Map();
    root.querySelectorAll("[data-focus]").forEach((node) => focused.set(node, node.getAttribute("data-focus")));
    const template = document.createElement("template");
    template.innerHTML = doc.html;
    children(root, template.content, previous);
    root.querySelectorAll("[data-follow]").forEach((node) => {
      const was = before.get(node);
      if (!was || was.atEnd || was.mark !== node.getAttribute("data-follow")) {
        node.scrollTop = node.scrollHeight;
      }
    });
    root.querySelectorAll("[data-focus]").forEach((node) => {
      if (focused.get(node) !== node.getAttribute("data-focus")) node.focus();
    });
  }

  // ---- actions ----

  function send(action, source) {
    const fields = {};
    root.querySelectorAll("input[name], textarea[name], select[name]").forEach((node) => {
      fields[node.getAttribute("name")] = fieldValue(node);
    });
    // A checkbox's value is set on the label that wraps it.
    const holder = source?.type === "checkbox" ? (source.closest("label.rk-check") ?? source) : source;
    const value =
      holder?.getAttribute("data-value") ??
      (source && isField(source) ? String(fieldValue(source)) : "");
    window.rattlekit
      .invoke("rk_action", { action, value, fields })
      .catch((error) => console.error("rattlekit:", action, error));
  }

  root.addEventListener("click", (event) => {
    const target = event.target.closest("[data-click]");
    if (target && !target.disabled) send(target.getAttribute("data-click"), target);
  });
  root.addEventListener("change", (event) => {
    const action = event.target.getAttribute("data-change");
    if (action) send(action, event.target);
  });
  root.addEventListener("keydown", (event) => {
    if (event.key !== "Enter" || event.isComposing) return;
    // Shift+Enter is how a textarea gets a new line.
    if (event.shiftKey && event.target.tagName === "TEXTAREA") return;
    const action = event.target.getAttribute("data-enter");
    if (!action) return;
    event.preventDefault();
    send(action, event.target);
  });

  document.addEventListener("keydown", (event) => {
    const key = event.key === " " ? "space" : event.key.toLowerCase();
    const combo = [
      event.ctrlKey || event.metaKey ? "ctrl" : null,
      event.altKey ? "alt" : null,
      event.shiftKey ? "shift" : null,
      key,
    ]
      .filter(Boolean)
      .join("+");
    const action = shortcuts[combo];
    if (!action) return;
    event.preventDefault();
    send(action, null);
  });

  // ---- events ----

  window.rattlekit.listen("rk:view", apply);
  window.rattlekit.listen("rk:toast", ({ message }) => {
    document.querySelector(".rk-toast")?.remove();
    const toast = document.createElement("div");
    toast.className = "rk-toast";
    toast.setAttribute("role", "status");
    toast.textContent = message;
    document.body.appendChild(toast);
    setTimeout(() => toast.remove(), 3000);
  });
  window.rattlekit.invoke("rk_view").then(apply);
})();
