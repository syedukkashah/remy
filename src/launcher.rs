//! Starts external programs, filling in what Windows doesn't do for bash users.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use brush_core::extensions::{
    DefaultErrorFormatter, DefaultProcessLauncher, ProcessLauncher, ShellExtensionsImpl,
};
use brush_core::processes::{ChildProcess, LaunchRequest};
use brush_core::{pathsearch, sys};

pub type Extensions = ShellExtensionsImpl<DefaultErrorFormatter, Launcher>;

#[derive(Clone, Default)]
pub struct Launcher;

impl ProcessLauncher for Launcher {
    fn spawn(&self, request: LaunchRequest) -> io::Result<ChildProcess> {
        DefaultProcessLauncher.spawn(prepare(request)?)
    }

    fn exec(&self, request: LaunchRequest) -> io::Error {
        match prepare(request) {
            Ok(request) => DefaultProcessLauncher.exec(request),
            Err(err) => err,
        }
    }
}

fn prepare(mut request: LaunchRequest) -> io::Result<LaunchRequest> {
    // The user may have added entries the bash way, which other programs can't read.
    let mut search_path = vec![];
    if let Some((_, value)) = request
        .env
        .iter_mut()
        .find(|(name, _)| name.eq_ignore_ascii_case("PATH"))
    {
        search_path = sys::fs::split_paths(value.as_str()).collect();
        if let Ok(joined) = std::env::join_paths(&search_path) {
            *value = joined.to_string_lossy().into_owned();
        }
    }

    let program = request.working_dir.join(&request.program);
    if let Some((interpreter, arg)) = read_shebang(&program) {
        let found = pathsearch::search_for_executable(search_path.into_iter(), &interpreter)
            .next()
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("{interpreter}: interpreter not found"),
                )
            })?;
        request.program = found;
        request.argv0 = interpreter;
        request
            .args
            .splice(0..0, arg.into_iter().chain([script_arg(&program)]));
    }
    Ok(request)
}

/// Forward slashes work for every interpreter, and keep `$(dirname "$0")` working.
fn script_arg(program: &Path) -> String {
    program.to_string_lossy().replace('\\', "/")
}

/// Reads the interpreter's name and optional argument from a script's `#!` line.
fn read_shebang(program: &PathBuf) -> Option<(String, Option<String>)> {
    let mut line = vec![];
    BufReader::new(File::open(program).ok()?.take(512))
        .read_until(b'\n', &mut line)
        .ok()?;
    parse_shebang(std::str::from_utf8(&line).ok()?)
}

/// Only the interpreter's name is kept: `/usr/bin/python3` doesn't exist on Windows, but
/// `python3` can be looked up in `PATH`.
fn parse_shebang(line: &str) -> Option<(String, Option<String>)> {
    let line = line.strip_prefix("#!")?.trim();
    let (interpreter, mut rest) = split_word(line);
    let mut name = interpreter.rsplit(['/', '\\']).next()?;
    if name == "env" {
        rest = rest.strip_prefix("-S").unwrap_or(rest).trim_start();
        (name, rest) = split_word(rest);
    }
    (!name.is_empty()).then(|| (name.to_owned(), (!rest.is_empty()).then(|| rest.to_owned())))
}

fn split_word(text: &str) -> (&str, &str) {
    let (word, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    (word, rest.trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shebang_lines() {
        let parse = |line| {
            parse_shebang(line).map(|(name, arg)| format!("{name}|{}", arg.unwrap_or_default()))
        };
        assert_eq!(parse("#!/bin/bash\r\n").as_deref(), Some("bash|"));
        assert_eq!(parse("#! /bin/sh -e\n").as_deref(), Some("sh|-e"));
        assert_eq!(parse("#!/usr/bin/env node\n").as_deref(), Some("node|"));
        assert_eq!(
            parse("#!/usr/bin/env -S deno run\n").as_deref(),
            Some("deno|run")
        );
        assert_eq!(parse("MZ\u{90}"), None);
        assert_eq!(parse("#!\n"), None);
    }
}
