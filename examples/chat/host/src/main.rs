//! Chat demo host: conversations in memory, the reply streamed as events.
//!
//! The assistant is a canned local responder, not a model.

use std::{
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rattlekit::ipc::{Invoke, InvokeError, InvokeResponse};
use serde_json::{json, Value};

struct Message {
    role: &'static str,
    text: String,
}

struct Conversation {
    id: u64,
    title: String,
    messages: Vec<Message>,
    updated_at: u64,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Conversation {
    fn new(id: u64, title: &str) -> Self {
        Self { id, title: title.into(), messages: Vec::new(), updated_at: now() }
    }

    fn summary(&self) -> Value {
        json!({ "id": self.id, "title": self.title, "count": self.messages.len(), "updated_at": self.updated_at })
    }
}

struct Chat {
    next_id: u64,
    conversations: Vec<Conversation>,
}

static CHAT: OnceLock<Mutex<Chat>> = OnceLock::new();

fn chat() -> &'static Mutex<Chat> {
    CHAT.get_or_init(|| {
        let mut welcome = Conversation::new(1, "Welcome");
        welcome.messages.push(Message {
            role: "assistant",
            text: "Hi. I am the demo responder that ships with this Chat example, not a model. \
                   Ask me anything and I will answer from a canned script. Try naming a RattleKit \
                   command, like chat_send or emit, and I will describe it."
                .into(),
        });
        Mutex::new(Chat { next_id: 2, conversations: vec![welcome] })
    })
}

fn locked() -> std::sync::MutexGuard<'static, Chat> {
    chat().lock().unwrap_or_else(|e| e.into_inner())
}

fn field<'a>(invoke: &'a Invoke, key: &str) -> Option<&'a str> {
    invoke.payload().get(key).and_then(Value::as_str)
}

fn conversation_id(invoke: &Invoke) -> Result<u64, InvokeError> {
    invoke
        .payload()
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| InvokeError::InvalidPayload("missing id".into()))
}

/// The canned reply: deterministic, keyed on the user's text.
fn reply_for(text: &str) -> String {
    let lower = text.to_lowercase();
    let known: [(&str, &str); 6] = [
        (
            "chat_send",
            "`chat_send` {id, text} appends your message and returns an ack. The reply then arrives \
             as `chat:chunk` events, one word at a time, and `chat:done` closes the stream.",
        ),
        (
            "chat_list",
            "`chat_list` returns every conversation as {id, title, count}. Titles come from the \
             first thing you say in a conversation.",
        ),
        (
            "chat_history",
            "`chat_history` {id} returns the stored messages of one conversation, oldest first.",
        ),
        (
            "chat_new",
            "`chat_new` creates an empty conversation and returns its id. `chat_delete` {id} removes \
             one for good.",
        ),
        (
            "emit",
            "`emit` is how the host pushes events: `rattlekit::event::emit_to_frontend(name, payload)` \
             from any thread, and the page listens with `window.rattlekit.listen(name, cb)`.",
        ),
        (
            "invoke",
            "`invoke` is the call direction: `window.rattlekit.invoke(command, payload)` returns a \
             Promise. Every command it names must be allow-listed in `capabilities/default.json`.",
        ),
    ];
    for (key, answer) in known {
        if lower.contains(key) {
            return answer.into();
        }
    }
    if lower.contains('?') {
        return "Good question. I am a demo responder with a small script, so I cannot really \
                reason about it. Try asking about `chat_send`, `chat_list`, `chat_history`, \
                `chat_new`, `emit` or `invoke`."
            .into();
    }
    format!(
        "You said “{}”. I am a demo responder, not a model: my answers are canned. Try asking \
         about a RattleKit command such as `chat_send`, `chat_list` or `emit`.",
        text.trim()
    )
}

fn title_for(text: &str) -> String {
    let mut title: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.chars().count() > 34 {
        let cut: String = title.chars().take(34).collect();
        title = format!("{}…", cut.trim_end());
    }
    title
}

#[rattlekit::command(raw)]
fn chat_new(_invoke: Invoke) -> InvokeResponse {
    let mut chat = locked();
    let id = chat.next_id;
    chat.next_id += 1;
    chat.conversations.push(Conversation::new(id, "New chat"));
    Ok(json!({ "id": id }))
}

#[rattlekit::command(raw)]
fn chat_list(_invoke: Invoke) -> InvokeResponse {
    let chat = locked();
    // Most recent first, like every chat sidebar.
    let mut sorted: Vec<&Conversation> = chat.conversations.iter().collect();
    sorted.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(b.id.cmp(&a.id)));
    let list: Vec<Value> = sorted.into_iter().map(Conversation::summary).collect();
    Ok(json!(list))
}

#[rattlekit::command(raw)]
fn chat_history(invoke: Invoke) -> InvokeResponse {
    let id = conversation_id(&invoke)?;
    let chat = locked();
    let conversation = chat
        .conversations
        .iter()
        .find(|c| c.id == id)
        .ok_or_else(|| InvokeError::InvalidPayload(format!("no conversation {id}")))?;
    let messages: Vec<Value> = conversation
        .messages
        .iter()
        .map(|m| json!({ "role": m.role, "text": m.text }))
        .collect();
    Ok(json!({ "id": id, "title": conversation.title, "messages": messages }))
}

#[rattlekit::command(raw)]
fn chat_send(invoke: Invoke) -> InvokeResponse {
    let id = conversation_id(&invoke)?;
    let text = field(&invoke, "text").unwrap_or("").trim().to_string();
    if text.is_empty() {
        return Err(InvokeError::InvalidPayload("empty message".into()));
    }
    let reply = reply_for(&text);
    {
        let mut chat = locked();
        let conversation = chat
            .conversations
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| InvokeError::InvalidPayload(format!("no conversation {id}")))?;
        if conversation.title == "New chat" {
            conversation.title = title_for(&text);
        }
        conversation.messages.push(Message { role: "user", text });
        conversation.updated_at = now();
    }
    // Stream the reply from a plain thread so the invoke returns at once.
    thread::spawn(move || {
        for word in reply.split_whitespace() {
            thread::sleep(Duration::from_millis(45));
            let chunk = json!({ "id": id, "text": format!("{word} ") });
            if rattlekit::event::emit_to_frontend("chat:chunk", chunk).is_err() {
                return;
            }
        }
        let mut chat = locked();
        if let Some(conversation) = chat.conversations.iter_mut().find(|c| c.id == id) {
            conversation.messages.push(Message { role: "assistant", text: reply });
            conversation.updated_at = now();
        }
        drop(chat);
        let _ = rattlekit::event::emit_to_frontend("chat:done", json!({ "id": id }));
    });
    Ok(json!({ "ack": true, "id": id }))
}

#[rattlekit::command(raw)]
fn chat_delete(invoke: Invoke) -> InvokeResponse {
    let id = conversation_id(&invoke)?;
    let mut chat = locked();
    let before = chat.conversations.len();
    chat.conversations.retain(|c| c.id != id);
    Ok(json!({ "deleted": before != chat.conversations.len() }))
}

fn main() -> rattlekit::Result<()> {
    chat();
    rattlekit::Builder::new()
        .invoke_handler(rattlekit::generate_handler![
            chat_new,
            chat_list,
            chat_history,
            chat_send,
            chat_delete
        ])
        .run(rattlekit::generate_context!())
}
