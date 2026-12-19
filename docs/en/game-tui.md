# Ion Relay with Game TUI

Press Enter during the demo to take over the cyan tank. You keep its position, score and the gaps in the brick walls.

## Run the game with Eidos 1.2

The game and its terminal package use Eidos 1.2 syntax. Unpack the Eidos SDK version 1.2.0 or later. Start PowerShell in the repository root or the extracted game source directory. Set `$sdk` to the absolute path of the SDK directory containing `manifest.json`.

To inspect the final frame without building a native executable, call [`replay`](../../examples/tanks/main.eidos) directly. PowerShell decodes the returned string into 24 lines.

```powershell
$env:EIDOS_SYSROOT = $sdk
$env:EIDOS_RUNTIME_ROOT = $sdk
& "$sdk/bin/eidosc.exe" --version
& "$sdk/bin/eidosc.exe" interpret examples/tanks --locked --offline --entry replay | ConvertFrom-Json
```

The interactive game uses a [C adapter](../../packages/game-tui/terminal.c) for keyboard input, frame timing and terminal mode restoration. Use a 256-color terminal with at least 80 columns and 24 rows.

On Windows, install LLVM and the Visual Studio C++ Build Tools with the Windows SDK. Make sure `clang`, `opt`, `llc`, `llvm-objcopy` and `lld-link` are on `PATH`. The [launcher](../../examples/tanks/play.ps1) compiles the adapter with Clang and passes the object to the Eidos compiler with `--link`.

```powershell
.\examples\tanks\play.ps1 -Demo
```

Omit `-Demo` to start at the title screen or use `-Replay demo` to print the final frame.

The launcher gives `-Compiler` priority over `EIDOSC`. With neither set, it looks under `EIDOS_RUNTIME_ROOT` or, if that variable is unset, in the project's `target/eidos-sdk/bin` directory. It falls back to `PATH`. When you specify a compiler inside the SDK, the launcher can infer missing SDK paths from its location.

```powershell
.\examples\tanks\play.ps1 -Compiler "$sdk/bin/eidosc.exe" -Replay demo
```

On Linux, set `sdk` to the absolute SDK path and install LLVM, a C compiler and the system C development libraries. Build a static archive containing the game entry point and runtime. The Eidos 1.2 game object uses absolute addresses, so pass `-no-pie` when linking the adapter.

```sh
export EIDOS_SYSROOT="$sdk" EIDOS_RUNTIME_ROOT="$sdk"
mkdir -p target
"$sdk/bin/eidosc" build examples/tanks --locked --offline --entry main --emit lib -o target/tanks.a
cc -std=c11 -O2 -no-pie packages/game-tui/terminal.c target/tanks.a -o target/tanks
target/tanks --demo
```

| Key | Action |
| --- | --- |
| Enter | Take over the current demo, or start the first level from the title screen. |
| Arrows or WASD | Turn and try to move one cell. |
| Space | Fire a pulse. Orange bricks break and blue-gray walls block pulses. |
| P | Pause or resume. |
| R or Q | Restart from the first level or quit and restore the terminal. |

## Switching from replay to live input

The [entry module](../../examples/tanks/main.eidos) represents control with `Session`. Both modes carry an `Arena.Game`. The demo also stores the inputs and index of the next frame.

```eidos
Session :: union { Manual(Arena.Game), Playback(Arena.Game, Array(Array(i32)), usize) }
```

These two branches of `update` handle live input and the Enter key during a demo. The terminal encodes Enter as `13`.

```eidos
(Manual(game), keys) => Manual(Arena.step(game, keys)),
(Playback(game, _, _), keys) if (Tui.pressed(keys, 13)) => Manual(Arena.step(game, keys)),
```

The second branch discards the recording and index with `_` but passes the current `game` to `Arena.step`. Try replacing `Arena.step(game, keys)` in this branch with `Arena.step(Arena.initial(), keys)`. Pressing Enter now starts a fresh game.

## Replaying input

[`Arena.step`](../../examples/tanks/arena.eidos) takes the previous game state and the current frame's keys and returns the next state. The demo advances once every 75 milliseconds. For tests that need only the final state, [Game TUI](../../packages/game-tui/tui.eidos) folds over the input without waiting.

```eidos
pub replay :: a -> (a -> Array(i32) -> a) -> Array(Array(i32)) -> a {
    (initial, step, frames) => fold(step, initial, frames),
}
```

These PowerShell commands compare going straight ahead with clearing an obstacle first.

```powershell
.\target\tanks.exe --replay ewwww
.\target\tanks.exe --replay ef..www
```

Each character represents one frame. `e` means Enter, `f` means Space and `w` means up. The two dots advance two frames without input. The first recording leaves `[^]` on row 18. The second reaches row 17.

## Rendering a game state

The [manifest](../../examples/tanks/Eidos.toml) imports the local [Game TUI package](../../packages/game-tui/Eidos.toml) as `Tui`. The game calls `Tui.run(75, initial, update, render)`. The loop passes each new state from `update` to `render`.

Selective imports let the entry module call frequently used functions and widget constructors such as `cell` and `Label` directly.

```eidos
use Text.concat;
use Tui.{Bar, Label, Rect, Screen, cell};
```

`view` fixes the map and time by partial application. The canvas supplies the two remaining coordinates. A fold draws each pulse on the canvas returned by the preceding step.

```eidos
board := Tui.canvas(80, 24, background(tiles, t));
pulses := fold(bolt, board, shots);
```

`background(tiles, t)` returns a function of two coordinates. Each cell is a `u24` with a byte each for the character, foreground and background. `Tui.changes` compares consecutive frames, so the terminal repaints a cell even when only its colors change.

During playback, `update` uses the collection operation `script.at(i)` to read one frame of input. Once the index passes the last frame, the result is `None`. The game uses `size(script)` to hold the final screen for 40 frames before starting over.

Because `present` returns `()`, Eidos 1.2 lets the terminal loop call it as a statement. The recursive call remains the final expression of the block.

```eidos
present(prev, frame);
loop(step, view, next, frame)
```

## Verify all three levels

Replay the complete demo in PowerShell. The final frame displays `RELAY SECURED` with a score of `1200`.

```powershell
.\target\tanks.exe --replay demo
```

With the full checkout and Rust installed, run `cargo test --locked --test game_tui` in the same shell with the SDK variables set. The [game tests](../../tests/game_tui.rs) use the Eidos 1.2 compiler and compare every line of the interpreted and native final frames.
