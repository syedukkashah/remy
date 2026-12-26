//! `fetch`: a picture made of characters, next to facts about the computer.

mod art;
mod config;
mod draw;
mod info;
mod layout;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use brush_core::builtins::{
    Builtin, ContentOptions, ContentType, Invocation, ParseArgs, UsageError,
};
use brush_core::{ExecutionContext, ExecutionResult, ShellExtensions};
use crossterm::{cursor, event, queue, terminal};

use art::Art;
use config::{Config, Hex, OnStart};

const USAGE: &str = "fetch: fetch [ART] [OPTION...]
    Show a picture made of characters, and facts about this computer.

    ART is the name of a picture, random, none, or the path of a picture or .txt file.

      --style STYLE      ascii, braille or blocks
      --colors COLORS    such as '#ff5f6d,#ffc371'
      --size WxH         in characters
      --border BORDER    round, square, double, heavy, ascii, tree, brackets or none
      --animate          move until a key is pressed
      --only-art         leave out the facts
      --list             list the pictures
      --gallery          show all pictures
      --name NAME        greet you by this name from now on, or '' for your Windows name
      --config           open the settings, ~/.remy/fetch.toml
";
const GAP: usize = 3;
/// Facts in less space than this are not worth showing.
const MIN_INFO_WIDTH: usize = 30;
const MIN_ART_WIDTH: usize = 16;
const FRAME: Duration = Duration::from_millis(50);

pub struct FetchCommand {
    args: Vec<String>,
}

#[derive(Default)]
struct Options {
    art: Option<String>,
    /// Lines for the settings, which check them.
    settings: Vec<(&'static str, String)>,
    animate: bool,
    only_art: bool,
    action: Action,
}

#[derive(Default, PartialEq)]
enum Action {
    #[default]
    Show,
    /// Shows it only if the settings want it for a new shell.
    Start,
    List,
    Gallery,
    Config,
    Help,
    /// Save the name to greet.
    Name(String),
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .cloned()
                .ok_or_else(|| format!("{arg} needs a value"))
        };
        match arg.as_str() {
            "--style" => options.settings.push(("style", value()?)),
            "--colors" => options.settings.push(("colors", value()?)),
            "--size" => options.settings.push(("size", value()?)),
            "--border" => options.settings.push(("border", value()?)),
            "--animate" => options.animate = true,
            "--only-art" => options.only_art = true,
            "--start" => options.action = Action::Start,
            "--list" => options.action = Action::List,
            "--gallery" => options.action = Action::Gallery,
            "--name" => options.action = Action::Name(value()?),
            "--config" => options.action = Action::Config,
            "--help" => options.action = Action::Help,
            name if !name.starts_with('-') && options.art.is_none() => {
                options.art = Some(name.into());
            }
            _ => return Err(format!("unknown option: {arg}")),
        }
    }
    Ok(options)
}

impl Options {
    fn apply(&self, config: &mut Config) -> Result<(), String> {
        fn read<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
            T::deserialize(toml::Value::String(text.into())).map_err(|error| error.to_string())
        }
        for (name, value) in &self.settings {
            match *name {
                "style" => config.art.style = read(value)?,
                "border" => {
                    config.border = read(value)?;
                    config.boxes.iter_mut().for_each(|item| item.border = None);
                }
                "colors" => {
                    let colors = value.split(',').map(|color| read::<Hex>(color.trim()));
                    config.art.colors = colors.collect::<Result<_, _>>()?;
                }
                _ => {
                    let size = value.split_once('x').and_then(|(width, height)| {
                        Some((width.parse().ok()?, height.parse().ok()?))
                    });
                    (config.art.width, config.art.height) =
                        size.ok_or_else(|| format!("{value:?} is not a size like 40x20"))?;
                }
            }
        }
        if let Some(name) = &self.art {
            config.art.name.clone_from(name);
        }
        Ok(())
    }
}

impl ParseArgs for FetchCommand {
    fn content(
        _name: &str,
        _content_type: ContentType,
        _options: &ContentOptions,
    ) -> Result<String, brush_core::Error> {
        Ok(USAGE.into())
    }

    fn parse(invocation: Invocation<'_>) -> Result<Self, UsageError> {
        let args = invocation.into_args().into_iter().map(String::from);
        Ok(Self {
            args: args.collect(),
        })
    }
}

impl<SE: ShellExtensions> Builtin<SE> for FetchCommand {
    type Error = brush_core::Error;

    async fn execute(
        self,
        context: ExecutionContext<'_, SE>,
    ) -> Result<ExecutionResult, Self::Error> {
        let is_first = context.shell.env_str("REMY_FIRST_SHELL").is_some();
        let in_window = context.shell.env_str("REMY_WINDOW_DIR").is_some();
        let folder = context.shell.working_dir().to_path_buf();
        let mut out = context.stdout();
        let result = tokio::task::block_in_place(|| {
            run(&self.args, &mut out, &folder, is_first || !in_window)
        });
        match result {
            Ok(()) => Ok(ExecutionResult::success()),
            Err(error) => {
                writeln!(context.stderr(), "fetch: {error}")?;
                Ok(ExecutionResult::general_error())
            }
        }
    }
}

fn run(args: &[String], out: &mut impl Write, folder: &Path, is_first: bool) -> Result<(), String> {
    let options = parse(args)?;
    let mut write = |text: &str| out.write_all(text.as_bytes()).map_err(explain);
    match &options.action {
        Action::Help => return write(USAGE),
        Action::List => {
            let names: String = art::SCENES
                .iter()
                .flat_map(|(name, _)| [*name, "\n"])
                .collect();
            return write(&names);
        }
        Action::Name(name) => {
            if options.art.is_some() {
                return Err("put quotes around a name with spaces".into());
            }
            if name.chars().any(char::is_control) {
                return Err("a name can only have letters and signs".into());
            }
            let config = config::save_name(&config::path(), name.trim())?;
            return write(&format!(
                "Your greeting is now: {}\n",
                layout::title(&config)
            ));
        }
        Action::Config => {
            let path = open_config().map_err(explain)?;
            return write(&format!("{}\n", path.display()));
        }
        _ => {}
    }

    let mut config = config::load(&config::path())?;
    let is_start = options.action == Action::Start;
    if is_start {
        let is_wanted = match config.on_start {
            OnStart::First => is_first,
            OnStart::Always => true,
            OnStart::Never => false,
        };
        if !is_wanted {
            return Ok(());
        }
    }
    options.apply(&mut config)?;
    let (columns, rows) = terminal::size().map_or((100, 40), |(columns, rows)| {
        (usize::from(columns), usize::from(rows))
    });
    if options.action == Action::Gallery {
        for (name, _) in art::SCENES {
            config.art.name = name.into();
            let picture = Drawing::new(&config, folder, columns, rows, true)?;
            write(&format!("\n{name}\n{}", join(&picture.frame(0.8))))?;
        }
        return Ok(());
    }
    let drawing = Drawing::new(&config, folder, columns, rows, options.only_art)?;
    let length = match (options.animate, is_start && config.art.animate > 0.0) {
        (true, _) => None,
        (false, true) => Some(Duration::from_secs_f32(config.art.animate.min(60.0))),
        (false, false) => {
            // The blank line keeps it apart from what comes next.
            return write(&format!("{}\n", join(&drawing.frame(0.8))));
        }
    };
    animate(out, &drawing, length, rows).map_err(explain)
}

fn explain(error: io::Error) -> String {
    error.to_string()
}

fn join(lines: &[String]) -> String {
    lines
        .iter()
        .flat_map(|line| [line.trim_end(), "\n"])
        .collect()
}

/// Writes the settings file if there is none, and opens it in the user's editor.
fn open_config() -> io::Result<PathBuf> {
    let path = config::path();
    config::create(&path)?;
    // Windows may have no program for .toml files, but it always has Notepad.
    std::process::Command::new("notepad.exe")
        .arg(&path)
        .spawn()?;
    Ok(path)
}

/// Everything that stays the same while the picture moves.
struct Drawing<'a> {
    config: &'a Config,
    source: Source,
    size: (usize, usize),
    characters: Vec<char>,
    colors: Vec<art::Color>,
    info: Vec<String>,
}

enum Source {
    Art(Art),
    /// The user's own characters.
    Text(Vec<String>),
    None,
}

impl<'a> Drawing<'a> {
    /// Leaves out what doesn't fit in `columns`.
    fn new(
        config: &'a Config,
        folder: &Path,
        columns: usize,
        rows: usize,
        only_art: bool,
    ) -> Result<Self, String> {
        let settings = &config.art;
        let mut source = choose(&settings.name, folder)?;
        let mut width = match &source {
            Source::Art(_) => settings.width.clamp(1, 400),
            Source::Text(lines) => lines
                .iter()
                .map(|line| layout::width_of(line))
                .max()
                .unwrap_or(0),
            Source::None => 0,
        };
        let info = if only_art {
            Vec::new()
        } else {
            let beside = columns.saturating_sub(width + GAP);
            let is_art = matches!(source, Source::Art(_));
            if width == 0 {
                layout::info(config, columns)
            } else if beside >= MIN_INFO_WIDTH + 20 || (beside >= MIN_INFO_WIDTH && !is_art) {
                layout::info(config, beside)
            } else if is_art && columns >= MIN_ART_WIDTH + GAP + MIN_INFO_WIDTH + 20 {
                width = columns - GAP - MIN_INFO_WIDTH - 20;
                layout::info(config, MIN_INFO_WIDTH + 20)
            } else {
                source = Source::None;
                layout::info(config, columns)
            }
        };
        let width = width.min(columns);
        let height = settings.height.clamp(1, 200) * width / settings.width.max(1);
        // Leaves a line for the prompt.
        let height = height.clamp(1, rows.saturating_sub(2).max(1));
        Ok(Self {
            config,
            source,
            size: (width, height),
            characters: settings.characters.chars().collect(),
            colors: settings
                .colors
                .iter()
                .map(|color| color.to_color())
                .collect(),
            info,
        })
    }

    fn frame(&self, time: f32) -> Vec<String> {
        let art = match &self.source {
            Source::None => return self.info.clone(),
            Source::Text(lines) => lines.clone(),
            Source::Art(art) => {
                let settings = &self.config.art;
                let look = draw::Look {
                    style: settings.style,
                    characters: &self.characters,
                    edges: settings.edges,
                    colors: &self.colors,
                    direction: settings.direction,
                };
                draw::draw(art, &look, self.size.0, self.size.1, time)
            }
        };
        if self.info.is_empty() {
            return art;
        }
        layout::beside(&art, &self.info, GAP)
    }

    fn moves(&self) -> bool {
        matches!(&self.source, Source::Art(art) if art.moves())
    }
}

/// `name` is a scene, `random`, `none`, or a path that may be relative to `folder`.
fn choose(name: &str, folder: &Path) -> Result<Source, String> {
    if let Some(art) = Art::named(name) {
        return Ok(Source::Art(art));
    }
    match name {
        "none" | "" => return Ok(Source::None),
        "random" => {
            let now = SystemTime::now().duration_since(UNIX_EPOCH);
            // Clocks tick in steps of 100 nanoseconds.
            let index = now.map_or(0, |now| now.subsec_nanos() as usize / 100);
            let (_, scene) = art::SCENES[index % art::SCENES.len()];
            return Ok(Source::Art(Art::Scene(scene)));
        }
        _ => {}
    }
    let path = match name.strip_prefix("~/").or(name.strip_prefix(r"~\")) {
        Some(rest) => std::env::home_dir().unwrap_or_default().join(rest),
        None => folder.join(name),
    };
    let explain = |error: String| {
        format!("can't show {name:?}: {error} (`fetch --list` lists the pictures by name)")
    };
    let is_text = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"));
    if !is_text {
        return Art::from_file(&path).map(Source::Art).map_err(explain);
    }
    let text = std::fs::read_to_string(&path).map_err(|error| explain(error.to_string()))?;
    let lines: Vec<&str> = text.lines().collect();
    let width = lines
        .iter()
        .map(|line| layout::width_of(line))
        .max()
        .unwrap_or(0);
    let pad = |line: &&str| {
        let room = width - layout::width_of(line);
        format!("{line}\x1b[0m{}", " ".repeat(room))
    };
    Ok(Source::Text(lines.iter().map(pad).collect()))
}

/// Moves for `length`, or until a key is pressed.
fn animate(
    out: &mut impl Write,
    drawing: &Drawing,
    length: Option<Duration>,
    rows: usize,
) -> io::Result<()> {
    let height = drawing.frame(0.0).len();
    // Moving back up works only for what is still on the screen.
    if !drawing.moves() || height + 1 > rows {
        return writeln!(out, "{}", join(&drawing.frame(0.8)));
    }
    let start = Instant::now();
    let watch_keys = length.is_none();
    if watch_keys {
        terminal::enable_raw_mode()?;
    }
    let result = (|| {
        queue!(out, cursor::Hide)?;
        loop {
            let frame_start = Instant::now();
            let time = start.elapsed();
            let text = join(&drawing.frame(0.8 + time.as_secs_f32()));
            out.write_all(text.replace('\n', "\x1b[K\r\n").as_bytes())?;
            out.flush()?;
            if length.is_some_and(|length| time >= length) {
                return Ok(());
            }
            let wait = FRAME.saturating_sub(frame_start.elapsed());
            if !watch_keys {
                std::thread::sleep(wait);
            } else if event::poll(wait)?
                && matches!(event::read()?, event::Event::Key(key) if key.is_press())
            {
                return Ok(());
            }
            queue!(out, cursor::MoveUp(height as u16))?;
        }
    })();
    if watch_keys {
        terminal::disable_raw_mode()?;
    }
    queue!(out, cursor::Show)?;
    writeln!(out)?;
    out.flush()?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(args: &str, columns: usize) -> Vec<String> {
        let args: Vec<String> = args.split(' ').map(String::from).collect();
        let options = parse(&args).unwrap();
        let mut config = Config::default();
        options.apply(&mut config).unwrap();
        Drawing::new(&config, Path::new("."), columns, 60, options.only_art)
            .unwrap()
            .frame(0.0)
    }

    #[test]
    fn fits_the_window() {
        for columns in [20, 40, 70, 90, 120, 200] {
            for line in lines("saturn --border double", columns) {
                let width = layout::width_of(line.trim_end());
                assert!(width <= columns.max(30), "{columns}: {width} {line:?}");
            }
        }
        assert_eq!(lines("moon --only-art --size 20x10", 80).len(), 10);
    }

    #[test]
    fn explains_mistakes() {
        let try_args = |args: &str| {
            let args: Vec<String> = args.split(' ').map(String::from).collect();
            parse(&args)?.apply(&mut Config::default())
        };
        assert!(try_args("fire --style blocks --colors #ff0000,#00ff00").is_ok());
        for wrong in [
            "--nonsense",
            "--style",
            "--style x",
            "--size 3",
            "--colors red",
        ] {
            assert!(try_args(wrong).is_err(), "{wrong}");
        }
        assert!(choose("no-such-picture", Path::new(".")).is_err());
    }
}
