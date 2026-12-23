//! Static `#![no_main]` Rust image linked with `examples/rattle-hello/src/main.rt`.
//!
//! `rattle shims` generates `rattle_hello.shims` and `rattle imports` generates
//! `rattle_hello.imports` next to this crate before `cargo rustc` links the
//! image that `rattle link --unproved --image` joins with the Rattle object.

#![no_main]

#[path = "rattle_hello.shims"]
mod shims;

#[link(name = "rattle_hello.imports", kind = "static", modifiers = "+verbatim")]
unsafe extern "C" {}
