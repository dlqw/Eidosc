<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/eidos-lockup-dark.svg">
    <img src="docs/brand/eidos-lockup.svg" width="252" alt="Eidos">
  </picture>
</h1>

<p align="center">
  简体中文 · <a href="README.en.md">English</a>　│　<a href="website/README.md">语言官网</a> · <a href="docs/compiler.md">编译器</a> · <a href="docs/api.md">标准库</a> · <a href="editors/vscode/README.md">VS Code</a>
</p>

**Eidos 是一门可以编译成原生程序的静态类型函数式语言。** 你可以先写一个处理数值的函数，再把它用在可选值、数组和自定义类型上。编译器会根据调用方式推断类型，并在编译时检查副作用。

本页的示例使用了 [Rust 版 eidosc 0.1.0](Cargo.toml)。如果你正在使用 .NET 版 0.9.0-alpha.1，可以查阅[对应的工具链文档](README.zh-CN.md)。

```text
add :: (x, y) => x + y;

calibrate :: (offset, xs) => xs.map(add(offset));

main :: () {
    adjust := calibrate(2);
    (adjust(Some(40)), adjust([40, 41, 42]))
}
```

这个[校准程序](examples/calibrate.eidos)只写了一次加法。`calibrate(2)` 会返回一个等待数据的函数。它遇到 `Some(40)` 时会保留 `Some`，遇到数组时会给每个元素加 2。如果读数缺失，`map` 会保留 `None`。

## 运行第一个程序

本仓库中的 `eidosc 0.1.0` 使用 Rust 构建。我们已经在 Windows x86_64 的 MSVC 环境下用 Rust 1.95.0 和 Clang 22 验证了以下命令。你可以在包含 `Cargo.toml` 的仓库根目录打开 PowerShell，先构建编译器，再用解释器运行示例。

```powershell
cargo build --release --locked
$compiler = ".\target\release\eidosc.exe"
& $compiler interpret examples/calibrate.eidos
```

```console
(Some(42), [42, 43, 44])
```

接下来，你可以检查程序、查看 `calibrate` 的类型，再生成独立的可执行文件。原生构建会用到 Clang 和本机链接器。

```powershell
& $compiler check examples/calibrate.eidos
& $compiler type examples/calibrate.eidos --entry calibrate
& $compiler build examples/calibrate.eidos -o target/calibrate.exe
.\target\calibrate.exe
```

编译器会为 `calibrate` 推断出 `a -> f(a) -> f(a) where Functor(f), Num(a)`。其中 `Num(a)` 允许函数对元素做加法，`Functor(f)` 允许函数用 `map` 转换容器里的元素。你可以在[派生示例](website/examples/derive.eidos)里看到自定义类型怎样获得相同的接口。

## 从实际问题出发

在[函数组合示例](website/examples/compose.eidos)中，`compose(double, inc)` 会返回一个新函数。你可以把它传给 `map`，让每个元素先加一，再乘二。[并行示例](website/examples/share.eidos)则会把同一份数组交给两个独立的计算。两个分支分别得到总和与加倍后的总和，原数组仍然保留了最初的值。

| 你要解决的问题 | 可以运行的示例 | 相关文档 |
| --- | --- | --- |
| 玩家怎样接手正在回放的对局？ | [终端坦克大战《Ion Relay》](examples/tanks/main.eidos) | [游戏教程](docs/game-tui.md) · [Game TUI 源码](packages/game-tui/tui.eidos) |
| 程序怎样保留传感器漏报的原因？ | [读数校准](examples/readings.eidos) | [模式匹配与函数类型](design/language.md) · [语法糖](design/sugar.md) |
| 出现溢出时，程序应该报告失败还是限制上界？ | [数值运算](examples/arithmetic.eidos) | [整数和浮点数](docs/arithmetic.md) |
| 两个任务怎样分别修改同一份输入？ | [并行更新](examples/updates.eidos) | [数组](docs/arrays.md) · [并行计算](docs/parallel.md) |
| 项目怎样声明模块、依赖和资源？ | [多模块气象项目](examples/weather/Eidos.toml) | [项目与包管理](docs/projects.md) |

## 语言与工具

在 Eidos 中，`add(1, 2)` 会依次应用两个参数，所以你也可以先写 `add(1)`。如果函数接收的是元组，调用方就会用 `sumPair((1, 2))` 一次传入一对值。[分阶段求值示例](examples/staged.eidos)展示了这个区别怎样影响副作用的执行时机。

| 方向 | 阅读入口 |
| --- | --- |
| 语言设计 | [协议与约束](docs/protocols.md) · [宏教程](docs/macros.md) · [元编程](design/metaprogramming.md) · [函数字段的派生](examples/derived_functions.eidos) |
| 标准库 | [接口参考](docs/api.md) · [链表](docs/lists.md) · [解析组合子](docs/parsers.md) · [外部回调](docs/callbacks.md) |
| 开发工具 | [命令行](docs/compiler.md) · [VS Code 扩展](editors/vscode/README.md) · [编辑器与调试](docs/projects.md#如何在编辑器中使用-eidos) |
| 原生程序 | [LLVM 后端](docs/control-flow.md) · [内存管理](design/native.md) · [交叉编译](docs/cross-linux.md) · [独立环境](docs/freestanding.md) |

## 验证与参与

你可以在仓库根目录运行 `cargo test --locked --test grammar --test check` 来验证语法和类型检查。[差分测试](tests/differential.rs)会比较解释器与原生程序的结果。[性能实验](docs/benchmarks.md)列出了测试环境、输入和复现步骤。

[版本记录](changelogs/0.1.0.md) · [验证方案](design/validation.md) · [任务清单](tasklist.md) · [官网开发说明](website/README.md) · [报告问题](https://github.com/dlqw/Eidosc/issues)
