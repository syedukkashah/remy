//! Ctrl-R: a fuzzy finder over the command history.
//!
//! `default.remyrc` binds the key to this builtin with `bind -x`, so the chosen command is handed
//! back to the line editor through `READLINE_LINE`, as in bash.

use std::collections::HashSet;
use std::io::{self, Write};

use brush_core::builtins::{
    Builtin, ContentOptions, ContentType, Invocation, ParseArgs, UsageError,
};
use brush_core::{ExecutionContext, ExecutionResult, ShellExtensions};
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::style::{Attribute, Print, SetAttribute};
use crossterm::terminal::{self, ClearType};
use crossterm::{cursor, event, queue};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher};

pub const BUILTIN_NAME: &str = "__remy_history";

pub struct HistorySearchCommand;

impl ParseArgs for HistorySearchCommand {
    fn content(
        name: &str,
        _content_type: ContentType,
        _options: &ContentOptions,
    ) -> Result<String, brush_core::Error> {
        Ok(format!("{name}: fuzzy history search (bound to Ctrl-R)"))
    }

    fn parse(_invocation: Invocation<'_>) -> Result<Self, UsageError> {
        Ok(Self)
    }
}

impl<SE: ShellExtensions> Builtin<SE> for HistorySearchCommand {
    type Error = brush_core::Error;

    async fn execute(
        self,
        context: ExecutionContext<'_, SE>,
    ) -> Result<ExecutionResult, Self::Error> {
        let mut seen = HashSet::new();
        let mut commands: Vec<String> = context
            .shell
            .history()
            .map(|history| history.iter().map(|i| i.command_line.clone()).collect())
            .unwrap_or_default();
        commands.reverse();
        commands.retain(|c| !c.trim().is_empty() && seen.insert(c.clone()));

        let query = context
            .shell
            .env_str("READLINE_LINE")
            .map(|line| line.into_owned())
            .unwrap_or_default();

        if let Some(chosen) = tokio::task::block_in_place(|| pick(&commands, query))? {
            let end = chosen.len();
            context.shell.set_edit_buffer(chosen, end)?;
        }
        Ok(ExecutionResult::success())
    }
}

/// Restores the terminal however the picker ends.
struct Screen;

impl Screen {
    fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let screen = Self;
        // Without wrapping, a line of wide characters is cut off instead of spilling over.
        crossterm::execute!(
            io::stdout(),
            terminal::EnterAlternateScreen,
            terminal::DisableLineWrap
        )?;
        Ok(screen)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = crossterm::execute!(
            io::stdout(),
            terminal::EnableLineWrap,
            terminal::LeaveAlternateScreen,
            cursor::Show
        );
        let _ = terminal::disable_raw_mode();
    }
}

fn pick(commands: &[String], mut query: String) -> io::Result<Option<String>> {
    let _screen = Screen::enter()?;
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut found = search(commands, &query, &mut matcher);
    let mut selected = 0;

    loop {
        draw(&found, &query, selected)?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let last = found.len().saturating_sub(1);
        match key.code {
            KeyCode::Esc => return Ok(None),
            KeyCode::Char('c' | 'g') if ctrl => return Ok(None),
            KeyCode::Enter | KeyCode::Tab => {
                return Ok(found.get(selected).map(ToString::to_string));
            }
            KeyCode::Down => selected = (selected + 1).min(last),
            KeyCode::Char('r') if ctrl => selected = (selected + 1).min(last),
            KeyCode::Up => selected = selected.saturating_sub(1),
            edit => {
                match edit {
                    KeyCode::Backspace => drop(query.pop()),
                    KeyCode::Char('u') if ctrl => query.clear(),
                    // AltGr arrives as Ctrl+Alt and does type characters.
                    KeyCode::Char(c) if ctrl == alt => query.push(c),
                    _ => continue,
                }
                found = search(commands, &query, &mut matcher);
                selected = 0;
            }
        }
    }
}

/// Best matches first; equally good ones stay newest first.
fn search<'a>(commands: &'a [String], query: &str, matcher: &mut Matcher) -> Vec<&'a str> {
    Pattern::parse(query, CaseMatching::Smart, Normalization::Smart)
        .match_list(commands.iter().map(String::as_str), matcher)
        .into_iter()
        .map(|(command, _score)| command)
        .collect()
}

fn draw(found: &[&str], query: &str, selected: usize) -> io::Result<()> {
    let (width, height) = terminal::size()?;
    let rows = usize::from(height.saturating_sub(1)).max(1);
    let first = selected.saturating_sub(rows - 1);
    let mut out = io::stdout().lock();

    queue!(
        out,
        cursor::Hide,
        cursor::MoveTo(0, 0),
        terminal::Clear(ClearType::All)
    )?;
    for (row, command) in found.iter().enumerate().skip(first).take(rows) {
        let line: String = command
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(usize::from(width))
            .collect();
        #[allow(clippy::cast_possible_truncation)] // bounded by the terminal height
        queue!(out, cursor::MoveTo(0, (row - first + 1) as u16))?;
        if row == selected {
            queue!(
                out,
                SetAttribute(Attribute::Reverse),
                Print(line),
                SetAttribute(Attribute::Reset)
            )?;
        } else {
            queue!(out, Print(line))?;
        }
    }
    queue!(
        out,
        cursor::MoveTo(0, 0),
        Print(format!("history> {query}")),
        cursor::Show
    )?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_search_finds_scattered_letters_newest_first() {
        let commands = ["git push", "npm run dev", "git pull"].map(String::from);
        let mut matcher = Matcher::new(Config::DEFAULT);
        assert_eq!(search(&commands, "nrd", &mut matcher), ["npm run dev"]);
        assert_eq!(search(&commands, "", &mut matcher), commands);
        assert_eq!(
            search(&commands, "git pu", &mut matcher),
            ["git push", "git pull"]
        );
    }
}
