# {{name}}

A [RattleKit](https://github.com/RONNCC/rattlekit) app written in
[Rattle](https://github.com/anthropics/rattle).

```sh
export RATTLE_STAGE=/path/to/rattle/rattle/build/stage2
rattlekit dev     # build and open the window
rattlekit build   # leaves the executable in target/rattle/
rattlekit bundle  # packages it as a .deb in target/bundle/
```

- `src/main.rt`: your app. State, `view`, `update`.
- `src/ui.rt`: the RattleKit API.
- `image/`: the Rust half that gets linked in. You should not need to touch it.

Rattle runs on x86-64 Linux only and has no releases, so build the compiler
once from a RattleKit checkout (several hours, about 16 GiB of memory):

```sh
git clone https://github.com/anthropics/rattle
rattlekit/scripts/rattle-toolchain.sh rattle 1
rattlekit/scripts/rattle-toolchain.sh rattle 2
```
