//! Keeps remy up to date with its releases on GitHub.
//!
//! This uses the `curl` and `tar` that come with Windows, so that remy needs no code for
//! downloads. Windows can't replace a program that is running, but it can rename it. So the old
//! programs make room for the new ones, which start with the next window.

use std::fs::{self, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::Error;

const RELEASES: &str = "https://github.com/syedukkashah/remy/releases";
/// The workflow in release.yml makes it.
const ARCHIVE: &str = "remy-windows-x64.zip";
const PROGRAMS: [&str; 2] = ["remy.exe", "remy-window.exe"];

/// Installs the latest release, if it is newer. Does nothing for a remy that get.ps1 didn't
/// install, such as one that was just built.
pub fn run() {
    let (Ok(program), Some(data)) = (std::env::current_exe(), std::env::var_os("LOCALAPPDATA"))
    else {
        return;
    };
    let folder = Path::new(&data).join(r"Programs\remy");
    if program.parent() != Some(&folder) {
        return;
    }
    // Not worth bothering the user with, since the next window tries again.
    if let Err(error) = update(&folder) {
        let _ = fs::write(folder.join("update.log"), format!("{error}\n"));
    }
}

fn update(folder: &Path) -> Result<(), Error> {
    remove_old(folder)?;
    // Other windows can do this at the same time. The file is free again when this one is done.
    let Ok(_lock) = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(folder.join("update.lock"))
    else {
        return Ok(());
    };

    let latest = format!("{RELEASES}/latest");
    let format = ["-w", "%{redirect_url}", "-o", "NUL"];
    let reply = system(
        "curl.exe",
        &[&["-s", "--max-time", "20", &latest][..], &format].concat(),
    )?;
    let address = String::from_utf8_lossy(&reply.stdout);
    let Some(tag) = address.trim().rsplit_once("/tag/").map(|(_, tag)| tag) else {
        return Ok(()); // There is no release yet.
    };
    if version(tag) <= version(env!("CARGO_PKG_VERSION")) {
        return Ok(());
    }

    let new = folder.join("update");
    if new.exists() {
        fs::remove_dir_all(&new)?;
    }
    fs::create_dir(&new)?;
    let archive = new.join(ARCHIVE).to_string_lossy().into_owned();
    let url = format!("{RELEASES}/download/{tag}/{ARCHIVE}");
    system(
        "curl.exe",
        &["-sSfL", "--max-time", "600", "-o", &archive, &url],
    )?;
    system("tar.exe", &["-xf", &archive, "-C", &new.to_string_lossy()])?;
    // A broken remy could not repair itself later.
    check(quiet(new.join("remy.exe")).args(["-c", "exit 0"]))?;
    replace(folder, &new)?;
    fs::remove_dir_all(&new)?;
    Ok(())
}

/// `v1.2.3` or `1.2.3`. None is older than every version.
fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
    let mut next = || parts.next()?.parse().ok();
    let version = [next()?, next()?, next()?];
    parts.next().is_none().then_some(version)
}

/// Removes the programs of earlier updates, except those that still run.
fn remove_old(folder: &Path) -> io::Result<()> {
    for file in fs::read_dir(folder)? {
        let path = file?.path();
        if path.extension().is_some_and(|extension| extension == "old") {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

/// Moves the programs from `new` to `folder`. Either all of them, or none.
fn replace(folder: &Path, new: &Path) -> io::Result<()> {
    if let Some(missing) = PROGRAMS.iter().find(|name| !new.join(name).is_file()) {
        return Err(io::Error::new(io::ErrorKind::NotFound, *missing));
    }
    let mut moved = Vec::new();
    let result = PROGRAMS.iter().try_for_each(|name| {
        let current = folder.join(name);
        // An older one with a plain name could still be running.
        let old = folder.join(format!("{name}.{}.old", std::process::id()));
        fs::rename(&current, &old)?;
        moved.push((current.clone(), old));
        fs::rename(new.join(name), &current)
    });
    if result.is_err() {
        for (current, old) in moved {
            let _ = fs::remove_file(&current);
            let _ = fs::rename(old, current);
        }
    }
    result
}

/// Runs a program from the Windows folder, and not another one with its name.
fn system(name: &str, args: &[&str]) -> Result<Output, Error> {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    check(quiet(PathBuf::from(windows).join("System32").join(name)).args(args))
}

fn quiet(program: PathBuf) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    command
}

fn check(command: &mut Command) -> Result<Output, Error> {
    let output = command.output()?;
    if output.status.success() {
        return Ok(output);
    }
    let message = String::from_utf8_lossy(&output.stderr);
    Err(format!("{command:?}: {} {message}", output.status).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(version("v0.10.0") > version("0.9.12"));
        assert!(version("v1.0.0") == version("1.0.0"));
        for wrong in ["", "v1", "1.2", "1.2.3.4", "1.2.x", "v1.2.3-beta"] {
            assert_eq!(version(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn replaces_all_programs_or_none() {
        let folder = std::env::temp_dir().join(format!("remy-update-{}", std::process::id()));
        let new = folder.join("update");
        fs::create_dir_all(&new).unwrap();
        let write = |folder: &Path, name: &str, text: &str| {
            fs::write(folder.join(name), text).unwrap();
        };
        let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap();
        for name in PROGRAMS {
            write(&folder, name, "old");
        }
        write(&new, PROGRAMS[0], "new");
        assert!(replace(&folder, &new).is_err());
        assert_eq!(PROGRAMS.map(read), ["old", "old"]);

        write(&new, PROGRAMS[1], "new");
        // The second one can't be moved while this has it open.
        let in_use = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(folder.join(PROGRAMS[1]))
            .unwrap();
        assert!(replace(&folder, &new).is_err());
        drop(in_use);
        assert_eq!(PROGRAMS.map(read), ["old", "old"]);

        write(&new, PROGRAMS[0], "new");
        replace(&folder, &new).unwrap();
        assert_eq!(PROGRAMS.map(read), ["new", "new"]);
        remove_old(&folder).unwrap();
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);
        fs::remove_dir_all(&folder).unwrap();
    }
}
