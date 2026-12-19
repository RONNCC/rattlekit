//! Build tooling for Rattler apps.

pub mod build;

use std::path::{Path, PathBuf};

/// Build-script entry point: locate and validate `rattler.json`, emit
/// `cargo:rerun-if-changed` for the config, `capabilities/` and `ui/` dirs,
/// and expose `identifier` / product name to the app via `cargo:` metadata.
pub fn build() {
    let config_path = config_path();

    assert!(
        config_path.exists(),
        "{}: rattler.json not found: run `rattler init` in your app directory (or set RATTLER_CONFIG)",
        config_path.display()
    );
    println!("cargo:rerun-if-changed={}", config_path.display());

    println!("cargo:rerun-if-env-changed=RATTLER_CONFIG");

    let config_dir = config_path.parent().unwrap_or_else(|| Path::new("."));
    let capabilities = config_dir.join("capabilities");
    if capabilities.exists() {
        println!("cargo:rerun-if-changed={}", capabilities.display());
    }

    let config = rattler_config::Config::from_path(&config_path).unwrap_or_else(|err| {
        panic!(
            "{}: invalid rattler.json ({err}): fix the config, see schema/rattler.schema.json",
            config_path.display()
        )
    });

    if !config.build.frontend_dist.is_empty() {
        let ui = build::resolve(config_dir, Path::new(&config.build.frontend_dist));
        if ui.exists() {
            println!("cargo:rerun-if-changed={}", ui.display());
        }
    }

    println!("cargo:identifier={}", config.identifier);
    println!("cargo:product-name={}", config.product_name);
}

/// `RATTLER_CONFIG` if set, else `rattler.json` in `CARGO_MANIFEST_DIR`.
fn config_path() -> PathBuf {
    match std::env::var_os("RATTLER_CONFIG") {
        Some(path) => PathBuf::from(path),
        None => Path::new(&std::env::var("CARGO_MANIFEST_DIR").expect(
            "CARGO_MANIFEST_DIR is not set: run this from an app build.rs (or set RATTLER_CONFIG)",
        ))
        .join("rattler.json"),
    }
}
