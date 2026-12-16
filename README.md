# Eidos

Eidos 是一门采用严格求值的系统级函数式语言。当前的 `eidosc 0.1.0` 已经可以检查源文件、解释执行程序，并且生成原生可执行文件。编译器使用 Rust 编写。我们已经在 Windows x86_64 上使用 Rust 1.95.0 和 LLVM 22 验证了下列命令。

[独立 LLVM 后端的使用说明](docs/control-flow.md)已经给出了直接生成原生程序的步骤和当前的适用范围。

[库存对账教程](docs/tutorial.md)会带领读者从输入校验开始，使用有序映射、集合和队列处理交易，最后生成 JSON 报告。[标准库接口参考](docs/api.md)已经列出了公开函数、协议方法和宏接口的类型签名。

[项目教程](docs/projects.md)已经说明了如何构建包含本地依赖、远程依赖和资源的多文件项目。[宏编写教程](docs/macros.md)已经展示了标准库与用户代码如何使用同一套反射和声明接口。[函数字段的示例](examples/derived_functions.eidos)已经演示了派生的 `map` 怎样保留回调的执行时机。

[外部回调教程](docs/callbacks.md)已经说明了 C 代码如何使用已经登记的闭包。[文件读写教程](docs/files.md)已经说明了程序怎样在回调返回时关闭文件。[编辑器和原生调试教程](docs/projects.md#如何在编辑器中使用-eidos)已经给出了格式化、语言服务器和调试构建的使用方法。

[性能实验说明](docs/benchmarks.md)已经给出了四种语言的对照测试、链表复用统计和浮点数组实验的复现方法。

[文本教程](docs/text.md)已经说明了程序怎样检查 UTF-8 字节、截取文本和处理多行数据。

[数组教程](docs/arrays.md)已经说明了如何查找重复值的范围，以及如何在处理数组时返回遇到的第一个错误。[读数示例](examples/updates.eidos)还演示了两个并行任务怎样分别更新同一个数组中的记录。

[链表教程](docs/lists.md)已经说明了查找何时会停止，以及带有效果的回调会按什么顺序执行。

[解析组合子教程](docs/parsers.md)已经说明了程序怎样从数组中依次读取元素、回溯到原下标并且拒绝多余的输入。

[协议教程](docs/protocols.md)已经说明了静态调用和动态封装会在何时检查方法的约束。

[数值运算教程](docs/arithmetic.md)已经说明了怎样检查整数溢出、限制像素值和控制浮点舍入。

[并发教程](docs/parallel.md)已经说明了纯计算怎样共享数组、异步任务怎样传送结果以及取消请求怎样生效。[网络示例](examples/async_datagram.eidos)会用 UDP 在本机传递经过压缩和编码的文本。[交叉编译教程](docs/cross-linux.md)已经给出了两个 Linux 目标的构建和验证步骤。

## 如何运行第一个程序

我们接下来会在仓库根目录构建编译器，再运行[读数校准程序](examples/readings.eidos)。Cargo 会用 Rust 构建编译器，并且预编译[格式化和参数解码代码](runtime/format.rs)。随后，命令行工具默认会直接生成 LLVM IR，并且调用 Clang 和本机链接器生成可执行文件。这个过程无需调用 `rustc`。单独运行已经生成的可执行文件时无需安装 Eidos 编译器。

```powershell
cargo build --release --locked
.\target\release\eidosc.exe run examples/readings.eidos
```

程序将会打印以下结果。

```console
(42, [3, 7], [42, 43, 44])
```

接下来，我们可以检查同一份程序的类型推断结果，并且保存原生程序。

```powershell
.\target\release\eidosc.exe type examples/readings.eidos --entry calibrate
.\target\release\eidosc.exe build examples/readings.eidos -o target/readings.exe
.\target\readings.exe
```

编译器将会为 `calibrate` 推断出 `i32 -> f(i32) -> f(i32) where Functor(f)`。程序员可以在[使用说明](docs/compiler.md)中查看其他命令与编译器的实现边界。[任务清单](tasklist.md)记录了设计中仍待完成的部分。

## 箭头与逗号各自表示什么

箭头 `->` 将会分隔函数的输入和结果。`(i32, i32)` 中的逗号会组成元组，`add(1, 2)` 中的逗号会分隔实参。我们可以用同一次加法来观察两种接口的差别。

```text
add :: i32 -> i32 -> i32 {
    (x, y) => x + y,
}

sumPair :: (i32, i32) -> i32 {
    ((x, y)) => x + y,
}
```

| 函数签名 | 调用方式 | 调用方可以做什么 |
| --- | --- | --- |
| `i32 -> i32 -> i32` | `add(1, 2)` | 调用方也可以先写 `add(1)`，稍后再传入第二个整数。 |
| `(i32, i32) -> i32` | `sumPair((1, 2))` | 调用方会一次传入一个二元组。编译器不会把它自动拆成两次应用。 |
| `i32 -> (i32, i32)` | `neighbors(2)` | 调用方将会得到一个二元组，并且可以直接解构它。 |

```text
neighbors :: (x) => (x - 1, x + 1);

example :: () {
    (lo, hi) := neighbors(2);
    [lo, hi].map(x => x * 2).map(add(1))
}
```

`example()` 将会返回 `[3, 7]`。因为私有函数可以省略签名，所以 `neighbors` 只需要写一行。这里的 `=>` 将会把参数绑定到计算结果的表达式。至于链式调用，`xs.map(f)` 会把 `xs` 作为 `map` 的最后一个参数。我们已经在[语法糖设计](design/sugar.md)中说明了这些简写的展开规则和求值顺序。

## 程序员会怎样写代码

假设传感器有时会漏报数据。现在我们要给每个有效读数加上偏移量，同时保留缺失的读数及其原因。

```text
Reason :: union { Offline, Timeout }

@derive(Functor)
Reading :: union(a) {
    Missing(Reason),
    Measured(a),
}

calibrate :: (offset, reading) => reading.map(add(offset));

recover :: match {
    (fallback, Missing(_)) => fallback,
    (_, Measured(x))      => x,
}
```

如果实现需要根据参数的形状选择分支，作者就可以用 `match` 省略签名并且直接写出各组模式。至于 `calibrate`，编译器将会从 `map` 推断出它可以用于任何实现了 `Functor` 的一元类型构造器。

| 调用方写下的表达式 | 程序将会得到的结果 | 编译器将会做出的选择 |
| --- | --- | --- |
| `calibrate(2, Measured(40))` | `Measured(42)` | 编译器将会选择派生的 `Reading` 实现。 |
| `calibrate(2, Missing(Timeout))` | `Missing(Timeout)` | 模式匹配将会保留原因，而且程序不会调用加法函数。 |
| `recover(0, calibrate(2, Measured(40)))` | `42` | 编译器将会检查两个函数的所有分支。 |
| `calibrate(2, [40, 41, 42])` | `[42, 43, 44]` | 编译器将会选择 `Array` 实现。数组足够长并且目标支持时，生成的循环可以使用 SIMD。 |

## 我们将怎样判断语言是否减轻了程序员的负担

我们已经把“不让程序员处理复杂度”落实到了下面几项可以检查的要求中。

| 程序员遇到的问题 | 语言将会提供的保证 | 程序员仍然需要决定的事项 |
| --- | --- | --- |
| 同一段逻辑需要处理不同形状的数据。 | 编译器将会推断局部类型、种类和唯一的协议实现，并且在发生歧义时指出缺少的信息。 | 作者将会为公开接口确定类型和允许发生的效果。 |
| 一个函数需要先接收配置，随后处理大量输入。 | 编译器将会静态确定每次应用的结果类型和调用时机。 | 作者将会决定何时计算配置，以及是否保存返回的函数。 |
| 多个调用方可能共享一份数据。 | 编译器将会管理引用并且保护旧值。只有能够证明或检测到独占时，程序才会覆盖存储。 | 作者将会决定是否保留旧值。 |
| 库需要增加语法或者自动生成实现。 | 工具将会展示展开结果，并且将诊断定位到使用处和定义处。 | 库作者将会声明生成的名称和约束。 |
| 某段代码必须满足分配或指令集方面的要求。 | 编译器将会检查显式性能约束，并且在无法满足时报告原因。 | 作者将会为关键路径选择约束，普通代码无需标注。 |

## 设计与验证

[0.1.0 版本记录](changelogs/0.1.0.md)已经汇总了当前编译器支持的功能。

我们接下来会先阅读[函数与类型规范](design/language.md)，利用相同的函数类型区分分支匹配与分阶段求值。随后我们会查看[元编程规范](design/metaprogramming.md)，了解 `Reading` 的实现如何生成。至于共享数据和机器指令，[原生编译与内存管理设计](design/native.md)已经给出了检查条件。

[验证方案](design/validation.md)已经列出了语言的验收条件。[Rust 参考模型](design/application.rs)专门验证函数应用的求值顺序。我们会用[对照测试](tests/differential.rs)比较同一份程序在解释器和原生后端上的行为。
