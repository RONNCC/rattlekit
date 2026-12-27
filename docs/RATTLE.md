# Writing apps in Rattle

A RattleKit app is a [Rattle](https://github.com/anthropics/rattle) program.
Your state lives in Rattle, you describe the screen with widgets, and each
thing the user does comes back to you as a command. No HTML or JavaScript is
needed.

```sh
rattlekit init my-app && cd my-app
export RATTLE_STAGE=/path/to/rattle/rattle/build/stage2
rattlekit dev      # build and open the window
rattlekit build    # leave the executable in target/rattle/
```

## The toolchain

Rattle publishes no releases and runs on **x86-64 Linux with AVX2 only**, so
the compiler is built from source once. That takes hours and about 16 GiB of
memory:

```sh
git clone https://github.com/anthropics/rattle
rattlekit/scripts/rattle-toolchain.sh rattle 1
rattlekit/scripts/rattle-toolchain.sh rattle 2
export RATTLE_STAGE=$PWD/rattle/rattle/build/stage2
```

`rattlekit doctor` says whether it was found. On macOS or Windows use
`rattlekit init --rust`, which writes a Rust app on the same runtime.

## The shape of an app

```rattle
#![dialect(Rust)]
mod ui;
use std::thread;

fn view(count: i64) -> ui::View {
    let mut page = ui::column();
    ui::add(&mut page, ui::number(count));
    ui::add(&mut page, ui::button("+1", "increment"));
    page
}

fn serve(mut app: ui::App) {
    let mut count = 0;
    ui::render(&mut app, view(count));
    while ui::wait(&mut app) {
        let command = ui::next(&mut app);
        if ui::is(&command, "increment") {
            count += 1;
        }
        ui::render(&mut app, view(count));
    }
}

fn main() -> u8 {
    let mut app = ui::new_app("Counter");
    let worker = ui::clone_app(&app);
    let handle = thread::spawn(move || serve(worker));
    let ran = ui::run(&mut app);
    handle.join();
    if ran { 0 } else { 1 }
}
```

The window needs the main thread, so your loop runs on a second one.
`ui.rt` is the whole API; `init` writes it, and `rattle shims` checks every
signature in it against the Rust library.

## What there is

| Need | Functions |
|---|---|
| Layout | `column`, `row`, `card`, `grid`, `modal`, `spacer`, `divider` |
| Text | `heading`, `subheading`, `text`, `muted`, `number`, `counted`, `code`, `badge`, `image` |
| Controls | `button`, `primary_button`, `danger_button`, `tab`, `input`, `password`, `textarea`, `checkbox`, `select`, `slider`, `progress` |
| Tables | `table`, `table_row`, `heading_cell`, `cell` |
| Composing | `add`, `class`, `key`, `set_value`, `disable` |
| Reading a command | `is`, `value_of`, `text_of`, `int_of`, `float_of`, `flag_of`, `data_of` |
| Behaviour | `every` (timers), `shortcut`, `toast`, `reset_field` |
| Window | `set_size`, `set_min_size`, `set_resizable`, `set_title`, `set_fullscreen`, `close` |
| Saved data | `open_store`, `store_get`, `store_set`, `store_get_json`, `store_set_json` |
| JSON | `json_object`, `json_array`, `json_parse`, and readers and writers for both |
| Your own page | `set_html`, `set_style`, `set_script`, `load_assets`, `allow`, `reply`, `emit` |

Things worth knowing:

- **Commands.** A widget's action arrives with every named field on screen:
  `text_of(&command, "draft")`. For items in a list, `set_value_number` on the
  button and read `int_of(&command, "value", 0)`.
- **Typed text is kept** across renders until the value you render for that
  field changes. To empty an input after using it, call `reset_field`.
- **Only what is on screen can fire.** An action no rendered widget or shortcut
  sends is refused, and every string you render is escaped.
- **Your own page.** With `set_html` or `load_assets` the page talks to Rattle
  with `window.rattlekit.invoke`; `allow` each command and answer with `reply`.

The [todo example](../examples/rattle-todo) uses most of this.

## What is not covered yet

The library:

- native menus, a tray icon, file open and save dialogs, notifications
- more than one window
- installers and app bundles

The language:

- **Proofs.** `rattlekit build` compiles without checking them (`rattle link
  --unproved`), so contracts in your code promise nothing. Checked builds need
  Rattle's Bazel rules.
- **`async`.** Commands arrive on a blocking queue; there is no async API. Use
  threads.
- **Calls into the library are foreign calls**, which Rattle takes on trust in
  any build.

Files, sockets and threads need no wrapper: use Rattle's `std`.
