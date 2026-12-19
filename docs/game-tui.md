# 用 Eidos 写终端坦克大战《Ion Relay》

在终端里，你可以随时按下回车键，接手正在演示的对局。游戏会保留青色坦克的位置、当前的分数和已经被击碎的砖墙留下的缺口。

## 我们将怎样用 Eidos 1.2 启动游戏

因为游戏和终端包已经采用了 Eidos 1.2 的语法，所以我们将使用 Eidos 1.2.0 或更高版本的独立工具包。我们接下来会在仓库根目录或游戏源码包的解压目录中打开 PowerShell，并且将 `$sdk` 设为包含 `manifest.json` 的工具包目录的绝对路径。

如果我们只想查看通关画面，解释器就可以直接运行[游戏的 `replay` 入口](../examples/tanks/main.eidos)。PowerShell 会将返回值还原为 24 行文本。这个过程无需安装本机编译工具。

```powershell
$env:EIDOS_SYSROOT = $sdk
$env:EIDOS_RUNTIME_ROOT = $sdk
& "$sdk/bin/eidosc.exe" --version
& "$sdk/bin/eidosc.exe" interpret examples/tanks --locked --offline --entry replay | ConvertFrom-Json
```

至于实时游戏，[C 适配器](../packages/game-tui/terminal.c)会读取键盘输入、控制刷新间隔，并且会在退出时恢复终端模式。我们将使用支持 256 色的终端，并且将窗口调整到至少 80 列和 24 行。

在 Windows 上，我们将先安装 LLVM 和带有 Windows SDK 的 Visual Studio C++ 生成工具，再运行[启动脚本](../examples/tanks/play.ps1)。脚本会调用 Clang 编译适配器，随后由 Eidos 编译器通过 `--link` 链接游戏。系统的搜索路径中需要有 `clang`、`opt`、`llc`、`llvm-objcopy` 和 `lld-link`。

```powershell
.\examples\tanks\play.ps1 -Demo
```

如果你省略 `-Demo`，游戏就会显示标题画面。你也可以用 `-Replay demo` 输出通关画面。

脚本会优先采用 `-Compiler` 参数，其次会读取 `EIDOSC` 环境变量。如果你没有指定编译器，脚本就会在 `EIDOS_RUNTIME_ROOT` 指定的工具包中查找编译器。这个变量没有被设置时，脚本会先查找项目中的 `target/eidos-sdk/bin`，再查找 `PATH`。如果你直接指定了独立工具包中的编译器，脚本会根据它的位置补全缺少的环境变量。

```powershell
.\examples\tanks\play.ps1 -Compiler "$sdk/bin/eidosc.exe" -Replay demo
```

在 Linux 上，我们也会把 `sdk` 设为工具包目录的绝对路径。我们将先安装 LLVM、C 编译器和系统的 C 开发库，再用 Eidos 生成包含游戏入口和运行时的静态库。因为 Eidos 1.2 生成的游戏代码使用了绝对地址，所以我们会用 `-no-pie` 链接终端适配器和游戏。

```sh
export EIDOS_SYSROOT="$sdk" EIDOS_RUNTIME_ROOT="$sdk"
mkdir -p target
"$sdk/bin/eidosc" build examples/tanks --locked --offline --entry main --emit lib -o target/tanks.a
cc -std=c11 -O2 -no-pie packages/game-tui/terminal.c target/tanks.a -o target/tanks
target/tanks --demo
```

| 按键 | 游戏中的操作 |
| --- | --- |
| Enter | 你会接手正在演示的对局。在标题画面按下回车后，游戏会从第一关开始。 |
| 方向键或 WASD | 青色坦克会转向并且尝试前进一格。 |
| 空格 | 坦克会发射一颗光弹。橙色的砖墙会被击碎，灰蓝色的墙会挡住光弹。 |
| P | 游戏会暂停。你再次按下 P 后，对局会继续。 |
| R 或 Q | R 会重新开始第一关，Q 会退出游戏并恢复终端。 |

## 按下回车时，游戏保留了什么

[游戏入口](../examples/tanks/main.eidos)用 `Session` 表示谁正在控制坦克。两种模式都保存了同一个类型的对局状态 `Arena.Game`。演示模式还会保存按键记录和下一帧的下标。

```eidos
Session :: union { Manual(Arena.Game), Playback(Arena.Game, Array(Array(i32)), usize) }
```

接下来看 `update` 函数里的两个分支。第一个分支会处理玩家的按键。第二个分支会在演示期间检查回车键，终端会把这个键编码成 `13`。

```eidos
(Manual(game), keys) => Manual(Arena.step(game, keys)),
(Playback(game, _, _), keys) if (Tui.pressed(keys, 13)) => Manual(Arena.step(game, keys)),
```

第二个分支用 `_` 忽略了剩余的按键记录和下标，却保留了 `game`。因此，`Arena.step` 会从当前对局继续计算。你可以把这个分支末尾的 `Arena.step(game, keys)` 改成 `Arena.step(Arena.initial(), keys)`，再运行一次演示。此时按下回车，游戏就会从第一关重新开始。

## 同一局游戏怎样回放

[游戏规则](../examples/tanks/arena.eidos)把一帧的计算写成了 `Arena.step`。它会接收上一帧的状态和本帧的按键数组，返回新的状态。演示时，程序每隔 75 毫秒取出一组按键。至于只关心最后一帧的测试，[Game TUI](../packages/game-tui/tui.eidos) 会用 `fold` 依次处理整段输入。

```eidos
pub replay :: a -> (a -> Array(i32) -> a) -> Array(Array(i32)) -> a {
    (initial, step, frames) => fold(step, initial, frames),
}
```

我们接下来会在 PowerShell 里回放两段输入。第一段输入会让坦克直接前进，第二段输入会让坦克先击碎砖墙再前进。

```powershell
.\target\tanks.exe --replay ewwww
.\target\tanks.exe --replay ef..www
```

每个字符都占一帧。`e` 代表回车，`f` 代表空格，`w` 代表向上移动。两个句点会让游戏在没有新输入的情况下继续两帧。因为第一段输入没有清除障碍，所以第一幅画面里的 `[^]` 会停在第 18 行。第二幅画面里的坦克会前进到第 17 行。

## 游戏将怎样绘制画面

[项目清单](../examples/tanks/Eidos.toml)把本地的 [Game TUI 包](../packages/game-tui/Eidos.toml)命名为 `Tui`。游戏会调用 `Tui.run(75, initial, update, render)`。其中，`update` 会更新对局，`render` 会把对局画到终端上。

游戏入口已经通过选择性导入引入了常用的控件和函数。因此，绘制面板时，代码可以直接调用 `Label` 和 `cell`。

```eidos
use Text.concat;
use Tui.{Bar, Label, Rect, Screen, cell};
```

绘制地图时，`view` 会先固定当前的地图和时间，再把剩下的坐标参数交给画布。接下来，`fold` 会把每颗光弹画到上一颗光弹留下的画面上。

```eidos
board := Tui.canvas(80, 24, background(tiles, t));
pulses := fold(bolt, board, shots);
```

`background(tiles, t)` 还需要两个坐标才能算出一个字符格。这个函数会返回一个 `u24` 值，其中三个字节分别存放字符、前景色和背景色。`Tui.changes` 会比较相邻两帧，所以即使字符没有改变，终端也会刷新颜色发生变化的位置。

至于演示的进度，`update` 会通过集合协议调用 `script.at(i)` 读取当前帧的按键。如果下标已经超出了数组范围，`at` 就会返回 `None`。游戏会根据 `size(script)` 停留 40 帧，然后重新播放演示。

终端每次刷新画面后，`present` 都会返回 `()`。因此，Eidos 1.2 允许我们在这个调用后直接写分号。接下来的 `loop` 调用仍然会作为整个块的返回表达式。

```eidos
present(prev, frame);
loop(step, view, next, frame)
```

## 我们将怎样验证三关的结果

我们接下来会在 PowerShell 中回放整场演示。游戏会直接输出最后一帧。画面会显示 `RELAY SECURED`，右侧的分数会达到 `1200`。

```powershell
.\target\tanks.exe --replay demo
```

如果你已经下载了完整的仓库并安装了 Rust，你还可以在设置了上述工具包环境变量的终端中运行 `cargo test --locked --test game_tui`。[游戏测试](../tests/game_tui.rs)会调用 Eidos 1.2 编译器，并且会逐行比较解释器和原生程序输出的画面。
