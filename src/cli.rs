use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "pock", version, about = "Fast translator for X11 desktops")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(about = "List supported languages")]
    Langs {
        #[arg(long)]
        json: bool,
    },
}
