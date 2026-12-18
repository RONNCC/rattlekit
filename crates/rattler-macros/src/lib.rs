//! Proc macros for Rattler.
//!
//! [`generate_context!`] reads `rattler.json` at compile time and embeds the
//! configuration plus the frontend assets in the binary. [`generate_handler!`]
//! turns a list of command functions into the IPC dispatch closure.
//!
//! Proc macros cannot emit `cargo:rerun-if-changed`; the app's build script
//! does that through `rattler-build`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::quote;
use rattler_config::Config;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Path as CommandPath, Token};

/// Expands to a [`Context`] with the app configuration and embedded assets.
///
/// The configuration comes from `RATTLER_CONFIG` when set, else
/// `rattler.json` in `CARGO_MANIFEST_DIR`. Frontend assets are embedded from
/// `build.frontendDist` unless `build.devUrl` is set or the directory is
/// missing.
///
/// ```ignore
/// use rattler::Builder;
///
/// fn main() -> rattler::Result<()> {
///     Builder::new().run(rattler::generate_context!())
/// }
/// ```
#[proc_macro]
pub fn generate_context(_input: TokenStream) -> TokenStream {
    expand_context()
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Expands to an IPC dispatch closure over the given command paths.
///
/// Each command is matched by the last segment of its path, e.g. `greet` for
/// `commands::greet`. Command functions take an [`Invoke`] and return an
/// [`InvokeResponse`].
///
/// ```ignore
/// use rattler::ipc::{Invoke, InvokeResponse};
///
/// fn greet(invoke: Invoke) -> InvokeResponse {
///     Ok(serde_json::json!({ "message": "hello" }))
/// }
///
/// let handler = rattler::generate_handler![greet];
/// ```
#[proc_macro]
pub fn generate_handler(input: TokenStream) -> TokenStream {
    expand_handler(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand_context() -> syn::Result<TokenStream2> {
    let config_path = config_path()?;
    let config =
        Config::from_path(&config_path).map_err(|err| syn::Error::new(Span::call_site(), err))?;
    let raw = std::fs::read_to_string(&config_path).map_err(|err| {
        syn::Error::new(
            Span::call_site(),
            format!("failed to read {}: {err}", config_path.display()),
        )
    })?;
    let assets = assets(&config_path, &config)?;

    // Proc-macro output cannot contain `$crate` (that only expands inside
    // `macro_rules!`), so the emitted code names the re-exporting crate directly.
    Ok(quote! {
        ::rattler::Context::from_json(#raw, #assets)
    })
}

fn config_path() -> syn::Result<PathBuf> {
    if let Some(path) = std::env::var_os("RATTLER_CONFIG") {
        return Ok(PathBuf::from(path));
    }
    let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR").ok_or_else(|| {
        syn::Error::new(
            Span::call_site(),
            "CARGO_MANIFEST_DIR is not set: set RATTLER_CONFIG to the rattler.json path",
        )
    })?;
    Ok(PathBuf::from(manifest_dir).join("rattler.json"))
}

fn assets(config_path: &Path, config: &Config) -> syn::Result<TokenStream2> {
    if config.build.dev_url.is_some() || config.build.frontend_dist.is_empty() {
        return Ok(quote! { &[] });
    }

    let config_dir = config_path.parent().unwrap_or_else(|| Path::new("."));
    let dir = config_dir.join(&config.build.frontend_dist);
    if !dir.is_dir() {
        return Ok(quote! { &[] });
    }
    let root = dir.canonicalize().map_err(|err| {
        syn::Error::new(
            Span::call_site(),
            format!("failed to resolve frontendDist {}: {err}", dir.display()),
        )
    })?;

    let mut files = Vec::new();
    walk(&root, &root, &mut files).map_err(|err| {
        syn::Error::new(
            Span::call_site(),
            format!("failed to read frontendDist {}: {err}", root.display()),
        )
    })?;
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let entries = files.iter().map(|(key, path)| {
        // include_bytes! wants a portable path; forward slashes work on every target.
        let path = path.to_string_lossy().replace('\\', "/");
        quote! { (#key, include_bytes!(#path) as &'static [u8]) }
    });

    Ok(quote! { &[ #(#entries),* ] })
}

/// Collect `(url path, file path)` for every file under `dir`. The URL path is
/// relative to `root`, with a leading `/`.
fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            walk(root, &path, out)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
            let key = rel
                .components()
                .map(|component| component.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            out.push((format!("/{key}"), path));
        }
    }
    Ok(())
}

struct CommandList(Punctuated<CommandPath, Token![,]>);

impl Parse for CommandList {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        Ok(Self(Punctuated::parse_terminated(input)?))
    }
}

fn expand_handler(input: TokenStream2) -> syn::Result<TokenStream2> {
    let commands: CommandList = syn::parse2(input)?;
    let mut seen = HashSet::new();
    let mut arms = Vec::with_capacity(commands.0.len());

    for path in &commands.0 {
        let Some(segment) = path.segments.last() else {
            return Err(syn::Error::new_spanned(path, "empty command path"));
        };
        let name = segment.ident.to_string();
        if !seen.insert(name.clone()) {
            return Err(syn::Error::new_spanned(
                path,
                format!("duplicate command `{name}`"),
            ));
        }
        arms.push(quote! {
            #name => #path(invoke),
        });
    }

    Ok(quote! {
        move |invoke: ::rattler::ipc::Invoke| -> ::rattler::ipc::InvokeResponse {
            match invoke.command() {
                #(#arms)*
                _ => Err(::rattler::ipc::InvokeError::CommandNotFound),
            }
        }
    })
}
