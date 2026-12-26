//! Runs real commands through the built `remy.exe`.

use std::path::PathBuf;
use std::process::{Command, Output};

/// A temporary folder that is deleted when the test ends.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("remy-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn remy(dir: &TempDir, script: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_remy"))
        .args(["-c", script])
        .current_dir(&dir.0)
        .output()
        .unwrap()
}

#[track_caller]
fn check(name: &str, script: &str, expected: &str) {
    let output = remy(&TempDir::new(name), script);
    let stdout = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stdout.trim_end(), expected, "stderr: {stderr}");
}

#[test]
fn grep_in_a_pipeline() {
    check(
        "grep",
        r"printf 'apple\nbanana\nApricot\n' | grep -i '^ap' | wc -l | tr -d ' '",
        "2",
    );
}

#[test]
fn sed_awk_sort_and_xargs() {
    check(
        "text",
        r"printf 'b 2\na 1\n' | sort | awk '{print $2}' | sed 's/^/n/' | xargs echo",
        "n1 n2",
    );
}

#[test]
fn unix_find_and_sort_win_over_windows_ones() {
    check(
        "find",
        "mkdir -p a/b; touch a/one.txt a/b/two.txt a/b/three.md; find . -name '*.txt' | sort",
        "./a/b/two.txt\n./a/one.txt",
    );
}

#[test]
fn quoted_wildcard_is_not_expanded() {
    check(
        "glob",
        "touch 1.txt 2.txt; echo *.txt; /usr/bin/true 2>/dev/null; ls | grep -c '.*'; printf '%s\\n' '*.txt'",
        "1.txt 2.txt\n2\n*.txt",
    );
}

#[test]
fn loops_functions_and_substitution() {
    check(
        "syntax",
        r#"f() { local t=0; for i in {1..4}; do ((t += i)); done; echo "$t"; }; [[ $(f) == 10 ]] && echo "sum=$(f)""#,
        "sum=10",
    );
}

#[test]
fn redirection_and_heredoc() {
    check(
        "redirect",
        "cat > f <<EOF\none\ntwo\nEOF\necho three >> f; tail -n 2 < f; ls missing 2> err; test -s err && echo logged",
        "two\nthree\nlogged",
    );
}

#[test]
fn cmd_scripts_run_by_bare_name() {
    check(
        "cmd",
        r"printf '@echo hi %%1\r\n' > tool.cmd; PATH=$PWD:$PATH; tool there",
        "hi there",
    );
}

#[test]
fn exit_status_is_passed_on() {
    let dir = TempDir::new("status");
    assert_eq!(remy(&dir, "exit 7").status.code(), Some(7));
    assert_eq!(remy(&dir, "false").status.code(), Some(1));
    assert_eq!(remy(&dir, "no-such-command-xyz").status.code(), Some(127));
}

#[test]
fn scripts_run_through_their_shebang() {
    check(
        "shebang",
        r#"printf '#!/usr/bin/env bash\necho "$1 from $(basename "$0")"\n' > s.sh; ./s.sh hi"#,
        "hi from s.sh",
    );
}

#[test]
fn git_bash_style_paths_work() {
    check(
        "posix-paths",
        r#"
        posix=$(cygpath -u "$PWD"); mkdir sub; echo data > "$posix/sub/f.txt"
        cd "$posix/sub" && cat f.txt
        [ -f "$posix/sub/f.txt" ] && echo found
        for f in $posix/sub/*.txt; do echo "${f##*/}"; done
        t=/tmp/remy-test-$$; echo temp > $t; cat $t; rm $t"#,
        "data\nfound\nf.txt\ntemp",
    );
}

#[test]
fn child_programs_get_a_windows_path() {
    check(
        "child-path",
        r#"export PATH="/c/remy-one:$PATH"; cmd /c "echo %PATH%" | cut -c1-14"#,
        "C:/remy-one;C:",
    );
}
