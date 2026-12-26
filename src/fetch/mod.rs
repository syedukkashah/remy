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
use brush_core::sys::fs::translate_posix_path;
use brush_core::{ExecutionContext, ExecutionResult, ShellExtensions};
use crossterm::{cursor, event, queue, terminal};

use art::Art;
use config::{Config, Hex, OnStart};

const USAGE: &str = "fetch: fetch [ART] [OPTION...]
    Show a picture made of characters, and facts about this computer.

    ART is the name of your own art, random, none, or the path of a picture or .txt file.

      --style STYLE      ascii, braille or blocks
      --colors COLORS    such as '#ff5f6d,#ffc371'
      --size WxH         in characters
      --border BORDER    round, square, double, heavy, ascii, tree, brackets or none
      --animate          move art with several frames until a key is pressed
      --only-art         leave out the facts
      --add FILE         add a picture or a .txt file to your art, in ~/.remy/art
      --list             list your art
      --gallery          show all of your art
      --name NAME        greet you by this name from now on, or '' for your Windows name
      --config           open the settings, ~/.remy/fetch.toml
";
const NO_ART: &str = "You have no art yet. `fetch --add FILE` adds a picture or a .txt file.\n";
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
    /// Copy a file to the user's art.
    Add(String),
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
            "--add" => options.action = Action::Add(value()?),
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
            let names: String = art::all(&art::folder())
                .iter()
                .flat_map(|(name, _)| [name, "\n"])
                .collect();
            return write(if names.is_empty() { NO_ART } else { &names });
        }
        Action::Add(file) => {
            let name = art::add(&full_path(file, folder), &art::folder())
                .map_err(|error| format!("can't add {file}: {error}"))?;
            return write(&format!("Added {name}. `fetch {name}` shows it.\n"));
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
        let all = art::all(&art::folder());
        if all.is_empty() {
            return write(NO_ART);
        }
        for (name, _) in all {
            config.art.name.clone_from(&name);
            // One broken file doesn't hide the others.
            let picture = match Drawing::new(&config, folder, columns, rows, true) {
                Ok(drawing) => join(&drawing.frame(0.0)),
                Err(error) => format!("{error}\n"),
            };
            write(&format!("\n{name}\n{picture}"))?;
        }
        return Ok(());
    }
    if is_start && let Err(error) = choose(&config.art.name, folder) {
        // A new shell still shows the facts.
        write(&format!("fetch: {error}\n"))?;
        config.art.name = "none".into();
    }
    let drawing = Drawing::new(&config, folder, columns, rows, options.only_art)?;
    let length = match (options.animate, is_start && config.art.animate > 0.0) {
        (true, _) => None,
        (false, true) => Some(Duration::from_secs_f32(config.art.animate.min(60.0))),
        (false, false) => {
            // The blank line keeps it apart from what comes next.
            return write(&format!("{}\n", join(&drawing.frame(0.0))));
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
    art: Art,
    size: (usize, usize),
    characters: Vec<char>,
    colors: Vec<art::Color>,
    info: Vec<String>,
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
        let mut art = choose(&settings.name, folder)?;
        let mut width = match &art {
            Art::Picture(_) => settings.width.clamp(1, 400),
            Art::Text(frames) => layout::width_of(&frames[0][0]),
            Art::None => 0,
        };
        let info = if only_art {
            Vec::new()
        } else {
            let beside = columns.saturating_sub(width + GAP);
            let is_picture = matches!(art, Art::Picture(_));
            if width == 0 {
                layout::info(config, columns)
            } else if beside >= MIN_INFO_WIDTH + 20 || (beside >= MIN_INFO_WIDTH && !is_picture) {
                layout::info(config, beside)
            } else if is_picture && columns >= MIN_ART_WIDTH + GAP + MIN_INFO_WIDTH + 20 {
                width = columns - GAP - MIN_INFO_WIDTH - 20;
                layout::info(config, MIN_INFO_WIDTH + 20)
            } else {
                art = Art::None;
                layout::info(config, columns)
            }
        };
        let width = width.min(columns);
        let height = settings.height.clamp(1, 200) * width / settings.width.max(1);
        // Leaves a line for the prompt.
        let height = height.clamp(1, rows.saturating_sub(2).max(1));
        Ok(Self {
            config,
            art,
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
        let art = match &self.art {
            Art::None => return self.info.clone(),
            Art::Text(frames) => {
                let index = (time * self.config.art.speed) as usize;
                frames[index % frames.len()].clone()
            }
            Art::Picture(picture) => {
                let settings = &self.config.art;
                let look = draw::Look {
                    style: settings.style,
                    characters: &self.characters,
                    edges: settings.edges,
                    colors: &self.colors,
                    direction: settings.direction,
                };
                draw::draw(picture, &look, self.size.0, self.size.1)
            }
        };
        if self.info.is_empty() {
            return art;
        }
        layout::beside(&art, &self.info, GAP)
    }

    fn moves(&self) -> bool {
        matches!(&self.art, Art::Text(frames) if frames.len() > 1)
    }
}

/// `name` is the name of the user's art, `random`, `none`, or a path.
fn choose(name: &str, folder: &Path) -> Result<Art, String> {
    let path = match name {
        "none" | "" => return Ok(Art::None),
        "random" => {
            let mut all = art::all(&art::folder());
            if all.is_empty() {
                return Ok(Art::None);
            }
            let now = SystemTime::now().duration_since(UNIX_EPOCH);
            // Clocks tick in steps of 100 nanoseconds.
            let index = now.map_or(0, |now| now.subsec_nanos() as usize / 100);
            all.swap_remove(index % all.len()).1
        }
        _ => art::find(&art::folder(), name).unwrap_or_else(|| full_path(name, folder)),
    };
    art::load(&path).map_err(|error| {
        format!(
            "can't show {}: {error} (`fetch --list` lists your art)",
            path.display()
        )
    })
}

/// The path may start with `~` or `/c/`, or be relative to `folder`.
fn full_path(path: &str, folder: &Path) -> PathBuf {
    match path.strip_prefix("~/").or(path.strip_prefix(r"~\")) {
        Some(rest) => std::env::home_dir().unwrap_or_default().join(rest),
        None => folder.join(translate_posix_path(Path::new(path))),
    }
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
        return writeln!(out, "{}", join(&drawing.frame(0.0)));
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
            let text = join(&drawing.frame(time.as_secs_f32()));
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
        let folder = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/assets"));
        Drawing::new(&config, folder, columns, 60, options.only_art)
            .unwrap()
            .frame(0.0)
    }

    #[test]
    fn fits_the_window() {
        for columns in [20, 40, 70, 90, 120, 200] {
            for line in lines("icon.png --border double", columns) {
                let width = layout::width_of(line.trim_end());
                assert!(width <= columns.max(30), "{columns}: {width} {line:?}");
            }
        }
        assert_eq!(lines("icon.png --only-art --size 20x10", 80).len(), 10);
    }

    #[test]
    fn explains_mistakes() {
        let try_args = |args: &str| {
            let args: Vec<String> = args.split(' ').map(String::from).collect();
            parse(&args)?.apply(&mut Config::default())
        };
        assert!(try_args("cat --style blocks --colors #ff0000,#00ff00").is_ok());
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
