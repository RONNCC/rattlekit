// Notes frontend: list + editor over the RattleKit bridge.
const $ = (id) => document.getElementById(id);

async function call(command, payload) {
  return window.rattler.invoke(command, payload);
}

// ---- state ----
let items = []; // summaries from the backend
let current = null; // { id, title, body } of the open note
let dirty = false;
let saveTimer = 0;
let savedTimer = 0;
let query = "";

// ---- helpers ----
function relativeTime(ms) {
  const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
  if (s < 60) return "just now";
  const m = Math.round(s / 60);
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} hr ago`;
  const d = Math.round(h / 24);
  if (d < 7) return `${d} day${d === 1 ? "" : "s"} ago`;
  return new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

function wordCount(text) {
  const t = text.trim();
  return t ? t.split(/\s+/).length : 0;
}

function titleOf(note) {
  return note.title.trim() || "Untitled";
}

function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text != null) node.textContent = text;
  return node;
}

// ---- list ----
function renderList({ animateNew } = {}) {
  const list = $("list");
  list.replaceChildren();
  const empty = $("empty");
  if (!items.length) {
    empty.hidden = false;
    empty.textContent = query ? `No notes match “${query}”.` : "No notes yet.";
  } else {
    empty.hidden = true;
  }
  $("count").textContent = items.length ? String(items.length) : "";

  for (const note of items) {
    const li = el("li", "item");
    li.setAttribute("role", "option");
    li.dataset.id = String(note.id);
    li.tabIndex = 0;
    li.setAttribute("aria-selected", current && current.id === note.id ? "true" : "false");
    if (animateNew && current && current.id === note.id) li.classList.add("enter");
    li.append(
      el("div", "item-title", titleOf(note)),
      el("div", "item-snippet", note.snippet || "No additional text"),
      el("div", "item-time", relativeTime(note.updated)),
    );
    li.addEventListener("click", () => openNote(note.id));
    li.addEventListener("keydown", (event) => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        openNote(note.id);
      }
    });
    list.append(li);
  }
}

async function refresh() {
  items = await call(query ? "notes_search" : "notes_list", { query });
  renderList();
}

// ---- editor ----
function renderEditor({ animateNew } = {}) {
  const blank = !current;
  $("editor").classList.toggle("is-blank", blank);
  $("blank").hidden = !blank;
  if (blank) {
    $("words").textContent = "";
    $("saved").className = "saved";
    return;
  }
  $("title").value = current.title;
  $("body").value = current.body;
  $("words").textContent = `${wordCount(current.body)} words`;
  $("confirm").hidden = true;
  renderList({ animateNew });
}

function setSaved(text, state) {
  const saved = $("saved");
  saved.textContent = text;
  saved.className = `saved ${state || ""}`.trim();
  clearTimeout(savedTimer);
  if (state === "show") {
    savedTimer = setTimeout(() => saved.classList.remove("show"), 1600);
  }
}

async function openNote(id) {
  if (dirty) await flushSave();
  try {
    const note = await call("note_get", { id });
    current = { id: note.id, title: note.title, body: note.body };
    dirty = false;
    $("confirm").hidden = true;
    renderEditor();
    $("body").focus();
  } catch (error) {
    current = null;
    renderEditor();
  }
}

async function createNote() {
  if (dirty) await flushSave();
  const note = await call("note_create");
  current = { id: note.id, title: note.title, body: note.body };
  dirty = false;
  await refresh();
  renderEditor({ animateNew: true });
  $("title").focus();
}

async function flushSave() {
  clearTimeout(saveTimer);
  if (!current || !dirty) return;
  const { id, title, body } = current;
  dirty = false;
  setSaved("saving…", "dirty show");
  try {
    const reply = await call("note_save", { id, title, body });
    if (reply && reply.saved) {
      setSaved("saved", "show");
      const item = items.find((n) => n.id === id);
      if (item) {
        item.title = title;
        item.updated = reply.updated;
        item.snippet = body.split(/\s+/).join(" ").slice(0, 80);
      }
      items.sort((a, b) => b.updated - a.updated);
      renderList();
    } else {
      dirty = true;
      setSaved("not saved", "dirty show");
    }
  } catch (error) {
    dirty = true;
    setSaved("not saved", "dirty show");
  }
}

function scheduleSave() {
  dirty = true;
  setSaved("editing…", "dirty show");
  clearTimeout(saveTimer);
  saveTimer = setTimeout(flushSave, 400);
}

// ---- delete ----
async function deleteNote() {
  if (!current) return;
  const id = current.id;
  await call("note_delete", { id });
  current = null;
  dirty = false;
  clearTimeout(saveTimer);
  await refresh();
  renderEditor();
}

// ---- wiring ----
$("search").addEventListener("input", (event) => {
  query = event.target.value.trim();
  if (dirty) flushSave();
  refresh();
});

$("new").addEventListener("click", createNote);

$("title").addEventListener("input", (event) => {
  if (!current) return;
  current.title = event.target.value;
  scheduleSave();
});

$("body").addEventListener("input", (event) => {
  if (!current) return;
  current.body = event.target.value;
  $("words").textContent = `${wordCount(current.body)} words`;
  scheduleSave();
});

$("delete").addEventListener("click", () => {
  if (!current) return;
  $("confirm").hidden = false;
  $("confirm-delete").focus();
});

$("confirm-keep").addEventListener("click", () => {
  $("confirm").hidden = true;
  $("delete").focus();
});

$("confirm-delete").addEventListener("click", deleteNote);

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !$("confirm").hidden) {
    $("confirm").hidden = true;
    $("delete").focus();
  }
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "n") {
    event.preventDefault();
    createNote();
  }
});

window.addEventListener("beforeunload", () => {
  clearTimeout(saveTimer);
  if (dirty && current) {
    call("note_save", { id: current.id, title: current.title, body: current.body });
  }
});

// ---- boot ----
(async () => {
  await refresh();
  if (items.length) await openNote(items[0].id);
  else renderEditor();
})();
