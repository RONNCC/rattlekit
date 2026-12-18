//! Builder that assembles an application.

use crate::app::{App, Context};
use crate::assets::AssetResolver;
use crate::error::Error;
use crate::ipc::{CommandHandler, Invoke, InvokeError, InvokeResponse};

/// Assembles an [`App`] from a [`Context`], an invoke handler and an asset source.
#[derive(Default)]
pub struct Builder {
    invoke_handler: Option<Box<dyn CommandHandler + Send + Sync>>,
    asset_resolver: Option<AssetResolver>,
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

    /// Overrides where assets are served from (embedded assets by default).
    pub fn asset_resolver(mut self, resolver: AssetResolver) -> Self {
        self.asset_resolver = Some(resolver);
        self
    }

    pub fn build(self, context: Context) -> Result<App, Error> {
        let asset_resolver = self
            .asset_resolver
            .unwrap_or(AssetResolver::Embedded(context.assets()));
        Ok(App::new(
            context,
            self.invoke_handler.unwrap_or_else(|| Box::new(deny_all)),
            asset_resolver,
        ))
    }

    /// Builds the app and runs it.
    pub fn run(self, context: Context) -> Result<(), Error> {
        self.build(context)?.run()
    }
}

/// Default handler: nothing is allowed without an explicit handler.
fn deny_all(_invoke: Invoke) -> InvokeResponse {
    Err(InvokeError::CommandNotFound)
}
