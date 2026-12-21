//! Proc macros for RattleKit.
//!
//! [`generate_context!`] reads `rattlekit.json` at compile time and embeds the
//! configuration plus the frontend assets in the binary. [`generate_handler!`]
//! turns a list of command functions into the IPC dispatch closure, and
//! [`command`] turns a typed function into one of those command functions.
//!
//! Proc macros cannot emit `cargo:rerun-if-changed`; the app's build script
//! does that through `rattlekit-build`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::{format_ident, quote};
use rattlekit_config::Config;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{FnArg, Path as CommandPath, ReturnType, Token, Type};

/// Expands to a `rattlekit::Context` with the app configuration and embedded assets.
///
/// The configuration comes from `RATTLEKIT_CONFIG` when set, else
/// `rattlekit.json` in `CARGO_MANIFEST_DIR`. Frontend assets are embedded from
/// `build.frontendDist`, even when `build.devUrl` is set: the runtime only
/// uses the dev URL in development, so a release build from a dev config
/// still needs the embedded UI. A configured `frontendDist` that does not
/// exist is a compile error; the asset table is empty only when it is unset.
///
/// ```ignore
/// use rattlekit::Builder;
///
/// fn main() -> rattlekit::Result<()> {
///     Builder::new().run(rattlekit::generate_context!())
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
/// `commands::greet`. Command functions take a `rattlekit::ipc::Invoke` and return a
/// `rattlekit::ipc::InvokeResponse`.
///
/// ```ignore
/// use rattlekit::ipc::{Invoke, InvokeResponse};
///
/// fn greet(invoke: Invoke) -> InvokeResponse {
///     Ok(serde_json::json!({ "message": "hello" }))
/// }
///
/// let handler = rattlekit::generate_handler![greet];
/// ```
///
/// The hidden wrapper `#[command]` emits takes the command function's
/// visibility, so `generate_handler!` can name it from another module only
/// when the function is at least `pub(crate)`. A private command works from
/// the module that defines it.
#[proc_macro]
pub fn generate_handler(input: TokenStream) -> TokenStream {
    expand_handler(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Turns a typed function into an IPC command.
///
/// ```ignore
/// #[rattlekit::command]
/// fn add(a: u32, b: u32) -> Result<u32, String> {
///     Ok(a + b)
/// }
/// ```
///
/// The original function is kept unchanged: same name, signature, body and
/// visibility, so normal Rust code still calls `add(1, 2)`. Next to it the
/// macro emits a hidden wrapper, `__cmd__add`, that takes an
/// `rattlekit::ipc::Invoke` and returns a `rattlekit::ipc::InvokeResponse`;
/// `generate_handler![add]` dispatches to that wrapper by name.
///
/// # Payload
///
/// The shape depends on the number of arguments, so adding or removing one
/// changes the wire format:
///
/// - no arguments: the payload is ignored, even when it is not null,
/// - exactly one argument: the payload is that argument itself, so
///   `fn save(note: Note)` takes a `Note` object directly. A primitive
///   argument, `fn inc(n: u32)`, takes the bare JSON number `3`, not
///   `{"n": 3}`,
/// - two or more arguments: the payload is a JSON object with one field per
///   argument, named after the argument and in declaration order.
///
/// Override the inferred shape with `payload = "arg"` or
/// `payload = "object"`:
///
/// ```ignore
/// #[rattlekit::command(payload = "object")]
/// fn inc(n: u32) -> Result<u32, String> { Ok(n + 1) } // takes `{"n": 3}`
/// ```
///
/// `#[command(raw)]` skips payload parsing: the single argument is the
/// `Invoke` itself, for commands that read it directly.
///
/// A payload that does not deserialize returns
/// `rattlekit::ipc::InvokeError::InvalidPayload` with the serde error.
///
/// # Errors
///
/// The function must return `Result<T, E>` with `T: Serialize` and
/// `E: Serialize + Display`. `Ok(value)` becomes the JSON value of `value`.
/// `Err(err)` becomes `rattlekit::ipc::InvokeError::App` with `err.to_string()` as
/// `message`, the JSON value of `err` as `data` (null if it cannot be
/// serialized), and as `code` either the short name of `E` (`Error` for both
/// `a::Error` and `b::Error`) or, with `#[command(code = "...")]`, that
/// string:
///
/// ```ignore
/// #[rattlekit::command(code = "note_not_found")]
/// fn load(id: String) -> Result<Note, LoadError> { /* ... */ }
/// ```
///
/// # Dependencies
///
/// The generated code names `::rattlekit`, `::serde`, `::serde_json`, and
/// `::std`, so the crate using it must depend on all four: `rattlekit`,
/// `serde` (with the `derive` feature, for the multi-argument payload
/// struct), `serde_json`, and `std`. `E` only needs `Display` and
/// `Serialize`. No re-exports are provided; add them to your own
/// `Cargo.toml`.
#[proc_macro_attribute]
pub fn command(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_command(attr.into(), item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// How the payload is deserialized; inferred from the argument count unless
/// `#[command(payload = "...")]` overrides it.
#[derive(Clone, Copy, PartialEq)]
enum PayloadShape {
    /// The payload is the single argument itself.
    Arg,
    /// The payload is an object with one field per argument.
    Object,
}

/// `#[command]`, `#[command(raw)]`, or `#[command(code = "note_not_found", payload = "object")]`.
#[derive(Default)]
struct CommandAttr {
    code: Option<syn::LitStr>,
    payload: Option<(PayloadShape, Span)>,
    raw: bool,
}

impl Parse for CommandAttr {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut attr = Self::default();
        while !input.is_empty() {
            let ident: syn::Ident = input.parse()?;
            match ident.to_string().as_str() {
                "raw" => {
                    if attr.raw {
                        return Err(syn::Error::new(ident.span(), "duplicate `raw` argument"));
                    }
                    attr.raw = true;
                }
                "code" => {
                    input.parse::<Token![=]>()?;
                    if attr.code.is_some() {
                        return Err(syn::Error::new(ident.span(), "duplicate `code` argument"));
                    }
                    attr.code = Some(input.parse()?);
                }
                "payload" => {
                    input.parse::<Token![=]>()?;
                    if attr.payload.is_some() {
                        return Err(syn::Error::new(ident.span(), "duplicate `payload` argument"));
                    }
                    let shape: syn::LitStr = input.parse()?;
                    let parsed = match shape.value().as_str() {
                        "arg" => PayloadShape::Arg,
                        "object" => PayloadShape::Object,
                        other => {
                            return Err(syn::Error::new(
                                shape.span(),
                                format!(
                                    "unknown payload shape `{other}`: expected `arg` or `object`"
                                ),
                            ))
                        }
                    };
                    attr.payload = Some((parsed, shape.span()));
                }
                other => {
                    return Err(syn::Error::new(
                        ident.span(),
                        format!(
                            "unknown #[command] argument `{other}`: expected `raw`, `code = \"...\"` or `payload = \"...\"`"
                        ),
                    ))
                }
            }
            if input.peek(Token![,]) {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(attr)
    }
}

fn expand_command(attr: TokenStream2, input: TokenStream2) -> syn::Result<TokenStream2> {
    let attr: CommandAttr = syn::parse2(attr)?;
    let func: syn::ItemFn = syn::parse2(input)?;
    if let Some(asyncness) = func.sig.asyncness {
        return Err(syn::Error::new_spanned(
            asyncness,
            "#[rattlekit::command] functions cannot be async",
        ));
    }
    // The impl is rebuilt as a safe fn, so an `unsafe fn` would silently
    // lose its contract (or fail with E0133 in the body).
    if let Some(unsafety) = func.sig.unsafety {
        return Err(syn::Error::new_spanned(
            unsafety,
            "#[rattlekit::command] functions cannot be unsafe",
        ));
    }
    if !func.sig.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &func.sig.generics,
            "#[rattlekit::command] functions cannot be generic",
        ));
    }

    let ident = &func.sig.ident;
    // Reserved prefix, so the wrapper cannot collide with a user function.
    let wrapper_ident = format_ident!("__cmd__{ident}");
    let args_ident = format_ident!("__RattleKit{}Args", ident);
    let vis = &func.vis;
    let attrs = &func.attrs;
    let block = &func.block;
    let output = &func.sig.output;

    let mut params = Vec::new();
    for input in &func.sig.inputs {
        match input {
            FnArg::Receiver(receiver) => {
                return Err(syn::Error::new_spanned(
                    receiver,
                    "commands cannot take self",
                ))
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
    let inputs = &func.sig.inputs;
    let field_idents: Vec<_> = params.iter().map(|(ident, _)| ident).collect();
    let field_tys: Vec<_> = params.iter().map(|(_, ty)| ty).collect();

    // Payload parsing and the call into the original function. The shape
    // depends on the argument count unless the attribute overrides it.
    let shape = match attr.payload {
        Some((shape, _)) => Some(shape),
        None => match params.len() {
            0 => None,
            1 => Some(PayloadShape::Arg),
            _ => Some(PayloadShape::Object),
        },
    };
    if let Some((_, span)) = attr.payload {
        if matches!(shape, Some(PayloadShape::Object)) && params.is_empty() {
            return Err(syn::Error::new(
                span,
                "an object payload needs at least one argument",
            ));
        }
        if matches!(shape, Some(PayloadShape::Arg)) && params.len() != 1 {
            return Err(syn::Error::new(
                span,
                "`payload = \"arg\"` needs exactly one argument",
            ));
        }
    }
    // `raw`: the function takes the `Invoke` and returns the response itself.
    let body = if attr.raw {
        if params.len() != 1 {
            return Err(syn::Error::new(
                ident.span(),
                "`#[command(raw)]` needs exactly one argument, the `Invoke`",
            ));
        }
        quote! { #ident(invoke) }
    } else {
        let err_ty = result_types(output)?.1;
        let code = match &attr.code {
            Some(code) => quote! { ::std::string::String::from(#code) },
            None => quote! {
                ::std::any::type_name::<#err_ty>()
                    .rsplit("::")
                    .next()
                    .unwrap_or("error")
                    .to_string()
            },
        };
        let call = match shape {
            None => quote! { #ident() },
            Some(PayloadShape::Arg) => quote! {
                let arg = ::serde_json::from_value(invoke.payload().clone())
                    .map_err(|err| ::rattlekit::ipc::InvokeError::InvalidPayload(err.to_string()))?;
                #ident(arg)
            },
            Some(PayloadShape::Object) => quote! {
                #[derive(::serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct #args_ident {
                    #(#field_idents: #field_tys,)*
                }
                let #args_ident { #(#field_idents,)* } = ::serde_json::from_value(invoke.payload().clone())
                    .map_err(|err| ::rattlekit::ipc::InvokeError::InvalidPayload(err.to_string()))?;
                #ident(#(#field_idents),*)
            },
        };
        quote! {
            match { #call } {
                ::std::result::Result::Ok(value) => ::serde_json::to_value(value)
                    .map_err(|_| ::rattlekit::ipc::InvokeError::Backend),
                ::std::result::Result::Err(err) => ::std::result::Result::Err(
                    ::rattlekit::ipc::InvokeError::App {
                        code: #code,
                        message: ::std::string::ToString::to_string(&err),
                        data: ::serde_json::to_value(&err)
                            .unwrap_or(::serde_json::Value::Null),
                    },
                ),
            }
        }
    };

    Ok(quote! {
        #(#attrs)*
        #vis fn #ident(#inputs) #output #block

        // The IPC wrapper: reserved name, so the user's function keeps its own.
        #[doc(hidden)]
        #vis fn #wrapper_ident(
            invoke: ::rattlekit::ipc::Invoke,
        ) -> ::rattlekit::ipc::InvokeResponse {
            #body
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
        ::rattlekit::Context::from_json(#raw, #assets, #capabilities)
    })
}

fn config_path() -> syn::Result<PathBuf> {
    if let Some(path) = std::env::var_os("RATTLEKIT_CONFIG") {
        return Ok(PathBuf::from(path));
    }
    let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR").ok_or_else(|| {
        syn::Error::new(
            Span::call_site(),
            "CARGO_MANIFEST_DIR is not set: set RATTLEKIT_CONFIG to the rattlekit.json path",
        )
    })?;
    Ok(PathBuf::from(manifest_dir).join("rattlekit.json"))
}

fn assets(config_path: &Path, config: &Config) -> syn::Result<TokenStream2> {
    if config.build.frontend_dist.is_empty() {
        return Ok(quote! { &[] });
    }

    let config_dir = config_path.parent().unwrap_or_else(|| Path::new("."));
    let dir = config_dir.join(&config.build.frontend_dist);
    if !dir.is_dir() {
        // Embedding nothing would ship a release binary that 404s every asset.
        return Err(syn::Error::new(
            Span::call_site(),
            format!("frontendDist {} does not exist", dir.display()),
        ));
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
    use rattlekit_config::capability::{capability_file, capability_key, CapabilityEntry};

    let config_dir = config_path.parent().unwrap_or_else(|| Path::new("."));
    let mut entries = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in &config.app.security.capabilities {
        let CapabilityEntry::Reference(name) = entry else {
            continue;
        };
        // Same rule as Acl::from_config, shared from rattlekit-config: a bare
        // name is under `capabilities/`, and the whole reference is the key,
        // so `a/default.json` and `b/default.json` never collide.
        let file = capability_file(name).map_err(|err| syn::Error::new(Span::call_site(), err))?;
        let key = capability_key(name).map_err(|err| syn::Error::new(Span::call_site(), err))?;
        if !seen.insert(key.clone()) {
            return Err(syn::Error::new(
                Span::call_site(),
                format!("capability {key} is referenced twice"),
            ));
        }
        // Same layout as the runtime's default capabilities dir:
        // `<config dir>/capabilities/<file without the prefix>`.
        let path = config_dir
            .join("capabilities")
            .join(file.strip_prefix("capabilities/").unwrap_or(&file));
        let text = std::fs::read_to_string(&path).map_err(|err| {
            syn::Error::new(
                Span::call_site(),
                format!("failed to read capability {}: {err}", path.display()),
            )
        })?;
        entries.push(quote! { (#key, #text) });
    }
    Ok(quote! { &[ #(#entries),* ] })
}

/// Collect `(url path, file path)` for every file under `dir`. The URL path is
/// relative to `root`, with a leading `/`.
fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let meta = std::fs::symlink_metadata(&path)?;
        // Dotfiles (.DS_Store and friends) and sourcemaps are build noise;
        // only files, so a real dir like `.well-known/` is still embedded.
        if meta.is_file() && (name.starts_with('.') || name.ends_with(".map")) {
            continue;
        }
        if meta.file_type().is_symlink() {
            println!("cargo:warning=skipping symlink {}", path.display());
        } else if meta.is_dir() {
            walk(root, &path, out)?;
        } else if meta.is_file() {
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
        // `#[command]` emits the wrapper as `__cmd__<name>` next to the function.
        let mut target_path = path.clone();
        target_path.segments.last_mut().unwrap().ident = format_ident!("__cmd__{name}");
        arms.push(quote! {
            #name => #target_path(invoke),
        });
    }

    Ok(quote! {
        move |invoke: ::rattlekit::ipc::Invoke| -> ::rattlekit::ipc::InvokeResponse {
            match invoke.command() {
                #(#arms)*
                _ => Err(::rattlekit::ipc::InvokeError::CommandNotFound),
            }
        }
    })
}

#[cfg(test)]
mod command_tests {
    use super::*;

    fn expand(source: &str) -> String {
        expand_with("", source)
    }

    fn expand_with(attr: &str, source: &str) -> String {
        try_expand(attr, source).unwrap().to_string()
    }

    fn try_expand(attr: &str, source: &str) -> syn::Result<TokenStream2> {
        expand_command(attr.parse().unwrap(), source.parse().unwrap())
    }

    #[test]
    fn multi_arg_uses_an_object_payload_in_order() {
        let output = expand("fn add(a: u32, b: u32) -> Result<u32, String> { Ok(a + b) }");
        assert!(output.contains("struct __RattleKitaddArgs"), "{output}");
        assert!(output.contains("a : u32 , b : u32"));
        assert!(output.contains("fn add (a : u32 , b : u32)"), "{output}");
        assert!(output.contains("fn __cmd__add (invoke"), "{output}");
    }

    #[test]
    fn single_arg_is_the_payload() {
        let output = expand("fn save(note: Note) -> Result<(), String> { Ok(()) }");
        assert!(!output.contains("struct __RattleKitsaveArgs"));
    }

    #[test]
    fn no_arg_command_ignores_the_payload() {
        let output = expand("fn ping() -> Result<String, String> { Ok(String::new()) }");
        assert!(output.contains("ping ()"), "{output}");
    }

    #[test]
    fn visibility_is_kept_on_both_functions() {
        let output = expand("pub fn add(a: u32) -> Result<u32, String> { Ok(a) }");
        assert!(output.contains("pub fn add (a : u32)"), "{output}");
        assert!(output.contains("pub fn __cmd__add (invoke"), "{output}");
    }

    #[test]
    fn payload_shape_can_be_overridden() {
        let output = expand_with(
            r#"payload = "object""#,
            "fn inc(n: u32) -> Result<u32, String> { Ok(n + 1) }",
        );
        assert!(output.contains("struct __RattleKitincArgs"), "{output}");
        assert!(output.contains("__cmd__inc (invoke"), "{output}");
    }

    #[test]
    fn payload_override_must_match_the_argument_count() {
        for (attr, source) in [
            (
                r#"payload = "object""#,
                "fn f() -> Result<(), String> { Ok(()) }",
            ),
            (
                r#"payload = "arg""#,
                "fn f(a: u32, b: u32) -> Result<(), String> { Ok(()) }",
            ),
            (
                r#"payload = "list""#,
                "fn f(a: u32) -> Result<(), String> { Ok(()) }",
            ),
        ] {
            assert!(try_expand(attr, source).is_err(), "{attr} on {source}");
        }
    }

    #[test]
    fn raw_passes_the_invoke_through() {
        let output = expand_with(
            "raw",
            "fn peek(invoke: Invoke) -> Result<(), String> { Ok(()) }",
        );
        assert!(output.contains("peek (invoke)"), "{output}");
        assert!(!output.contains("from_value"), "{output}");
    }

    #[test]
    fn code_defaults_to_the_short_error_name() {
        let output = expand("fn f() -> Result<(), a::b::LoadError> { Ok(()) }");
        assert!(
            output.contains("type_name :: < a :: b :: LoadError >"),
            "{output}"
        );
    }

    #[test]
    fn code_attribute_overrides_the_error_name() {
        let output = expand_with(
            r#"code = "note_not_found""#,
            "fn f() -> Result<(), a::LoadError> { Ok(()) }",
        );
        assert!(
            output.contains(r#"String :: from ("note_not_found")"#),
            "{output}"
        );
        assert!(!output.contains("type_name"), "{output}");
    }

    #[test]
    fn unsafe_and_async_are_rejected() {
        for source in [
            "unsafe fn f() -> Result<(), String> { Ok(()) }",
            "async fn f() -> Result<(), String> { Ok(()) }",
        ] {
            let err = try_expand("", source).unwrap_err().to_string();
            assert!(err.contains("cannot be"), "{err}");
        }
    }

    #[test]
    fn unknown_attribute_argument_is_rejected() {
        assert!(try_expand("nope = \"x\"", "fn f() -> Result<(), String> { Ok(()) }").is_err());
    }
}

#[cfg(test)]
mod context_tests {
    use super::*;

    #[test]
    fn capability_reference_escaping_the_capabilities_dir_is_rejected() {
        // A secret beside the capabilities dir must never be embedded.
        let root =
            std::env::temp_dir().join(format!("rattlekit-macros-escape-{}", std::process::id()));
        let dir = root.join("capabilities");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(root.join("secrets.json"), "{}").unwrap();
        let config_path = root.join("rattlekit.json");
        std::fs::write(
            &config_path,
            r#"{"productName":"t","version":"0.0.1","identifier":"com.example.t",
                "app":{"security":{"capabilities":["../secrets.json"]}}}"#,
        )
        .unwrap();
        let config = Config::from_path(&config_path).unwrap();

        let err = capabilities(&config_path, &config).unwrap_err();
        assert!(
            err.to_string().contains("must resolve under capabilities/"),
            "{err}"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
