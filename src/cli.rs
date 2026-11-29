use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "pock", version, about = "Fast translator for X11 desktops")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(about = "Translate text from arguments or stdin")]
    Translate(TranslateArgs),
    #[command(about = "List supported languages")]
    Langs {
        #[arg(long, help = "Print as JSON")]
        json: bool,
    },
}

#[derive(Debug, Args)]
pub struct TranslateArgs {
    #[arg(help = "Text to translate (reads stdin when omitted)")]
    pub text: Vec<String>,
    #[arg(short = 's', long = "from", value_name = "LANG", help = "Source language (default: detect)")]
    pub from: Option<String>,
    #[arg(short = 't', long = "to", value_name = "LANG", help = "Target language (default: from config)")]
    pub to: Option<String>,
    #[arg(long, value_name = "NAME", help = "Use only this engine (google, mymemory)")]
    pub engine: Option<String>,
    #[arg(long, help = "Print the full result as JSON")]
    pub json: bool,
    #[arg(long, help = "Translate each input line separately")]
    pub lines: bool,
    #[arg(long, help = "Do not save to history")]
    pub no_history: bool,
}
