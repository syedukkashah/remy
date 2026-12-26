//! `z`: jump to a previously visited directory by partial name.
//!
//! Directories are ranked by how often and how recently they were visited.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use brush_core::builtins::{
    Builtin, ContentOptions, ContentType, Invocation, ParseArgs, UsageError,
};
use brush_core::{ExecutionContext, ExecutionResult, ShellExtensions};

const USAGE: &str = "z: z [PART...]\n    Jump to the best match among visited directories. \
                     With no arguments, list them.";
/// Once all scores add up to this, every score is halved so old favourites fade.
const MAX_TOTAL_SCORE: f64 = 5000.0;

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    path: String,
    visits: f64,
    last_visit: u64,
}

impl Entry {
    fn rank(&self, now: u64) -> f64 {
        let weight = match now.saturating_sub(self.last_visit) {
            0..3_600 => 4.0,
            3_600..86_400 => 2.0,
            86_400..604_800 => 0.5,
            _ => 0.25,
        };
        self.visits * weight
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn database() -> io::Result<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|dir| PathBuf::from(dir).join("remy").join("dirs.tsv"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA is not set"))
}

fn load(file: &Path) -> io::Result<Vec<Entry>> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(text.lines().filter_map(parse_entry).collect()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(err) => Err(err),
    }
}

fn parse_entry(line: &str) -> Option<Entry> {
    let mut fields = line.splitn(3, '\t');
    Some(Entry {
        visits: fields.next()?.parse().ok()?,
        last_visit: fields.next()?.parse().ok()?,
        path: fields.next()?.to_string(),
    })
}

/// Writes through a temporary file, so another remy never reads a half-written database.
fn save(file: &Path, entries: &[Entry]) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text: String = entries
        .iter()
        .map(|e| format!("{}\t{}\t{}\n", e.visits, e.last_visit, e.path))
        .collect();
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, file)
}

pub fn record_visit(dir: &Path) -> io::Result<()> {
    let file = database()?;
    let mut entries = load(&file)?;
    visit(&mut entries, &dir.to_string_lossy(), now());
    save(&file, &entries)
}

fn visit(entries: &mut Vec<Entry>, path: &str, now: u64) {
    match entries
        .iter_mut()
        .find(|e| e.path.eq_ignore_ascii_case(path))
    {
        Some(entry) => {
            entry.visits += 1.0;
            entry.last_visit = now;
        }
        None => entries.push(Entry {
            path: path.to_string(),
            visits: 1.0,
            last_visit: now,
        }),
    }
    if entries.iter().map(|e| e.visits).sum::<f64>() > MAX_TOTAL_SCORE {
        entries.iter_mut().for_each(|e| e.visits /= 2.0);
        entries.retain(|e| e.visits >= 0.5);
    }
}

/// Whether the parts appear in order, ignoring case, with the last one in the final folder name.
fn matches(path: &str, parts: &[String]) -> bool {
    let path = path.replace('\\', "/").to_lowercase();
    let last_folder = path.trim_end_matches('/').rfind('/').map_or(0, |i| i + 1);
    let Some((last, init)) = parts.split_last() else {
        return false;
    };
    let normalize = |part: &String| part.replace('\\', "/").to_lowercase();

    let mut position = 0;
    for part in init.iter().map(normalize) {
        match path[position..].find(&part) {
            Some(found) => position += found + part.len(),
            None => return false,
        }
    }
    let last = normalize(last);
    path[position..]
        .rfind(&last)
        .is_some_and(|found| position + found + last.len() > last_folder)
}

fn ranked(mut entries: Vec<Entry>, now: u64) -> Vec<Entry> {
    entries.sort_by(|a, b| b.rank(now).total_cmp(&a.rank(now)));
    entries
}

pub struct JumpCommand {
    parts: Vec<String>,
}

impl ParseArgs for JumpCommand {
    fn content(
        _name: &str,
        _content_type: ContentType,
        _options: &ContentOptions,
    ) -> Result<String, brush_core::Error> {
        Ok(USAGE.to_string())
    }

    fn parse(invocation: Invocation<'_>) -> Result<Self, UsageError> {
        let parts = invocation.into_args().into_iter().map(String::from);
        Ok(Self {
            parts: parts.collect(),
        })
    }
}

impl<SE: ShellExtensions> Builtin<SE> for JumpCommand {
    type Error = brush_core::Error;

    async fn execute(
        self,
        context: ExecutionContext<'_, SE>,
    ) -> Result<ExecutionResult, Self::Error> {
        let entries = ranked(load(&database()?)?, now());

        if self.parts.is_empty() {
            for entry in &entries {
                writeln!(context.stdout(), "{}", entry.path)?;
            }
            return Ok(ExecutionResult::success());
        }

        // A real path works as it does with `cd`.
        if let [only] = self.parts.as_slice() {
            let dir = context.shell.absolute_path(only);
            if dir.is_dir() {
                context.shell.set_working_dir(&dir)?;
                return Ok(ExecutionResult::success());
            }
        }

        let current = context.shell.working_dir().to_path_buf();
        let target = entries.iter().map(|e| Path::new(&e.path)).find(|path| {
            matches(&path.to_string_lossy(), &self.parts) && **path != *current && path.is_dir()
        });
        match target {
            Some(path) => {
                context.shell.set_working_dir(path)?;
                Ok(ExecutionResult::success())
            }
            None => {
                writeln!(context.stderr(), "z: no match: {}", self.parts.join(" "))?;
                Ok(ExecutionResult::general_error())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(text: &str) -> Vec<String> {
        text.split(' ').map(String::from).collect()
    }

    #[test]
    fn last_part_must_be_in_final_folder() {
        assert!(matches(r"C:\code\Remy", &parts("rem")));
        assert!(!matches(r"C:\code\remy\src", &parts("remy")));
        assert!(matches(r"C:\code\remy\src", &parts("remy src")));
        assert!(!matches(r"C:\code\remy\src", &parts("src remy")));
    }

    #[test]
    fn recent_visits_outrank_old_frequent_ones() {
        let mut entries = vec![];
        for _ in 0..5 {
            visit(&mut entries, r"C:\old", 0);
        }
        visit(&mut entries, r"C:\new", 10_000_000);
        assert_eq!(ranked(entries, 10_000_000)[0].path, r"C:\new");
    }

    #[test]
    fn visits_ignore_case_and_round_trip() {
        let mut entries = vec![];
        visit(&mut entries, r"C:\A dir", 5);
        visit(&mut entries, r"c:\a DIR", 9);
        assert_eq!(entries.len(), 1);

        let file = std::env::temp_dir().join(format!("remy-test-{}.tsv", std::process::id()));
        save(&file, &entries).unwrap();
        let loaded = load(&file);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(loaded.unwrap(), entries);
    }
}
