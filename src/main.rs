mod app;
mod cli;
mod config;
mod index;
mod note;
mod session;
mod store;
mod ui;
mod watch;

use std::io::stdout;
use std::path::PathBuf;

use clap::Parser;
use ratatui::crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
};
use ratatui::crossterm::execute;

use crate::app::App;
use crate::store::Store;

#[derive(Parser)]
#[command(version, about = env!("CARGO_PKG_DESCRIPTION"))]
struct Args {
    /// Single notes folder for this session (overrides config `roots`).
    #[arg(long, global = true)]
    dir: Option<PathBuf>,
    /// Machine-readable output for subcommands.
    #[arg(long, global = true)]
    json: bool,
    /// Print detected terminal color capability and a theme test pattern, then exit.
    #[arg(long)]
    diagnose_colors: bool,
    /// Folder to add to your roots (saved to config) and open.
    folder: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Option<cli::Cmd>,
}

/// SGR background color sequence for a theme color, for the `--diagnose-colors` test pattern.
fn bg_sgr(c: ratatui::style::Color) -> String {
    use ratatui::style::Color::*;
    match c {
        Reset => "49".into(),
        Black => "40".into(),
        Red => "41".into(),
        Green => "42".into(),
        Yellow => "43".into(),
        Blue => "44".into(),
        Magenta => "45".into(),
        Cyan => "46".into(),
        Gray => "47".into(),
        DarkGray => "100".into(),
        LightRed => "101".into(),
        LightGreen => "102".into(),
        LightYellow => "103".into(),
        LightBlue => "104".into(),
        LightMagenta => "105".into(),
        LightCyan => "106".into(),
        White => "107".into(),
        Rgb(r, g, b) => format!("48;2;{r};{g};{b}"),
        Indexed(n) => format!("48;5;{n}"),
    }
}

/// SGR foreground color sequence, mirroring [`bg_sgr`].
fn fg_sgr(c: ratatui::style::Color) -> String {
    use ratatui::style::Color::*;
    match c {
        Reset => "39".into(),
        Black => "30".into(),
        Red => "31".into(),
        Green => "32".into(),
        Yellow => "33".into(),
        Blue => "34".into(),
        Magenta => "35".into(),
        Cyan => "36".into(),
        Gray => "37".into(),
        DarkGray => "90".into(),
        LightRed => "91".into(),
        LightGreen => "92".into(),
        LightYellow => "93".into(),
        LightBlue => "94".into(),
        LightMagenta => "95".into(),
        LightCyan => "96".into(),
        White => "97".into(),
        Rgb(r, g, b) => format!("38;2;{r};{g};{b}"),
        Indexed(n) => format!("38;5;{n}"),
    }
}

fn bg_swatch(c: ratatui::style::Color) -> String {
    format!("\x1b[{}m        \x1b[0m", bg_sgr(c))
}

fn fg_sample(c: ratatui::style::Color) -> String {
    format!("\x1b[{}mabcdefgh\x1b[0m", fg_sgr(c))
}

/// Reports what color capability was detected and how the Industrial Forge theme maps onto
/// it, so a user can tell whether a washed-out display is the app or the terminal. Nothing
/// here is written to disk or sent anywhere; it only prints to stdout.
fn diagnose_colors(dir: Option<PathBuf>) -> anyhow::Result<()> {
    let cfg = config::load(dir)?;
    let mode = ui::theme::detect_color_mode();
    let p = ui::theme::adapt(cfg.theme, mode);
    let env = |k: &str| std::env::var(k).unwrap_or_else(|_| "(unset)".into());
    println!("notes-rs color diagnostic");
    println!("  TERM_PROGRAM        : {}", env("TERM_PROGRAM"));
    println!("  TERM                : {}", env("TERM"));
    println!("  COLORTERM           : {}", env("COLORTERM"));
    println!(
        "  NO_COLOR            : {}",
        if std::env::var_os("NO_COLOR").is_some() {
            "set"
        } else {
            "(unset)"
        }
    );
    println!("  detected capability : {}", mode.label());
    println!("  rendering mode      : {}", mode.label());
    println!();
    println!("  background   {}", bg_swatch(p.background));
    println!("  sidebar      {}", bg_swatch(p.surface_raised));
    println!("  editor       {}", bg_swatch(p.surface));
    println!("  primary text {}", fg_sample(p.text_primary));
    println!("  muted text   {}", fg_sample(p.muted));
    println!(
        "  selection    \x1b[{}m\x1b[{}m  selected  \x1b[0m",
        bg_sgr(p.surface_raised),
        fg_sgr(p.accent)
    );
    println!("  orange accent{}", fg_sample(p.accent));
    println!();
    println!(
        "If these swatches look correct but the running app does not, the difference is in \
         your terminal's own window rendering (dimming, transparency, inactive-window \
         effects), not in notes-rs."
    );
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    if args.diagnose_colors {
        return diagnose_colors(args.dir);
    }
    if args.cmd.is_some() && args.folder.is_some() {
        anyhow::bail!("a folder argument cannot be combined with a subcommand");
    }
    if args.cmd.is_none() && args.json {
        anyhow::bail!("--json only applies to subcommands (ls, search, cat, new, …)");
    }
    let mut cfg = config::load(args.dir)?;
    if let Some(cmd) = args.cmd {
        return cli::run(cmd, &cfg, args.json);
    }
    let mut start = None;
    if let Some(folder) = args.folder {
        let root = config::resolve_root(&folder)?;
        if !cfg.roots_fixed && !cfg.roots.contains(&root) {
            cfg.roots.push(root.clone());
            config::save(&cfg)?;
        }
        start = Some(root);
    }
    ui::theme::init(cfg.theme);
    let store = Store::load(&cfg.roots)?;
    let (watchers, rx) = watch::spawn(&cfg.roots)?;

    let mut term = ratatui::init();
    execute!(stdout(), EnableMouseCapture, EnableBracketedPaste)?;
    let mut app = App::new(cfg, store, rx, watchers);
    app.start_filter = start;
    let res = app.run(&mut term);
    let _ = execute!(stdout(), DisableMouseCapture, DisableBracketedPaste);
    ratatui::restore();
    res
}
