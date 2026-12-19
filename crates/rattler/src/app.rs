//! Application lifecycle and handle.

use std::collections::HashMap;
#[cfg(feature = "wry")]
use std::sync::{Arc, Mutex};

use rattler_config::config::Config;

use rattler_runtime::WebviewId;

use crate::acl::Acl;
use crate::assets::{self, AssetResolver};
use crate::error::Error;
use crate::ipc::{self, CommandHandler};
use crate::manager::Manager;

/// Runtime data generated for an app: its configuration and embedded assets.
///
/// Built by `generate_context!` and handed to [`Builder::build`](crate::Builder::build).
pub struct Context {
    config: Config,
    assets: &'static [(&'static str, &'static [u8])],
    config_path: Option<std::path::PathBuf>,
}

impl Context {
    pub fn new(config: Config, assets: &'static [(&'static str, &'static [u8])]) -> Self {
        Self {
            config,
            assets,
            config_path: None,
        }
    }

    /// Parses a `rattler.json` document produced by `generate_context!`.
    ///
    /// # Panics
    ///
    /// Panics if `raw` is not a valid `rattler.json`, which means the
    /// config was not validated at build time.
    pub fn from_json(raw: &str, assets: &'static [(&'static str, &'static [u8])]) -> Self {
        let config =
            serde_json::from_str(raw).expect("generate_context!: rattler.json is not valid");
        let mut context = Self::new(config, assets);
        context.config_path = std::env::var_os("RATTLER_CONFIG").map(std::path::PathBuf::from);
        context
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn assets(&self) -> &'static [(&'static str, &'static [u8])] {
        self.assets
    }

    /// Where the config was loaded from, when known (`RATTLER_CONFIG`).
    /// Capability files resolve relative to its directory.
    pub fn config_path(&self) -> Option<&std::path::Path> {
        self.config_path.as_deref()
    }
}

/// A built application: configuration, assets, command handler, allowlist
/// and shared state.
pub struct App {
    config: Config,
    invoke_handler: Arc<dyn CommandHandler + Send + Sync>,
    asset_resolver: AssetResolver,
    manager: Arc<Manager>,
    acl: Acl,
}

impl App {
    pub(crate) fn new(
        context: Context,
        invoke_handler: Box<dyn CommandHandler + Send + Sync>,
        asset_resolver: AssetResolver,
        acl: Acl,
        manager: Manager,
    ) -> Self {
        let Context {
            config, assets: _, ..
        } = context;
        Self {
            config,
            invoke_handler: Arc::from(invoke_handler),
            asset_resolver,
            manager: Arc::new(manager),
            acl,
        }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Shared state for commands, as registered with
    /// [`Builder::manage`](crate::Builder::manage).
    pub fn manager(&self) -> &Arc<Manager> {
        &self.manager
    }

    /// The resolved allowlist: default-deny, deny wins over allow.
    pub fn acl(&self) -> &Acl {
        &self.acl
    }

    /// The command handler the IPC layer dispatches to.
    pub fn invoke_handler(&self) -> &(dyn CommandHandler + Send + Sync) {
        &*self.invoke_handler
    }

    /// Opens every configured window and runs the event loop until exit.
    pub fn run(self) -> Result<(), Error> {
        #[cfg(feature = "wry")]
        {
            self.run_wry()
        }
        #[cfg(not(feature = "wry"))]
        {
            let _ = self;
            Err(Error::NoRuntime)
        }
    }

    #[cfg(feature = "wry")]
    fn run_wry(self) -> Result<(), Error> {
        use rattler_runtime::{
            AssetRequest as RuntimeRequest, CustomProtocol, Runtime as _, WebviewAttributes,
            WindowAttributes,
        };
        use rattler_runtime_wry::WryRuntime;

        let App {
            config,
            invoke_handler,
            asset_resolver,
            // Commands reach the state through the handler, which captured it.
            manager: _,
            acl,
        } = self;
        let windows = if config.app.windows.is_empty() {
            vec![config.default_window()]
        } else {
            config.app.windows.clone()
        };
        validate_window_labels(&windows).map_err(Error::Config)?;
        let config = Arc::new(config);
        let resolver = Arc::new(asset_resolver);
        let acl = Arc::new(acl);
        let handler = invoke_handler;

        // Window label -> its webview, filled as the runtime creates them.
        // IPC responses go to the webview of the window that sent the
        // message; events go to every window (EventTarget has only `Any`).
        let webviews: Arc<Mutex<HashMap<String, WebviewId>>> =
            Arc::new(Mutex::new(HashMap::new()));

        let runtime = WryRuntime::new();
        let wry = runtime.wry_handle();

        let assets_config = Arc::clone(&config);
        let assets_resolver = Arc::clone(&resolver);
        let protocol = CustomProtocol {
            name: "rattler".into(),
            handler: Arc::new(move |request: RuntimeRequest| {
                serve(request, &assets_resolver, &assets_config)
            }),
        };

        {
            // Events evaluate in the webview of every open window.
            let wry = wry.clone();
            let webviews = Arc::clone(&webviews);
            crate::event::set_emitter(Box::new(move |event: &crate::event::Event| {
                let script = event.to_js();
                let mut map = webviews.lock().expect("webview map lock");
                if delivered(&mut map, |webview| wry.evaluate_script(webview, &script)) {
                    Ok(())
                } else {
                    Err(Error::Ipc("no frontend connected".into()))
                }
            }));
        }

        let pool = ipc::WorkerPool::new(ipc::WORKERS, {
            let wry = wry.clone();
            let webviews = Arc::clone(&webviews);
            move |window: String, script: String| {
                // Runs on a worker: post the script to the UI thread.
                let mut map = webviews.lock().expect("webview map lock");
                match webview_for(&map, &window) {
                    Some(webview) => {
                        if let Err(error) = wry.evaluate_script(webview, &script) {
                            eprintln!("rattler: failed to deliver ipc response: {error}");
                            // The window closed: forget it so later
                            // deliveries stop targeting a dead webview.
                            map.remove(&window);
                        }
                    }
                    None => eprintln!("rattler: no webview for window {window:?}, ipc response dropped"),
                }
            }
        });

        let ipc_handler = {
            let handler: Arc<dyn CommandHandler + Send + Sync> = handler;
            let acl = Arc::clone(&acl);
            let pool = pool
                .submit_handle()
                .expect("worker pool lives for the app's lifetime");
            Box::new(move |message: rattler_runtime::IpcMessage| {
                // Only the app's own pages may talk over the bridge; a
                // navigated page keeps the injected IPC object otherwise.
                if !message.uri.starts_with("rattler:") {
                    eprintln!("rattler: ipc message from foreign origin {:?} dropped", message.uri);
                    return;
                }
                if !pool.dispatch(handler.clone(), acl.clone(), message.window, message.body) {
                    eprintln!("rattler: worker pool closed, ipc message dropped");
                }
            })
        };

        // Every window gets the same bridge, IPC handler and protocol.
        let webview_attrs = move || WebviewAttributes {
            url: "rattler://localhost/".into(),
            initialization_script: vec![assets::BRIDGE_JS.into()],
            ipc_handler: Some(ipc_handler.clone()),
            custom_protocols: vec![protocol.clone()],
        };

        let webviews_for_run = Arc::clone(&webviews);
        runtime
            .run(move |handle| {
                for window in &windows {
                    let window_id = handle.create_window(
                        WindowAttributes::default()
                            .with_label(window.label.clone())
                            .with_title(window.title.clone())
                            .with_size(window.width, window.height)
                            .with_resizable(window.resizable)
                            .with_min_size(window.min_width, window.min_height),
                    )?;
                    let webview_id = handle.create_webview(window_id, webview_attrs())?;
                    webviews_for_run
                        .lock()
                        .expect("webview map lock")
                        .insert(window.label.clone(), webview_id);
                }
                Ok(())
            })
            .map_err(Error::from)
    }
}

/// Delivers to every registered webview, dropping the ones the runtime no
/// longer has (their window closed), and reports whether any was reached.
fn delivered<E>(
    map: &mut HashMap<String, WebviewId>,
    mut send: impl FnMut(WebviewId) -> Result<(), E>,
) -> bool {
    let mut any = false;
    map.retain(|_, webview| match send(*webview) {
        Ok(()) => {
            any = true;
            true
        }
        Err(_) => false,
    });
    any
}

/// Rejects empty or duplicate window labels: the webview map is keyed by
/// label, so a duplicate would silently replace an earlier window.
fn validate_window_labels(
    windows: &[rattler_config::config::WindowConfig],
) -> Result<(), rattler_config::ConfigError> {
    let mut seen = std::collections::HashSet::new();
    for window in windows {
        if window.label.is_empty() {
            return Err(rattler_config::ConfigError::InvalidWindow(
                "window label must not be empty".into(),
            ));
        }
        if !seen.insert(window.label.as_str()) {
            return Err(rattler_config::ConfigError::InvalidWindow(format!(
                "duplicate window label {:?}",
                window.label
            )));
        }
    }
    Ok(())
}

/// The webview of `window`, if that window is open.
fn webview_for(map: &HashMap<String, WebviewId>, window: &str) -> Option<WebviewId> {
    map.get(window).copied()
}

/// Serve one `rattler://` request through the asset resolver.
#[cfg(feature = "wry")]
fn serve(
    request: rattler_runtime::AssetRequest,
    resolver: &AssetResolver,
    config: &Config,
) -> rattler_runtime::AssetResponse {
    let rest = request
        .uri
        .split_once("://")
        .map_or(request.uri.as_str(), |(_, rest)| rest);
    let (host, path) = rest
        .split_once('/')
        .map_or((rest, "/"), |(host, path)| (host, path));
    let local = assets::AssetRequest::new(request.method, host, format!("/{path}"));
    let response = assets::handle(&local, resolver, config);
    rattler_runtime::AssetResponse {
        status: response.status,
        headers: response.headers,
        body: response.body,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivery_prunes_closed_webviews() {
        let mut map = HashMap::new();
        map.insert("main".to_string(), WebviewId(0));
        map.insert("closed".to_string(), WebviewId(1));

        // The runtime no longer knows webview 1: it is pruned, and 0 still
        // counts as delivered.
        let mut seen = Vec::new();
        let ok = delivered(&mut map, |webview| {
            seen.push(webview);
            if webview == WebviewId(1) {
                Err("unknown webview")
            } else {
                Ok(())
            }
        });
        assert!(ok);
        assert_eq!(seen.len(), 2);
        assert_eq!(map.get("main"), Some(&WebviewId(0)));
        assert!(!map.contains_key("closed"));

        // Nothing left to deliver to.
        let mut empty = HashMap::new();
        assert!(!delivered(&mut empty, |_| Ok::<(), ()>(())));
    }

    #[test]
    fn window_labels_must_be_non_empty_and_unique() {
        use rattler_config::config::WindowConfig;
        let window = |label: &str| WindowConfig {
            label: label.into(),
            ..WindowConfig::default()
        };

        assert!(validate_window_labels(&[window("main"), window("settings")]).is_ok());
        assert!(validate_window_labels(&[window("main"), window("main")]).is_err());
        assert!(validate_window_labels(&[window("")]).is_err());
    }

    #[test]
    fn webviews_are_tracked_per_window() {
        let mut map = HashMap::new();
        map.insert("main".to_string(), WebviewId(0));
        map.insert("settings".to_string(), WebviewId(1));

        // A message from window 2 resolves to window 2's webview.
        assert_eq!(webview_for(&map, "settings"), Some(WebviewId(1)));
        assert_eq!(webview_for(&map, "main"), Some(WebviewId(0)));
        assert_eq!(webview_for(&map, "closed"), None);
    }
}
