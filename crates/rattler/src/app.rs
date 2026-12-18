//! Application lifecycle and handle.

#[cfg(feature = "wry")]
use std::sync::Arc;

use rattler_config::config::Config;

use crate::assets::{self, AssetResolver};
use crate::error::Error;
use crate::event;
use crate::ipc::{self, CommandHandler};
use crate::manager::Manager;

/// Runtime data generated for an app: its configuration and embedded assets.
///
/// Built by `generate_context!` and handed to [`Builder::build`](crate::Builder::build).
pub struct Context {
    config: Config,
    assets: &'static [(&'static str, &'static [u8])],
}

impl Context {
    pub fn new(config: Config, assets: &'static [(&'static str, &'static [u8])]) -> Self {
        Self { config, assets }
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
        Self::new(config, assets)
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn assets(&self) -> &'static [(&'static str, &'static [u8])] {
        self.assets
    }
}

/// A built application: configuration, assets, command handler and state.
pub struct App {
    config: Config,
    invoke_handler: Box<dyn CommandHandler + Send + Sync>,
    asset_resolver: AssetResolver,
    manager: Manager,
}

impl App {
    pub(crate) fn new(
        context: Context,
        invoke_handler: Box<dyn CommandHandler + Send + Sync>,
        asset_resolver: AssetResolver,
    ) -> Self {
        let Context { config, assets: _ } = context;
        Self {
            config,
            invoke_handler,
            asset_resolver,
            manager: Manager::new(),
        }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn manager(&self) -> &Manager {
        &self.manager
    }

    /// The command handler the IPC layer dispatches to.
    pub fn invoke_handler(&self) -> &(dyn CommandHandler + Send + Sync) {
        &*self.invoke_handler
    }

    /// Opens the main window and runs the event loop until exit.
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
            AssetRequest as RuntimeRequest, CustomProtocol, IpcMessage, Runtime as _,
            WebviewAttributes, WindowAttributes,
        };
        use rattler_runtime_wry::runtime::WryRuntime;

        let App {
            config,
            invoke_handler,
            asset_resolver,
            ..
        } = self;
        let window = config.default_window();
        let config = Arc::new(config);
        let resolver = Arc::new(asset_resolver);
        let handler: Arc<dyn CommandHandler + Send + Sync> = Arc::from(invoke_handler);
        // Filled once the webview exists; the IPC handler delivers responses through it.
        let target: Arc<
            std::sync::Mutex<Option<(rattler_runtime::RuntimeHandle, rattler_runtime::WebviewId)>>,
        > = Arc::new(std::sync::Mutex::new(None));

        let assets_config = Arc::clone(&config);
        let assets_resolver = Arc::clone(&resolver);
        let protocol = CustomProtocol {
            name: "rattler".into(),
            handler: Arc::new(move |request: RuntimeRequest| {
                serve(request, &assets_resolver, &assets_config)
            }),
        };

        {
            // Events emitted by commands or the backend evaluate in the webview.
            let target = Arc::clone(&target);
            event::set_emitter(Box::new(move |event: &event::Event| {
                let target = target.lock().expect("ipc target lock");
                if let Some((handle, webview)) = target.as_ref() {
                    if let Err(error) = handle.evaluate_script(*webview, &event.to_js()) {
                        eprintln!("rattler: failed to deliver event: {error}");
                    }
                }
            }));
        }

        let ipc_handler = {
            let handler = Arc::clone(&handler);
            let target = Arc::clone(&target);
            Box::new(move |message: IpcMessage| {
                let Some(invoke) = ipc::parse_invoke(&message.body) else {
                    eprintln!("rattler: dropping malformed IPC message");
                    return;
                };
                let id = invoke.id();
                let response = ipc::format_response(id, &handler.handle(invoke));
                let target = target.lock().expect("ipc target lock");
                match target.as_ref() {
                    Some((handle, webview)) => {
                        if let Err(error) = handle.evaluate_script(*webview, &response) {
                            eprintln!("rattler: failed to deliver ipc response: {error}");
                        }
                    }
                    None => eprintln!("rattler: webview not ready, ipc response dropped"),
                }
            })
        };

        let webview = WebviewAttributes {
            url: "rattler://localhost/".into(),
            initialization_script: vec![assets::BRIDGE_JS.into()],
            ipc_handler: Some(ipc_handler),
            custom_protocols: vec![protocol],
        };

        let target_for_run = Arc::clone(&target);
        WryRuntime::new()
            .run(move |handle| {
                let opened = handle
                    .create_window(
                        WindowAttributes::default()
                            .with_label(window.label.clone())
                            .with_title(window.title.clone())
                            .with_size(window.width, window.height)
                            .with_resizable(window.resizable)
                            .with_min_size(window.min_width, window.min_height),
                    )
                    .map_err(Error::from_runtime)
                    .and_then(|id| {
                        handle
                            .create_webview(id, webview)
                            .map(|webview| (id, webview))
                            .map_err(Error::from_runtime)
                    });
                match opened {
                    Ok((_, webview)) => {
                        *target_for_run.lock().expect("ipc target lock") =
                            Some((handle.clone(), webview));
                    }
                    Err(error) => eprintln!("rattler: {error}"),
                }
            })
            .map_err(Error::from_runtime)
    }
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
