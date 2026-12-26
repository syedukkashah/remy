//! Makes the GNU tools bundled with Git for Windows available as ordinary commands.

use std::path::{Path, PathBuf};

/// Prepends Git's Unix tool directory to this process's `PATH`. Returns false if Git was not found.
///
/// It goes first so that `find` and `sort` are the Unix ones, not the unrelated Windows programs
/// of the same name.
pub fn add_to_path() -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let Some(tools) = find_tools(&dirs) else {
        return false;
    };
    dirs.retain(|dir| *dir != tools);
    dirs.insert(0, tools);

    let Ok(joined) = std::env::join_paths(dirs) else {
        return false;
    };
    // SAFETY: called from `main` before any other thread exists.
    unsafe {
        std::env::set_var("PATH", joined);
        // Git's tools expand wildcards themselves when started by a non-MSYS program. remy has
        // already done that, so a quoted "*.txt" must reach them untouched.
        if std::env::var_os("MSYS").is_none() {
            std::env::set_var("MSYS", "noglob");
        }
    }
    true
}

fn find_tools(path_dirs: &[PathBuf]) -> Option<PathBuf> {
    // git.exe is at <root>\cmd, <root>\bin or <root>\mingw64\bin.
    let from_git = path_dirs
        .iter()
        .filter(|dir| dir.join("git.exe").is_file())
        .flat_map(|dir| dir.ancestors().skip(1).take(2).map(Path::to_path_buf));
    let from_defaults = ["ProgramFiles", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .flat_map(|base| {
            let base = PathBuf::from(base);
            [base.join("Git"), base.join("Programs").join("Git")]
        });
    from_git
        .chain(from_defaults)
        .map(|root| root.join("usr").join("bin"))
        .find(|dir| dir.join("grep.exe").is_file())
}
