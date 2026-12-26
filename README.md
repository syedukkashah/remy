<img src="assets/icon.png" width="64" height="64" alt="">

# remy

Created in [T3 Code](https://t3.codes).

Linux commands and PowerShell in one Windows terminal window.

![Three panes over a picture of dunes: git history, a sun made of characters, and a search](assets/screenshots/panes.png)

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

In PowerShell:

```powershell
irm https://raw.githubusercontent.com/syedukkashah/remy/master/get.ps1 | iex
```

This adds remy to the Start menu, in its own window, and to Windows Terminal. It needs no
administrator rights. From then on it updates itself: a new window looks for a new release, and the
next window has it. `automatic = false` under `[update]` in `~/.remy/window.toml` turns that off.

To build it yourself, get [Rust](https://rustup.rs) with the MSVC build tools and run
`.\install.ps1`.

To open remy by default in Windows Terminal, choose it under Settings > Startup > Default profile.

## Make it yours

| | |
| --- | --- |
| ![The greeting in amber, with mountains made of characters next to facts about the computer](assets/screenshots/greeting.png) | ![bash and PowerShell side by side, over a picture of the moon](assets/screenshots/powershell.png) |
| `fetch` with your own art, in the retro style | bash and PowerShell side by side |

![The command palette, with a list of commands, looks and themes](assets/screenshots/palette.png)

- **Window:** `Ctrl+Shift+P` lists everything it can do. The `Look:` commands change it all at once:
  modern, glass, floating, neon or retro. Themes, fonts, glass, wallpapers, tabs, the title bar and
  effects are settings of their own, in `~/.remy/window.toml`. Changes show as soon as you save.
- **Wallpapers:** choose a picture from the palette, or put yours in `~/.remy/wallpapers`.
- **Greeting:** `fetch` shows facts about your computer, next to your own art. `fetch --add cat.png`
  adds a picture, which gets drawn with characters, or a `.txt` file with ASCII art. Text with a
  line `[frame]` between its frames moves with `fetch cat --animate`.
  `fetch --name "Chef"` changes the name it greets you by. `fetch --config` opens its settings.

Put your own aliases and settings in `~/.remyrc`.

## Known gaps

- Process substitution, such as `diff <(a) <(b)`, doesn't work on Windows yet.

## Develop

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
```

## Releases

Set `version` in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, and commit both. Then push
a tag with the same version:

```bash
git tag v0.2.0 && git push origin master v0.2.0
```

GitHub builds the release, and every installed remy updates itself to it.

## License

[MIT](LICENSE). `vendor/brush-core` is by the [brush](https://github.com/reubeno/brush) authors, under
their own [MIT license](vendor/brush-core/LICENSE). Releases come with the licenses of everything
else that they contain.
