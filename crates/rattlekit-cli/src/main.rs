//! The `rattlekit` command.

mod build;
mod cli;
mod dev;
mod info;
mod init;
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
        } => init::run(path, name, force, ci),
        Command::Dev { dev_url } => dev::run(dev_url),
        Command::Build => build::run(),
        Command::Doctor => info::run(),
    };
    if let Err(message) = result {
        eprintln!("error: {message}");
        std::process::exit(1);
    }
}
