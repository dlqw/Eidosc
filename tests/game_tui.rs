use eidosc::Project;
use std::{fs, path::Path, process::Command};

#[test]
fn package_clips_composes_and_diffs_without_a_terminal() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let package = Path::new("packages/game-tui").canonicalize().unwrap();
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
    let result = Project::open(dir)
        .unwrap()
        .analyze()
        .unwrap()
        .interpret("main")
        .unwrap();
    assert_eq!(
        result.trim_end(),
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
    let clang = std::env::var_os("CLANG").unwrap_or_else(|| "clang".into());
    assert!(
        Command::new(clang)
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
    let build = Command::new(
        std::env::var_os("EIDOS_TEST_NATIVE")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_eidosc").into()),
    )
    .args(["build", "examples/tanks", "--locked", "--link"])
    .arg(&obj)
    .arg("-o")
    .arg(&exe)
    .output()
    .unwrap();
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
}
