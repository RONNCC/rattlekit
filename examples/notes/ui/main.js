// Notes frontend: list + editor over the RattleKit bridge.
const $ = (id) => document.getElementById(id);

async function call(command, payload) {
  return window.rattlekit.invoke(command, payload);
}

// The bridge rejects with { error: "..." }; anything else is a plain Error.
function message(error) {
  if (error && typeof error === "object" && "error" in error) return String(error.error);
  return String(error && error.message ? error.message : error);
}

// ---- state ----
let items = []; // summaries from the backend
let totalNotes = 0; // unfiltered count, for "2 of 5" while searching
let current = null; // { id, title, body, updated } of the open note
let dirty = false;
let saveTimer = 0;
let retryTimer = 0;
let savedTimer = 0;
let inflight = null; // promise of the save in progress
// Monotonic tokens: each request family checks its reply is still the latest.
let listSeq = 0;
let openSeq = 0;
let saveSeq = 0;
let query = "";
let errorRetry = null;

// ---- helpers ----
function relativeTime(ms) {
  const s = Math.max(0, Math.floor((Date.now() - ms) / 1000));
  if (s < 60) return "just now";
  const m = Math.floor(s / 60);
  if (m < 60) return `${m} min ago`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h} hr ago`;
  const d = Math.floor(h / 24);
  if (d < 7) return `${d} day${d === 1 ? "" : "s"} ago`;
  const date = new Date(ms);
  const options = { month: "short", day: "numeric" };
  if (date.getFullYear() !== new Date().getFullYear()) options.year = "numeric";
  return date.toLocaleDateString(undefined, options);
}

function wordCount(text) {
  const t = text.trim();
  return t ? t.split(/\s+/).length : 0;
}

function words(text) {
  const n = wordCount(text);
  return `${n} word${n === 1 ? "" : "s"}`;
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

// ---- errors ----
// One place for every failure the user can see: a message plus an optional retry.
function showError(text, retry) {
  $("error-text").textContent = text;
  errorRetry = retry || null;
  $("error-retry").hidden = !retry;
  $("error").hidden = false;
}

function clearError() {
  $("error").hidden = true;
  errorRetry = null;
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
  $("count").textContent = query
    ? `${items.length} of ${totalNotes}`
    : `${items.length} note${items.length === 1 ? "" : "s"}`;

  const selected =
    current && items.some((n) => n.id === current.id) ? String(current.id) : null;
  const tabTarget = selected ?? (items[0] ? String(items[0].id) : null);

  for (const note of items) {
    const id = String(note.id);
    const li = el("li", "item");
    li.setAttribute("role", "option");
    li.dataset.id = id;
    li.tabIndex = id === tabTarget ? 0 : -1;
    li.setAttribute("aria-selected", selected === id ? "true" : "false");
    if (animateNew && current && current.id === note.id) li.classList.add("enter");
    li.append(
      el("div", "item-title", titleOf(note)),
      el("div", "item-time", relativeTime(note.updated)),
      el("div", "item-snippet", note.snippet || "No additional text"),
    );
    li.addEventListener("click", () => openNote(note.id));
    li.addEventListener("keydown", (event) => onRowKey(event, note.id));
    list.append(li);
  }
}

// Roving tabindex: arrows move focus between rows, Enter opens and enters the body.
function onRowKey(event, id) {
  const rows = [...$("list").querySelectorAll(".item")];
  const index = rows.findIndex((row) => row.dataset.id === String(id));
  let next = null;
  if (event.key === "ArrowDown") next = rows[Math.min(index + 1, rows.length - 1)];
  else if (event.key === "ArrowUp") next = rows[Math.max(index - 1, 0)];
  else if (event.key === "Home") next = rows[0];
  else if (event.key === "End") next = rows[rows.length - 1];
  if (next) {
    event.preventDefault();
    for (const row of rows) row.tabIndex = row === next ? 0 : -1;
    next.focus();
    return;
  }
  if (event.key === "Enter" || event.key === " ") {
    event.preventDefault();
    openNote(id).then((opened) => {
      if (opened) $("body").focus();
    });
  }
}

async function refresh() {
  const seq = ++listSeq;
  try {
    // While searching, the unfiltered list still gives the "2 of 5" total.
    const [hits, all] = await Promise.all([
      call(query ? "notes_search" : "notes_list", { query }),
      query ? call("notes_list") : null,
    ]);
    if (seq !== listSeq) return; // a newer request owns the view now
    items = hits;
    if (all) totalNotes = all.length;
    else totalNotes = items.length;
    renderList();
  } catch (error) {
    if (seq !== listSeq) return;
    showError(`Could not load notes: ${message(error)}`, refresh);
  }
}

// ---- editor ----
function renderEditor({ animateNew } = {}) {
  const blank = !current;
  $("editor").classList.toggle("is-blank", blank);
  $("blank").hidden = !blank;
  $("confirm").hidden = true;
  resetSaved();
  if (blank) {
    $("title").value = "";
    $("body").value = "";
    $("words").textContent = "";
    $("edited").textContent = "";
  } else {
    $("title").value = current.title;
    $("body").value = current.body;
    $("words").textContent = words(current.body);
    $("edited").textContent = current.updated
      ? `edited ${relativeTime(current.updated)}`
      : "";
  }
  renderList({ animateNew });
}

function resetSaved() {
  clearTimeout(savedTimer);
  const saved = $("saved");
  saved.textContent = "";
  saved.className = "saved";
  saved.dataset.last = "";
}

// #saved is visual only; the status region hears each transition once.
function setSaved(text, state) {
  const saved = $("saved");
  const key = `${state}|${text}`;
  if (saved.dataset.last === key) return;
  saved.dataset.last = key;
  saved.textContent = text;
  saved.className = `saved ${state || ""}`.trim();
  clearTimeout(savedTimer);
  if (state.includes("show")) {
    savedTimer = setTimeout(() => saved.classList.remove("show"), 1600);
  }
  if (text === "saved") announce("Saved");
  else if (text.startsWith("not saved")) announce("Not saved");
}

function announce(text) {
  const status = $("sr-status");
  status.textContent = "";
  // Written a frame later so a repeated message is announced again.
  setTimeout(() => {
    status.textContent = text;
  }, 30);
}

async function openNote(id) {
  if (current && current.id === id) return true;
  const ok = await flushSave();
  if (!ok) {
    showError("Changes are not saved - retry before switching notes.", () => openNote(id));
    return false;
  }
  const seq = ++openSeq;
  try {
    const note = await call("note_get", { id });
    if (seq !== openSeq) return false;
    current = { id: note.id, title: note.title, body: note.body, updated: note.updated };
    dirty = false;
    clearError();
    renderEditor();
    $("body").focus();
    return true;
  } catch (error) {
    if (seq !== openSeq) return false;
    // The previous note stays open when this one fails.
    showError(`Could not open note: ${message(error)}`, () => openNote(id));
    return false;
  }
}

async function createNote() {
  const ok = await flushSave();
  if (!ok) {
    showError("Changes are not saved - retry before creating a note.", createNote);
    return;
  }
  // A leftover search would hide the new note.
  $("search").value = "";
  query = "";
  const seq = ++openSeq;
  try {
    const note = await call("note_create");
    if (seq !== openSeq) return;
    current = { id: note.id, title: note.title, body: note.body, updated: note.updated };
    dirty = false;
    clearError();
    await refresh();
    renderEditor({ animateNew: true });
    $("title").focus();
  } catch (error) {
    if (seq !== openSeq) return;
    showError(`Could not create a note: ${message(error)}`, createNote);
  }
}

// ---- saving ----
const TIMEOUT = Symbol("timeout");

function withTimeout(promise, ms) {
  let timer = 0;
  const timeout = new Promise((resolve) => {
    timer = setTimeout(() => resolve(TIMEOUT), ms);
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
}

// Flushes pending edits. Resolves true only when nothing is left unsaved.
async function flushSave() {
  clearTimeout(saveTimer);
  clearTimeout(retryTimer);
  if (inflight) {
    // Never hang navigation on a stuck save: wait at most 5 s.
    const outcome = await withTimeout(inflight, 5000);
    if (outcome === TIMEOUT) return !dirty;
    if (!outcome) return false;
  }
  if (!current || !dirty) return true;
  inflight = saveNow();
  let ok;
  try {
    ok = await inflight;
  } finally {
    inflight = null;
  }
  if (!ok) return false;
  // Input that arrived mid-save is saved before we report success.
  return dirty ? flushSave() : true;
}

async function saveNow() {
  const { id, title, body } = current;
  const seq = ++saveSeq;
  dirty = false;
  setSaved("saving…", "dirty show");
  try {
    const reply = await call("note_save", { id, title, body });
    if (!reply || !reply.saved) throw new Error("save rejected");
    if (seq === saveSeq && current && current.id === id && !dirty) {
      setSaved("saved", "show");
    }
    const item = items.find((n) => n.id === id);
    if (item) {
      item.title = title;
      item.updated = reply.updated;
      item.snippet = body.split(/\s+/).join(" ").slice(0, 80);
      items.sort((a, b) => b.updated - a.updated);
      renderList();
    }
    return true;
  } catch (error) {
    if (current && current.id === id) dirty = true;
    setSaved("not saved - retry", "dirty show");
    showError(`Could not save: ${message(error)}`, flushSave);
    clearTimeout(retryTimer);
    retryTimer = setTimeout(flushSave, 2000);
    return false;
  }
}

function scheduleSave() {
  dirty = true;
  setSaved("editing…", "dirty show");
  clearTimeout(saveTimer);
  clearTimeout(retryTimer);
  saveTimer = setTimeout(flushSave, 400);
}

// ---- delete ----
async function deleteNote() {
  if (!current) return;
  const id = current.id;
  const index = Math.max(
    0,
    items.findIndex((n) => n.id === id),
  );
  clearTimeout(saveTimer);
  clearTimeout(retryTimer);
  dirty = false;
  $("confirm-error").hidden = true;
  try {
    await call("note_delete", { id });
  } catch (error) {
    const box = $("confirm-error");
    box.textContent = `Could not delete: ${message(error)}`;
    box.hidden = false;
    return;
  }
  current = null;
  $("confirm").hidden = true;
  clearError();
  await refresh();
  const next = items[Math.min(index, items.length - 1)];
  if (next) {
    if (await openNote(next.id)) {
      const row = $("list").querySelector(`[data-id="${next.id}"]`);
      if (row) row.focus();
    }
  } else {
    renderEditor();
    $("new").focus();
  }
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
  $("words").textContent = words(current.body);
  scheduleSave();
});

$("delete").addEventListener("click", () => {
  if (!current) return;
  $("confirm-error").hidden = true;
  $("confirm").hidden = false;
  $("confirm-keep").focus();
});

$("confirm-keep").addEventListener("click", () => {
  $("confirm").hidden = true;
  $("delete").focus();
});

$("confirm-delete").addEventListener("click", deleteNote);

$("error-retry").addEventListener("click", () => {
  const retry = errorRetry;
  clearError();
  if (retry) retry();
});

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    if (!$("confirm").hidden) {
      $("confirm").hidden = true;
      $("delete").focus();
      return;
    }
    if ($("search").value) {
      $("search").value = "";
      query = "";
      refresh();
      return;
    }
  }
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "f") {
    event.preventDefault();
    $("search").focus();
    $("search").select();
  }
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "n") {
    event.preventDefault();
    createNote();
  }
});

function flushQuietly() {
  if (dirty && current) flushSave().catch(() => {});
}

document.addEventListener("visibilitychange", () => {
  if (document.hidden) flushQuietly();
});
window.addEventListener("pagehide", flushQuietly);

// Relative times age while the app stays open.
setInterval(() => {
  for (const row of $("list").querySelectorAll(".item")) {
    const note = items.find((n) => String(n.id) === row.dataset.id);
    const time = row.querySelector(".item-time");
    if (note && time) time.textContent = relativeTime(note.updated);
  }
  if (current && current.updated) {
    $("edited").textContent = `edited ${relativeTime(current.updated)}`;
  }
}, 30000);

// ---- boot ----
(async () => {
  try {
    await refresh();
    if (items.length) await openNote(items[0].id);
    else renderEditor();
  } catch (error) {
    showError(`Could not start Notes: ${message(error)}`, () => location.reload());
  }
})();
