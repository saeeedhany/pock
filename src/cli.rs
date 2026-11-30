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
    #[command(about = "Run the background daemon that shows popups")]
    Daemon,
    #[command(about = "Show the popup for the current selection")]
    Popup {
        #[arg(long, help = "Translate this text instead of the selection")]
        text: Option<String>,
        #[arg(short = 't', long = "to", value_name = "LANG", help = "Target language (default: from config)")]
        to: Option<String>,
    },
    #[command(about = "Freeze the screen, then click a line or drag a box to read and translate it")]
    Ocr {
        #[arg(long, help = "Print the text instead of translating it")]
        print: bool,
    },
    #[command(about = "Turn translate on select on or off (toggles when no state is given)")]
    Select {
        #[arg(value_enum, default_value = "toggle")]
        state: SelectState,
    },
    #[command(about = "Read all the text in the focused window and translate it")]
    Window {
        #[arg(long, help = "Print the text instead of translating it")]
        print: bool,
    },
    #[command(about = "Pronounce text")]
    Speak(SpeakArgs),
    #[command(about = "Reload the daemon's configuration")]
    Reload,
    #[command(about = "Stop the daemon")]
    Quit,
    #[command(about = "Browse and manage translation history")]
    History(HistoryArgs),
    #[command(about = "Open a window to search, read, star and delete your history")]
    Archive,
    #[command(about = "Quiz yourself on your starred words")]
    Review,
    #[command(about = "Send starred translations to Anki")]
    Anki {
        #[command(subcommand)]
        command: AnkiCommand,
    },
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
    #[arg(long, value_name = "NAME", help = "Use only this engine (google, mymemory, libretranslate, deepl)")]
    pub engine: Option<String>,
    #[arg(long, help = "Print the full result as JSON")]
    pub json: bool,
    #[arg(long, help = "Translate each input line separately")]
    pub lines: bool,
    #[arg(long, help = "Do not save to history")]
    pub no_history: bool,
    #[arg(long, help = "Ask the engines even if history has this text")]
    pub fresh: bool,
}

#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct HistoryArgs {
    #[command(subcommand)]
    pub command: Option<HistoryCommand>,
    #[command(flatten)]
    pub list: ListArgs,
}

#[derive(Debug, Subcommand)]
pub enum HistoryCommand {
    #[command(about = "List or search history (the default)")]
    List(ListArgs),
    #[command(about = "Star or unstar an entry")]
    Star {
        id: i64,
        #[arg(long, help = "Remove the star")]
        off: bool,
    },
    #[command(about = "Delete an entry")]
    Delete { id: i64 },
    #[command(about = "Delete every entry")]
    Clear {
        #[arg(long, help = "Confirm deleting everything")]
        yes: bool,
    },
    #[command(about = "Print the whole history")]
    Export {
        #[arg(long, value_enum, default_value = "json")]
        format: ExportFormat,
    },
}

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum ExportFormat {
    Json,
    Tsv,
    Csv,
}

#[derive(Debug, Args, Default)]
pub struct ListArgs {
    #[arg(long, value_name = "TEXT", help = "Search source and translation")]
    pub search: Option<String>,
    #[arg(long, value_name = "LANG", help = "Only entries translated from this language")]
    pub from: Option<String>,
    #[arg(long, value_name = "LANG", help = "Only entries translated to this language")]
    pub to: Option<String>,
    #[arg(long, help = "Only starred entries")]
    pub starred: bool,
    #[arg(long, value_name = "YYYY-MM-DD", help = "Only entries used on or after this day")]
    pub since: Option<String>,
    #[arg(long, value_name = "YYYY-MM-DD", help = "Only entries used on or before this day")]
    pub until: Option<String>,
    #[arg(long, value_name = "N", default_value_t = 50, help = "Maximum entries, 0 for all")]
    pub limit: usize,
    #[arg(long, group = "format", help = "Print as JSON")]
    pub json: bool,
    #[arg(long, group = "format", help = "Print as TSV")]
    pub tsv: bool,
    #[arg(long, group = "format", help = "Print as CSV")]
    pub csv: bool,
}

#[derive(Debug, Args)]
pub struct SpeakArgs {
    #[arg(help = "Text to pronounce (reads stdin when omitted)")]
    pub text: Vec<String>,
    #[arg(short = 'l', long = "lang", value_name = "LANG", help = "Language (default: detect)")]
    pub lang: Option<String>,
    #[arg(long, value_enum, help = "Speech provider (default: from config)")]
    pub provider: Option<ProviderArg>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum SelectState {
    On,
    Off,
    Toggle,
}

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum ProviderArg {
    Google,
    Espeak,
}

#[derive(Debug, Subcommand)]
pub enum AnkiCommand {
    #[command(about = "Write every starred word to a deck file that Anki or AnkiDroid can import")]
    Export {
        #[arg(default_value = "pock.apkg", help = "Where to write the deck")]
        path: std::path::PathBuf,
        #[arg(long, help = "Leave out the pronunciations")]
        no_sound: bool,
    },
    #[command(about = "Send every starred translation not sent yet")]
    Sync,
    #[command(about = "Say whether Anki is reachable and how many words are waiting")]
    Status,
}
