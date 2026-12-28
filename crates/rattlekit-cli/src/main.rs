//! The `rattlekit` command.

mod build;
mod bundle;
mod cli;
mod dev;
mod info;
mod init;
mod rattle;
mod setup;
mod templates;

use clap::Parser;

use cli::{Cli, Command};

fn main() {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Init {
            path,
            name,
            force,
            ci,
            rust,
        } => init::run(path, name, force, ci, rust).map_err(dev::Error::from),
        Command::Dev { dev_url } => dev::run(dev_url),
        Command::Build => build::run(),
        Command::Bundle => bundle::run(),
        Command::Setup { from, force } => setup::run(from, force),
        Command::Doctor => info::run().map_err(dev::Error::from),
    };
    if let Err(error) = result {
        eprintln!("error: {}", error.message);
        std::process::exit(error.code);
    }
}
