# rattle-todo

A todo list written entirely in Rattle: state, a filtered list, saved data,
a shortcut and a confirmation dialog. There is no HTML or JavaScript; the app
describes its screen with `ui::` widgets.

```sh
export RATTLE_STAGE=/path/to/rattle/rattle/build/stage2
cargo run -p rattlekit-cli -- dev    # from this folder
```

See [`scripts/rattle-toolchain.sh`](../../scripts/rattle-toolchain.sh) for how
to build the compiler.
