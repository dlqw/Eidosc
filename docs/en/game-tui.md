# Ion Relay with Game TUI

Press Enter during the demo to take over the cyan tank. You keep its position, score and the gaps in the brick walls.

## Run the game

To inspect the final frame without a terminal, call [`replay`](../../examples/tanks/main.eidos) directly. The interpreter runs only Eidos code on this path. No terminal adapter or native link is needed. PowerShell decodes the returned string into 24 lines.

```powershell
eidosc interpret examples/tanks --locked --entry replay | ConvertFrom-Json
```

The interactive game uses a [C adapter](../../packages/game-tui/terminal.c) for keyboard input, frame timing and terminal mode restoration.

On Windows, use a 256-color terminal with at least 80 columns and 24 rows. Install Rust, Clang and a native linker. Start PowerShell in the repository root and run the following command.

```powershell
.\examples\tanks\play.ps1 -Demo
```

The [launcher](../../examples/tanks/play.ps1) builds the compiler, compiles the adapter and links it with the game. For the standalone source archive, put an `eidosc` build with `u24` support on `PATH` and run the same command from the extracted directory. You can also pass an absolute path to `-Compiler`.

On Linux, run these commands from the repository root. If you downloaded the source archive and already have `eidosc`, replace the first command with `mkdir -p target` and use `eidosc` in place of `target/release/eidosc` in the third command.

```sh
cargo build --release --locked
clang -std=c11 -O2 -c packages/game-tui/terminal.c -o target/tui.o
target/release/eidosc build examples/tanks --locked --link target/tui.o -o target/tanks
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

`view` fixes the map and time by partial application. The canvas supplies the two remaining coordinates. A fold draws each pulse on the canvas returned by the preceding step.

```eidos
s := Tui.canvas(80, 24, background(tiles, t));
a := fold(bolt, s, shots);
```

`background(tiles, t)` returns a function of two coordinates. Each cell is a `u24` with a byte each for the character, foreground and background. `Tui.changes` compares consecutive frames, so the terminal repaints a cell even when only its colors change.

## Verify all three levels

Replay the complete demo and run the [game tests](../../tests/game_tui.rs) from the repository root.

```powershell
.\target\tanks.exe --replay demo
cargo test --locked --test game_tui
```

The final frame displays `RELAY SECURED` with a score of `1200`.
