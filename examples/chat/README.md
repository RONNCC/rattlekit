# chat

A ChatGPT-like chat app on RattleKit 0.0.1: a sidebar of conversations, a
streaming transcript, and a composer.

The assistant is a **canned local responder**, not a model. It answers from a
short deterministic script, says so, and suggests RattleKit commands to try.

## What it shows

- **IPC invoke.** `window.rattlekit.invoke(command, payload)` (a Promise) calls
  the host commands `chat_new`, `chat_list`, `chat_history`, `chat_send` and
  `chat_delete`.
- **Events.** `chat_send` returns an ack at once and streams the reply word by
  word from a spawned thread:
  `rattlekit::event::emit_to_frontend("chat:chunk", json!({"id", "text"}))`,
  ending with `chat:done`. The page listens with
  `window.rattlekit.listen(name, cb)` and appends the chunks.
- **ACL.** Every command in `generate_handler!` is allow-listed in
  `capabilities/default.json` (`allow-chat-new`, …, `core:default` for
  listen). Anything else is denied.
- **State.** Conversations live in a `static Mutex<Chat>` inside the host:
  in memory only, gone when the app closes. The first conversation is seeded
  with a welcome message; a conversation's title becomes the first user
  message.

## Layout

```
chat/
├── rattlekit.json              window "main" 1120x760, ui/ as frontend
├── capabilities/default.json what the webview may call
├── host/
│   ├── Cargo.toml
│   ├── build.rs              rattlekit_build::build()
│   └── src/main.rs           commands, in-memory state, streaming thread
└── ui/
    ├── index.html
    ├── styles.css
    └── main.js
```

## Build and run

```sh
cd examples/chat/host
RATTLEKIT_CONFIG=../rattlekit.json cargo run
```

A 1120×760 window titled **Chat** opens. Type a message and press Enter
(Shift+Enter adds a new line). The reply streams in; the sidebar title updates
from your first message. Hover a conversation to delete it.

No backend library is linked, so the host's own Rust commands answer.
