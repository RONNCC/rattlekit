//! Application lifecycle and handle.

use std::collections::HashMap;
#[cfg(feature = "wry")]
use std::sync::{Arc, Mutex};

use rattler_config::config::Config;

#[cfg(feature = "wry")]
use rattler_runtime::{RuntimeHandle, WindowId};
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
    capabilities: &'static [(&'static str, &'static str)],
    config_path: Option<std::path::PathBuf>,
}

impl Context {
    pub fn new(
        config: Config,
        assets: &'static [(&'static str, &'static [u8])],
        capabilities: &'static [(&'static str, &'static str)],
    ) -> Self {
        Self {
            config,
            assets,
            capabilities,
            config_path: None,
        }
    }

    /// Parses a `rattler.json` document produced by `generate_context!`.
    ///
    /// # Panics
    ///
    /// Panics if `raw` is not a valid `rattler.json`, which means the
    /// config was not validated at build time.
    pub fn from_json(
        raw: &str,
        assets: &'static [(&'static str, &'static [u8])],
        capabilities: &'static [(&'static str, &'static str)],
    ) -> Self {
        let config =
            serde_json::from_str(raw).expect("generate_context!: rattler.json is not valid");
        let mut context = Self::new(config, assets, capabilities);
        context.config_path = std::env::var_os("RATTLER_CONFIG").map(std::path::PathBuf::from);
        context
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn assets(&self) -> &'static [(&'static str, &'static [u8])] {
        self.assets
    }

    /// Capability file contents embedded at compile time, by name.
    pub fn capabilities(&self) -> &'static [(&'static str, &'static str)] {
        self.capabilities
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
    ///
    /// While the app runs, it also holds an [`AppHandle`] (keyed by type), so
    /// a command can resize, retitle, focus or close a window by label with
    /// `manager.state::<AppHandle>()`.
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
            manager,
            acl,
        } = self;
        // `rattler dev` exports the dev server URL; `build.devUrl` is the
        // fallback, and the embedded assets are used when neither is set.
        // A release build ignores both: loading a remote origin there would
        // also make the bridge trust it.
        let configured_dev_url =
            dev_url_from(std::env::var("RATTLER_DEV_URL").ok(), config.build.dev_url.clone());
        let dev_url = dev_url(configured_dev_url.clone(), cfg!(debug_assertions));
        if dev_url.is_none() {
            if let Some(url) = configured_dev_url {
                eprintln!(
                    "rattler: ignoring dev server {url:?} in a release build; \
                     embedded assets are used"
                );
            }
        }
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
        // message; events go to every window, or to one by label.
        let webviews: Arc<Mutex<HashMap<String, WebviewId>>> =
            Arc::new(Mutex::new(HashMap::new()));
        // Window label -> its window, so commands can address a window by
        // label. Kept next to the webview map: both are filled as windows
        // are created.
        let window_ids: Arc<Mutex<HashMap<String, WindowId>>> =
            Arc::new(Mutex::new(HashMap::new()));

        let runtime = WryRuntime::new().track_webviews(Arc::clone(&webviews));
        let window_handle = runtime.handle();
        let wry = runtime.wry_handle();
        // Registered before the loop starts, so a command dispatched from
        // the first page load already finds it.
        manager.add_state(AppHandle {
            handle: window_handle,
            windows: Arc::clone(&window_ids),
        });

        let assets_config = Arc::clone(&config);
        let assets_resolver = Arc::clone(&resolver);
        let protocol = CustomProtocol {
            name: "rattler".into(),
            handler: Arc::new(move |request: RuntimeRequest| {
                serve(request, &assets_resolver, &assets_config)
            }),
        };

        {
            // Events evaluate in the webview of their target window.
            let wry = wry.clone();
            let webviews = Arc::clone(&webviews);
            crate::event::set_emitter(Box::new(move |event: &crate::event::Event| {
                let script = event.to_js();
                let mut map = webviews.lock().expect("webview map lock");
                match event.target() {
                    crate::event::EventTarget::Any => {
                        if delivered(
                            &mut map,
                            |webview| wry.evaluate_script(webview, &script),
                            webview_gone,
                        ) {
                            Ok(())
                        } else {
                            Err(Error::Ipc("no frontend connected".into()))
                        }
                    }
                    crate::event::EventTarget::Window(label) => match targeted(
                        &mut map,
                        label,
                        |webview| wry.evaluate_script(webview, &script),
                        webview_gone,
                    ) {
                        Some(true) => Ok(()),
                        Some(false) => Err(Error::Ipc("frontend disconnected".into())),
                        None => Err(Error::Ipc(format!("unknown window {label:?}"))),
                    },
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
                            // Only a webview the runtime no longer knows means
                            // the window closed; a transient failure must not
                            // evict a live window from the map.
                            if webview_gone(&error) {
                                map.remove(&window);
                            }
                        }
                    }
                    None => eprintln!("rattler: no webview for window {window:?}, ipc response dropped"),
                }
            }
        });

        // The dev server (if any) is the only other origin the bridge
        // trusts: `rattler dev` loads the frontend from it.
        let dev_origin: Option<String> = dev_url.as_deref().and_then(rattler_runtime::origin_of);
        // Empty in production, so the webview may only navigate to the app.
        let allowed_origins: Vec<String> = dev_origin.iter().cloned().collect();
        let ipc_handler = {
            let handler: Arc<dyn CommandHandler + Send + Sync> = handler;
            let acl = Arc::clone(&acl);
            // Only `None` if the pool shut down first: log and drop messages
            // instead of panicking.
            let pool = pool.submit_handle();
            if pool.is_none() {
                eprintln!("rattler: worker pool already shut down, ipc disabled");
            }
            Box::new(move |message: rattler_runtime::IpcMessage| {
                // Only the app's own pages may talk over the bridge; a
                // navigated page keeps the injected IPC object otherwise.
                if !trusted_origin(&message.uri, dev_origin.as_deref()) {
                    eprintln!("rattler: ipc message from foreign origin {:?} dropped", message.uri);
                    return;
                }
                let Some(pool) = &pool else {
                    return;
                };
                if !pool.dispatch(
                    handler.clone(),
                    acl.clone(),
                    message.window,
                    message.body,
                ) {
                    eprintln!("rattler: worker pool closed, ipc message dropped");
                }
            })
        };

        // Every window gets the same bridge, IPC handler and protocol.
        let initial_url = webview_url(dev_url.as_deref());
        let webview_attrs = move || WebviewAttributes {
            url: initial_url.clone(),
            initialization_script: vec![assets::BRIDGE_JS.into()],
            ipc_handler: Some(ipc_handler.clone()),
            custom_protocols: vec![protocol.clone()],
            allowed_origins: allowed_origins.clone(),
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
                    window_ids
                        .lock()
                        .expect("window map lock")
                        .insert(window.label.clone(), window_id);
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

/// A handle to the running app's windows, managed for commands.
///
/// Resolves window labels to runtime ids and forwards window operations to
/// the runtime. Window creation stays with the app's `run`, so the maps here
/// only ever describe windows that already exist.
#[cfg(feature = "wry")]
pub struct AppHandle {
    handle: RuntimeHandle,
    windows: Arc<Mutex<HashMap<String, WindowId>>>,
}

#[cfg(feature = "wry")]
impl AppHandle {
    /// The window id of `label`, or an error naming the unknown label.
    fn window(&self, label: &str) -> Result<WindowId, Error> {
        resolve_window(&self.windows.lock().expect("window map lock"), label)
    }

    /// Changes the title of the window `label`.
    pub fn set_title(&self, label: &str, title: &str) -> Result<(), Error> {
        self.handle
            .set_window_title(self.window(label)?, title)
            .map_err(Error::from)
    }

    /// Gives the window `label` focus.
    pub fn focus(&self, label: &str) -> Result<(), Error> {
        self.handle.focus_window(self.window(label)?);
        Ok(())
    }

    /// Closes the window `label`, ending the app when it was the last one.
    pub fn close(&self, label: &str) -> Result<(), Error> {
        let id = self.window(label)?;
        // Drop the label first: the window is going away, so events and
        // commands must stop finding it even before the loop applies it.
        self.windows
            .lock()
            .expect("window map lock")
            .remove(label);
        self.handle.close_window(id).map_err(Error::from)
    }
}

/// The window id of `label` in `windows`, or an error naming the label.
#[cfg(feature = "wry")]
fn resolve_window(
    windows: &HashMap<String, WindowId>,
    label: &str,
) -> Result<WindowId, Error> {
    windows
        .get(label)
        .copied()
        .ok_or_else(|| Error::Runtime(format!("unknown window {label:?}")))
}

/// Whether a delivery error means the webview no longer exists. The wry
/// runtime reports a missing webview as `Webview("unknown webview N")`; any
/// other error (a script error, GTK failure) is transient for the map.
fn webview_gone(error: &rattler_runtime::RuntimeError) -> bool {
    matches!(error, rattler_runtime::RuntimeError::Webview(message) if message.starts_with("unknown webview"))
}

/// Delivers to every registered webview, dropping only the ones the runtime
/// no longer has (their window closed), and reports whether any was reached.
fn delivered<E>(
    map: &mut HashMap<String, WebviewId>,
    mut send: impl FnMut(WebviewId) -> Result<(), E>,
    gone: impl Fn(&E) -> bool,
) -> bool {
    let mut any = false;
    map.retain(|_, webview| match send(*webview) {
        Ok(()) => {
            any = true;
            true
        }
        Err(error) => !gone(&error),
    });
    any
}

/// Delivers to one window's webview, dropping it only when the runtime no
/// longer has it. `None` when the label is not registered; `Some(false)` when
/// its webview is gone or the send failed transiently.
fn targeted<E>(
    map: &mut HashMap<String, WebviewId>,
    label: &str,
    send: impl FnOnce(WebviewId) -> Result<(), E>,
    gone: impl Fn(&E) -> bool,
) -> Option<bool> {
    let webview = *map.get(label)?;
    match send(webview) {
        Ok(()) => Some(true),
        Err(error) => {
            if gone(&error) {
                map.remove(label);
            }
            Some(false)
        }
    }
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

/// The dev server URL: the runtime env `rattler dev` sets wins over
/// `build.devUrl`; an empty value counts as unset. Only a debug build uses
/// it (`debug`): a release binary never loads (or trusts) a dev origin.
fn dev_url_from(env: Option<String>, config: Option<String>) -> Option<String> {
    env.or(config).filter(|url| !url.is_empty())
}

/// The dev server URL to actually load: [`dev_url_from`], gated on `debug`.
fn dev_url(configured: Option<String>, debug: bool) -> Option<String> {
    configured.filter(|_| debug)
}

/// The initial webview URL: the dev server when one is configured, else
/// the embedded assets served over `rattler://`.
fn webview_url(dev_url: Option<&str>) -> String {
    dev_url
        .filter(|url| !url.is_empty())
        .map_or_else(|| "rattler://localhost/".to_string(), str::to_owned)
}

/// The origin the embedded app is served from.
const APP_ORIGIN: &str = "rattler://localhost";

/// Whether `uri` may talk over the bridge: the app's own origin exactly
/// (any case), or the dev server origin when one is configured. The
/// origins are compared whole: a bare `rattler:` prefix is not trusted.
fn trusted_origin(uri: &str, dev_origin: Option<&str>) -> bool {
    let origin = rattler_runtime::origin_of(uri);
    let matches = |allowed: &str| {
        origin
            .as_deref()
            .is_some_and(|origin| origin.eq_ignore_ascii_case(allowed))
    };
    matches(APP_ORIGIN) || dev_origin.is_some_and(matches)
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
        let ok = delivered(
            &mut map,
            |webview| {
                seen.push(webview);
                if webview == WebviewId(1) {
                    Err("unknown webview")
                } else {
                    Ok(())
                }
            },
            |error: &&str| *error == "unknown webview",
        );
        assert!(ok);
        assert_eq!(seen.len(), 2);
        assert_eq!(map.get("main"), Some(&WebviewId(0)));
        assert!(!map.contains_key("closed"));

        // A transient failure keeps the window; only a gone webview is pruned.
        let mut map = HashMap::new();
        map.insert("main".to_string(), WebviewId(0));
        let ok = delivered(
            &mut map,
            |_| Err::<(), _>("script error"),
            |error: &&str| *error == "unknown webview",
        );
        assert!(!ok);
        assert_eq!(map.get("main"), Some(&WebviewId(0)));

        // Nothing left to deliver to.
        let mut empty = HashMap::new();
        assert!(!delivered(&mut empty, |_| Ok::<(), ()>(()), |_: &()| false));
    }

    #[test]
    fn targeting_delivers_to_one_window() {
        let mut map = HashMap::new();
        map.insert("main".to_string(), WebviewId(0));
        map.insert("settings".to_string(), WebviewId(1));

        // Only the addressed window is reached.
        let mut seen = Vec::new();
        let ok = targeted(&mut map, "settings", |webview| {
            seen.push(webview);
            Ok::<(), &str>(())
        }, |_| false);
        assert_eq!(ok, Some(true));
        assert_eq!(seen, vec![WebviewId(1)]);

        // An unknown label never sends.
        let mut sent = false;
        let ok = targeted(&mut map, "closed", |_| {
            sent = true;
            Ok::<(), &str>(())
        }, |_| false);
        assert_eq!(ok, None);
        assert!(!sent);

        // A gone webview is pruned; a transient failure keeps the window.
        let ok = targeted(&mut map, "main", |_| Err::<(), _>("unknown webview"), |e: &&str| *e == "unknown webview");
        assert_eq!(ok, Some(false));
        assert!(!map.contains_key("main"));
        let ok = targeted(&mut map, "settings", |_| Err::<(), _>("script error"), |e: &&str| *e == "unknown webview");
        assert_eq!(ok, Some(false));
        assert!(map.contains_key("settings"));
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
    fn dev_url_wins_over_embedded_assets() {
        assert_eq!(webview_url(Some("http://localhost:5173")), "http://localhost:5173");
        assert_eq!(webview_url(None), "rattler://localhost/");
        assert_eq!(webview_url(Some("")), "rattler://localhost/");
    }

    #[test]
    fn env_dev_url_wins_over_config() {
        let env = Some("http://localhost:5173".to_string());
        let config = Some("http://localhost:4000".to_string());
        assert_eq!(
            dev_url_from(env.clone(), config).as_deref(),
            Some("http://localhost:5173")
        );
        assert_eq!(
            dev_url_from(None, Some("http://localhost:4000".into())).as_deref(),
            Some("http://localhost:4000")
        );
        assert_eq!(dev_url_from(None, None), None);
        assert_eq!(dev_url_from(Some(String::new()), None), None);
    }

    #[test]
    fn dev_url_is_ignored_in_release() {
        let configured = Some("http://localhost:5173".to_string());
        assert_eq!(dev_url(configured.clone(), true).as_deref(), Some("http://localhost:5173"));
        assert_eq!(dev_url(configured, false), None);
        assert_eq!(dev_url(None, true), None);
    }

    #[test]
    fn bridge_trusts_app_origin_and_configured_dev_origin() {
        let dev = Some("http://localhost:5173");
        // The app origin, exactly, in any case.
        assert!(trusted_origin("rattler://localhost/index.html", dev));
        assert!(trusted_origin("RATTLER://LOCALHOST/index.html", None));
        assert!(trusted_origin("rattler://localhost/", None));
        // A bare scheme prefix is not an origin.
        assert!(!trusted_origin("rattler:evil", None));
        assert!(!trusted_origin("rattler:/x", None));
        assert!(!trusted_origin("rattler://evil/index.html", None));
        // The dev origin matches exactly, path or not.
        assert!(trusted_origin("http://localhost:5173/", dev));
        assert!(trusted_origin("http://localhost:5173", dev));
        assert!(!trusted_origin("http://localhost:51730/", dev));
        assert!(!trusted_origin("http://localhost:5173.evil.com/", dev));
        assert!(!trusted_origin("https://example.com/", dev));
        // Production: only the app origin.
        assert!(!trusted_origin("http://localhost:5173/", None));
    }

    #[test]
    #[cfg(feature = "wry")]
    fn window_labels_resolve_to_runtime_ids() {
        let windows = HashMap::from([
            ("main".to_string(), WindowId(0)),
            ("settings".to_string(), WindowId(1)),
        ]);
        assert_eq!(resolve_window(&windows, "main").unwrap(), WindowId(0));
        assert_eq!(resolve_window(&windows, "settings").unwrap(), WindowId(1));
        assert!(resolve_window(&windows, "closed").is_err());
        assert!(resolve_window(&HashMap::new(), "main").is_err());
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
