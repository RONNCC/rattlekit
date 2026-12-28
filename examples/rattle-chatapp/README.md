# ChatApp

![ChatApp running](../../docs/images/chatapp.jpg)

A small chat app written in Rattle: a list of chats, message bubbles, replies
that stream in, and a box to type in. No HTML or JavaScript.

To try it without building anything, download `chatapp-deb` from the latest
[Rattle workflow run](https://github.com/RONNCC/rattlekit/actions/workflows/rattle.yml?query=branch%3Amaster)
(you have to be signed in to GitHub), unzip it, and on x86-64 Ubuntu 24.04 or
newer:

```sh
sudo apt install ./chatapp_0.1.0_amd64.deb
chatapp
```

To change it and build it yourself:

```sh
rattlekit setup   # once per machine: installs the Rattle compiler
rattlekit dev     # from this folder
```

Out of the box it is a **demo**: the replies are written into the app and
marked "demo reply".

For real replies, give it your own credentials for the
[Claude API](https://platform.claude.com) before starting it. API use is billed
to your account.

```sh
ant auth login   # sign in with the Anthropic CLI: https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart
export ANTHROPIC_AUTH_TOKEN=$(ant auth print-credentials --access-token)
# or, with an API key:
export ANTHROPIC_API_KEY=...
rattlekit dev
```

If Claude Code says its own `/login` is expiring or has ended, run `/login`
before going on, or it can switch to this sign-in without asking, which sends
this conversation to your Console organization and bills it.

The token from `ant` expires after a while; export it again then.

| Variable | For |
|---|---|
| `CHATAPP_MODEL` | another model than `claude-opus-5-6` |
| `ANTHROPIC_BASE_URL` | another server with the same API |

With the default model the request also asks the API to hand a declined prompt
to a fallback model (`fallbacks: "default"`).

The key is only read from the environment and sent to that server. Chats are
saved in `~/.local/share/com.example.chatapp/store.json`.

- `src/main.rt`: state, screen and what each action does.
- `src/model.rt`: the API request and its stream, and the demo replies.
- `src/chats.rt`: the conversations and saving them.
- `src/style.rt`: the look.

Ctrl+N starts a chat and Esc stops a reply.
