//! Proc macros for Rattler.
//!
//! [`generate_context!`] reads `rattler.json` at compile time and embeds the
//! configuration plus the frontend assets in the binary. [`generate_handler!`]
//! turns a list of command functions into the IPC dispatch closure, and
//! [`command`] turns a typed function into one of those command functions.
//!
//! Proc macros cannot emit `cargo:rerun-if-changed`; the app's build script
//! does that through `rattler-build`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::{format_ident, quote};
use rattler_config::Config;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{FnArg, Path as CommandPath, ReturnType, Token, Type};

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

/// Turns a typed function into an IPC command.
///
/// ```ignore
/// #[rattler::command]
/// fn add(a: u32, b: u32) -> Result<u32, String> {
///     Ok(a + b)
/// }
/// ```
///
/// The wrapper keeps the function's name and takes an [`Invoke`], so
/// `generate_handler![add]` works unchanged. The original body stays
/// available as `add_impl`.
///
/// # Payload
///
/// The payload is a JSON object with one field per argument, named after the
/// argument and in declaration order. Two special cases:
///
/// - no arguments: the payload is ignored,
/// - exactly one argument: the payload is that argument itself, so
///   `fn save(note: Note)` takes a `Note` object directly.
///
/// A payload that does not deserialize returns
/// [`InvokeError::InvalidPayload`] with the serde error.
///
/// # Errors
///
/// The function must return `Result<T, E>` with `T: Serialize` and
/// `E: Serialize + Display`. `Ok(value)` becomes the JSON value of `value`.
/// `Err(err)` becomes [`InvokeError::App`] with the short name of `E` as
/// `code`, `err.to_string()` as `message`, and the JSON value of `err` as
/// `data` (null if it cannot be serialized).
///
/// The generated code names `::rattler`, `::serde`, `::serde_json`, and
/// `::std`, so the crate using it must depend on `rattler`, `serde` and
/// `serde_json`.
#[proc_macro_attribute]
pub fn command(_attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_command(item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand_command(input: TokenStream2) -> syn::Result<TokenStream2> {
    let func: syn::ItemFn = syn::parse2(input)?;
    if let Some(asyncness) = func.sig.asyncness {
        return Err(syn::Error::new_spanned(
            asyncness,
            "#[rattler::command] functions cannot be async",
        ));
    }
    if !func.sig.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &func.sig.generics,
            "#[rattler::command] functions cannot be generic",
        ));
    }

    let ident = &func.sig.ident;
    let impl_ident = format_ident!("{ident}_impl");
    let args_ident = format_ident!("__Rattler{}Args", ident);
    let vis = &func.vis;
    let attrs = &func.attrs;
    let block = &func.block;
    let output = &func.sig.output;

    let mut params = Vec::new();
    for input in &func.sig.inputs {
        match input {
            FnArg::Receiver(receiver) => {
                return Err(syn::Error::new_spanned(receiver, "commands cannot take self"))
            }
            FnArg::Typed(arg) => match &*arg.pat {
                syn::Pat::Ident(pat) => params.push((pat.ident.clone(), (*arg.ty).clone())),
                other => {
                    return Err(syn::Error::new_spanned(
                        other,
                        "command arguments must be plain identifiers",
                    ))
                }
            },
        }
    }
    let err_ty = result_types(output)?.1;
    let inputs = &func.sig.inputs;
    let field_idents: Vec<_> = params.iter().map(|(ident, _)| ident).collect();
    let field_tys: Vec<_> = params.iter().map(|(_, ty)| ty).collect();

    // Payload parsing and the call into the original function.
    let call = match params.len() {
        0 => quote! { #impl_ident() },
        1 => quote! {
            let arg = ::serde_json::from_value(invoke.payload().clone())
                .map_err(|err| ::rattler::ipc::InvokeError::InvalidPayload(err.to_string()))?;
            #impl_ident(arg)
        },
        _ => quote! {
            #[derive(::serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct #args_ident {
                #(#field_idents: #field_tys,)*
            }
            let #args_ident { #(#field_idents,)* } = ::serde_json::from_value(invoke.payload().clone())
                .map_err(|err| ::rattler::ipc::InvokeError::InvalidPayload(err.to_string()))?;
            #impl_ident(#(#field_idents),*)
        },
    };

    Ok(quote! {
        #(#attrs)*
        fn #impl_ident(#inputs) #output #block

        #vis fn #ident(invoke: ::rattler::ipc::Invoke) -> ::rattler::ipc::InvokeResponse {
            match { #call } {
                ::std::result::Result::Ok(value) => ::serde_json::to_value(value)
                    .map_err(|_| ::rattler::ipc::InvokeError::Backend),
                ::std::result::Result::Err(err) => ::std::result::Result::Err(
                    ::rattler::ipc::InvokeError::App {
                        code: ::std::any::type_name::<#err_ty>()
                            .rsplit("::")
                            .next()
                            .unwrap_or("error")
                            .to_string(),
                        message: ::std::string::ToString::to_string(&err),
                        data: ::serde_json::to_value(&err)
                            .unwrap_or(::serde_json::Value::Null),
                    },
                ),
            }
        }
    })
}

fn result_types(output: &ReturnType) -> syn::Result<(Type, Type)> {
    let err = || syn::Error::new_spanned(output, "commands must return Result<T, E>");
    let ReturnType::Type(_, ty) = output else {
        return Err(err());
    };
    let Type::Path(path) = &**ty else {
        return Err(err());
    };
    let segment = path.path.segments.last().ok_or_else(err)?;
    if segment.ident != "Result" {
        return Err(err());
    }
    let syn::PathArguments::AngleBracketed(args) = &segment.arguments else {
        return Err(err());
    };
    let mut types = args.args.iter().filter_map(|arg| match arg {
        syn::GenericArgument::Type(ty) => Some(ty.clone()),
        _ => None,
    });
    match (types.next(), types.next()) {
        (Some(ok), Some(err_ty)) => Ok((ok, err_ty)),
        _ => Err(err()),
    }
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
    let capabilities = capabilities(&config_path, &config)?;

    // Proc-macro output cannot contain `$crate` (that only expands inside
    // `macro_rules!`), so the emitted code names the re-exporting crate directly.
    Ok(quote! {
        ::rattler::Context::from_json(#raw, #assets, #capabilities)
    })
}

#[cfg(test)]
mod command_tests {
    use super::*;

    fn expand(source: &str) -> String {
        let tokens: TokenStream2 = source.parse().unwrap();
        expand_command(tokens).unwrap().to_string()
    }

    #[test]
    fn multi_arg_uses_an_object_payload_in_order() {
        let output = expand("fn add(a: u32, b: u32) -> Result<u32, String> { Ok(a + b) }");
        assert!(output.contains("struct __RattleraddArgs"), "{output}");
        assert!(output.contains("a : u32 , b : u32"));
        assert!(output.contains("fn add_impl"));
        assert!(output.contains("fn add (invoke"));
    }

    #[test]
    fn single_arg_is_the_payload() {
        let output = expand("fn save(note: Note) -> Result<(), String> { Ok(()) }");
        assert!(!output.contains("struct __RattlersaveArgs"));
    }

    #[test]
    fn no_arg_command_ignores_the_payload() {
        let output = expand("fn ping() -> Result<String, String> { Ok(String::new()) }");
        assert!(output.contains("ping_impl ()"));
    }

    #[test]
    fn non_result_return_is_rejected() {
        let tokens: TokenStream2 = "fn add(a: u32) -> u32 { a }".parse().unwrap();
        assert!(expand_command(tokens).is_err());
    }

    #[test]
    fn async_is_rejected() {
        let tokens: TokenStream2 = "async fn add(a: u32) -> Result<u32, String> { Ok(a) }"
            .parse()
            .unwrap();
        assert!(expand_command(tokens).is_err());
    }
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

/// Embeds every capability file referenced by `app.security.capabilities` as
/// `(name, contents)`. References resolve under `<config dir>/capabilities/`.
/// Inline capabilities are handled at runtime, so they are skipped here.
fn capabilities(config_path: &Path, config: &Config) -> syn::Result<TokenStream2> {
    use rattler_config::capability::CapabilityEntry;

    let config_dir = config_path.parent().unwrap_or_else(|| Path::new("."));
    let mut entries = Vec::new();
    for entry in &config.app.security.capabilities {
        let CapabilityEntry::Reference(name) = entry else {
            continue;
        };
        // Same rule as Acl::from_config: the reference is relative to the
        // config dir (`capabilities/default.json`), or a bare name under
        // `capabilities/` (`default`). The embedded key is the file stem.
        let file = if name.ends_with(".json") {
            name.clone()
        } else {
            format!("{name}.json")
        };
        let stem = file
            .rsplit('/')
            .next()
            .unwrap_or(&file)
            .strip_suffix(".json")
            .unwrap_or(&file)
            .to_string();
        let path = if name.contains('/') {
            config_dir.join(&file)
        } else {
            config_dir.join("capabilities").join(&file)
        };
        let text = std::fs::read_to_string(&path).map_err(|err| {
            syn::Error::new(
                Span::call_site(),
                format!("failed to read capability {}: {err}", path.display()),
            )
        })?;
        entries.push(quote! { (#stem, #text) });
    }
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
