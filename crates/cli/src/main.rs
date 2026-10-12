mod convert;
mod info;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "procreate-toolbox", version, about = "View, convert and inspect Procreate (.procreate) files")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Convert a .procreate file to PNG, JPEG or layered PSD.
    ///
    /// The two paths may be given in either order; whichever is the .procreate
    /// file is the input. The output format comes from the other path's
    /// extension unless --format is given.
    Convert(convert::Args),
    /// Print document metadata and the layer tree.
    Info(info::Args),
    /// Open files in the graphical viewer.
    #[cfg(feature = "gui")]
    View { files: Vec<std::path::PathBuf> },
}

fn main() -> ExitCode {
    // Finder on older macOS passes a `-psn_…` process serial number to app bundles.
    let cli = Cli::parse_from(std::env::args_os().filter(|a| !a.to_string_lossy().starts_with("-psn_")));
    let result = match cli.command {
        Some(Command::Convert(args)) => convert::run(args),
        Some(Command::Info(args)) => info::run(args),
        #[cfg(feature = "gui")]
        Some(Command::View { files }) => procreate_viewer::run(files),
        None => no_command(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::FAILURE
        }
    }
}

/// Launching from a macOS app bundle (Finder, Dock) passes no subcommand, so open
/// the viewer there; on a terminal, show help instead.
fn no_command() -> anyhow::Result<()> {
    #[cfg(feature = "gui")]
    if launched_from_app_bundle() {
        return procreate_viewer::run(Vec::new());
    }
    use clap::CommandFactory;
    Cli::command().print_help()?;
    Ok(())
}

#[cfg(feature = "gui")]
fn launched_from_app_bundle() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/MacOS/"))
}
