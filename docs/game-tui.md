# 用 Eidos 写终端坦克大战《Ion Relay》

在终端里，你可以随时按下回车键，接手正在演示的对局。游戏会保留青色坦克的位置、当前的分数和已经被击碎的砖墙留下的缺口。

## 启动游戏

如果只需要回放整场演示，[游戏的 `replay` 入口](../examples/tanks/main.eidos)会直接返回最后一帧。解释器可以只运行 Eidos 代码，整个过程无需编译或链接终端适配器。PowerShell 会把返回的字符串还原为 24 行文本。

```powershell
eidosc interpret examples/tanks --locked --entry replay | ConvertFrom-Json
```

实时游戏需要读取键盘、控制刷新间隔和恢复终端模式。当前版本把这些工作交给了 [C 适配器](../packages/game-tui/terminal.c)。

在 Windows 上，我们会用支持 256 色的终端运行游戏。窗口至少需要 80 列和 24 行。你可以在安装了 Rust、Clang 和本机链接器后，在仓库根目录打开 PowerShell，然后执行下面的命令。

```powershell
.\examples\tanks\play.ps1 -Demo
```

[启动脚本](../examples/tanks/play.ps1)会构建编译器，编译[终端适配器](../packages/game-tui/terminal.c)，再把它和游戏链接成一个可执行文件。如果你下载了独立的游戏源码包，你需要先把支持 `u24` 的 `eidosc` 加入 `PATH`，再从解压目录运行同一条命令。你也可以用 `-Compiler` 指定编译器的完整路径。

在 Linux 上，我们会在仓库根目录执行以下命令。如果你已经安装了 `eidosc` 并且正在使用独立源码包，你可以用 `mkdir -p target` 代替第一条命令，再把第三条命令中的 `target/release/eidosc` 换成 `eidosc`。

```sh
cargo build --release --locked
clang -std=c11 -O2 -c packages/game-tui/terminal.c -o target/tui.o
target/release/eidosc build examples/tanks --locked --link target/tui.o -o target/tanks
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

## 从对局状态绘制画面

[项目清单](../examples/tanks/Eidos.toml)把本地的 [Game TUI 包](../packages/game-tui/Eidos.toml)命名为 `Tui`。游戏会调用 `Tui.run(75, initial, update, render)`。其中，`update` 会更新对局，`render` 会把对局画到终端上。

绘制地图时，`view` 会先固定当前的地图和时间，再把剩下的坐标参数交给画布。接下来，`fold` 会把每颗光弹画到上一颗光弹留下的画面上。

```eidos
s := Tui.canvas(80, 24, background(tiles, t));
a := fold(bolt, s, shots);
```

`background(tiles, t)` 还需要两个坐标才能算出一个字符格。这个函数会返回一个 `u24` 值，其中三个字节分别存放字符、前景色和背景色。`Tui.changes` 会比较相邻两帧，所以即使字符没有改变，终端也会刷新颜色发生变化的位置。

## 验证三关的结果

我们可以在仓库根目录重放完整的演示，再运行[游戏测试](../tests/game_tui.rs)。

```powershell
.\target\tanks.exe --replay demo
cargo test --locked --test game_tui
```

游戏会直接输出最后一帧。画面会显示 `RELAY SECURED`，右侧的分数会达到 `1200`。
