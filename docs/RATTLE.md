# Writing apps in Rattle

A RattleKit app is a [Rattle](https://github.com/anthropics/rattle) program.
Your state lives in Rattle, you describe the screen with widgets, and each
thing the user does comes back to you as a command. No HTML or JavaScript is
needed.

```sh
rattlekit setup    # once per machine: installs the Rattle compiler
rattlekit init my-app && cd my-app
rattlekit dev      # build and open the window, again after each save in src/
rattlekit build    # leave the executable in target/rattle/
rattlekit bundle   # package it as a .deb in target/bundle/
```

## The toolchain

Rattle publishes no releases and runs on **x86-64 Linux with AVX2 only**.
`rattlekit setup` installs the compiler that this repository's CI builds from
Rattle's source, without proof checking, into `~/.local/share/rattlekit`. It
downloads through the [GitHub CLI](https://cli.github.com), because GitHub only
gives workflow artifacts to a signed-in user (`gh auth login`). Only builds of
this repository's main branch are accepted.

Without `gh`, download `rattle-compiler` from a
[Rattle workflow run](https://github.com/RONNCC/rattlekit/actions/workflows/rattle.yml?query=branch%3Amaster)
in the browser and run `rattlekit setup --from rattle-compiler.zip`.

To build the compiler yourself (about six hours on four cores and 16 GiB):

```sh
git clone https://github.com/anthropics/rattle
rattlekit/scripts/rattle-toolchain.sh rattle 1
rattlekit/scripts/rattle-toolchain.sh rattle 2
export RATTLE_STAGE=$PWD/rattle/rattle/build/stage2
```

`RATTLE_STAGE` wins over what `setup` installed. `rattlekit doctor` says which
compiler it finds. On macOS or Windows use `rattlekit init --rust`, which
writes a Rust app on the same runtime.

## The shape of an app

An app is a type that implements `ui::Program`, handed to `ui::start`:

```rattle
#![dialect(Rust)]

#[macro_use]
mod ui;

struct Counter {
    count: i64,
}

impl ui::Program for Counter {
    fn view(&self) -> ui::View {
        col![
            ui::heading("hello"),
            ui::number(self.count),
            row![ui::button("-1", "less"), ui::primary_button("+1", "more")],
        ]
    }

    fn update(&mut self, _app: &mut ui::App, command: &ui::Command) {
        if ui::is(command, "more") {
            self.count += 1;
        } else if ui::is(command, "less") {
            self.count -= 1;
        }
    }
}

fn main() -> u8 {
    ui::start("hello", Counter { count: 0 })
}
```

- `view` draws the state. `col!`, `row!` and `card!` hold widgets; for a list,
  make one and `ui::add` to it in a loop.
- `update` gets one command for each thing the user does.
- `setup`, which you may leave out, runs before the window opens: size,
  shortcuts and timers.

`ui.rt` is the whole API, and the code behind `start` and the macros. `init`
writes it, and `rattle shims` checks every signature in it against the Rust
library.

## What there is

| Need | Functions |
|---|---|
| Layout | `column`, `row`, `card`, `grid`, `modal`, `spacer`, `divider` |
| Text | `heading`, `subheading`, `text`, `muted`, `markdown`, `number`, `counted`, `code`, `badge`, `image` |
| Controls | `button`, `primary_button`, `danger_button`, `tab`, `input`, `password`, `textarea`, `checkbox`, `select`, `slider`, `progress` |
| Tables | `table`, `table_row`, `heading_cell`, `cell` |
| Composing | `col!`, `row!`, `card!`, `add`, `class`, `key`, `set_value`, `disable` |
| Reading a command | `is`, `value_of`, `text_of`, `int_of`, `float_of`, `flag_of`, `data_of` |
| Behaviour | `every` (timers), `shortcut`, `toast`, `reset_field`, `on_enter`, `focus`, `follow` |
| Streaming | `stream_post` (HTTP, with the `http` feature), `stream_text`, `cancel_stream` |
| Window | `set_size`, `set_min_size`, `set_resizable`, `set_title`, `set_fullscreen`, `close` |
| Files and clipboard | `open_file`, `save_file`, `open_folder`, `copy_text`, `paste_text` |
| Saved data | `open_store`, `store_get`, `store_set`, `store_get_json`, `store_set_json` |
| JSON | `json_object`, `json_array`, `json_parse`, `json_get`, and readers and writers for both |
| Your own page | `set_html`, `set_style`, `set_script`, `load_assets`, `allow`, `reply`, `emit` |

Things worth knowing:

- **Commands.** A widget's action arrives with every named field on screen:
  `text_of(&command, "draft")`. For items in a list, `set_value_number` on the
  button and read `int_of(&command, "value", 0)`.
- **Typed text is kept** across renders until the value you render for that
  field changes. To empty an input after using it, call `reset_field`.
- **Only what is on screen can fire.** An action no rendered widget or shortcut
  sends is refused, and every string you render is escaped.
- **Dialogs and the clipboard** do not block. The answer arrives as a command
  named by the `action` you pass, with the path or text in `value_of`; it is
  `""` when the user cancelled. Read and write the file with `std::fs`.
- **Your own page.** With `set_html` or `load_assets` the page talks to Rattle
  with `window.rattlekit.invoke`; `allow` each command and answer with `reply`.

The [todo example](../examples/rattle-todo) uses much of this, and
[Moorfinch](../examples/rattle-moorfinch), a chat app, shows streaming.

## Installing on another machine

`rattlekit bundle` builds the app and writes
`target/bundle/<name>_<version>_amd64.deb`, for Debian and Ubuntu:

```sh
sudo apt install ./target/bundle/my-app_0.0.1_amd64.deb
```

The package holds the executable and a desktop menu entry, plus the square PNGs
listed in `bundle.icon` of `rattlekit.json`, and depends on the webview. It
runs on the distribution release it was built on, or a newer one. Only the
executable is packaged, so put files the app needs inside it with `add_asset`
and do not rely on `load_assets` from a relative folder.

## What is not covered yet

The library:

- native menus, a tray icon, notifications
- more than one window
- installers other than `.deb`

The language:

- **Proofs.** `rattlekit build` compiles without checking them (`rattle link
  --unproved`), so contracts in your code promise nothing. Checked builds need
  Rattle's Bazel rules.
- **`async`.** Commands arrive on a blocking queue; there is no async API. Use
  threads.
- **Calls into the library are foreign calls**, which Rattle takes on trust in
  any build.

Files, sockets and threads need no wrapper: use Rattle's `std`. It has no TLS
and cannot start programs, so HTTPS goes through `stream_post`: add
`"rattlekit/http"` to the `gui` feature in `image/Cargo.toml`.
