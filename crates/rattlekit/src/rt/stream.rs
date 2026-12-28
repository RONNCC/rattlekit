//! Text that arrives a piece at a time: the lines of an HTTP reply, or a string
//! played out word by word. Each piece is a command, so the app draws it the
//! way it draws everything else.
//!
//! The command's value is the piece. The last one has `done` set and, when
//! something went wrong, `error`.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use crate::serde_json::{self, Value};

use super::{AppState, Json, Pending};

/// The streams still wanted.
#[derive(Default)]
pub(super) struct Streams {
    live: HashSet<u64>,
    last: u64,
}

/// One running stream's way to the app.
struct Sink {
    state: Arc<AppState>,
    action: String,
    id: u64,
}

impl Sink {
    /// Queues one piece. `false` once the stream was cancelled or the app
    /// closed, and then nothing is queued.
    fn send(&self, value: &str, done: bool, status: u16, error: &str) -> bool {
        let mut inner = self.state.lock();
        if inner.closed || !inner.streams.live.contains(&self.id) {
            return false;
        }
        if done {
            inner.streams.live.remove(&self.id);
        }
        let pending = Pending {
            name: self.action.clone(),
            payload: serde_json::json!({
                "value": value,
                "stream": self.id,
                "done": done,
                "status": status,
                "error": error,
            }),
            reply_tx: None,
        };
        self.state.push(&mut inner, pending);
        true
    }
}

/// Runs `work` on its own thread and returns the stream's number, from 1.
fn start(state: &Arc<AppState>, action: &str, work: impl FnOnce(&Sink) + Send + 'static) -> u64 {
    let id = {
        let mut inner = state.lock();
        inner.streams.last += 1;
        let id = inner.streams.last;
        inner.streams.live.insert(id);
        id
    };
    let sink = Sink {
        state: Arc::clone(state),
        action: action.to_owned(),
        id,
    };
    std::thread::spawn(move || work(&sink));
    id
}

pub(super) fn cancel(state: &AppState, id: u64) {
    let mut inner = state.lock();
    inner.streams.live.remove(&id);
    // Pieces already queued would otherwise still be drawn.
    inner
        .queue
        .retain(|p| p.payload.get("stream").and_then(Value::as_u64) != Some(id));
}

/// Plays `text` out a word every `millis` milliseconds.
pub(super) fn text(state: &Arc<AppState>, text: &str, millis: u64, action: &str) -> u64 {
    let text = text.to_owned();
    start(state, action, move |sink| {
        for word in text.split_inclusive(' ') {
            std::thread::sleep(Duration::from_millis(millis));
            if !sink.send(word, false, 200, "") {
                return;
            }
        }
        sink.send("", true, 200, "");
    })
}

/// `headers` is an object of strings.
pub(super) fn post(
    state: &Arc<AppState>,
    url: &str,
    headers: &Json,
    body: &Json,
    action: &str,
) -> u64 {
    let url = url.to_owned();
    let headers = headers.0.as_object().cloned().unwrap_or_default();
    let body = body.0.to_string();
    start(state, action, move |sink| {
        http::post(sink, &url, &headers, &body)
    })
}

#[cfg(feature = "http")]
mod http {
    use std::io::{BufRead, BufReader, Read};
    use std::time::Duration;

    use super::{Sink, Value};

    /// The most of an error reply that is kept.
    const ERROR_LIMIT: u64 = 16 * 1024;

    pub(super) fn post(
        sink: &Sink,
        url: &str,
        headers: &serde_json::Map<String, Value>,
        body: &str,
    ) {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            // A redirect would take the headers, keys included, elsewhere.
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(120)))
            .build()
            .into();
        let mut request = agent.post(url);
        for (name, value) in headers {
            if let Some(value) = value.as_str() {
                request = request.header(name.as_str(), value);
            }
        }
        // ureq's errors name the address and the cause, never a header.
        let mut response = match request.send(body) {
            Ok(response) => response,
            Err(error) => {
                sink.send("", true, 0, &error.to_string());
                return;
            }
        };
        let status = response.status().as_u16();
        let reader = response.body_mut().as_reader();
        if !(200..300).contains(&status) {
            let mut answer = String::new();
            let _ = reader.take(ERROR_LIMIT).read_to_string(&mut answer);
            let message = if answer.trim().is_empty() {
                format!("the server answered {status}")
            } else {
                answer
            };
            sink.send("", true, status, &message);
            return;
        }
        for line in BufReader::new(reader).lines() {
            match line {
                Ok(line) if line.is_empty() => {}
                Ok(line) => {
                    if !sink.send(&line, false, status, "") {
                        return;
                    }
                }
                Err(error) => {
                    sink.send("", true, status, &error.to_string());
                    return;
                }
            }
        }
        sink.send("", true, status, "");
    }
}

#[cfg(not(feature = "http"))]
mod http {
    use super::{Sink, Value};

    pub(super) fn post(sink: &Sink, _: &str, _: &serde_json::Map<String, Value>, _: &str) {
        sink.send(
            "",
            true,
            0,
            "this build has no HTTP: enable rattlekit's `http` feature",
        );
    }
}
