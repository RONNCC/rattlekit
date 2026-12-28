//! The Rust half of the executable: it links the RattleKit library and the
//! functions `rattle shims` generates from `src/ui.rt`. Your code is in `src/`.

#![no_main]

#[path = "app.shims"]
mod shims;

#[link(name = "app.imports", kind = "static", modifiers = "+verbatim")]
unsafe extern "C" {}
