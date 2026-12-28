//! Static `#![no_main]` Rust image linked with `examples/rattle-hello/src/main.rt`.
//!
//! `rattle shims` generates `app.shims` and `rattle imports` generates
//! `app.imports` next to this crate before `cargo rustc` links the
//! image that `rattle link --unproved --image` joins with the Rattle object.

#![no_main]

#[path = "app.shims"]
mod shims;

#[link(name = "app.imports", kind = "static", modifiers = "+verbatim")]
unsafe extern "C" {}
