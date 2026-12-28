# {{name}}

A [RattleKit](https://github.com/RONNCC/rattlekit) app written in
[Rattle](https://github.com/anthropics/rattle).

```sh
rattlekit setup   # once per machine: installs the Rattle compiler
rattlekit dev     # build and open the window, again after each save in src/
rattlekit build   # leaves the executable in target/rattle/
rattlekit bundle  # packages it as a .deb in target/bundle/
```

- `src/main.rt`: your app. Its state, `view` and `update`.
- `src/ui.rt`: the RattleKit API.
- `image/`: the Rust half that gets linked in. You should not need to touch it.

Rattle runs on x86-64 Linux only.
