// Chat demo frontend: conversations over the RattleKit IPC bridge.
// Commands: chat_new, chat_list, chat_history, chat_send, chat_delete.
// Events:  chat:chunk {id, text}, chat:done {id}.
const $ = (id) => document.getElementById(id);

const state = {
  activeId: null,
  conversations: [],
  streamingId: null,
  
};

async function call(command, payload) {
  try {
    return await window.rattler.invoke(command, payload);
  } catch (error) {
    return { error: error && error.error ? error.error : String(error) };
  }
}

function showError(text) {
  let row = $("error");
  if (!text) return row?.remove();
  if (!row) {
    row = document.createElement("p");
    row.id = "error";
    row.className = "error-row";
    row.setAttribute("role", "alert");
    $("composer").before(row);
  }
  row.textContent = text;
}

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
}

// Sidebar ----------------------------------------------------------------

function renderSidebar(loading = false) {
  const list = $("conversations");
  list.replaceChildren();
  if (loading) {
    list.append(el("p", "sidebar-note", "Loading…"));
    return;
  }
  if (!state.conversations.length) {
    list.append(el("p", "sidebar-note", "No conversations yet."));
    return;
  }
  for (const conv of state.conversations) {
    const row = el("div", "conv");
    row.setAttribute("role", "button");
    row.tabIndex = 0;
    row.dataset.id = conv.id;
    row.setAttribute("aria-current", String(conv.id === state.activeId));

    row.append(el("span", "conv-title", conv.title));
    row.append(el("span", "conv-count", String(conv.count)));

    const del = el("button", "conv-del");
    del.type = "button";
    del.title = "Delete conversation";
    del.setAttribute("aria-label", `Delete ${conv.title}`);
    del.innerHTML =
      '<svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M6 6l12 12M18 6L6 18"/></svg>';
    del.addEventListener("click", (event) => {
      event.stopPropagation();
      removeConversation(conv.id);
    });

    row.append(del);
    row.addEventListener("click", () => openConversation(conv.id));
    row.addEventListener("keydown", (event) => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        openConversation(conv.id);
      }
    });
    list.append(row);
  }
}

async function refreshList() {
  const result = await call("chat_list");
  if (!Array.isArray(result)) {
    state.conversations = [];
    renderSidebar();
    showError(result.error || "Could not list conversations.");
    return;
  }
  state.conversations = result;
  renderSidebar();
}

// Transcript -------------------------------------------------------------

function messageNode(role, text) {
  const row = el("article", `msg ${role}`);
  row.append(el("span", "avatar", role === "user" ? "Y" : "R"));
  row.append(el("div", "bubble", text));
  return row;
}

function renderTranscript(history) {
  const box = $("transcript");
  box.replaceChildren();
  $("title").textContent = history.title;
  $("empty").hidden = history.messages.length > 0;
  for (const message of history.messages) {
    box.append(messageNode(message.role, message.text));
  }
  scrollToEnd();
}

function scrollToEnd() {
  const box = $("transcript");
  box.scrollTop = box.scrollHeight;
}

async function openConversation(id) {
  state.activeId = id;
  renderSidebar();
  $("title").textContent = "…";
  $("transcript").replaceChildren(el("p", "sidebar-note", "Loading…"));
  const history = await call("chat_history", { id });
  if (history.error || id !== state.activeId) {
    if (history.error && id === state.activeId) showError(history.error);
    return;
  }
  renderTranscript(history);
}

// Actions ----------------------------------------------------------------

async function newChat() {
  showError(null);
  const created = await call("chat_new");
  if (created.error) return showError(created.error);
  await refreshList();
  await openConversation(created.id);
  $("input").focus();
}

async function removeConversation(id) {
  const result = await call("chat_delete", { id });
  if (result.error) return showError(result.error);
  await refreshList();
  if (id === state.activeId) {
    const next = state.conversations[0];
    if (next) await openConversation(next.id);
    else {
      state.activeId = null;
      $("title").textContent = "Chat";
      $("transcript").replaceChildren();
      $("empty").hidden = false;
    }
  }
}

async function send() {
  const input = $("input");
  const text = input.value.trim();
  if (!text || state.activeId == null || state.streamingId != null) return;
  showError(null);

  const box = $("transcript");
  box.append(messageNode("user", text));
  $("empty").hidden = true;
  input.value = "";
  autosize();
  syncSend();
  scrollToEnd();

  const reply = el("article", "msg assistant streaming");
  reply.dataset.id = String(state.activeId);
  reply.append(el("span", "avatar", "R"));
  reply.append(el("div", "bubble", ""));
  box.append(reply);
  state.streamingId = state.activeId;
  scrollToEnd();

  const ack = await call("chat_send", { id: state.activeId, text });
  if (ack.error) {
    state.streamingId = null;
    reply.remove();
    showError(ack.error);
  }
}

// Events -----------------------------------------------------------------

window.rattler.listen("chat:chunk", ({ id, text }) => {
  if (id !== state.streamingId) return;
  const bubble = $("transcript").querySelector(`.msg.streaming[data-id="${id}"] .bubble`);
  if (!bubble) return;
  bubble.textContent += text;
  scrollToEnd();
});

window.rattler.listen("chat:done", ({ id }) => {
  if (id !== state.streamingId) return;
  state.streamingId = null;
  const row = $("transcript").querySelector(`.msg.streaming[data-id="${id}"]`);
  if (row) row.classList.remove("streaming");
  refreshList(); // the title and count may have changed
});

// Composer ---------------------------------------------------------------

function autosize() {
  const input = $("input");
  input.style.height = "auto";
  input.style.height = `${Math.min(input.scrollHeight, 180)}px`;
}

function syncSend() {
  $("send").disabled =
    !$("input").value.trim() || state.activeId == null || state.streamingId != null;
}

$("input").addEventListener("input", () => {
  autosize();
  syncSend();
});

$("input").addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    send();
  }
});

$("composer").addEventListener("submit", (event) => {
  event.preventDefault();
  send();
});

$("new-chat").addEventListener("click", newChat);

// Boot -------------------------------------------------------------------

(async () => {
  renderSidebar(true);
  await refreshList();
  const first = state.conversations[0];
  if (first) await openConversation(first.id);
  syncSend();
})();
