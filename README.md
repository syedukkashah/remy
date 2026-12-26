<img src="assets/icon.png" width="64" height="64" alt="">

# remy

Created in [T3 Code](https://t3.codes).

Linux commands and PowerShell in one Windows terminal window.

- **Bash:** runs bash syntax and scripts, using [brush](https://github.com/reubeno/brush).
- **Linux commands:** `grep`, `sed`, `find` and the rest are the GNU versions that come with
  [Git for Windows](https://git-scm.com/download/win), which has to stay installed.
- **PowerShell:** `Alt+P` switches the window to PowerShell and back. The current folder follows
  you both ways. Environment variables set in PowerShell don't come back.
- **Prompt:** shows the folder, git branch and changes, Python environment, exit status, and the
  time that slow commands took.
- **History:** suggests as you type. `Ctrl+R` searches with fuzzy matching.
- **Navigation:** `z name` jumps to a folder that you have visited.
- **Completion:** `Tab` completes paths and `git`, `npm` and `docker` commands.

## Install

Needs [Rust](https://rustup.rs) with the MSVC build tools. In PowerShell:

```powershell
.\install.ps1
```

This adds remy to the Start menu, in its own window, and to Windows Terminal. Run it again to update.

The window has tabs, split panes and retro looks. `Ctrl+Shift+P` lists everything it can do. Its
settings are in `~/.remy/window.toml`.

To open remy by default in Windows Terminal, choose it under Settings > Startup > Default profile.

Put your own aliases and settings in `~/.remyrc`.

## Known gaps

- Process substitution, such as `diff <(a) <(b)`, doesn't work on Windows yet.

## Develop

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
```
