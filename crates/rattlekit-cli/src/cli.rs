//! Command-line argument definitions.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// Build desktop apps with Rattle.
#[derive(Debug, Parser)]
#[command(name = "rattlekit", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create a new RattleKit app.
    Init {
        /// Directory to create the app in.
        path: Option<PathBuf>,
        /// App name (defaults to the directory name).
        #[arg(long)]
        name: Option<String>,
        /// Write into a non-empty directory.
        #[arg(long)]
        force: bool,
        /// Non-interactive: take defaults.
        #[arg(long)]
        ci: bool,
        /// Write a Rust app instead of a Rattle one (for macOS and Windows,
        /// where Rattle does not run).
        #[arg(long)]
        rust: bool,
    },
    /// Install the Rattle compiler (once per machine).
    Setup {
        /// Install from an already downloaded `rattle-compiler` archive.
        #[arg(long)]
        from: Option<PathBuf>,
        /// Fetch it again even if one is installed.
        #[arg(long)]
        force: bool,
    },
    /// Run the app in development mode.
    Dev {
        /// Frontend dev server URL; overrides `build.devUrl`.
        #[arg(long)]
        dev_url: Option<String>,
    },
    /// Build the app for release.
    Build,
    /// Build the app and package it as a Linux `.deb`.
    Bundle,
    /// Check the development environment.
    Doctor,
}
