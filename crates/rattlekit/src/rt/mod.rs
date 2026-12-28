//! The `extern "Rust"` facade a Rattle application is written against.
//!
//! Rattle's FFI passes opaque `Drop + Send + Sync` handles, `&str`, slices and
//! scalars: no closures, raw pointers or `Result` cross the boundary. So the
//! app keeps its state in Rattle, describes its screen with a [`View`], and
//! pulls one [`Command`] per user action from a queue:
//!
//! ```text
//! spawned Rattle thread:  render(view(state)); while wait() { update(state, next()); render(..) }
//! main thread:            App::run  (the OS webview event loop)
//! ```
//!
//! Apps that want their own HTML use [`App::set_html`] or
//! [`App::load_assets`] and answer `window.rattlekit.invoke` calls instead,
//! allowing each command with [`App::allow`].
//!
//! Without the `wry` feature the same API runs headlessly, for tests.

mod data;
#[cfg(all(feature = "wry", target_os = "linux"))]
mod desktop;
mod markdown;
mod stream;
mod view;

pub use data::{Json, Store};
pub use view::View;

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::ipc::InvokeError;
use crate::serde_json::{self, Map, Value};

/// The page served when the app renders views and sets no HTML of its own.
const SHELL: &str = r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <link rel="stylesheet" href="/rattlekit.css">
    <link rel="stylesheet" href="/rk-view.css">
    <link rel="stylesheet" href="/app.css">
  </head>
  <body>
    <main id="rk-root"></main>
    <script src="/rk-view.js"></script>
    <script src="/app.js"></script>
  </body>
</html>
"#;

const VIEW_JS: &str = include_str!("view.js");
const VIEW_CSS: &str = include_str!("view.css");

/// Commands the view renderer itself sends; apps cannot use the prefix.
const RESERVED: &str = "rk_";

type Reply = mpsc::Sender<Result<Value, InvokeError>>;

#[derive(Debug)]
struct Pending {
    name: String,
    payload: Value,
    reply_tx: Option<Reply>,
}

#[derive(Debug, Clone, Copy)]
struct WindowSize {
    width: u32,
    height: u32,
    min: Option<(u32, u32)>,
    resizable: bool,
}

impl Default for WindowSize {
    fn default() -> Self {
        Self {
            width: 800,
            height: 600,
            min: None,
            resizable: true,
        }
    }
}

#[derive(Default)]
struct AppInner {
    html: String,
    script: String,
    style: String,
    assets: BTreeMap<String, Vec<u8>>,
    allowed: Vec<String>,
    window: WindowSize,
    queue: VecDeque<Pending>,
    view: String,
    /// Actions of the current and previous render: a click may be in flight
    /// while the next render replaces its button.
    actions: [HashSet<String>; 2],
    shortcuts: BTreeMap<String, String>,
    revision: u64,
    /// Field name -> the render from which its value replaces what is typed.
    resets: BTreeMap<String, u64>,
    last_reply: String,
    last_event: String,
    closed: bool,
    streams: stream::Streams,
    #[cfg(feature = "wry")]
    handle: Option<crate::AppHandle>,
}

impl AppInner {
    fn can_act(&self, action: &str) -> bool {
        self.actions.iter().any(|set| set.contains(action))
            || self.shortcuts.values().any(|a| a == action)
    }

    /// What the page needs to draw the current screen.
    fn document(&self) -> Value {
        serde_json::json!({
            "revision": self.revision,
            "resets": self.resets,
            "html": self.view,
            "shortcuts": self.shortcuts,
        })
    }
}

#[derive(Default)]
struct AppState {
    inner: Mutex<AppInner>,
    ready: Condvar,
}

impl AppState {
    fn lock(&self) -> MutexGuard<'_, AppInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push(&self, inner: &mut AppInner, pending: Pending) {
        inner.queue.push_back(pending);
        self.ready.notify_all();
    }

    /// Queues `action` with `value`, the answer to something the app asked.
    #[cfg(all(feature = "wry", target_os = "linux"))]
    fn answer(&self, action: String, value: String) {
        let mut inner = self.lock();
        if !inner.closed {
            let pending = Pending {
                name: action,
                payload: serde_json::json!({ "value": value }),
                reply_tx: None,
            };
            self.push(&mut inner, pending);
        }
    }

    fn close(&self) {
        self.lock().closed = true;
        self.ready.notify_all();
    }
}

/// Handle to a RattleKit desktop application controlled from Rattle.
pub struct App {
    title: String,
    state: Arc<AppState>,
}

/// One command from the page: a view action, a custom `invoke`, or a timer.
pub struct Command {
    valid: bool,
    name: String,
    payload: Value,
    raw: String,
    reply_tx: Option<Reply>,
    state: Arc<AppState>,
}

#[cfg_attr(not(feature = "wry"), allow(dead_code))]
struct RtHandler {
    state: Arc<AppState>,
}

fn app_error(code: &str, message: &str) -> InvokeError {
    InvokeError::App {
        code: code.into(),
        message: message.into(),
        data: Value::Null,
    }
}

#[cfg_attr(not(feature = "wry"), allow(dead_code))]
impl RtHandler {
    /// A user action on a rendered view: queued, and answered at once, since
    /// the answer is the next render.
    fn action(&self, payload: &Value) -> crate::ipc::InvokeResponse {
        let name = data::text_at(payload, "action");
        let mut inner = self.state.lock();
        if inner.closed {
            return Err(app_error("closed", "app closed"));
        }
        if !inner.can_act(name) {
            return Err(app_error(
                "unknown_action",
                "no widget on screen sends that",
            ));
        }
        let mut fields = payload
            .get("fields")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_else(Map::new);
        fields.insert("value".into(), data::text_at(payload, "value").into());
        let pending = Pending {
            name: name.to_owned(),
            payload: Value::Object(fields),
            reply_tx: None,
        };
        self.state.push(&mut inner, pending);
        Ok(Value::Null)
    }

    /// Any other command: queued, then answered by [`Command::reply`].
    fn command(&self, name: &str, payload: Value) -> crate::ipc::InvokeResponse {
        let (tx, rx) = mpsc::channel();
        {
            let mut inner = self.state.lock();
            if inner.closed {
                return Err(app_error("closed", "app closed"));
            }
            let pending = Pending {
                name: name.to_owned(),
                payload,
                reply_tx: Some(tx),
            };
            self.state.push(&mut inner, pending);
        }
        rx.recv_timeout(Duration::from_secs(30))
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => {
                    app_error("timeout", "the Rattle handler did not reply in 30 seconds")
                }
                mpsc::RecvTimeoutError::Disconnected => {
                    app_error("no_reply", "the Rattle handler dropped the command")
                }
            })?
    }
}

#[cfg(feature = "wry")]
impl crate::ipc::CommandHandler for RtHandler {
    fn handle(&self, invoke: crate::ipc::Invoke) -> crate::ipc::InvokeResponse {
        crate::trace(format_args!("command {:?}", invoke.command()));
        match invoke.command() {
            "rk_view" => Ok(self.state.lock().document()),
            "rk_action" => self.action(invoke.payload()),
            name => self.command(name, invoke.payload().clone()),
        }
    }
}

impl App {
    /// Creates a new application with the given window title.
    pub fn new(title: &str) -> Self {
        Self {
            title: title.to_owned(),
            state: Arc::new(AppState::default()),
        }
    }

    /// Clones a handle sharing the same app state and command queue so a
    /// worker thread can serve commands while [`App::run`] owns the UI thread.
    pub fn clone_handle(app: &Self) -> Self {
        Self {
            title: app.title.clone(),
            state: Arc::clone(&app.state),
        }
    }

    /// Returns `true` when this binary was built with the `wry` webview runtime.
    pub fn has_gui() -> bool {
        cfg!(feature = "wry")
    }

    /// Writes a line to stdout and flushes it.
    pub fn log(message: &str) {
        use std::io::Write;
        let mut out = std::io::stdout();
        let _ = writeln!(out, "{message}");
        let _ = out.flush();
    }

    /// Returns the app's configured title.
    pub fn title(app: &App) -> &str {
        &app.title
    }

    // Content.

    /// Draws `view` as the whole screen. Safe to call from any thread, before
    /// or after the window opens.
    pub fn render(app: &mut Self, view: View) {
        let document = {
            let mut inner = app.state.lock();
            let mut actions = HashSet::new();
            view.actions(&mut actions);
            inner.actions.swap(0, 1);
            inner.actions[0] = actions;
            inner.view = view.to_html();
            inner.revision += 1;
            inner.document()
        };
        // No window yet: the page asks for the screen when it loads.
        let _ = crate::event::emit_to_frontend("rk:view", document);
    }

    /// Whether the screen last rendered contains `needle` (for headless tests).
    pub fn view_contains(app: &App, needle: &str) -> bool {
        app.state.lock().view.contains(needle)
    }

    /// Makes the next [`App::render`] overwrite what is typed in the field
    /// `name` with the value rendered for it, for example to empty an input
    /// after adding what it held. Otherwise typed text stays until the
    /// rendered value changes.
    pub fn reset_field(app: &mut Self, name: &str) {
        let mut inner = app.state.lock();
        let next = inner.revision + 1;
        inner.resets.insert(name.to_owned(), next);
    }

    /// Sends `action` as a command when `keys` is pressed, such as `ctrl+s`,
    /// `ctrl+shift+n` or `escape`. `ctrl` also means Command on macOS.
    pub fn shortcut(app: &mut Self, keys: &str, action: &str) {
        app.state
            .lock()
            .shortcuts
            .insert(keys.to_ascii_lowercase(), action.to_owned());
    }

    /// Shows a short message that fades by itself.
    pub fn toast(app: &mut Self, message: &str) {
        app.record_and_emit("rk:toast", serde_json::json!({ "message": message }));
    }

    /// Sets the HTML document served at `index.html`, replacing the built-in
    /// view shell. To keep using [`App::render`], give it `<main
    /// id="rk-root">` and load `/rk-view.js`.
    pub fn set_html(app: &mut Self, html: &str) {
        app.state.lock().html = html.to_owned();
    }

    /// Sets the JavaScript served at `/app.js` (the CSP blocks inline scripts).
    pub fn set_script(app: &mut Self, script: &str) {
        app.state.lock().script = script.to_owned();
    }

    /// Sets the stylesheet served at `/app.css`, applied over the UI kit.
    pub fn set_style(app: &mut Self, css: &str) {
        app.state.lock().style = css.to_owned();
    }

    /// Serves `contents` at `path` (for example `/logo.svg`).
    pub fn add_asset(app: &mut Self, path: &str, contents: &[u8]) {
        let path = format!("/{}", path.trim_start_matches('/'));
        app.state.lock().assets.insert(path, contents.to_vec());
    }

    /// Serves every file under the folder `dir`, so HTML, CSS, scripts and
    /// images can live in files. Call it before [`App::run`].
    pub fn load_assets(app: &mut Self, dir: &str) -> bool {
        fn visit(
            root: &std::path::Path,
            dir: &std::path::Path,
            out: &mut BTreeMap<String, Vec<u8>>,
        ) -> std::io::Result<()> {
            for entry in std::fs::read_dir(dir)? {
                let path = entry?.path();
                if path.is_dir() {
                    visit(root, &path, out)?;
                } else if let Ok(relative) = path.strip_prefix(root) {
                    let name = relative.to_string_lossy().replace('\\', "/");
                    out.insert(format!("/{name}"), std::fs::read(&path)?);
                }
            }
            Ok(())
        }
        let root = std::path::Path::new(dir);
        let mut found = BTreeMap::new();
        match visit(root, root, &mut found) {
            Ok(()) => {
                app.state.lock().assets.append(&mut found);
                true
            }
            Err(error) => {
                eprintln!("rattlekit: cannot load assets from {dir:?}: {error}");
                false
            }
        }
    }

    /// Allows the page to `invoke(command)` (default-deny otherwise). View
    /// actions and shortcuts need no allowing.
    pub fn allow(app: &mut Self, command: &str) {
        if command.starts_with(RESERVED) {
            eprintln!("rattlekit: {command:?}: names starting {RESERVED:?} are reserved");
            return;
        }
        let mut inner = app.state.lock();
        if !inner.allowed.iter().any(|c| c == command) {
            inner.allowed.push(command.to_owned());
        }
    }

    // Window.

    /// Sets the window's size, before or while it is open.
    pub fn set_size(app: &mut Self, width: u32, height: u32) {
        let mut inner = app.state.lock();
        inner.window.width = width;
        inner.window.height = height;
        #[cfg(feature = "wry")]
        if let Some(handle) = inner.handle.clone() {
            drop(inner);
            report(handle.set_size("main", width, height));
        }
    }

    /// Sets the smallest size the window can be dragged to. Call before
    /// [`App::run`].
    pub fn set_min_size(app: &mut Self, width: u32, height: u32) {
        app.state.lock().window.min = Some((width.max(1), height.max(1)));
    }

    /// Whether the user may resize the window. Call before [`App::run`].
    pub fn set_resizable(app: &mut Self, resizable: bool) {
        app.state.lock().window.resizable = resizable;
    }

    /// Renames the open window.
    pub fn set_title(app: &mut Self, title: &str) {
        app.title = title.to_owned();
        #[cfg(feature = "wry")]
        if let Some(handle) = app.handle() {
            report(handle.set_title("main", title));
        }
    }

    pub fn set_fullscreen(app: &mut Self, fullscreen: bool) {
        #[cfg(feature = "wry")]
        if let Some(handle) = app.handle() {
            report(handle.set_fullscreen("main", fullscreen));
        }
        #[cfg(not(feature = "wry"))]
        let _ = (app, fullscreen);
    }

    /// Closes the window, which ends [`App::run`] and [`App::wait_command`].
    pub fn close(app: &mut Self) {
        #[cfg(feature = "wry")]
        let handle = app.handle();
        app.state.close();
        #[cfg(feature = "wry")]
        if let Some(handle) = handle {
            report(handle.close("main"));
        }
    }

    /// Returns whether the app has been closed.
    pub fn is_closed(app: &App) -> bool {
        app.state.lock().closed
    }

    #[cfg(feature = "wry")]
    fn handle(&self) -> Option<crate::AppHandle> {
        self.state.lock().handle.clone()
    }

    // File dialogs and the clipboard. Answers arrive as commands, so nothing
    // blocks. Each returns `false` when it cannot ask: no window is open yet,
    // or the build has no GUI.

    /// Asks which file to open. `action` then arrives as a command whose
    /// value is the path, or `""` if the dialog was cancelled.
    pub fn open_file(app: &mut Self, action: &str) -> bool {
        #[cfg(all(feature = "wry", target_os = "linux"))]
        {
            app.pick(desktop::Pick::Open, action)
        }
        #[cfg(not(all(feature = "wry", target_os = "linux")))]
        {
            let _ = (app, action);
            false
        }
    }

    /// Asks where to save, suggesting the file name `name`. The answer arrives
    /// as for [`App::open_file`]; an existing file is only chosen once the user
    /// has agreed to replace it.
    pub fn save_file(app: &mut Self, name: &str, action: &str) -> bool {
        #[cfg(all(feature = "wry", target_os = "linux"))]
        {
            app.pick(desktop::Pick::Save(name.to_owned()), action)
        }
        #[cfg(not(all(feature = "wry", target_os = "linux")))]
        {
            let _ = (app, name, action);
            false
        }
    }

    /// Asks for a folder. The answer arrives as for [`App::open_file`].
    pub fn open_folder(app: &mut Self, action: &str) -> bool {
        #[cfg(all(feature = "wry", target_os = "linux"))]
        {
            app.pick(desktop::Pick::Folder, action)
        }
        #[cfg(not(all(feature = "wry", target_os = "linux")))]
        {
            let _ = (app, action);
            false
        }
    }

    #[cfg(all(feature = "wry", target_os = "linux"))]
    fn pick(&self, pick: desktop::Pick, action: &str) -> bool {
        let Some(handle) = self.handle() else {
            return false;
        };
        let state = Arc::clone(&self.state);
        let action = action.to_owned();
        desktop::pick(&handle, pick, move |path| state.answer(action, path))
    }

    /// Puts `text` on the clipboard.
    pub fn copy_text(app: &mut Self, text: &str) -> bool {
        #[cfg(all(feature = "wry", target_os = "linux"))]
        {
            app.handle()
                .is_some_and(|handle| desktop::copy(&handle, text.to_owned()))
        }
        #[cfg(not(all(feature = "wry", target_os = "linux")))]
        {
            let _ = (app, text);
            false
        }
    }

    /// Reads the clipboard: `action` then arrives as a command whose value is
    /// the text, or `""` if there is none.
    pub fn paste_text(app: &mut Self, action: &str) -> bool {
        #[cfg(all(feature = "wry", target_os = "linux"))]
        {
            let Some(handle) = app.handle() else {
                return false;
            };
            let state = Arc::clone(&app.state);
            let action = action.to_owned();
            desktop::paste(&handle, move |text| state.answer(action, text))
        }
        #[cfg(not(all(feature = "wry", target_os = "linux")))]
        {
            let _ = (app, action);
            false
        }
    }

    // Streams: text that arrives a piece at a time, each piece a command named
    // `action`. Its value is the piece; the last has the flag `done`, and
    // `error` if something went wrong. Each call returns the stream's number,
    // also sent as `stream`.

    /// POSTs `body` to `url` in the background and streams the reply line by
    /// line, empty lines left out. `headers` is an object of strings. The last
    /// piece also has the HTTP `status`. Redirects are not followed. Needs the
    /// `http` feature.
    pub fn stream_post(
        app: &mut Self,
        url: &str,
        headers: &Json,
        body: &Json,
        action: &str,
    ) -> u64 {
        stream::post(&app.state, url, headers, body, action)
    }

    /// Streams `text` itself, a word every `millis` milliseconds.
    pub fn stream_text(app: &mut Self, text: &str, millis: u64, action: &str) -> u64 {
        stream::text(&app.state, text, millis, action)
    }

    /// Stops a stream. Nothing more of it arrives.
    pub fn cancel_stream(app: &mut Self, stream: u64) {
        stream::cancel(&app.state, stream);
    }

    // Commands.

    /// Sends `action` as a command every `millis` milliseconds until the app
    /// closes. A tick is skipped while the last one is still queued.
    pub fn every(app: &mut Self, millis: u64, action: &str) {
        let state = Arc::clone(&app.state);
        let name = action.to_owned();
        let period = Duration::from_millis(millis.max(10));
        std::thread::spawn(move || {
            let mut due = Instant::now() + period;
            let mut inner = state.lock();
            while !inner.closed {
                let now = Instant::now();
                if now < due {
                    inner = state
                        .ready
                        .wait_timeout(inner, due - now)
                        .unwrap_or_else(|e| e.into_inner())
                        .0;
                    continue;
                }
                due = now + period;
                if !inner.queue.iter().any(|p| p.name == name) {
                    let pending = Pending {
                        name: name.clone(),
                        payload: Value::Null,
                        reply_tx: None,
                    };
                    state.push(&mut inner, pending);
                }
            }
        });
    }

    /// Queues a command as if the page had sent it, for headless tests.
    /// Refused unless the command is allowed or on screen.
    pub fn push_command(app: &mut Self, command: &str, payload_json: &str) -> bool {
        let mut inner = app.state.lock();
        if !inner.allowed.iter().any(|c| c == command) && !inner.can_act(command) {
            return false;
        }
        let pending = Pending {
            name: command.to_owned(),
            payload: serde_json::from_str(payload_json).unwrap_or(Value::Null),
            reply_tx: None,
        };
        app.state.push(&mut inner, pending);
        true
    }

    /// Blocks until a command is queued or the app closes.
    ///
    /// Returns `true` if a command is ready for [`App::next_command`], `false`
    /// once the app has closed and the queue is empty.
    pub fn wait_command(app: &mut Self) -> bool {
        let mut inner = app.state.lock();
        while inner.queue.is_empty() && !inner.closed {
            inner = app
                .state
                .ready
                .wait(inner)
                .unwrap_or_else(|e| e.into_inner());
        }
        !inner.queue.is_empty()
    }

    /// Pops the next queued command, or an invalid [`Command`] when there is
    /// none.
    pub fn next_command(app: &mut Self) -> Command {
        let mut inner = app.state.lock();
        let next = inner.queue.pop_front();
        let valid = next.is_some();
        let (name, payload, reply_tx) = match next {
            Some(p) => (p.name, p.payload, p.reply_tx),
            None => (String::new(), Value::Null, None),
        };
        Command {
            valid,
            name,
            raw: payload.to_string(),
            payload,
            reply_tx,
            state: Arc::clone(&app.state),
        }
    }

    /// Returns the number of queued commands.
    pub fn pending_count(app: &App) -> usize {
        app.state.lock().queue.len()
    }

    /// Opens the window and runs the event loop on the calling thread, which
    /// must be the main one, until the window closes.
    ///
    /// Returns `false` if this build has no GUI or the window failed to open.
    pub fn run(app: &mut Self) -> bool {
        #[cfg(feature = "wry")]
        {
            let ok = app.run_window();
            app.state.close();
            ok
        }
        #[cfg(not(feature = "wry"))]
        {
            let _ = app;
            false
        }
    }

    /// The window settings and command allowlist as the config the app runtime
    /// reads.
    #[cfg_attr(not(feature = "wry"), allow(dead_code))]
    fn config(title: &str, inner: &AppInner) -> Value {
        let permissions: Vec<String> = ["rk_view", "rk_action"]
            .into_iter()
            .chain(inner.allowed.iter().map(String::as_str))
            .map(|command| format!("allow-{command}"))
            .collect();
        let mut window = serde_json::json!({
            "label": "main",
            "title": title,
            "width": inner.window.width,
            "height": inner.window.height,
            "resizable": inner.window.resizable,
        });
        if let Some((width, height)) = inner.window.min {
            window["minWidth"] = width.into();
            window["minHeight"] = height.into();
        }
        serde_json::json!({
            "productName": title,
            "version": "0.0.1",
            "identifier": "dev.rattlekit.rattle-app",
            "app": {
                "windows": [window],
                "security": {
                    "capabilities": [{
                        "identifier": "rattle-default",
                        "description": "Commands allowed by rattlekit::rt::App::allow",
                        "windows": ["main"],
                        "permissions": permissions
                    }]
                }
            }
        })
    }

    /// Every file the page can load: the built-in ones, then the app's, which
    /// win on the same path. Sorted, as the asset lookup requires.
    #[cfg_attr(not(feature = "wry"), allow(dead_code))]
    fn files(inner: &AppInner) -> BTreeMap<String, Vec<u8>> {
        let html = if inner.html.is_empty() {
            SHELL
        } else {
            &inner.html
        };
        let mut files: BTreeMap<String, Vec<u8>> = [
            ("/app.css", inner.style.as_str()),
            ("/app.js", &inner.script),
            ("/index.html", html),
            ("/rattlekit.css", crate::assets::UI_CSS),
            ("/rk-view.css", VIEW_CSS),
            ("/rk-view.js", VIEW_JS),
        ]
        .into_iter()
        .map(|(path, text)| (path.to_owned(), text.as_bytes().to_vec()))
        .collect();
        files.extend(inner.assets.clone());
        files
    }

    #[cfg(feature = "wry")]
    fn run_window(&mut self) -> bool {
        let (config, files) = {
            let inner = self.state.lock();
            (
                Self::config(&self.title, &inner).to_string(),
                Self::files(&inner),
            )
        };
        // The runtime serves `'static` assets; the app runs once per process.
        let entries: Vec<(&'static str, &'static [u8])> = files
            .into_iter()
            .map(|(path, bytes)| (&*path.leak(), &*bytes.leak()))
            .collect();
        let context = crate::Context::from_json(&config, entries.leak(), &[]);
        let on_setup = Arc::clone(&self.state);
        let on_exit = Arc::clone(&self.state);
        crate::trace(format_args!("opening the window"));
        let result = crate::Builder::new()
            .invoke_handler(RtHandler {
                state: Arc::clone(&self.state),
            })
            .on_setup(move |handle, _| on_setup.lock().handle = Some(handle.clone()))
            .on_exit(move |_| on_exit.close())
            .run(context);
        self.state.lock().handle = None;
        match result {
            Ok(()) => true,
            Err(error) => {
                eprintln!("rattlekit: cannot run the app: {error}");
                false
            }
        }
    }

    // Events, for apps with their own page.

    fn record_and_emit(&mut self, event: &str, payload: Value) {
        self.state.lock().last_event = format!("{event}:{payload}");
        // Errors mean there is no window yet, so no listener either.
        let _ = crate::event::emit_to_frontend(event, payload);
    }

    /// Emits an event with a JSON payload to the frontend.
    pub fn emit(app: &mut Self, event: &str, payload_json: &str) {
        let value = serde_json::from_str(payload_json).unwrap_or(Value::Null);
        app.record_and_emit(event, value);
    }

    /// Whether the last reply contains `needle` (for headless tests).
    pub fn last_reply_contains(app: &App, needle: &str) -> bool {
        app.state.lock().last_reply.contains(needle)
    }

    /// Whether the last emitted event contains `needle` (for headless tests).
    pub fn last_event_contains(app: &App, needle: &str) -> bool {
        app.state.lock().last_event.contains(needle)
    }
}

#[cfg(feature = "wry")]
fn report(result: Result<(), crate::Error>) {
    if let Err(error) = result {
        eprintln!("rattlekit: {error}");
    }
}

impl Command {
    /// Returns `true` if this handle holds a real command.
    pub fn is_valid(cmd: &Self) -> bool {
        cmd.valid
    }

    /// The command or action name.
    pub fn name(cmd: &Self) -> &str {
        &cmd.name
    }

    /// Whether this is the command `name`.
    pub fn is(cmd: &Self, name: &str) -> bool {
        cmd.valid && cmd.name == name
    }

    /// The payload as JSON text.
    pub fn payload(cmd: &Self) -> &str {
        &cmd.raw
    }

    /// The value set on the widget that fired, or `""`.
    pub fn value(cmd: &Self) -> &str {
        data::text_at(&cmd.payload, "value")
    }

    /// The text of the field or payload key `key`, or `""`.
    pub fn text<'a>(cmd: &'a Self, key: &str) -> &'a str {
        data::text_at(&cmd.payload, key)
    }

    /// The whole number at `key` (typed text parses), or `default`.
    pub fn int(cmd: &Self, key: &str, default: i64) -> i64 {
        data::int_at(&cmd.payload, key, default)
    }

    /// The number at `key` (typed text parses), or `default`.
    pub fn float(cmd: &Self, key: &str, default: f64) -> f64 {
        data::float_at(&cmd.payload, key, default)
    }

    /// Whether the checkbox or payload key `key` is on.
    pub fn flag(cmd: &Self, key: &str) -> bool {
        data::flag_at(&cmd.payload, key)
    }

    /// A copy of the whole payload, to walk nested values.
    pub fn data(cmd: &Self) -> Json {
        Json(cmd.payload.clone())
    }

    fn finish(cmd: &mut Self, result: Result<Value, InvokeError>) {
        cmd.state.lock().last_reply = match &result {
            Ok(value) => value.to_string(),
            Err(error) => format!("error:{error}"),
        };
        if let Some(tx) = cmd.reply_tx.take() {
            let _ = tx.send(result);
        }
    }

    /// Completes the command with a JSON string; `false` if it is not JSON.
    pub fn reply(cmd: &mut Self, json: &str) -> bool {
        let Ok(value) = serde_json::from_str::<Value>(json) else {
            return false;
        };
        Self::finish(cmd, Ok(value));
        true
    }

    /// Completes the command with a built [`Json`] value.
    pub fn reply_json(cmd: &mut Self, json: &Json) {
        Self::finish(cmd, Ok(json.0.clone()));
    }

    /// Completes the command with a plain string.
    pub fn reply_text(cmd: &mut Self, text: &str) {
        Self::finish(cmd, Ok(text.into()));
    }

    /// Rejects the command with an application error message.
    pub fn reply_err(cmd: &mut Self, message: &str) {
        Self::finish(cmd, Err(app_error("rattle_error", message)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_command_roundtrip_and_acl() {
        let mut app = App::new("Hello from Rattle");
        // Nothing is allowed until the app says so.
        assert!(!App::push_command(&mut app, "greet", "{}"));
        App::allow(&mut app, "greet");
        App::allow(&mut app, "rk_view_other");

        assert!(!App::push_command(&mut app, "forbidden", "{}"));
        assert!(!App::push_command(&mut app, "rk_view_other", "{}"));
        assert!(App::push_command(&mut app, "greet", "{\"name\":\"world\"}"));
        assert_eq!(App::pending_count(&app), 1);
        assert!(App::wait_command(&mut app));

        let mut cmd = App::next_command(&mut app);
        assert!(Command::is(&cmd, "greet"));
        assert_eq!(Command::text(&cmd, "name"), "world");
        assert_eq!(Command::payload(&cmd), "{\"name\":\"world\"}");
        assert!(!Command::reply(&mut cmd, "not json"));
        assert!(Command::reply(&mut cmd, "{\"message\":\"hello\"}"));
        assert!(App::last_reply_contains(&app, "hello"));

        App::emit(&mut app, "tick", "{\"n\":1}");
        assert!(App::last_event_contains(&app, "tick"));

        assert!(!Command::is_valid(&App::next_command(&mut app)));
        App::close(&mut app);
        assert!(!App::wait_command(&mut app));
    }

    #[test]
    fn only_actions_on_screen_reach_the_app() {
        let mut app = App::new("t");
        App::render(&mut app, View::button("Add", "add"));
        assert!(App::view_contains(&app, "Add"));
        let page = RtHandler {
            state: Arc::clone(&app.state),
        };
        let action = |name: &str| {
            page.action(&serde_json::json!({
                "action": name, "value": "7",
                "fields": { "draft": "milk", "done": true }
            }))
        };
        assert!(action("delete_everything").is_err());
        action("add").unwrap();
        let cmd = App::next_command(&mut app);
        assert!(Command::is(&cmd, "add"));
        assert_eq!(Command::text(&cmd, "draft"), "milk");
        assert_eq!(Command::int(&cmd, "value", 0), 7);
        assert!(Command::flag(&cmd, "done"));
        App::reset_field(&mut app, "draft");
        App::render(&mut app, View::button("Add", "add"));
        let document = app.state.lock().document();
        assert_eq!(document["resets"]["draft"], document["revision"]);

        // Still accepted for one render after its button goes away.
        App::render(&mut app, View::column());
        action("add").unwrap();
        App::render(&mut app, View::column());
        assert!(action("add").is_err());

        App::shortcut(&mut app, "Ctrl+S", "save");
        action("save").unwrap();
    }

    #[test]
    fn a_custom_command_waits_for_the_reply() {
        let mut app = App::new("t");
        let page = RtHandler {
            state: Arc::clone(&app.state),
        };
        let mut worker = App::clone_handle(&app);
        let thread = std::thread::spawn(move || {
            App::wait_command(&mut worker);
            Command::reply_text(&mut App::next_command(&mut worker), "pong");
            App::wait_command(&mut worker);
            // Dropped without a reply.
            drop(App::next_command(&mut worker));
        });
        assert_eq!(page.command("ping", Value::Null).unwrap(), "pong");
        let error = page.command("ping", Value::Null).unwrap_err();
        assert!(error.to_string().contains("dropped"), "{error}");
        thread.join().unwrap();
        App::close(&mut app);
    }

    #[test]
    fn a_timer_ticks_without_piling_up_and_stops_on_close() {
        let mut app = App::new("t");
        App::every(&mut app, 10, "tick");
        assert!(App::wait_command(&mut app));
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(App::pending_count(&app), 1);
        assert!(Command::is(&App::next_command(&mut app), "tick"));
        App::close(&mut app);
        assert!(!App::wait_command(&mut app));
    }

    #[test]
    fn app_files_override_the_built_in_ones() {
        let mut app = App::new("t");
        App::set_style(&mut app, "body{}");
        App::add_asset(&mut app, "logo.svg", b"<svg/>");
        App::add_asset(&mut app, "/rattlekit.css", b"mine");
        let inner = app.state.lock();
        let files = App::files(&inner);
        assert_eq!(files["/logo.svg"], b"<svg/>");
        assert_eq!(files["/rattlekit.css"], b"mine");
        assert_eq!(files["/app.css"], b"body{}");
        assert!(String::from_utf8_lossy(&files["/index.html"]).contains("rk-root"));
        let config = App::config("t", &inner);
        let config: rattlekit_config::Config = serde_json::from_value(config).unwrap();
        config.validate().unwrap();
    }

    /// Every piece of a stream, up to and including the last.
    fn drain(app: &mut App) -> Vec<Command> {
        let mut pieces = Vec::new();
        while App::wait_command(app) {
            let piece = App::next_command(app);
            let done = Command::flag(&piece, "done");
            pieces.push(piece);
            if done {
                break;
            }
        }
        pieces
    }

    #[test]
    fn text_streams_word_by_word_and_stops_when_cancelled() {
        let mut app = App::new("t");
        let id = App::stream_text(&mut app, "one two", 1, "piece");
        let pieces = drain(&mut app);
        let words: Vec<_> = pieces.iter().map(Command::value).collect();
        assert_eq!(words, ["one ", "two", ""]);
        assert_eq!(Command::int(&pieces[0], "stream", 0), id as i64);

        let long = "w ".repeat(1000);
        let id = App::stream_text(&mut app, &long, 1, "piece");
        assert!(App::wait_command(&mut app));
        App::cancel_stream(&mut app, id);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(App::pending_count(&app), 0);
    }

    #[cfg(feature = "http")]
    #[test]
    fn post_streams_the_reply_line_by_line() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", server.local_addr().unwrap());
        let answers = [
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\ndata: a\n\ndata: b\n",
            "HTTP/1.1 401 Unauthorized\r\nConnection: close\r\n\r\nno key",
        ];
        let thread = std::thread::spawn(move || {
            for answer in answers {
                let (mut socket, _) = server.accept().unwrap();
                let mut request = Vec::new();
                let mut byte = [0];
                while !request.ends_with(b"{\"q\":1}") {
                    socket.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                assert!(String::from_utf8_lossy(&request).contains("x-api-key: k"));
                socket.write_all(answer.as_bytes()).unwrap();
            }
        });
        let mut headers = Json::object();
        Json::set_text(&mut headers, "x-api-key", "k");
        let body = Json::parse("{\"q\":1}");
        let mut app = App::new("t");

        App::stream_post(&mut app, &url, &headers, &body, "piece");
        let pieces = drain(&mut app);
        let lines: Vec<_> = pieces.iter().map(Command::value).collect();
        assert_eq!(lines, ["data: a", "data: b", ""]);
        assert_eq!(Command::text(&pieces[2], "error"), "");

        App::stream_post(&mut app, &url, &headers, &body, "piece");
        let pieces = drain(&mut app);
        assert_eq!(Command::int(&pieces[0], "status", 0), 401);
        assert_eq!(Command::text(&pieces[0], "error"), "no key");
        thread.join().unwrap();
    }
}
