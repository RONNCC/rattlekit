//! Builder that assembles an application.

use crate::acl::Acl;
use crate::app::{App, Context};
use crate::assets::AssetResolver;
use crate::error::Error;
use crate::ipc::{CommandHandler, Invoke, InvokeError, InvokeResponse};
use crate::manager::Manager;

/// Assembles an [`App`] from a [`Context`], an invoke handler, state and an
/// asset source.
#[derive(Default)]
pub struct Builder {
    invoke_handler: Option<Box<dyn CommandHandler + Send + Sync>>,
    asset_resolver: Option<AssetResolver>,
    manager: Manager,
    capabilities_dir: Option<std::path::PathBuf>,
}

impl Builder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the handler for commands invoked from the frontend.
    pub fn invoke_handler<H>(mut self, handler: H) -> Self
    where
        H: CommandHandler + Send + Sync + 'static,
    {
        self.invoke_handler = Some(Box::new(handler));
        self
    }

    /// Makes `value` available to commands through
    /// [`Manager::state`](crate::Manager::state), keyed by its type.
    pub fn manage<T: Send + Sync + 'static>(self, value: T) -> Self {
        self.manager.add_state(value);
        self
    }

    /// Uses an existing state store, so a handler closure built with the same
    /// (cloned) [`Manager`] reads what [`Builder::manage`] would insert.
    pub fn manager(mut self, manager: Manager) -> Self {
        self.manager = manager;
        self
    }

    /// Overrides where assets are served from (embedded assets by default).
    pub fn asset_resolver(mut self, resolver: AssetResolver) -> Self {
        self.asset_resolver = Some(resolver);
        self
    }

    /// Overrides where capability files referenced by the config are read
    /// from. An explicit override wins over embedded capabilities; without
    /// one the capabilities embedded by `generate_context!` are used, falling
    /// back to `<rattler.json dir>/capabilities` (the convention `rattler
    /// init`, the examples and the docs use) when none are embedded.
    pub fn capabilities_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.capabilities_dir = Some(dir.into());
        self
    }

    pub fn build(self, context: Context) -> Result<App, Error> {
        // Fail before any window opens: the webview map is keyed by label.
        for (index, window) in context.config().app.windows.iter().enumerate() {
            if window.label.is_empty() {
                return Err(Error::Config(rattler_config::ConfigError::InvalidWindow(
                    format!("window {index} has an empty label"),
                )));
            }
            if context.config().app.windows[..index]
                .iter()
                .any(|earlier| earlier.label == window.label)
            {
                return Err(Error::Config(rattler_config::ConfigError::InvalidWindow(
                    format!("duplicate window label {:?}", window.label),
                )));
            }
        }
        let asset_resolver = self
            .asset_resolver
            .unwrap_or(AssetResolver::Embedded(context.assets()));
        // An explicit directory wins; otherwise use the capabilities
        // generate_context! embedded, falling back to disk for dev builds.
        let acl = match self.capabilities_dir {
            Some(dir) => Acl::from_config(context.config(), &dir)?,
            None if !context.capabilities().is_empty() => {
                Acl::from_embedded(context.capabilities(), context.config())?
            }
            None => Acl::from_config(
                context.config(),
                &default_capabilities_dir(context.config_path()),
            )?,
        };
        Ok(App::new(
            context,
            self.invoke_handler.unwrap_or_else(|| Box::new(deny_all)),
            asset_resolver,
            acl,
            self.manager,
        ))
    }

    /// Builds the app and runs it.
    pub fn run(self, context: Context) -> Result<(), Error> {
        self.build(context)?.run()
    }
}

/// Where capability files live when neither an override nor embedded
/// capabilities are available: `capabilities/` next to `rattler.json`, else
/// `capabilities/` in the current directory.
///
/// Dev-only fallback: a bundled app carries its capabilities embedded, so
/// this path is for `cargo run` and the examples, never for a shipped build.
fn default_capabilities_dir(config_path: Option<&std::path::Path>) -> std::path::PathBuf {
    match config_path.and_then(std::path::Path::parent) {
        Some(dir) => dir.join("capabilities"),
        None => std::path::PathBuf::from("capabilities"),
    }
}

/// Default handler: nothing is allowed without an explicit handler.
fn deny_all(_invoke: Invoke) -> InvokeResponse {
    Err(InvokeError::CommandNotFound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rattler_config::config::Config;

    static ASSETS: &[(&str, &[u8])] = &[("/index.html", b"<html></html>")];

    fn context() -> Context {
        let config: Config = serde_json::from_str(
            r#"{"productName":"t","version":"0.0.1","identifier":"com.example.t",
                "app":{"security":{"capabilities":["default"]}}}"#,
        )
        .unwrap();
        Context::new(config, ASSETS, &[])
    }

    fn capabilities_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rattler-builder-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("default.json"),
            r#"{"identifier":"default","windows":["main"],"permissions":["allow-greet"]}"#,
        )
        .unwrap();
        dir
    }

    #[test]
    fn default_capabilities_dir_is_next_to_the_config() {
        let path = std::path::Path::new("/app/rattler.json");
        assert_eq!(
            default_capabilities_dir(Some(path)),
            std::path::PathBuf::from("/app/capabilities")
        );
        assert_eq!(
            default_capabilities_dir(None),
            std::path::PathBuf::from("capabilities")
        );
    }

    #[test]
    fn capability_reference_resolves_from_the_capabilities_dir() {
        let dir = capabilities_dir("resolve");
        let app = Builder::new()
            .capabilities_dir(&dir)
            .build(context())
            .unwrap();
        assert!(app.acl().resolve("main", "greet"));
        assert!(!app.acl().resolve("main", "other"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
