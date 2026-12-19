//! Command dispatch between frontend and backend.

use std::sync::{mpsc, Arc, Mutex};
use std::thread;

use serde::ser::{Serialize, Serializer};
use serde::Deserialize;
use serde_json::Value;

use crate::acl::Acl;

/// Number of worker threads that run commands off the UI thread.
pub const WORKERS: usize = 2;

/// One message from the frontend: `{id, command, payload}`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invoke {
    id: u32,
    command: String,
    payload: Value,
}

impl Invoke {
    pub fn new(id: u32, command: impl Into<String>, payload: Value) -> Self {
        Self {
            id,
            command: command.into(),
            payload,
        }
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn command(&self) -> &str {
        &self.command
    }

    pub fn payload(&self) -> &Value {
        &self.payload
    }
}

/// What a command returns to the frontend.
pub type InvokeResponse = Result<Value, InvokeError>;

/// Why a command failed. Serialized to the frontend as
/// `{"error": "<message>"}`, plus `code` and `data` for [`InvokeError::App`].
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum InvokeError {
    #[error("command not found")]
    CommandNotFound,
    /// Kept for tests and internal use: [`dispatch`] answers a denied command
    /// with [`InvokeError::CommandNotFound`] so the frontend cannot probe the
    /// allowlist.
    #[error("command not allowed")]
    Denied,
    #[error("backend error")]
    Backend,
    #[error("invalid payload: {0}")]
    InvalidPayload(String),
    /// An app-defined failure: a stable `code`, a human `message`, and any
    /// extra `data`. The frontend rejects the invoke promise with it.
    #[error("{code}: {message}")]
    App {
        code: String,
        message: String,
        data: Value,
    },
}

impl InvokeError {
    pub fn to_json(&self) -> Value {
        match self {
            Self::App {
                code,
                message,
                data,
            } => serde_json::json!({ "error": message, "code": code, "data": data }),
            other => serde_json::json!({ "error": other.to_string() }),
        }
    }
}

impl Serialize for InvokeError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_json().serialize(serializer)
    }
}

/// A command the frontend can call.
pub trait CommandHandler {
    fn handle(&self, invoke: Invoke) -> InvokeResponse;
}

impl<F> CommandHandler for F
where
    F: Fn(Invoke) -> InvokeResponse,
{
    fn handle(&self, invoke: Invoke) -> InvokeResponse {
        self(invoke)
    }
}

/// Largest IPC message the host accepts, in bytes (8 MiB).
///
/// `dispatch` rejects anything longer with an `{"error":"message too large"}`
/// reply, and the worker pool rejects it before queueing, so a hostile or
/// runaway page cannot queue unbounded messages or make the host parse a
/// giant payload.
pub const MAX_MESSAGE_BYTES: usize = 8 * 1024 * 1024;

/// Parse an IPC envelope. `None` for malformed input (bad JSON, missing or unknown fields).
pub fn parse_invoke(raw: &str) -> Option<Invoke> {
    serde_json::from_str(raw).ok()
}

/// Format the host -> JS response: `window.__RATTLER__.resolve(id, ok, payload)`.
pub fn format_response(id: u32, response: &InvokeResponse) -> String {
    match response {
        Ok(payload) => format!("window.__RATTLER__.resolve({id}, true, {payload})"),
        Err(error) => format!(
            "window.__RATTLER__.resolve({id}, false, {})",
            error.to_json()
        ),
    }
}

/// The `id` of a raw message that is not a valid [`Invoke`], so its promise can
/// still be settled. Reads only the id field, without building the payload;
/// `None` if the id is missing or not a `u32`.
fn raw_id(raw: &str) -> Option<u32> {
    #[derive(Deserialize)]
    struct IdOnly {
        id: Option<u64>,
    }
    if let Ok(IdOnly { id: Some(id) }) = serde_json::from_str(raw) {
        return u32::try_from(id).ok();
    }
    // Truncated or otherwise invalid JSON: find the first numeric `"id"` field
    // so its promise is still settled. Best effort, and harmless if wrong: the
    // bridge ignores a response for an id it does not have pending.
    let rest = raw.split_once("\"id\"").map(|(_, rest)| rest)?;
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    let digits = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    rest[..rest.len() - digits.len()].parse().ok()
}

/// The error reply for a message the host cannot dispatch: `None` when the
/// message names no id, since there is no promise to settle.
fn error_reply(raw: &str, error: &str) -> Option<String> {
    let id = raw_id(raw)?;
    Some(format!(
        "window.__RATTLER__.resolve({id}, false, {})",
        serde_json::json!({ "error": error })
    ))
}

/// Logs and replies to an oversized raw message, if it names an id.
/// Returns whether it was oversized.
fn reject_oversized(raw: &str, window: &str, deliver: &Arc<Deliver>) -> bool {
    if raw.len() <= MAX_MESSAGE_BYTES {
        return false;
    }
    eprintln!(
        "rattler: dropping oversized IPC message ({} bytes, max {MAX_MESSAGE_BYTES})",
        raw.len()
    );
    if let Some(reply) = error_reply(raw, "message too large") {
        deliver(window.to_string(), reply);
    }
    true
}

/// Dispatch one invoke and format its response.
///
/// No ACL check: this runs any command. Use [`dispatch`] on any path that a
/// frontend message reaches; this is for benches and tests only.
#[doc(hidden)]
pub fn wrap_command<H: CommandHandler + ?Sized>(handler: &H, invoke: Invoke) -> String {
    let id = invoke.id();
    format_response(id, &handler.handle(invoke))
}

/// Parse a raw IPC string, dispatch it, and return the response script.
/// Malformed input is logged to stderr and answered with an
/// `{"error":"invalid message"}` reply when it names an id.
///
/// No ACL check: this runs any command. Use [`dispatch`] on any path that a
/// frontend message reaches; this is for benches and tests only.
#[doc(hidden)]
pub fn handle_raw<H: CommandHandler + ?Sized>(handler: &H, raw: &str) -> Option<String> {
    let invoke = match parse_or_reply(raw) {
        Ok(invoke) => invoke,
        Err(reply) => return reply,
    };
    Some(wrap_command(handler, invoke))
}

/// [`parse_checked`], or the error reply for a rejected message (see
/// [`error_reply`]).
fn parse_or_reply(raw: &str) -> Result<Invoke, Option<String>> {
    parse_checked(raw).ok_or_else(|| {
        let error = if raw.len() > MAX_MESSAGE_BYTES {
            "message too large"
        } else {
            "invalid message"
        };
        error_reply(raw, error)
    })
}

/// Parses `raw`, logging a message over [`MAX_MESSAGE_BYTES`] or one that is
/// not a valid envelope. `None` for both.
fn parse_checked(raw: &str) -> Option<Invoke> {
    if raw.len() > MAX_MESSAGE_BYTES {
        eprintln!(
            "rattler: dropping oversized IPC message ({} bytes, max {MAX_MESSAGE_BYTES})",
            raw.len()
        );
        return None;
    }
    let invoke = parse_invoke(raw);
    if invoke.is_none() {
        eprintln!("rattler: dropping malformed IPC message");
    }
    invoke
}

/// The request path shared by the IPC callback and tests: parse the
/// envelope, check the window's allowlist, then dispatch.
///
/// A command the window may not run never reaches `handler`; it is answered
/// with [`InvokeError::CommandNotFound`], the same answer as an unknown
/// command, so the frontend cannot tell the allowlist from the handler's
/// command set. Malformed input and messages over [`MAX_MESSAGE_BYTES`] get
/// no response unless they name an id, in which case the promise is settled
/// with an error reply.
pub fn dispatch<H: CommandHandler + ?Sized>(
    handler: &H,
    acl: &Acl,
    window: &str,
    raw: &str,
) -> Option<String> {
    let invoke = match parse_or_reply(raw) {
        Ok(invoke) => invoke,
        Err(reply) => return reply,
    };
    let id = invoke.id();
    let response = if acl.resolve(window, invoke.command()) {
        handler.handle(invoke)
    } else {
        Err(InvokeError::CommandNotFound)
    };
    Some(format_response(id, &response))
}

/// Runs commands on background threads so the UI thread never executes one.
///
/// A command still reaches the app's shared state through [`Manager`], which
/// is `Send + Sync` and captured by the handler. The response goes back
/// through `deliver` as `(window label, response script)`, so the app can
/// evaluate it in the webview of the window that sent the message.
pub struct WorkerPool {
    sender: Option<mpsc::Sender<Command>>,
    workers: Vec<thread::JoinHandle<()>>,
    deliver: Arc<Deliver>,
}

type Job = Box<dyn FnOnce() + Send>;

/// One message on a worker queue: run a job, or exit. `Stop` is queued behind
/// the jobs already sent, so each worker drains them before it exits.
enum Command {
    Run(Job),
    Stop,
}
type Deliver = dyn Fn(String, String) + Send + Sync;

impl WorkerPool {
    /// Starts `size` (at least one) worker threads. `deliver` receives the
    /// window label and the response script from whichever worker finished
    /// the command.
    pub fn new(
        size: usize,
        deliver: impl Fn(String, String) + Send + Sync + 'static,
    ) -> Self {
        let (sender, receiver) = mpsc::channel::<Command>();
        let receiver = Arc::new(Mutex::new(receiver));
        let workers = (0..size.max(1))
            .map(|_| {
                let receiver = Arc::clone(&receiver);
                thread::spawn(move || loop {
                    // The lock guard is a temporary of this statement, so it is
                    // dropped before the job runs: a job never holds the queue
                    // lock, and a panicking one cannot poison it.
                    let command = receiver.lock().expect("worker queue lock").recv();
                    let command = match command {
                        Ok(command) => command,
                        Err(_) => return,
                    };
                    match command {
                        // A panicking command must not kill its worker and
                        // permanently shrink the pool.
                        Command::Run(job) => {
                            if let Err(payload) = std::panic::catch_unwind(
                                std::panic::AssertUnwindSafe(job),
                            ) {
                                let message = payload
                                    .downcast_ref::<&str>()
                                    .map(|s| s.to_string())
                                    .or_else(|| payload.downcast_ref::<String>().cloned())
                                    .unwrap_or_else(|| "non-string panic payload".into());
                                eprintln!("rattler: command panicked: {message}");
                            }
                        }
                        Command::Stop => return,
                    }
                })
            })
            .collect();
        Self {
            sender: Some(sender),
            workers,
            deliver: Arc::new(deliver),
        }
    }

    /// Queues `job`. Returns `false` once the pool is shut down.
    pub fn submit(&self, job: impl FnOnce() + Send + 'static) -> bool {
        match &self.sender {
            Some(sender) => sender.send(Command::Run(Box::new(job))).is_ok(),
            None => false,
        }
    }

    /// Queues one raw IPC message: ACL-check, run, deliver the response.
    /// An oversized message (`raw.len() > MAX_MESSAGE_BYTES`) is answered
    /// here instead of being queued.
    pub fn dispatch<H>(&self, handler: Arc<H>, acl: Arc<Acl>, window: String, raw: String) -> bool
    where
        H: CommandHandler + Send + Sync + 'static,
    {
        if reject_oversized(&raw, &window, &self.deliver) {
            return true;
        }
        let deliver = Arc::clone(&self.deliver);
        self.submit(move || {
            dispatch_and_deliver(&*handler, &acl, &window, &raw, &deliver);
        })
    }

    /// A `'static` copy of [`dispatch`](Self::dispatch) for callbacks that
    /// outlive this pool value (the pool itself stays alive until the app
    /// exits, so its sender does too). `None` once the pool is shut down.
    pub fn submit_handle(&self) -> Option<SubmitHandle> {
        Some(SubmitHandle {
            sender: self.sender.clone()?,
            deliver: Arc::clone(&self.deliver),
        })
    }

    /// Stops accepting jobs and joins the workers.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        if let Some(sender) = self.sender.take() {
            // One Stop per worker. Workers no longer wait for every sender to
            // drop: SubmitHandle clones live on in webview callbacks, so
            // waiting on the channel would hang the join.
            for _ in 0..self.workers.len() {
                let _ = sender.send(Command::Stop);
            }
        }
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

impl Drop for WorkerPool {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Dispatch one raw message on a worker and deliver its reply. A command
/// panic would otherwise leave the frontend promise pending forever: the
/// guard answers it with a backend error, then the pool logs the panic.
fn dispatch_and_deliver<H: CommandHandler + ?Sized>(
    handler: &H,
    acl: &Acl,
    window: &str,
    raw: &str,
    deliver: &Arc<Deliver>,
) {
    let guard = PanicReply {
        deliver: Arc::clone(deliver),
        window,
        raw,
        armed: std::sync::atomic::AtomicBool::new(true),
    };
    if let Some(response) = dispatch(handler, acl, window, raw) {
        deliver(window.to_string(), response);
    }
    guard.disarm();
}

/// On drop without [`disarm`](Self::disarm), delivers a backend-error reply
/// for the in-flight message so a panicking command never leaves the
/// frontend promise pending.
struct PanicReply<'a> {
    deliver: Arc<Deliver>,
    window: &'a str,
    raw: &'a str,
    armed: std::sync::atomic::AtomicBool,
}

impl PanicReply<'_> {
    fn disarm(&self) {
        self.armed
            .store(false, std::sync::atomic::Ordering::Release);
    }
}

impl Drop for PanicReply<'_> {
    fn drop(&mut self) {
        if !self.armed.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        // Only a panic drops this while armed, so the stack is unwinding.
        let Some(invoke) = parse_invoke(self.raw) else {
            return;
        };
        let response = Err(InvokeError::Backend);
        self.deliver
            .as_ref()(self.window.to_string(), format_response(invoke.id(), &response));
    }
}

/// A `'static` handle that queues raw IPC messages on a pool's workers.
#[derive(Clone)]
pub struct SubmitHandle {
    sender: mpsc::Sender<Command>,
    deliver: Arc<Deliver>,
}

impl SubmitHandle {
    /// Queues one raw IPC message: ACL-check, run, deliver the response.
    /// Returns `false` once the pool is shut down.
    /// An oversized message (`raw.len() > MAX_MESSAGE_BYTES`) is answered
    /// here instead of being queued.
    pub fn dispatch<H>(&self, handler: Arc<H>, acl: Arc<Acl>, window: String, raw: String) -> bool
    where
        H: CommandHandler + Send + Sync + ?Sized + 'static,
    {
        if reject_oversized(&raw, &window, &self.deliver) {
            return true;
        }
        let deliver = Arc::clone(&self.deliver);
        self.sender
            .send(Command::Run(Box::new(move || {
                dispatch_and_deliver(&*handler, &acl, &window, &raw, &deliver);
            })))
            .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier};
    use std::time::{Duration, Instant};

    fn handler(invoke: Invoke) -> InvokeResponse {
        match invoke.command() {
            "echo" => Ok(invoke.payload().clone()),
            _ => Err(InvokeError::CommandNotFound),
        }
    }

    /// Allows `echo` for the `main` window only.
    fn acl_main_only() -> Acl {
        let config: rattler_config::config::Config = serde_json::from_str(
            r#"{"productName":"t","version":"0.0.1","identifier":"com.example.t",
                "app":{"security":{"capabilities":[{"identifier":"main","windows":["main"],"permissions":["allow-echo"]}]}}}"#,
        )
        .unwrap();
        Acl::from_config(&config, std::path::Path::new(".")).unwrap()
    }

    #[test]
    fn parses_valid_envelope() {
        let invoke = parse_invoke(r#"{"id":3,"command":"echo","payload":{"a":1}}"#).unwrap();
        assert_eq!(invoke.id(), 3);
        assert_eq!(invoke.command(), "echo");
        assert_eq!(invoke.payload(), &json!({"a": 1}));
    }

    #[test]
    fn rejects_missing_field() {
        assert_eq!(parse_invoke(r#"{"id":3,"command":"echo"}"#), None);
    }

    #[test]
    fn rejects_unknown_field() {
        assert_eq!(
            parse_invoke(r#"{"id":3,"command":"echo","payload":null,"extra":true}"#),
            None
        );
    }

    #[test]
    fn rejects_bad_json() {
        assert_eq!(parse_invoke("{not json"), None);
    }

    #[test]
    fn formats_response_with_id_7() {
        assert_eq!(
            format_response(7, &Ok(json!({"ok": true}))),
            r#"window.__RATTLER__.resolve(7, true, {"ok":true})"#
        );
        assert_eq!(
            format_response(7, &Err(InvokeError::Denied)),
            r#"window.__RATTLER__.resolve(7, false, {"error":"command not allowed"})"#
        );
    }

    #[test]
    fn app_error_round_trips_through_format_response() {
        let error = InvokeError::App {
            code: "NOTE_MISSING".into(),
            message: "no note 42".into(),
            data: json!({ "id": 42 }),
        };
        let script = format_response(9, &Err(error));
        // serde_json without `preserve_order` sorts object keys.
        assert_eq!(
            script,
            r#"window.__RATTLER__.resolve(9, false, {"code":"NOTE_MISSING","data":{"id":42},"error":"no note 42"})"#
        );
        // The payload after `false` is valid JSON with every part kept.
        let payload = script
            .split_once(", false, ")
            .and_then(|(_, rest)| rest.strip_suffix(')'))
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(payload).unwrap(),
            json!({"error": "no note 42", "code": "NOTE_MISSING", "data": {"id": 42}})
        );
    }

    #[test]
    fn wrap_command_dispatches() {
        let ok = wrap_command(&handler, Invoke::new(1, "echo", json!("hi")));
        assert_eq!(ok, r#"window.__RATTLER__.resolve(1, true, "hi")"#);

        let err = wrap_command(&handler, Invoke::new(1, "missing", Value::Null));
        assert_eq!(
            err,
            r#"window.__RATTLER__.resolve(1, false, {"error":"command not found"})"#
        );
    }

    #[test]
    fn handle_raw_drops_malformed() {
        assert_eq!(handle_raw(&handler, "nope"), None);
        assert_eq!(
            handle_raw(&handler, r#"{"id":2,"command":"echo","payload":null}"#).as_deref(),
            Some("window.__RATTLER__.resolve(2, true, null)")
        );
    }

    #[test]
    fn malformed_with_an_id_gets_a_reply() {
        // Bad JSON, and a valid envelope missing a field: both settle the
        // promise instead of leaving it pending.
        assert_eq!(
            handle_raw(&handler, r##"{"id":4,"command":"echo","payload":#}"##).as_deref(),
            Some(r#"window.__RATTLER__.resolve(4, false, {"error":"invalid message"})"#)
        );
        assert_eq!(
            dispatch(&handler, &Acl::default(), "main", r#"{"id":5,"command":"echo"}"#).as_deref(),
            Some(r#"window.__RATTLER__.resolve(5, false, {"error":"invalid message"})"#)
        );
    }

    #[test]
    fn malformed_without_an_id_stays_silent() {
        assert_eq!(dispatch(&handler, &Acl::default(), "main", "{not json"), None);
        assert_eq!(dispatch(&handler, &Acl::default(), "main", r#"{"command":"echo"}"#), None);
        // An id the envelope cannot carry is not one either.
        assert_eq!(
            dispatch(&handler, &Acl::default(), "main", r#"{"id":-1,"command":"echo","payload":null}"#),
            None
        );
    }

    #[test]
    fn oversized_message_is_rejected_with_a_reply() {
        assert_eq!(MAX_MESSAGE_BYTES, 8 * 1024 * 1024);
        let pad = "x".repeat(MAX_MESSAGE_BYTES);
        let raw = format!(r#"{{"id":6,"command":"echo","payload":"{pad}"}}"#);
        assert!(raw.len() > MAX_MESSAGE_BYTES);
        assert_eq!(
            dispatch(&handler, &Acl::default(), "main", &raw).as_deref(),
            Some(r#"window.__RATTLER__.resolve(6, false, {"error":"message too large"})"#)
        );

        // The bound is on bytes, so exactly the limit still goes through.
        let head = r#"{"id":8,"command":"echo","payload":""#;
        let tail = r#""}"#;
        let exact = format!(
            "{head}{}{tail}",
            "x".repeat(MAX_MESSAGE_BYTES - head.len() - tail.len())
        );
        assert_eq!(exact.len(), MAX_MESSAGE_BYTES);
        assert!(dispatch(&handler, &Acl::default(), "main", &exact).is_some());

        // No id: nothing to settle, still silent.
        assert_eq!(dispatch(&handler, &Acl::default(), "main", &"x".repeat(MAX_MESSAGE_BYTES + 1)), None);
    }

    #[test]
    fn worker_pool_rejects_an_oversized_message_without_queueing() {
        let (tx, rx) = mpsc::channel::<String>();
        let pool = WorkerPool::new(1, move |_window: String, script: String| {
            tx.send(script).unwrap();
        });
        let raw = format!(r#"{{"id":9,"command":"echo","payload":"{}"}}"#, "x".repeat(MAX_MESSAGE_BYTES));
        assert!(pool.dispatch(Arc::new(handler as fn(Invoke) -> InvokeResponse), Arc::new(Acl::default()), "main".into(), raw));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).expect("no reply for an oversized message"),
            r#"window.__RATTLER__.resolve(9, false, {"error":"message too large"})"#
        );
        pool.shutdown();
    }

    #[test]
    fn dispatch_checks_acl_before_handler() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        let counting = move |invoke: Invoke| {
            counted.fetch_add(1, Ordering::SeqCst);
            handler(invoke)
        };
        let acl = acl_main_only();
        let raw = r#"{"id":1,"command":"echo","payload":"hi"}"#;

        assert_eq!(
            dispatch(&counting, &acl, "main", raw).unwrap(),
            r#"window.__RATTLER__.resolve(1, true, "hi")"#
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Another window is not covered by the capability: denied, not run,
        // and answered exactly like an unknown command.
        assert_eq!(
            dispatch(&counting, &acl, "settings", raw).unwrap(),
            r#"window.__RATTLER__.resolve(1, false, {"error":"command not found"})"#
        );
        // The command itself is not allowed even in "main".
        assert_eq!(
            dispatch(&counting, &acl, "main", r#"{"id":2,"command":"other","payload":null}"#)
                .unwrap(),
            r#"window.__RATTLER__.resolve(2, false, {"error":"command not found"})"#
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn dispatch_with_empty_acl_denies_everything() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        let counting = move |invoke: Invoke| {
            counted.fetch_add(1, Ordering::SeqCst);
            handler(invoke)
        };
        assert_eq!(
            dispatch(&counting, &Acl::default(), "main", r#"{"id":1,"command":"echo","payload":null}"#)
                .unwrap(),
            r#"window.__RATTLER__.resolve(1, false, {"error":"command not found"})"#
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn worker_pool_returns_before_a_slow_command_finishes() {
        let started = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let done = Arc::new(AtomicBool::new(false));
        let pool = WorkerPool::new(1, |_window, _script| {});

        let (job_started, job_release, job_done) =
            (started.clone(), release.clone(), done.clone());
        let start = Instant::now();
        assert!(pool.submit(move || {
            job_started.wait();
            job_release.wait();
            job_done.store(true, Ordering::SeqCst);
        }));
        // submit returned while the job is still blocked on the worker.
        assert!(start.elapsed() < Duration::from_secs(5));
        started.wait();
        assert!(!done.load(Ordering::SeqCst));
        release.wait();
        pool.shutdown();
        assert!(done.load(Ordering::SeqCst));
    }

    #[test]
    fn worker_pool_delivers_the_response() {
        let delivered = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&delivered);
        let pool = WorkerPool::new(2, move |window, script| {
            assert_eq!(window, "main");
            sink.lock().unwrap().push(script);
        });
        assert!(pool.dispatch(
            Arc::new(handler as fn(Invoke) -> InvokeResponse),
            Arc::new(acl_main_only()),
            "main".into(),
            r#"{"id":5,"command":"echo","payload":1}"#.into(),
        ));
        let wait = Instant::now();
        while delivered.lock().unwrap().is_empty() && wait.elapsed() < Duration::from_secs(5) {
            thread::yield_now();
        }
        assert_eq!(
            delivered.lock().unwrap().as_slice(),
            [r#"window.__RATTLER__.resolve(5, true, 1)"#]
        );
        pool.shutdown();
    }

    #[test]
    fn denied_and_unknown_commands_look_the_same() {
        let acl = acl_main_only();
        let denied = dispatch(
            &handler,
            &acl,
            "settings",
            r#"{"id":1,"command":"echo","payload":null}"#,
        );
        let unknown = dispatch(
            &handler,
            &acl,
            "main",
            r#"{"id":1,"command":"missing","payload":null}"#,
        );
        assert_eq!(denied, unknown);
    }

    #[test]
    fn worker_pool_drops_with_a_live_submit_handle() {
        let pool = WorkerPool::new(1, |_, _| {});
        let handle = pool.submit_handle().unwrap();
        let (done, finished) = mpsc::channel();
        let joiner = thread::spawn(move || {
            drop(pool);
            // The handle's sender clone outlives the pool: the workers must
            // still exit, or this thread never reaches the send.
            let _ = handle;
            done.send(()).unwrap();
        });
        finished
            .recv_timeout(Duration::from_secs(5))
            .expect("dropping the pool with a live SubmitHandle deadlocked");
        joiner.join().unwrap();
    }

    #[test]
    fn panicking_job_does_not_stop_later_jobs() {
        let pool = WorkerPool::new(1, |_, _| {});
        let (done, finished) = mpsc::channel();
        assert!(pool.submit(|| panic!("boom")));
        assert!(pool.submit(move || done.send(()).unwrap()));
        finished
            .recv_timeout(Duration::from_secs(5))
            .expect("a panicking job killed its worker");
        pool.shutdown();
    }

    #[test]
    fn panicking_command_still_answers_the_frontend() {
        let (tx, rx) = mpsc::channel::<String>();
        let pool = WorkerPool::new(1, move |_window: String, script: String| {
            tx.send(script).unwrap();
        });
        let acl = Arc::new(acl_main_only());
        let handler: Arc<fn(Invoke) -> InvokeResponse> = Arc::new(|_| panic!("boom"));
        assert!(pool.dispatch(handler, acl, "main".into(), r#"{"id":5,"command":"echo","payload":null}"#.into()));
        let reply = rx.recv_timeout(Duration::from_secs(5)).expect("no reply after a panic");
        assert_eq!(
            reply,
            r#"window.__RATTLER__.resolve(5, false, {"error":"backend error"})"#
        );
        pool.shutdown();
    }

    #[test]
    fn worker_pool_refuses_jobs_once_stopped() {
        let mut pool = WorkerPool::new(1, |_, _| {});
        assert!(pool.submit(|| {}));
        pool.stop();
        assert!(!pool.submit(|| {}));
    }
}
