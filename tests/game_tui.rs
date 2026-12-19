use std::{env, fs, path::PathBuf, process::Command};

fn sdk_root() -> PathBuf {
    env::var_os("EIDOS_RUNTIME_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap().join("target/eidos-sdk"))
}

// The game and its dependency use Eidos 1.2 syntax, including unit statements.
fn compiler() -> Command {
    let sdk = sdk_root();
    let bundled = sdk
        .join("bin/eidosc")
        .with_extension(env::consts::EXE_EXTENSION);
    let exe = env::var_os("EIDOS_TEST_NATIVE")
        .or_else(|| env::var_os("EIDOSC"))
        .or_else(|| bundled.is_file().then(|| bundled.into_os_string()))
        .unwrap_or_else(|| "eidosc".into());
    let mut command = Command::new(exe);
    command.env("EIDOS_RUNTIME_ROOT", sdk);
    command
}

#[test]
fn game_and_tui_are_formatted_by_the_bootstrap_compiler() {
    for project in ["examples/tanks", "packages/game-tui"] {
        let output = compiler()
            .args(["fmt", project, "--check", "--offline"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{project}: {output:?}");
    }
}

#[cfg(windows)]
#[test]
fn launcher_uses_the_sdk_even_in_a_checkout_and_rejects_the_seed() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Ion Relay");
    for (dir, files) in [
        (
            "examples/tanks",
            &[
                "play.ps1",
                "main.eidos",
                "arena.eidos",
                "Eidos.toml",
                "Eidos.lock",
            ][..],
        ),
        (
            "packages/game-tui",
            &["terminal.c", "tui.eidos", "Eidos.toml"][..],
        ),
    ] {
        fs::create_dir_all(root.join(dir)).unwrap();
        for file in files {
            let path = PathBuf::from(dir).join(file);
            fs::copy(&path, root.join(&path)).unwrap();
        }
    }
    // A Cargo manifest used to make play.ps1 build the old compiler.
    fs::write(root.join("Cargo.toml"), "").unwrap();
    let mut launch = Command::new("powershell.exe");
    launch
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(root.join("examples/tanks/play.ps1"))
        .args(["-Replay", "demo"])
        .env("EIDOSC", compiler().get_program())
        .env("EIDOS_RUNTIME_ROOT", sdk_root());
    let result = launch.output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stdout).contains("RELAY SECURED"));
    let old = launch
        .args(["-Compiler", env!("CARGO_BIN_EXE_eidosc")])
        .output()
        .unwrap();
    assert!(!old.status.success());
    assert!(String::from_utf8_lossy(&old.stderr).contains("Eidos 1.2"));
}

#[test]
fn package_clips_composes_and_diffs_without_a_terminal() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let package = env::current_dir().unwrap().join("packages/game-tui");
    fs::write(
        dir.join("Eidos.toml"),
        format!(
            r#"[package]
name = "screen-test"
version = "0.1.0"
entry = "main.eidos"
[dependencies]
Tui = {{ path = '{}', package = "game-tui", version = "^0.1" }}
"#,
            package.display()
        ),
    )
    .unwrap();
    fs::write(
        dir.join("main.eidos"),
        r#"
main :: () {
    a := Tui.canvas(5, 3, fn(x, y) { Tui.cell(46, 255, 255) });
    b := Tui.draw(a, [
        Tui.Rect(-1,-1,3,3,Tui.cell(35,1,2)),
        Tui.Sprite(3,0,5,6,["ABC","DEF"]),
        Tui.Label(-1,2,7,8,"XYZ"),
    ]);
    c := Tui.put(b,5,0,Tui.cell(33,0,0));
    d := Tui.put(c,4,2,Tui.cell(46,0,0));
    keys := Tui.replay(0,fn(n,ks) { n + (Tui.direction(ks) orelse 0) },[[119,100],[259]]);
    (Tui.plain(b),Array.size(Tui.changes(b,c)),Tui.changes(c,d),keys)
}
"#,
    )
    .unwrap();
    let result = compiler()
        .arg("interpret")
        .arg(dir)
        .arg("--offline")
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout).unwrap().trim_end(),
        r###"("##.AB\n##.DE\nYZ...", 0, [(14, 46)], 4)"###
    );
}

#[test]
fn tank_replays_exercise_the_native_game_and_terminal_adapter() {
    let temp = tempfile::tempdir().unwrap();
    let obj = temp.path().join("tui.o");
    let exe = temp
        .path()
        .join(format!("tanks{}", std::env::consts::EXE_SUFFIX));
    let default_cc = if cfg!(target_os = "linux") {
        "cc"
    } else {
        "clang"
    };
    let cc = env::var_os("CLANG").unwrap_or_else(|| default_cc.into());
    assert!(
        Command::new(&cc)
            .args([
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-c",
                "packages/game-tui/terminal.c",
                "-o"
            ])
            .arg(&obj)
            .status()
            .unwrap()
            .success()
    );
    let mut driver = compiler();
    driver.args(["build", "examples/tanks", "--locked", "--offline"]);
    let build = if cfg!(target_os = "linux") {
        let lib = temp.path().join("tanks.a");
        let archive = driver
            .args(["--entry", "main", "--emit", "lib", "-o"])
            .arg(&lib)
            .output()
            .unwrap();
        assert!(archive.status.success(), "{archive:?}");
        Command::new(cc)
            .arg("-no-pie")
            .arg(&obj)
            .arg(&lib)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap()
    } else {
        driver
            .arg("--link")
            .arg(&obj)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap()
    };
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let frame = |keys: &str| {
        let output = Command::new(&exe)
            .args(["--replay", keys])
            .output()
            .unwrap();
        assert!(output.status.success());
        let screen = String::from_utf8(output.stdout).unwrap();
        assert_eq!(screen.lines().count(), 24);
        assert!(
            screen
                .lines()
                .all(|row| row.len() == 80 && !row.contains('\x1b'))
        );
        screen
    };
    assert!(frame("").contains("Watch demo"));
    let initial = frame("e");
    assert!(initial.contains("ARCADE    1/3"));
    assert_eq!(frame("epwfff....p"), initial);
    assert!(frame("ep").contains("PAUSED"));
    assert_eq!(frame("ew").lines().nth(18).unwrap().find("[^]"), Some(29));
    assert_eq!(
        frame("ewwww").lines().nth(17).unwrap().find("[^]"),
        Some(29)
    );
    assert_eq!(
        frame("ef..www").lines().nth(16).unwrap().find("[^]"),
        Some(29)
    );
    let relay = frame("eaaaawwwwwwwaaa");
    assert!(relay.contains("STASIS  42") && relay.lines().nth(6).unwrap().contains("50"));
    let revisited = frame("eaaaawwwwwwwaaada");
    assert!(revisited.contains("STASIS  40") && revisited.lines().nth(6).unwrap().contains("50"));
    let lost = frame(&format!("e{}", ".".repeat(320)));
    assert!(lost.contains("SIGNAL LOST") && lost.contains("OFFLINE"));
    assert_eq!(frame(&format!("e{}r", ".".repeat(320))), initial);
    let victory = frame("demo");
    assert!(victory.contains("RELAY SECURED"));
    assert!(
        victory.contains("1200") && victory.contains("3/3") && victory.contains("HOSTILES   0")
    );
    let replay = compiler()
        .args([
            "interpret",
            "examples/tanks",
            "--locked",
            "--offline",
            "--entry",
            "replay",
        ])
        .output()
        .unwrap();
    assert!(replay.status.success(), "{replay:?}");
    assert_eq!(
        serde_json::from_slice::<String>(&replay.stdout).unwrap(),
        victory.lines().collect::<Vec<_>>().join("\n")
    );
}
