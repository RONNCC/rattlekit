// Chat demo frontend: conversations over the RattleKit IPC bridge.
// Commands: chat_new, chat_list, chat_history, chat_send, chat_delete.
// Events:  chat:chunk {id, text}, chat:done {id}.
const $ = (id) => document.getElementById(id);

const CHIPS = ["What does chat_send do?", "How does emit work?", "Explain invoke"];

const state = {
  activeId: null,
  conversations: [],
  streams: new Map(), // conversation id -> streamed reply text
  drafts: new Map(), // conversation id -> unsent draft
  loadingList: true,
  listFailed: false,
  loadSeq: 0,
  deleting: null,
};

const activeStreaming = () => state.activeId != null && state.streams.has(state.activeId);

async function call(command, payload) {
  try {
    return await window.rattlekit.invoke(command, payload);
  } catch (error) {
    return { error: error && error.error ? error.error : String(error) };
  }
}

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
}

function announce(text) {
  $("status").textContent = text;
}

function relativeTime(seconds) {
  const diff = Math.max(0, Math.round(Date.now() / 1000) - seconds);
  if (diff < 60) return "now";
  if (diff < 3600) return `${Math.floor(diff / 60)}m`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h`;
  return `${Math.floor(diff / 86400)}d`;
}

// Error row --------------------------------------------------------------

// The host string is kept in the title; the row shows a short echo of it.
function showError(text, detail) {
  const row = $("error");
  if (!text) return row?.remove();
  let node = row;
  if (!node) {
    node = el("p", "error-row");
    node.id = "error";
    node.setAttribute("role", "alert");
    $("composer").before(node);
  }
  const words = detail ? detail.split(/\s+/).filter(Boolean) : [];
  const echo = words.length > 12 ? `${words.slice(0, 12).join(" ")}…` : words.join(" ");
  const message = el("span", "error-text");
  message.append(el("strong", null, text));
  if (echo) message.append(" ", el("span", "error-detail", echo));
  if (detail) message.title = detail;
  const dismiss = el("button", "error-dismiss", "×");
  dismiss.type = "button";
  dismiss.setAttribute("aria-label", "Dismiss");
  dismiss.addEventListener("click", () => showError(null));
  node.replaceChildren(message, dismiss);
}

// Sidebar ----------------------------------------------------------------

function convButton(conv) {
  const open = el("button", "conv-open");
  open.type = "button";
  open.dataset.id = conv.id;
  open.setAttribute("aria-current", String(conv.id === state.activeId));
  open.title = conv.title;
  open.append(el("span", "conv-title", conv.title));
  open.append(el("span", "conv-time", relativeTime(conv.updated_at)));
  open.addEventListener("click", () => openConversation(conv.id));

  const del = el("button", "conv-del");
  del.type = "button";
  del.dataset.id = conv.id;
  del.setAttribute("aria-label", `Delete ${conv.title}`);
  del.innerHTML =
    '<svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18"/></svg>';
  del.addEventListener("click", () => removeConversation(conv.id, del));

  const li = el("li", "conv");
  li.dataset.id = conv.id;
  li.append(open, del);
  return li;
}

// Keyed diff: existing rows stay in place, so focus and a pending delete survive.
function renderSidebar() {
  const list = $("conversations");
  if (state.loadingList) {
    list.replaceChildren(el("li", "sidebar-note", "Loading…"));
  } else if (state.listFailed) {
    const retry = el("button", "sidebar-retry", "Retry");
    retry.type = "button";
    retry.addEventListener("click", () => {
      state.loadingList = true;
      renderSidebar();
      refreshList();
    });
    const note = el("li", "sidebar-note", "Couldn't load conversations.");
    note.append(retry);
    list.replaceChildren(note);
  } else if (!state.conversations.length) {
    list.replaceChildren(el("li", "sidebar-note", "No conversations yet."));
  } else {
    // Drop placeholders (Loading…, empty or error notes) left by an earlier render.
    for (const child of [...list.children]) {
      if (!child.classList.contains("conv")) child.remove();
    }
    const existing = new Map();
    for (const child of list.children) {
      if (child.classList.contains("conv") && child.dataset.id) existing.set(child.dataset.id, child);
    }
    state.conversations.forEach((conv, index) => {
      const key = String(conv.id);
      const row = existing.get(key) || convButton(conv);
      existing.delete(key);
      const open = row.querySelector(".conv-open");
      open.setAttribute("aria-current", String(conv.id === state.activeId));
      open.title = conv.title;
      open.querySelector(".conv-title").textContent = conv.title;
      open.querySelector(".conv-time").textContent = relativeTime(conv.updated_at);
      if (list.children[index] !== row) list.insertBefore(row, list.children[index] || null);
    });
    for (const stale of existing.values()) stale.remove();
  }
  syncChrome();
}

async function refreshList() {
  const result = await call("chat_list");
  state.loadingList = false;
  if (!Array.isArray(result)) {
    state.listFailed = true;
    renderSidebar();
    showError("Couldn't load conversations.", result.error);
    return;
  }
  state.listFailed = false;
  state.conversations = result;
  renderSidebar();
}

// Transcript -------------------------------------------------------------

// The host wraps literal text in `backticks`; render those runs as <code>.
function inlineText(parent, text) {
  text.split("`").forEach((part, index) => {
    if (!part) return;
    if (index % 2 === 0) parent.append(part);
    else {
      const code = document.createElement("code");
      code.textContent = part;
      parent.append(code);
    }
  });
}

function messageNode(role, text, { mark = false, streaming = false, id = null } = {}) {
  const row = el("article", `msg ${role}`);
  row.setAttribute("aria-label", role === "user" ? "You" : "Assistant");
  if (role === "assistant" && mark) {
    const dot = el("span", "msg-mark");
    dot.setAttribute("aria-hidden", "true");
    row.append(dot);
  }
  const bubble = el("div", "bubble");
  inlineText(bubble, text);
  row.append(bubble);
  if (streaming) {
    row.classList.add("streaming");
    row.setAttribute("aria-busy", "true");
    row.dataset.id = String(id);
  }
  return row;
}

function chipsNode() {
  const wrap = el("div", "chips");
  for (const prompt of CHIPS) {
    const chip = el("button", "chip", prompt);
    chip.type = "button";
    chip.addEventListener("click", () => send(prompt));
    wrap.append(chip);
  }
  return wrap;
}

function renderTranscript(history) {
  const box = $("transcript");
  box.replaceChildren();
  let last = null;
  for (const message of history.messages) {
    box.append(messageNode(message.role, message.text, {
      mark: message.role === "assistant" && last !== "assistant",
    }));
    last = message.role;
  }
  const awaiting = history.messages.at(-1)?.role === "user" && state.streams.has(history.id);
  if (awaiting) {
    box.append(
      messageNode("assistant", state.streams.get(history.id), { streaming: true, id: history.id }),
    );
  }
  if (!history.messages.some((m) => m.role === "user")) {
    if (!history.messages.length) {
      const empty = el("div", "empty");
      empty.id = "empty";
      empty.append(el("p", "empty-title", "Ask the demo responder"));
      empty.append(el("p", "empty-sub", "Canned answers, streamed word by word. Not a model."));
      empty.append(chipsNode());
      box.append(empty);
    } else {
      box.append(chipsNode());
    }
  }
  syncChrome();
  scrollToEnd(true);
}

function nearBottom() {
  const box = $("transcript");
  return box.scrollHeight - box.scrollTop - box.clientHeight < 80;
}

function scrollToEnd(force = false) {
  const box = $("transcript");
  if (!force && !nearBottom()) {
    $("jump").hidden = false;
    return;
  }
  box.scrollTop = box.scrollHeight;
  $("jump").hidden = true;
}

function syncChrome() {
  const conv = state.conversations.find((c) => c.id === state.activeId);
  $("title").textContent = conv ? conv.title : "Chat";
  syncSend();
}

function clearError() {
  showError(null);
}

async function openConversation(id) {
  if (id === state.activeId) return;
  const input = $("input");
  if (state.activeId != null && input.value.trim()) state.drafts.set(state.activeId, input.value);
  state.activeId = id;
  state.deleting = null;
  clearError();
  input.value = state.drafts.get(id) || "";
  autosize();
  renderSidebar();
  const seq = ++state.loadSeq;
  const history = await call("chat_history", { id });
  if (seq !== state.loadSeq || id !== state.activeId) return;
  if (history.error) {
    showError(history.error);
    return;
  }
  renderTranscript(history);
  syncChrome();
  announce(`Opened ${history.title}`);
  input.focus();
}

// Actions ----------------------------------------------------------------

async function newChat() {
  if (activeStreaming()) return;
  clearError();
  const created = await call("chat_new");
  if (created.error) return showError(created.error);
  await refreshList();
  await openConversation(created.id);
  if (state.activeId === created.id) $("input").focus();
}

async function removeConversation(id, button) {
  if (state.deleting !== id) {
    state.deleting = id;
    button.classList.add("confirming");
    button.setAttribute("aria-label", "Delete?");
    setTimeout(() => {
      if (state.deleting !== id) return;
      state.deleting = null;
      button.classList.remove("confirming");
      button.setAttribute("aria-label", `Delete ${button.closest(".conv")?.querySelector(".conv-title")?.textContent || "conversation"}`);
    }, 3000);
    return;
  }
  state.deleting = null;
  const result = await call("chat_delete", { id });
  if (result.error) return showError(result.error);
  state.streams.delete(id);
  state.drafts.delete(id);
  const wasActive = id === state.activeId;
  const index = state.conversations.findIndex((c) => c.id === id);
  await refreshList();
  if (wasActive) {
    if (state.conversations[0]) await openConversation(state.conversations[0].id);
    else {
      state.activeId = null;
      $("transcript").replaceChildren();
      announce("No conversation open");
    }
  }
  syncChrome();
  const next = state.conversations[Math.min(index, state.conversations.length - 1)];
  const nextOpen = next && $("conversations").querySelector(`.conv-open[data-id="${next.id}"]`);
  (nextOpen || $("input")).focus();
}

function moveToFront(id) {
  const index = state.conversations.findIndex((c) => c.id === id);
  if (index > 0) state.conversations.unshift(state.conversations.splice(index, 1)[0]);
}

async function send(text) {
  const input = $("input");
  const message = (text ?? input.value).trim();
  if (!message || activeStreaming()) return;
  if (state.activeId == null) await newChat();
  if (state.activeId == null) return;
  clearError();

  const id = state.activeId;
  moveToFront(id);
  renderSidebar();
  const conv = state.conversations.find((c) => c.id === id);
  if (conv) $("title").textContent = conv.title;

  const box = $("transcript");
  $("empty")?.remove();
  const user = messageNode("user", message);
  user.classList.add("enter");
  box.append(user);
  if (text == null) {
    input.value = "";
    autosize();
  }
  state.streams.set(id, "");
  const reply = messageNode("assistant", "", { streaming: true, id });
  reply.classList.add("enter");
  box.append(reply);
  syncSend();
  scrollToEnd(true);
  announce("Assistant is replying…");

  const ack = await call("chat_send", { id, text: message });
  if (ack.error) {
    state.streams.delete(id);
    reply.remove();
    user.remove();
    if (text == null && !input.value) input.value = message;
    autosize();
    syncChrome();
    showError("Couldn't send. Try again.", ack.error);
    input.focus();
    return;
  }
  input.focus();
  refreshList();
}

// Events -----------------------------------------------------------------

window.rattlekit.listen("chat:chunk", ({ id, text }) => {
  if (!state.streams.has(id)) return;
  state.streams.set(id, state.streams.get(id) + text);
  const bubble = $("transcript").querySelector(`.msg.streaming[data-id="${id}"] .bubble`);
  if (!bubble) return;
  bubble.append(text);
  scrollToEnd();
});

window.rattlekit.listen("chat:done", ({ id }) => {
  const full = state.streams.get(id);
  if (full === undefined) return;
  state.streams.delete(id);
  const row = $("transcript").querySelector(`.msg.streaming[data-id="${id}"]`);
  if (!row) {
    // The bubble was lost to a re-render: reload the conversation from the host.
    if (id === state.activeId) {
      state.activeId = null;
      openConversation(id);
    }
  } else {
    row.classList.remove("streaming");
    row.removeAttribute("aria-busy");
    row.removeAttribute("data-id");
  }
  if (id === state.activeId) {
    announce(full);
    syncChrome();
    scrollToEnd(true);
  }
  refreshList();
});

// Composer ---------------------------------------------------------------

function autosize() {
  const input = $("input");
  input.style.height = "auto";
  input.style.height = `${Math.min(input.scrollHeight, 180)}px`;
}

function syncSend() {
  const sendButton = $("send");
  const busy = activeStreaming();
  sendButton.disabled = !$("input").value.trim() || busy;
  sendButton.setAttribute("aria-label", busy ? "Replying…" : "Send");
  $("composer").setAttribute("aria-busy", String(busy));
}

$("input").addEventListener("input", () => {
  autosize();
  syncSend();
});

$("input").addEventListener("keydown", (event) => {
  if (
    event.key === "Enter" &&
    !event.shiftKey &&
    !event.isComposing &&
    event.keyCode !== 229
  ) {
    event.preventDefault();
    send();
  }
});

$("composer").addEventListener("submit", (event) => {
  event.preventDefault();
  send();
});

$("new-chat").addEventListener("click", newChat);
$("jump").addEventListener("click", () => scrollToEnd(true));
$("transcript").addEventListener("scroll", () => {
  $("jump").hidden = nearBottom();
});

// Keyboard: Cmd/Ctrl+N new chat, arrows rove the list, Esc returns to the composer.
document.addEventListener("keydown", (event) => {
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "n") {
    event.preventDefault();
    newChat();
    return;
  }
  if (event.key === "Escape") {
    if (document.body.classList.contains("drawer-open")) closeDrawer();
    $("input").focus();
    return;
  }
  if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
  const current = event.target instanceof Element
    ? event.target.closest("#conversations .conv-open")
    : null;
  if (!current) return;
  const buttons = [...$("conversations").querySelectorAll(".conv-open")];
  const next = buttons[buttons.indexOf(current) + (event.key === "ArrowDown" ? 1 : -1)];
  if (next) {
    event.preventDefault();
    next.focus();
  }
});

// Drawer (only shown under 640px) -----------------------------------------

function openDrawer() {
  document.body.classList.add("drawer-open");
  $("scrim").hidden = false;
  $("drawer-toggle").setAttribute("aria-expanded", "true");
}

function closeDrawer() {
  document.body.classList.remove("drawer-open");
  $("scrim").hidden = true;
  $("drawer-toggle").setAttribute("aria-expanded", "false");
}

$("drawer-toggle").addEventListener("click", () =>
  document.body.classList.contains("drawer-open") ? closeDrawer() : openDrawer(),
);
$("scrim").addEventListener("click", closeDrawer);

// Boot -------------------------------------------------------------------

(async () => {
  renderSidebar();
  $("input").focus();
  await refreshList();
  const first = state.conversations[0];
  if (first) await openConversation(first.id);
  syncSend();
})();
