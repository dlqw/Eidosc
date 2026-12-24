# 如何使用 eidosc 1.6.0

项目已经弃用了 [Rust 种子编译器](../src/main.rs)。我们将通过[自举编译器](../compiler/src/main.eidos)开发和验证新的语言功能。下文中的 Cargo 命令只会用于旧版实现的兼容性检查。自举编译器仍然会通过 `--emit rust` 生成 Rust 源码。

## 我们怎样使用独立工具包

我们先解压适用于本机的工具包，然后在解压目录中打开 PowerShell 并运行 `& .\Enable-Eidos.ps1`。这个脚本会为当前会话选择工具包，并且会运行 `eidosc doctor`。如果 PowerShell 仍然调用了旧的启动脚本，我们可以用 `Get-Command eidosc -All` 检查命令的查找顺序。第一项应当指向当前工具包中的 `bin\eidosc.exe`。

如果我们使用 Linux，就会在解压目录中运行下面的命令。我们启用了工具包后，就可以在当前终端中切换到项目目录，再运行 `eidosc help` 或 `eidosc learn`。即使我们还没有安装 LLVM，解释器也能运行这些练习。

```sh
export EIDOS_SYSROOT="$PWD" EIDOS_RUNTIME_ROOT="$PWD"
export PATH="$PWD/bin:$PATH"
eidosc doctor
```

我们可以在解压后的工具包根目录中运行下面的命令。编译器会先检查工具包中的编译器源码，再使用清单中的本机运行时对象构建应用程序。因为工具包只包含独立运行时，所以我们在构建应用程序时需要指定 `--standalone`。我们可以把[示例源码](../examples/readings.eidos)放在工具包外面，并且将命令中的路径换成它的实际位置。

```powershell
& .\bin\eidosc.exe check compiler --locked --offline
& .\bin\eidosc.exe build ..\readings.eidos --standalone --offline --no-cache -o ..\readings.exe
& ..\readings.exe
```

```sh
./bin/eidosc check compiler --locked --offline
./bin/eidosc build ../readings.eidos --standalone --offline --no-cache -o ../readings
../readings
```

这个示例会输出 `(42, [3, 7], [42, 43, 44])`。构建程序时，系统需要提供 LLVM 的 `opt` 和 `llc`。Linux 需要提供 `ld.lld`，Windows 需要提供 `lld-link` 和 Windows SDK 的系统导入库。

## 我们怎样查看命令帮助

我们运行 `eidosc` 时，编译器会根据当前目录中是否存在 `Eidos.toml` 来选择示例。

| 我们将要完成的操作 | 我们将会使用的命令 |
| --- | --- |
| 我们将会查看所有命令。 | `eidosc --help` |
| 我们将会查看构建选项和示例。 | `eidosc help build` 或 `eidosc build -h` |
| 我们将会预览新库的文件。 | `eidosc new math --lib --dry-run` |
| 我们将会检查标准库和本机的运行时对象。 | `eidosc doctor` |
| 我们将会检查当前目录中的项目。 | `eidosc check` |
| 我们将会用解释器运行这个项目。 | `eidosc interpret` |

我们会用 `eidosc check . --offline` 离线检查当前项目。至于 `run`、`interpret` 和 `eval`，编译器会把 `--` 后面的参数原样传给程序。我们拼错了命令或选项时，编译器会在能够确定候选项时给出修改建议，并且会返回退出码 2。

接下来，我们可以用 `eidosc doctor` 核对标准库和运行时的路径。只要其中一项检查失败，编译器就会返回退出码 1。该命令不会运行项目中的代码，也不会检查外部的 LLVM 工具。

我们使用 Eidos 1.6.0 时，可以运行 `eidosc doctor --check-native`。默认检查通过后，编译器会使用内置的最小程序验证本机的编译和链接环境。编译器会显示 `OPT`、`LLC` 和链接器的配置，并且会在临时目录中生成独立程序。检查结束后，编译器会清理文件。整个过程不会加载当前项目，也不会运行生成的程序。

如果检查报告找不到工具，我们将先核对 `PATH` 中的工具名称以及上述环境变量。至于链接器，Windows 会读取 `LLD_LINK`，Linux 会读取 `LD_LLD`。如果 Windows 上的链接器报告缺少 `kernel32.lib` 等导入库，我们还需要核对 `LIB` 是否包含 Windows SDK 的 x64 库目录。

说到终端的显示方式，编译器会分别检测标准输出和标准错误，并且会根据终端的宽度调整说明文字的布局。我们也可以用 `COLUMNS` 指定宽度。在自动模式下，如果我们重定向了输出、设置了非空的 `NO_COLOR`，或者把 `TERM` 设为了 `dumb`，编译器就会停用相应输出中的颜色。我们还可以在命令之前指定 `--color=always` 或 `--color=never`。这些选项不会改变程序的输出、语言服务器的消息和增量检查的 JSON 响应。

最后，我们可以用 `eidosc completions` 为 PowerShell、Bash、Zsh 或 Fish 生成补全脚本。我们会在没有同名文件的目录中运行下面的第一条命令，检查生成的脚本后，再运行第二条命令。PowerShell 将只会在当前会话中加载补全功能。

```powershell
eidosc completions powershell > eidosc-completion.ps1
. ./eidosc-completion.ps1
```

## 我们怎样在终端中练习 Eidos

我们可以先运行 `eidosc learn`，也可以用 `eidosc learn --list` 选择一个主题。比如，我们运行 `eidosc learn options` 后，练习会要求我们取出数组 `x` 的第一个元素，并且在数组为空时返回零。我们输入 `7` 后，解释器会指出空数组这个反例。接下来，我们可以输入 `:hint` 查看提示，或者输入 `:doc Array.get` 阅读签名。我们输入 `Array.get(x, 0) orelse 0` 后，解释器会用三组输入验证答案。我们还可以用 `:solution` 查看参考答案，用 `:skip` 跳过当前练习，或者用 `:quit` 退出。

如果我们只想验证一个表达式，就可以在 PowerShell 或 Bash 中运行 `eidosc eval '6 * 7'`。至于 `eidosc eval --type 'println(42)'`，编译器只会显示入口函数的类型和效果，并且不会执行这个调用。因为解释器可以访问本机资源，所以我们只应当运行可信的代码。

我们运行 `eidosc repl` 后，可以按顺序输入下面的内容。解释器会在当前会话中保留函数定义。一次求值失败后，解释器仍然会接受下一行输入，并且不会重新执行之前的表达式。

```text
:def twice :: (x) => x + x;
twice(21)
:type println(42)
:search ConsoleWrite
:source Console.writeText
:defs
:undo
:quit
```

我们可以用 `:reset` 清空定义。每个表达式或定义都需要写在一行内。脚本通过管道传入多行内容时，解释器会关闭提示符。如果其中任何一行失败了，解释器就会在会话结束时返回退出码 1。

### 我们怎样查询标准库并读取诊断

我们会先用 `eidosc search Text ConsoleWrite` 查找同时匹配两个词的名称和签名。接下来，我们会用 `eidosc doc Console` 查看模块成员，再用 `eidosc doc Console.writeText --source` 阅读当前 SDK 中的[函数实现](../stdlib/system.eidos)。如果我们正在使用 VS Code，就可以运行 `Eidos: Search Standard Library…`。我们按回车键后，编辑器会打开选中的定义。

| 命令 | 工具将会收到的数据 |
| --- | --- |
| `eidosc search --json` | 编译器会返回完整的声明列表。每个条目都会包含名称、类别、签名、路径和定位范围。行号和 UTF-16 列号都会从零开始。 |
| `eidosc doc Array.reverse --source --json` | 编译器还会在 `source` 中返回声明的源代码。 |
| `eidosc check . --json` | 编译器会输出含有 `ok` 和 `diagnostics` 的单行 JSON。源码诊断会把 UTF-8 字节范围记录在 `startByte` 和 `endByte` 中。范围会包含起点并且排除终点。 |

检查成功时，编译器会返回退出码 0，并且会列出警告。检查失败时，编译器会返回退出码 1，并且会报告遇到的第一个错误。我们可以把 `--json` 与 `--locked` 或 `--offline` 一起使用。如果我们要收集耗时或进行增量检查，就需要另行使用 `--timings` 或 `--incremental`。

## 我们怎样用 Eidos 重建编译器

我们使用 1.3.1 工具包时，需要先在 Windows x64 上运行[隔离自举脚本](../scripts/bootstrap/selfhost.py)。我们将把 `$sdk` 设为已解压的工具包目录，再把 `$out` 设为尚未创建的输出目录。脚本会先用旧标准库构建过渡编译器。随后，过渡编译器会读取 1.4.0 的内建表和标准库，并且会为各个目标重新构建运行时。如果我们已经使用了 1.4.0 工具包，就可以直接执行后面的重建命令。

```powershell
python -B scripts/bootstrap/selfhost.py --sdk $sdk $out
```


如果我们已经取得了独立的 Eidos 编译器，就可以从源码构建对应目标的运行时，再用新对象链接[下一代编译器](../compiler/Eidos.toml)。我们可以在工具包的根目录中运行 `bin/eidosc`。如果我们要在其他目录中使用编译器，就要把 `EIDOS_SYSROOT` 和 `EIDOS_RUNTIME_ROOT` 都设为工具包根目录的绝对路径。编译器会从 `EIDOS_SYSROOT` 读取标准库、LLVM 片段和 Rust 运行时源码。工具包已经包含了 `--emit rust` 所需的源码模板。如果我们要执行生成的 Rust 程序，我们还需要安装 `rustc`。

我们在 Windows x64 上重建[运行时](../runtime/native/win64/Eidos.toml)和编译器时，会先把 `$seed` 设为独立编译器的完整路径，再把 `$out` 设为新的输出目录。因为旧版运行时没有提供[终端查询函数](../runtime/native/host.eidos)，所以我们会先重建运行时对象，再用它链接编译器。下面的命令会在源码仓库的根目录中执行。系统的搜索路径中需要有 `opt`、`llc` 和 `lld-link`，并且 `LIB` 需要包含 Windows SDK 的系统导入库目录。

```powershell
New-Item -ItemType Directory -Path $out
$env:EIDOS_SYSROOT = (Get-Location).Path
$flags = @("--offline", "--locked", "--no-cache", "--target", "x86_64-pc-windows-msvc")
& $seed build runtime/native/win64 @flags --freestanding --emit runtime -o "$out/runtime.o"
if ($LASTEXITCODE) { throw "Runtime build failed" }
& $seed build compiler @flags --standalone --runtime-object "$out/runtime.o" -o "$out/eidosc.exe"
if ($LASTEXITCODE) { throw "Compiler build failed" }
& "$out/eidosc.exe" check compiler --offline --locked
```

Linux 上的编译器会使用 `ld.lld`。我们在 x86_64 上会把运行时项目换成 `linux-x64`，并且会把目标设为 `x86_64-unknown-linux-gnu`。我们在 AArch64 上会选择 `linux-arm64` 和 `aarch64-unknown-linux-gnu`。[自举指南](../design/bootstrap.md)已经给出了隔离环境中的两轮重建命令和依赖检查方法。

## 我们怎样复现已弃用的 Rust 种子编译器

如果维护者需要复现历史行为，就可以在仓库根目录运行 `cargo build --release --locked`。Cargo 将根据 [Cargo.lock](../Cargo.lock) 构建旧版编译器。历史测试曾经使用过 Windows x86_64、MSVC、Rust 1.95.0 和 Clang 22。

## 从源文件运行程序

[宏编写教程](macros.md)已经给出了表达式宏、局部语法和标准库顺序绑定的完整示例。

在[终端坦克大战教程](game-tui.md)中，你会用 Eidos 编译一个完整的游戏，并且可以在终端里接手正在演示的对局。

我们接下来会在仓库根目录打开 PowerShell，并且会把 `$sdk` 设为已经解压的 Windows 工具包的绝对路径。我们将先检查[读数校准程序](../examples/readings.eidos)，再分别使用解释器和原生程序运行同一份文件。

```powershell
$compiler = Join-Path $sdk "bin/eidosc.exe"
$env:EIDOS_SYSROOT = $sdk
$env:EIDOS_RUNTIME_ROOT = $sdk
& $compiler check examples/readings.eidos
& $compiler type examples/readings.eidos --entry calibrate
& $compiler expand examples/readings.eidos
& $compiler interpret examples/readings.eidos
& $compiler run examples/readings.eidos --standalone
```

`type` 将会显示 `i32 -> f(i32) -> f(i32) where Functor(f)`。解释器和原生程序都会打印 `(42, [3, 7], [42, 43, 44])`。每次调用编译器时，前端会读取一份 UTF-8 源文件，并且加载内置的[标准定义](../src/prelude.eidos)。当前版本允许在同一个文件内声明多个模块。

| 命令 | 编译器会执行哪些操作 |
| --- | --- |
| `new` | 编译器会在新目录中[创建应用程序或库](projects.md#如何创建项目)。 |
| `init` | 编译器会[初始化已有目录](projects.md#如何初始化已有目录)，并且会保留已有源码。 |
| `check` | 前端会展开宏，并且检查名称、类型、效果、模式覆盖和源码中的约束。该命令无需链接器。 |
| `type` | 编译器会显示 `--entry` 指定的声明的签名。省略名称时，编译器会查询 `main`。 |
| `expand` | 编译器会显示展开后的程序，便于检查推导出来的实现和绑定。 |
| `ir` | 编译器会显示[带类型的基本块及所有权操作](control-flow.md)。 |
| `interpret` | 解释器会执行已经验证的基本块，并且会把 `--` 后面的参数提供给 `args()`。调用 C 函数时需要改用原生后端。 |
| `run` | 编译器会在临时目录中构建并执行程序，并且把 `--` 后面的参数传给子进程。 |
| `build` | 编译器默认会保存可执行文件。`-o` 会指定输出路径，父目录需要已经存在。 |
| `package` | 编译器会把当前包和版本索引写入 `-o` 指定的[静态仓库目录](projects.md#如何打包并使用远程依赖)。 |
| `deps` | 编译器会列出项目直接和间接依赖的模块、包名、版本和内容摘要。 |
| `lock` | 编译器会重新选择符合条件的版本，并且会在项目通过检查后更新锁文件。开发者可以用 `--offline` 限制编译器只读取本地文件。 |
| `emit` | 编译器默认会输出 LLVM IR。`build` 和 `emit` 都接受 `--emit`。 |

运行入口会接收一个 `()` 参数。默认入口是 `main`。如果返回值的类型是 `()`，程序只会输出计算过程中产生的日志。否则启动代码还会按调试格式打印返回值。前端会在诊断中给出文件名、行列号和错误编号。例如，`E102` 表示分支没有覆盖所有输入，`E304` 表示效果不匹配。我们已经在[诊断测试](../tests/diagnostics.rs)中保存了对应的反例。

## 怎样逐步显示宏的展开结果

我们可以先运行 `eidosc expand examples/pattern_bindings.eidos --entry main --step`。编译器会依次显示展开 `main` 时遇到的宏调用和最终的函数定义。如果目标是模块成员，我们就需要写出完整的限定名。省略 `--entry` 但保留 `--step` 时，编译器只会显示项目中的展开步骤。如果我们直接运行 `expand`，编译器仍然会显示通过检查的完整程序。

我们加上 `--json` 后，[报告程序](../compiler/src/expansion_report.eidos)会返回 `ok`、`entry`、`expanded`、`steps` 和 `diagnostics`。每个步骤都会记录所属声明、宏名、调用位置、定义位置和嵌套宏展开前的结果。源码范围会使用 UTF-8 字节偏移量，并且会包含起点、排除终点。如果编译器无法确定具体的模板，它就会在能够找到宏声明时标出该声明。类型检查失败后，编译器会返回退出码 `1`，并且会保留已经完成的步骤。诊断信息还会指出引入错误的宏模板。

## 如何检查执行能力和重复检查的开销

这一节介绍了当前分支的[自举编译器](../compiler/src/main.eidos)。我们可以先用 `--help` 核对命令接受的参数，再用 `--capabilities` 查看编译器已经识别的宿主服务及其执行限制。`check --no-cache` 会返回状态码 `2`，因为 `--no-cache` 控制的是原生构建的对象缓存。`check` 默认会在成功时保持静默。[构建命令](../compiler/src/build.eidos)会从同一组选项定义生成帮助文本并检查参数。

[解释器](../compiler/src/runtime.eidos)在执行入口函数之前，会沿直接调用和无条件跳转检查裸机操作和外部函数。因此，即使程序先写文件再通过辅助函数执行裸机指令，解释器也会在写入前报告错误。至于条件分支和间接调用，[执行器](../compiler/src/machine.eidos)会在程序实际选中操作时检查权限。编译期求值仍然会拒绝带有外部效果的调用。

```sh
eidosc --capabilities
eidosc check examples/readings.eidos --offline --timings
eidosc check examples/readings.eidos --offline --incremental --timings
eidosc ir examples/readings.eidos --explain-ownership
eidosc ir examples/readings.eidos --explain-ownership --no-node-reuse
```

单次检查会把各阶段的纳秒数和输入数量写到标准错误。`project` 会统计项目文件，`parse` 和 `library` 会分别统计用户声明和标准库声明。`resolve` 会统计两组声明，`expand` 会统计用户声明，`solve` 与 `ir` 会统计函数定义。`ir` 还包含了[完整检查](../design/language.md#编译器会在哪个阶段检查每项约束)中的分配和尾调用分析。

我们可以用[对照程序](../scripts/bootstrap/test_fields.py)比较两个自举编译器。我们先把新版和旧版编译器的路径分别赋给 `$compiler` 和 `$previous`，再在仓库根目录执行下面的命令。程序会复制当前编译器的源码，并且会让两个版本交替检查同一份副本。每轮检查都会启动新进程，下一轮会交换两个版本的执行顺序。程序会分别报告类型求解、中间表示生成和完整检查等耗时的中位数。这些时间都没有计入原生代码生成和链接。

```powershell
python -B scripts/bootstrap/test_fields.py $compiler --baseline $previous --original-only --samples 6
```

如果单次检查需要执行宏，[计时程序](../compiler/src/main.eidos)还会输出以 `expand library=` 开头的一行。下表中的前三项已经计入了 `check expand`，所以计算总时间时只需要累加以 `check` 开头的各行。`@eval` 的求值时间会计入 `solve`。

| 字段 | 编译器的统计范围 |
| --- | --- |
| `library` | 编译器会记录解析标准库名称和分层编译标准宏所用的纳秒数。 |
| `project` | 编译器会记录准备项目中的宏、辅助函数与反射信息所用的纳秒数。 |
| `apply` | 编译器会记录展开语法宏和生成派生声明所用的纳秒数。类型推断期间执行的带类型宏会计入 `solve`。 |
| `bodies` | 编译器会统计供宏调用的中间表示中的函数体数量，其中包含了从匿名函数中提取的函数体。 |
| `inherited` | 编译器会统计项目编译本地宏时从隔离的标准库中接收的已验证函数数量。每个函数及其闭包会共用一个缓存条目。 |

如果项目只调用了标准宏，编译器会直接使用标准库的编译结果，此时 `inherited` 会显示零。如果项目改变了标准库的名称解析结果、覆盖了算术函数，或者声明了协议或实例，[调度器](../compiler/src/schedule.eidos)会重新检查本地宏所用的标准库函数，因此该字段也会显示零。

开启 `--incremental` 后，进程会等待标准输入。工具每发送一个空行，编译器就会重新读取项目，并且会向标准输出写入一行 JSON。工具关闭输入后，编译器就会退出。每次请求的 `status` 都会单独表示成败，`diagnostics` 会列出诊断，`reusedFunctions` 会给出复用的函数数量。启用了 `--timings` 时，`elapsedNanos` 会记录这次请求的总耗时。

| `cache` 的取值 | 编译器已经完成的工作 |
| --- | --- |
| `miss` | 编译器已经检查了输入并重新生成了原始中间表示。 |
| `unchanged` | 编译器已经核对了项目摘要、输入路径和标准库内容，并复用了上次成功检查的结果。 |
| `partial` | 编译器已经重新求解了受影响的函数组，复用了其他函数的类型结果和原始中间表示，并且重新检查了整个模块的分配与尾调用约束。 |
| `error` | 本次检查已经失败了，编译器会保留上一次成功的快照。 |

[增量检查](../compiler/src/incremental.eidos)的缓存只在当前进程内有效。因为进程已经固定了编译器、项目和选项，所以调用方切换这些条件时需要启动新的进程。构建命令不会读取这份缓存。函数体或签名发生变化时，编译器将沿[函数之间的引用关系](../compiler/src/components.eidos)找到所有调用方和相互递归的函数，并重新求解这些函数。编译器还会重新检查借用规则，重新处理宏和常量，并把复用的结果绑定到当前源码。因为新增名称、联合类型的布局或协议实例的变化可能影响其他函数的解析结果，所以编译器在这些情况下会放弃整组函数的缓存。

至于所有权，`--explain-ownership` 会在函数的中间表示后列出基本块、寄存器和源码位置。遇到复制时，报告会指出下一次读取、闭包捕获、部分应用或者基本块出口。`--no-node-reuse` 会关闭这次报告中的节点复用。因为中间表示中的复制可能只会增加引用计数，所以我们还需要通过[分配计数测试](../tests/direct_llvm.rs)测量实际的分配与释放次数。

[原生后端](../compiler/src/memory_report.eidos)在启用 `--memory-report` 后会列出源文件、行列、基本块和寄存器。我们可以先运行下面的命令，再比较两份报告。报告会说明被调用的函数是否只借用参数，以及数组的所有后续路径是否都会在读取前覆盖同一下标。如果数组在执行时仍有其他所有者，程序就可能需要复制元素。报告只描述静态判断，实际分配次数仍需由运行时测量。

```sh
eidosc build tests/fixtures/shared_read.eidos --offline --no-cache --emit llvm --memory-report -o shared.ll
eidosc build examples/updates.eidos --offline --no-cache --emit llvm --memory-report -o updates.ll
```

### 我们怎样复测这些变化

我们接下来先把 `EIDOS_SYSROOT` 指向当前仓库，再把 `EIDOS_RUNTIME_ROOT` 指向包含三个运行时对象和 `manifest.json` 的工具包目录。下面的命令假定 `$compiler` 已经保存了本次构建的自举编译器的绝对路径，`$results` 已经指向了一个尚未创建的测量目录。

```powershell
$env:EIDOS_SYSROOT = (Get-Location).Path
python scripts/bootstrap/test_maintenance.py $compiler -v
python scripts/bootstrap/test_native.py $compiler $env:EIDOS_RUNTIME_ROOT -v
python scripts/bootstrap/test_runtime.py $compiler -v
python scripts/bootstrap/test_fields.py $compiler
python scripts/bootstrap/measure_check.py $compiler $results --samples 7
```

[字段对照程序](../scripts/bootstrap/test_fields.py)会复制编译器源码，并在临时目录里生成具名读取函数和局部更新函数。[测量程序](../scripts/bootstrap/measure_check.py)需要测量主机安装 Python 的 `psutil`。它会先记录一次分阶段计时，再交替执行独立检查和同一进程内的重复检查。`samples.jsonl` 会保存每次测量的输入摘要、耗时和内存，`summary.json` 会保存编译器摘要、中位数和第 95 百分位数。在 Windows 上，内存值会记录进程的历史工作集峰值。因为增量检查会保留已有快照，所以局部修改组的峰值也会包含先前的请求。

维护者在运行[数值](../scripts/bootstrap/test_integers.py)、[浮点](../scripts/bootstrap/test_floats.py)、[压缩](../scripts/bootstrap/test_codec.py)、[Unicode](../scripts/bootstrap/test_unicode.py)、[区域](../scripts/bootstrap/test_locales.py)和[时区](../scripts/bootstrap/test_zones.py)对照程序之前，可以把 `EIDOS_TEST_CORPUS` 指向一个空目录。对照程序会在该目录中保存测试程序、原始输入、预期字节和摘要。全部检查通过后，维护者可以用[重放脚本](../scripts/bootstrap/replay_runtime.py)在 Linux 虚拟机中检查同一组输入。下面的命令使用了与[隔离构建](../scripts/bootstrap/linux.py)相同的内核和工具归档。`$runtime` 需要指向相应架构的运行时对象，`$guestResults` 需要指向一个新目录。

```powershell
python scripts/bootstrap/replay_runtime.py $compiler $runtime $env:EIDOS_TEST_CORPUS $guestResults x86_64 --qemu $qemu --kernel $kernel --tools $tools
```

我们还可以通过[并发资源测试](../scripts/bootstrap/test_lifetimes.py)检查每个存活的地址与线程句柄。测试程序将通过 Clang 编译[计数代码](../tests/fixtures/async_lifetimes.c)，并且只会替换被测程序中调用分配和线程服务的入口。原来的运行时对象将保持不变。下面的两个命令将分别使用 Windows 和 Linux 的运行时对象，并将结果写入两个新目录。

```powershell
$winRuntime = Join-Path $env:EIDOS_RUNTIME_ROOT 'objects/x86_64-pc-windows-msvc/standalone/eidos_format.o'
python scripts/bootstrap/test_lifetimes.py $compiler $winRuntime "$results/win64" win64
python scripts/bootstrap/test_lifetimes.py $compiler $runtime "$results/linux-x64" x86_64 --qemu $qemu --kernel $kernel --tools $tools
```

至于 AArch64，维护者将把架构参数改为 `aarch64`，并且会同时更换虚拟机程序、内核、工具归档与运行时对象。

## 如何检查生成的机器指令

```powershell
& $compiler build examples/readings.eidos -o target/readings.exe
.\target\readings.exe
& $compiler emit examples/simd.eidos --emit rust -o target/simd.rs
& $compiler emit examples/simd.eidos --emit llvm -o target/simd.ll
& $compiler emit examples/simd.eidos --emit asm -o target/simd.s
& $compiler emit examples/simd.eidos --emit obj -o target/simd.obj
Select-String -Path target/simd.s -Pattern '^ed_affine4:' -Context 0,10
```

[向量示例](../examples/simd.eidos)中的 `affine4` 会对四个单精度浮点数分别进行乘法和加法。我们已经在本机生成的 LLVM IR 中看到了 `fmul <4 x float>` 和 `fadd <4 x float>`，并且在 `ed_affine4` 的汇编中找到了 `mulps` 和 `addps`。`--native` 会启用当前处理器支持的指令集。其他机器可能无法运行这种构建产物。

在 Windows 和 Linux 的 x86-64 平台上，默认的 LLVM 构建可以为部分整数归约生成两份循环代码。首次处理短数组时，程序可以直接执行基础版本。处理较长的数组时，程序会检查处理器和操作系统是否支持 AVX2，并且会保存检查结果。如果两者都支持 AVX2，程序就会选择允许使用 AVX2 的版本。其他机器会执行基础版本。因此，同一个可执行文件可以在两类机器上运行，但是文件可能会稍大。`--native` 会直接针对本机生成代码。`--scalar` 和 `--debug` 都会关闭这项自动选择。

`--scalar` 会关闭 LLVM 的循环向量化和基本块向量化。因为示例要求使用 SIMD，所以运行 `& $compiler run examples/simd.eidos --scalar` 时，编译器将会报告 `E602`。独立后端遇到 `@requireSimd` 时，会调用 `llvm-objdump` 检查实际生成或者从缓存恢复的目标文件。用户可以用环境变量 `LLVM_OBJDUMP` 指定工具路径。输出汇编时，编译器会直接检查生成的汇编。如果同一条返回路径上多次出现运算符、类型和有序操作数都相同的向量表达式，检查器就会将这些表达式计为一次计算。其他路径仍会独立接受检查。`check` 和 `--emit rust` 都不会执行汇编检查。

[路径检查器](../src/simd/paths.rs)会先从带类型的中间表示中统计每条正常返回路径上的向量运算、元素类型和次数，再沿着目标函数中的跳转和顺序执行路径检查实际指令。每条机器代码的返回路径都必须满足至少一组源码要求，并且每组要求都必须有对应的返回路径。因为优化器可能把两个分支都改成无条件计算，所以同一条机器路径可以满足多组要求。检查器不会将互斥分支中的指令相加，也不会计入无条件跳转跳过的指令。

程序仍然可以在向量运算后用标量处理剩余元素。如果某条源码返回路径完全没有可核对的向量运算，或者检查器无法解析跳转目标，那么编译器会报告 `E602`。为了限制复杂控制流的检查成本，两次分析各自最多会访问 131,072 个不同的位置与计数组合。超过限制时，编译器同样会报告 `E602`。因为检查器核对的是指令种类和次数，所以它无法证明每条指令与源码表达式的操作数一一对应。优化器消除重复计算时，检查器也可能因为指令数量不足而拒绝程序。

## 编译器怎样检查堆分配

[类型检查阶段](../src/ir/contracts.rs)会追踪 `@noalloc` 函数的直接调用、回调和结构比较。[独立 LLVM 后端](../src/llvm/noalloc.rs)随后会从每个实际生成的入口出发，检查共享调用表、运行时辅助函数、失败分支和释放引用时调用的析构函数。遇到分配器、调整堆存储大小的操作或者无法确定目标的调用时，编译器会报告 `E601`，并且会列出调用路径。

[构建脚本](../build.rs)还会为每个随编译器提供的目标生成运行时的 LLVM IR。[运行时检查器](../runtime/noalloc.rs)会从文本匹配、字符计数和 UTF-8 校验三个入口追踪实际调用。如果其中任意一个入口可能调用未获验证的函数，运行时构建就会失败。这项检查依赖编译器的内建指令以及宿主提供的基本内存操作和终止函数遵守约定。用户自行替换的外部运行时不在验证范围内。

## 如何定位闭包分配和节点复用

我们接下来先让编译器生成[链表程序](../examples/lists.eidos)的内存报告，再关闭节点复用并且比较同一个函数的报告。

```powershell
& $compiler emit examples/lists.eidos --entry main --memory-report -o target/lists.ll 2> target/memory.txt
& $compiler emit examples/lists.eidos --entry main --memory-report --no-node-reuse -o target/lists-copy.ll 2> target/copy.txt
Select-String -Path target/memory.txt,target/copy.txt -Pattern 'bumpHead|reuse candidate|heap node'
```

[代码生成器](../src/llvm/memory.rs)会按构造器生成释放函数，并且会把函数地址保存在节点头部。当程序复用独占节点时，[分配函数](../src/llvm/rc.ll)会先调用旧的释放函数，再写入新构造器的释放函数。因为共享节点还可能被其他调用方读取，所以程序会保留原节点的头部，并且会另外分配新节点。只有物理类型相同的节点才会参与复用。

[报告生成器](../src/llvm/report.rs)会把每个函数实例的源码位置、基本块和寄存器写到标准错误流。行号和字节列号会从一开始计算。调用方也可以在 Rust 接口中把项目传给 `LlvmOptions.memory_sources`，随后读取 `LlvmUnit.memory_report`。

| 报告中的操作 | 编译器已经确定了什么 |
| --- | --- |
| `inline environment` | 数组循环会按值接收回调的捕获字段。LLVM 仍然可以选择寄存器或者栈上的存储空间。 |
| `fused loop` | [区间循环](../examples/ranges.eidos)将直接遍历整数区间。回调自身仍然可能分配存储，映射和筛选也会分配结果数组。 |
| `heap environment` | 程序会为闭包保存捕获值。报告还会列出捕获字段和调用表入口的数量。 |
| `stack context` | 并行调用会在调用方的栈上保存工作线程的回调和结果。回调本身仍然可能持有堆上环境。 |
| `retain` 和 `release` | 后端已经为这个值生成了引用复制或者释放操作。一个复合值可能包含多个引用。 |
| `reuse candidate` | 构造器会先检查原节点是否独占。共享节点仍然需要重新分配。 |
| `array update` | 数组操作会在输入共享时复制数据。即使数组独占，追加元素时也可能需要扩大存储空间。 |

因为报告记录了 LLVM 优化前的静态操作位置，所以报告行数无法表示程序执行时的分配次数。运行时辅助函数内部的操作也可能没有单独的源码位置。开发者可以结合[分配计数与反汇编实验](benchmarks.md)核对实际行为。[回归测试](../tests/debug.rs)已经检查了开启报告前后的 LLVM 输出以及目标文件缓存命中后的报告。

## 如何查询循环没有被向量化的原因

我们接下来会先编译[数组映射与求和示例](../tests/fixtures/vector_report.eidos)，再检查同一次编译生成的汇编。

```powershell
& $compiler emit tests/fixtures/vector_report.eidos --emit asm --vector-report -o target/loops.s
Select-String -Path target/loops.s -Pattern '^ed_adjust:|^ed_sum:' -Context 0,60
```

`--vector-report` 会把 [LLVM 的循环向量化诊断](https://llvm.org/docs/Vectorizers.html)写到标准错误流。报告会保留源码位置、优化阶段和分析结果，并且会合并内容完全相同的提示。因为同一处调用可能引入多个循环，所以开发者需要结合汇编来判断每条提示对应的操作。[引用计数运行时](../src/llvm/rc.ll)中的循环会保留运行时自身的文件名与行号。

在这次 Windows x86_64 测试中，LLVM 已经为第二行的映射循环选择了四个通道。至于第五行的浮点求和，LLVM 报告了无法证明改变运算顺序仍然安全。其他目标可能会采用不同的指令。报告只会列出优化器实际发出的提示。它无法替代对最终指令的核查。

`build`、`emit` 和 `run` 都已经支持这个选项。因为缓存中的目标文件没有保存优化器的诊断，所以请求报告时，编译器会跳过目标文件缓存。报告需要启用优化的 LLVM 后端，因此它不能与 `--scalar`、`--debug` 或 `--backend rust` 一起使用。

## 如何与 C 程序交换结构体

我们接下来会使用 Clang 编译 [C 代码](../examples/ffi/layout.c)，再把目标文件链接到 [Eidos 程序](../examples/ffi/layout.eidos)。C 函数将会调用 Eidos 导出的 `ed_transpose`，并且把交换字段后的结构体返回给 Eidos。程序将会打印 `(7, 42)`。

```powershell
clang -std=c11 -c examples/ffi/layout.c -o target/device.obj
& $compiler run examples/ffi/layout.eidos --link target/device.obj
& $compiler build examples/ffi/layout.eidos --emit lib -o target/layout.lib
```

`--emit obj` 和 `--emit lib` 会从类型已经确定的公开函数和要求验证 SIMD 的函数开始生成代码，并且编译它们依赖的实现。显式指定 `--entry` 时，编译器还会生成程序入口。[交叉编译教程](cross-linux.md)已经给出了独立链接的示例。如果目标没有操作系统，我们可以按照[宿主接口说明](freestanding.md)提供分配器和终止处理函数。调用方需要为最终程序提供外部符号。导出给 C 的函数需要使用 `@export` 和 `pub`，结构体需要使用 `@repr(C)`。普通的 `pub` 函数没有承诺 C 调用约定。对于没有 `main` 的源文件，`rust`、`llvm` 和 `asm` 也可以直接输出库代码。

## 应用程序怎样选择链接范围

开发者可以运行 `eidosc build app --standalone --entry-only`，让编译器从程序入口、显式导出和需要检查的 `@requireSimd` 函数开始确定依赖。开发者可以同时使用 `--entry NAME` 指定入口。默认构建仍会保留公开的非泛型函数。因为库的调用方可能来自其他项目，所以编译器只会对可执行程序接受 `--entry-only`。如果入口调用了图形接口，开发者仍然需要链接相应的库。

当多个模块引用同名的外部 C 函数时，LLVM 后端会按目标平台的调用约定、参数和返回值的 ABI 分类合并相容的声明。如果声明不相容，诊断会列出符号和两个源文件中的位置。重复定义和保留符号冲突仍然会被拒绝。

## 应用程序怎样引用原生回调

在 LLVM 后端中，开发者可以为同一模块内具有具体签名的 `@export` 函数声明私有地址函数。编译器会检查参数、返回值和效应，并且会引用导出的 C 包装函数。[窗口测试](../tests/fixtures/grafo_window.eidos)已经演示了窗口类的注册、消息处理和注销。

```eidos
@export pub step :: i32 -> i32 { (x) => x + 1 }
@callbackAddress(step)
address :: () ->{IO} Memory.FunctionAddress(i32 -> i32);
@utf16z("Example")
name :: () ->{IO} usize;
main :: () => unsafe { (Memory.functionValue(address()) != 0, name() != 0) };
```

地址声明不能引用捕获局部变量的闭包或泛型函数。`@utf8z` 和 `@utf16z` 会生成以零结尾的只读数据。调用者只能在 `unsafe` 中获取这些地址，并且不能写入或释放字符串。地址只会在所属模块保持加载期间有效。调用者应当先注销回调，等所有调用返回后再卸载模块。原始符号地址 `@linkAddress` 和静态存储 `@storage` 仍然需要 `--freestanding`。

Windows 上的 LLVM 程序会先在内存中格式化每次输出，再将完整的字节序列写入标准输出。运行时会在短写后继续写入剩余的字节。需要检测输出失败的调用者可以检查 `Console.writeBytes` 返回的布尔值。

## 怎样构建独立程序

在独立和裸机模式下，[LLVM 后端](../src/llvm/division.rs)会为浮点取余生成内部函数。因为目标平台上的 LLVM 可能会把取余指令转换为对 `fmod` 或 `fmodf` 的调用，所以内部函数会直接计算每个标量或向量元素的余数。[独立程序测试](../tests/standalone.rs)会将极小值、负零、无穷大和无效输入的结果与解释器进行比较，并且会检查可执行文件的导入项。

在这两种模式下，[融合乘加的实现](../src/llvm/fma.ll)会用 128 位整数保存单精度或双精度浮点数的精确乘积。它会对齐加数，并且会保留被移出部分是否非零的信息。它在完成加法后才会舍入一次，因此程序无需链接数学库的 `fma` 和 `fmaf`。[测试用例](../tests/fixtures/standalone_fma.eidos)已经覆盖了乘积溢出后与加数抵消的情况。

编译器会检查类型和权限，并且会根据目标架构选择指令。[平台模块](system.md)会封装系统调用、原生句柄和资源的生命周期。[Windows 图形示例](../examples/triangle/README.md)已经可以直接链接 Windows SDK 的导入库。[Linux 示例](../examples/freestanding/linux/process.eidos)会在独立模式下直接调用内核。

### 操作系统上的程序怎样独立链接

我们接下来会在 Windows x64 的开发环境中运行[同步示例](../examples/standalone.eidos)，再构建[异步数据报示例](../examples/async_datagram.eidos)。编译器会自动提供程序入口，因此应用程序只需要定义 `main`。同步示例会输出 `Ok(Ok(("ready", 1, true)))`。

```powershell
$compiler = Join-Path $sdk "bin/eidosc.exe"
& $compiler run examples/standalone.eidos --standalone
& $compiler build examples/async_datagram.eidos --standalone -o target/datagram.exe
llvm-readobj --coff-imports target/datagram.exe
```

| 模式 | 编译器会怎样提供运行时服务 |
| --- | --- |
| 默认模式 | 编译器会保留原有的宿主启动方式和运行库依赖。 |
| `--standalone` | LLVM 后端会将[独立运行时](../runtime/native)链接到可执行文件中。Windows 版本会使用 LLD 和 Windows SDK 的系统导入库。Linux 版本会使用 LLD 生成静态 ELF 文件。 |
| `--freestanding` | 编译器会将服务交给调用方提供，适合[裸机映像](freestanding.md)和自定义启动代码。 |

独立工具包已经包含了三个目标平台的运行时对象。编译器会按目标平台从清单中选择对应的文件。因为独立运行时已经提供了宿主服务，所以这个模式不能与 `@host`、`--freestanding` 或检测器运行库同时使用。调用方通过 `--link` 添加的外部代码仍然可能引入额外依赖。

我们接下来会使用工具包中的 AArch64 运行时对象，并且会检查程序是否依赖动态加载器。

```powershell
& $compiler build examples/standalone.eidos --standalone --target aarch64-unknown-linux-gnu -o target/standalone-arm64
llvm-readobj --needed-libs --program-headers target/standalone-arm64
```

### 如何启动裸机程序

我们接下来会使用 Clang 的汇编器和 LLD 生成 [AArch64 串口示例](../examples/freestanding/virt/main.eidos)的映像。启动代码会设置栈指针，随后 Eidos 会向串口写入 `Eidos` 和换行符。虚拟机等待中断时，我们可以按下 `Ctrl+C` 结束模拟。

```powershell
$board = "examples/freestanding/virt"
& $compiler emit "$board/main.eidos" --emit obj --target aarch64-none-elf -o target/boot.o
clang --target=aarch64-none-elf -c "$board/start.S" -o target/start.o
ld.lld --no-undefined -T "$board/virt.ld" target/start.o target/boot.o -o target/virt.elf
llvm-nm --undefined-only target/virt.elf
qemu-system-aarch64 -M virt -cpu cortex-a53 -display none -monitor none -serial stdio -nic none -kernel target/virt.elf
```

### 如何验证中断返回

[定时器测试](../tests/freestanding.rs)会分别构建两种架构的映像。我们设置了模拟器的路径后，测试还会启动对应的虚拟机。两个任务会在三次定时器中断中交替运行，并且会检查恢复后的寄存器和栈。

```powershell
$env:QEMU_SYSTEM_AARCH64 = (Get-Command qemu-system-aarch64).Source
$env:QEMU_SYSTEM_X86_64 = (Get-Command qemu-system-x86_64).Source
cargo test --locked --test freestanding
```

### 如何使用 Eidos 提供内存服务

[单线程分配器](../examples/freestanding/arena.eidos)已经通过 `@host` 提供了[动态数组示例](../examples/freestanding/managed.eidos)所需的内存服务。我们将会把两个目标文件链接到一起，再检查未解析的符号。这次链接只会验证依赖关系。程序要在裸机上启动，还需要[启动代码和内存布局](freestanding.md)。

```powershell
$target = "x86_64-unknown-none-elf"
$compiler = Join-Path $sdk "bin/eidosc.exe"
& $compiler emit examples/freestanding/managed.eidos --emit obj --target $target -o target/managed.o
& $compiler emit examples/freestanding/arena.eidos --emit obj --target $target -o target/arena.o
ld.lld --no-undefined -e ed_total target/managed.o target/arena.o -o target/managed.elf
llvm-nm --undefined-only target/managed.elf
```

## 从示例了解语言功能

| 示例 | 程序会演示哪些行为 |
| --- | --- |
| [匿名函数](../examples/consumers.eidos)和[多态字段](../examples/quantified_fields.eidos) | 程序会在协议方法、局部绑定和递归数据中使用相同的多态函数。 |
| [方法约束](../examples/constraints.eidos) | [协议教程](protocols.md)已经说明了编译器怎样检查局部别名、转发函数和动态封装所需的实例。 |
| [多态](../examples/polymorphism.eidos)和[动态分派](../examples/dynamic.eidos) | 程序会在不同类型上调用同一个多态参数，并且通过协议访问不同类型的值。 |
| [嵌套量化](../examples/nested_calls.eidos) | 程序会分两次传入参数，然后会分别读取整数和布尔值。两个数组折叠操作将会共用一个捕获数组的闭包。 |
| [文件的分块读取](../examples/chunks.eidos) | 程序会统计文件中的数据块数量和总字节数。[文件接口说明](files.md)已经给出了读取失败和到达文件末尾时的行为。 |
| [效果](../examples/effects.eidos)与[常量](../examples/constants.eidos) | 日志会显示分阶段应用的求值顺序。常量示例会在编译期间计算出 `144`。 |
| [可选值](../examples/options.eidos)与[结果](../examples/results.eidos) | 程序会演示缺失值的处理和提前返回的行为。 |
| [反射与同名声明](../examples/reflection.eidos) | 编译器会在用户已经定义了 `Constructor` 和 `FieldType` 时展开反射宏，并且会为 `Reading` 派生 `Functor`。 |
| [分阶段求值](../examples/staged.eidos) | 编译器和运行时程序将会分别调用 `scale`。程序将会先记录一次 `1`，再输出 `(42, 6)`。 |
| [管道和数组推导式](../examples/comprehensions.eidos) | 程序将会先求出循环的上限，再按顺序收集符合条件的数对。 |
| [构建器](../examples/builder.eidos)与[图](../examples/graph.eidos) | 程序会在局部构建数组，并且验证删除节点之后旧标识已经失效。 |
| [数组](../examples/arrays.eidos) | 程序会用二分查找确定重复值的范围，并且会在发现第一个负数时返回错误。 |
| [链表](../examples/lists.eidos) | 程序会比较共享和独占路径的结果，并且遍历一百万个节点。 |

## 如何在 Rust 项目中使用编译器

调用者可以通过 [CheckedProgram](../src/lib.rs) 复用一次分析的结果。我们可以把 `compile_llvm(Some("main"), None)` 返回的编译单元交给 [Build::write_llvm](../src/llvm/build.rs) 来生成文件。第一个参数会指定入口，生成库时可以传入 `None`。第二个参数会指定目标平台，省略目标时编译器将会采用本机配置。

```rust
let source = "add :: (x, y) => x + y; main :: () => add(40)(2);";
let program = eidosc::CheckedProgram::analyze(source)?;
assert_eq!(program.interpret("main")?.trim(), "42");
let unit = program.compile_llvm(Some("main"), None)?;
```

[解析器](../src/parse/mod.rs)和[宏展开器](../src/expand.rs)会产生供[检查器](../src/check/mod.rs)使用的语法树。[解释器](../src/eval/execute.rs)和[直接生成 LLVM IR 的后端](control-flow.md)会读取同一份已经验证的中间表示。为了兼容已有调用方，库中的 `compile` 和 `Build::write` 仍然会使用 [Rust 源码后端](../src/native/mod.rs)。[任务清单](../tasklist.md)已经列出了该实现与[获批设计](../design/native.md)之间的差距。

## 如何运行测试

我们将先把 `EIDOS_SYSROOT` 指向仓库，并且让 `EIDOS_RUNTIME_ROOT` 继续指向独立工具包。测试新功能时，`$compiler` 将指向本轮从源码重建的编译器。[维护回归](../scripts/bootstrap/test_maintenance.py)会直接调用这个编译器。

```powershell
$env:EIDOS_SYSROOT = (Get-Location).Path
& $compiler check compiler --offline --locked
python -B scripts/bootstrap/test_maintenance.py $compiler
python -B scripts/bootstrap/test_cli.py $compiler -v
python -B scripts/bootstrap/test_scaffold.py $compiler -v
python -B scripts/bootstrap/test_effects_14.py $compiler -v
python -B scripts/bootstrap/test_short_names.py $compiler -v
python -B scripts/bootstrap/measure_source.py --compiler $compiler
python -B scripts/bootstrap/test_fields.py $compiler --samples 3
```

[名称解析测试](../scripts/bootstrap/test_short_names.py)会同时检查解释器、LLVM 和 Rust 后端，并且会向语言服务器发送跳转、补全、引用和重命名请求。我们还会用 `python -B scripts/bootstrap/test_unit_statements.py $compiler -v` 核对[块中的分号](../design/language.md#块中的分号会怎样影响返回值)、错误传播、宏展开和编辑器诊断。如果工具包中的编译器无法识别选择性导入或者表达式语句，我们将会先按照[旧版工具包的升级说明](../design/bootstrap.md#旧版工具包怎样构建使用了选择性导入的编译器)构建过渡版本。

当我们传入 `--compiler` 时，[源码统计脚本](../scripts/bootstrap/measure_source.py)会调用解析器。脚本会把以小写名称为直接调用目标的普通调用计入 `named_calls`，其中带模块前缀的调用会被计入 `qualified_calls`。脚本会把前缀及其末尾的点号计入 `prefix_chars`，并且会把链式调用、导入声明和导入中的非空白字符分别计入 `method_calls`、`imports` 和 `import_chars`。这些数字会反映源码中的写法，无法直接说明运行时的性能。

如果我们从 1.1 的工具包开始重建，我们将会先获取下列提交，然后在新目录里依次构建各个过渡版本。如果工具包已经支持了选择性导入，我们就可以跳过第一个版本。如果我们从 1.2 开始重建，我们只需要保留文件元数据和 1.3.1 的两个过渡版本。如果我们使用了 1.3.1 的工具包，脚本将会自动构建支持新效应语法的过渡版本。

```powershell
git fetch origin 1202699ebec6ef2ac8c9812b7127cdd35280c350
git fetch origin 4a8c6d5ce03d7a07ac4b9c063aed4adb87da3330
git fetch origin 698ad4158c68c4a6cb0a4dde029f5a2a879d5cc5
python -B scripts/bootstrap/selfhost.py --sdk --bridge 519a71cb779ad5087c3aeb1062c3b07c3d7b9555 --bridge 1202699ebec6ef2ac8c9812b7127cdd35280c350 --bridge 4a8c6d5ce03d7a07ac4b9c063aed4adb87da3330 --bridge 698ad4158c68c4a6cb0a4dde029f5a2a879d5cc5 $sdk $out
```

### 我们怎样复测已弃用的 Rust 实现

完整测试会调用 `rustc`、Clang 和 `llvm-as`。如果 Clang 不在搜索路径中，测试人员可以将 `CLANG` 环境变量设置为可执行文件的路径。因为两个后端的运行时代码都不属于编译器的 Rust 模块，所以我们会单独检查它们的格式。

```powershell
cargo fmt --all --check
rustfmt --edition 2024 --check src/native/runtime.rs src/native/registration.rs runtime/format.rs
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

[所有权测试](../tests/generated/ownership.rs)会为每个种子生成 64 组链表。测试程序会重新排列、复制或丢弃前八个节点中的数组，并且会保留从不同位置开始的后缀。独立的数组模型会计算修改结果和原后缀。测试会在开启和关闭节点复用时分别核对解释器和两种特化预算的原生结果，并且会核对 Rust 后端的结果。

[随机测试](../tests/generated.rs)每次会对示例程序执行 512 次变异。对于通过类型检查的源码，[变异测试](../tests/generated/mutation.rs)会检查格式化的幂等性，并且会调用 `llvm-as` 验证生成的 LLVM IR。我们可以通过环境变量 `LLVM_AS` 指定工具路径。测试会交替使用 0、1 和 4096 三种特化预算。编译器无法生成代码时，测试会保留失败阶段和诊断编号，并且会先按行再按 Unicode 字符缩减触发错误的输入。

测试还会生成 32 个有类型的表达式，覆盖整数运算、递归数据类型、高阶多态、结构比较和惰性分支。[表达式生成器](../tests/generated/typed.rs)还会生成包含多态数据、嵌套量化、局部闭包和提前返回的调用，并且会独立计算期望值和效果顺序。解释器、两种特化预算下的 LLVM 后端和 Rust 源码后端都会分别与期望值比较。测试失败时，[缩减器](../tests/generated/reduce.rs)会先移除无关的测试函数，再用子表达式或绝对值更小的整数替换表达式树中的节点。缩减器每次都会重新计算结果和效果顺序，并且只会保留能复现相同失败阶段的修改。我们可以在 PowerShell 中使用下面的命令复现指定的一组输入。

```powershell
$env:EIDOS_TEST_SEED = "20261215"
cargo test --locked --test generated
Remove-Item Env:EIDOS_TEST_SEED
```

## 程序入口如何确定类型

如果入口函数直接返回 `Process.status(17)`，程序将会在释放作用域内的资源后向操作系统返回退出码 `17`，并且会保留程序主动写出的内容。这个接口会接受一个 `u8`。普通整数的返回行为没有改变，例如 `main :: () => 17;` 仍然会打印 `17` 并且返回退出码 `0`。调用方还可以使用 [`CheckedProgram::interpret_with_status`](../src/lib.rs) 在 Rust 进程内同时取得解释器的输出和退出码。

编译器会先保留函数签名中可以推广的变量。因为可执行程序的入口没有调用者提供类型实参，所以[入口检查器](../src/kind.rs)会为剩余的无约束值类型选用 `()`，并且会将未指定的效果行尾设为空行。局部表达式中无法再获得类型信息的单态变量也会使用这个规则。例如 `@typeName(None)` 在没有其他上下文时将会返回 `"Option(())"`。如果编译器仍然需要选择具体的协议实例，入口检查器将会报告 `E303`。

[局部类型推断器](../src/check/local.rs)会一起检查同一个解构模式引入的名字。对于已经证明具有空效果行的右侧表达式，检查器会推广没有被外层环境或数值字面量限定的变量。函数和数据都已经支持这种推广。如果所有使用位置都要求同一个具体类型，编译器会直接采用这个类型。程序员可以在[局部值示例](control-flow.md#编译器怎样传递多态数据)中查看不同类型的使用方式。

## 泛型函数如何比较值

[类型检查器](../src/world/comparison.rs)已经可以从比较表达式推断约束。显式签名需要列出相应的约束。因为两个向量的逐通道比较会返回掩码，所以返回布尔值的通用比较函数不能直接接收向量。

```text
same :: a -> a -> bool where Equatable(a) { (x,y) => x == y }
before :: a -> a -> bool where Ordered(a) { (x,y) => x < y || same(x,y) }
equalArrays :: Array(a) -> Array(a) -> bool where StructuralEq(a) { (xs,ys) => same(xs,ys) }
```

数值、文本和布尔值已经支持 `Ordered`。这个约束也会满足 `Equatable` 的要求。数组、元组和代数数据类型的相等比较会检查当前值中实际存在的字段。字段类型需要满足 `StructuralEq`。当字段本身是向量时，只有所有通道都相等，字段比较才会返回真。

至于相互调用的函数，[递归组的推断器](../src/check/groups.rs)会先检查整个递归组，再统一确定数值字面量的类型，并且检查每个函数公开的约束。这样一来，调用者从任何一个函数进入递归组时，检查器都会核对组内用到的约束。


## 多个回调怎样共享效果行

在 1.4.0 中，`eidosc infer` 会按名称排序并显示[效应成员](api.md#开发者怎样阅读输入输出接口的签名)。语言服务器会在效应行的 `IO.` 后面提供补全。如果函数超过了允许的效应，`E304` 会指出引入效应的调用。支持相关位置的编辑器还会显示声明和回调。如果函数体把任意行变量限制成了固定效应，`E303` 会提示作者检查泛型签名。因为编译器需要配套的内建表和标准库，所以更换版本时，我们需要同时更新 `EIDOS_SYSROOT` 和 `EIDOS_RUNTIME_ROOT`，并且重新启动语言服务器。

[调用检查器](../compiler/src/application.eidos)会先收集同一次应用中各个回调的效果，再确定签名中共享的效果行。下面的程序会把 `inc` 和 `trace` 按照不同的顺序传给 `combine`。

```text
combine :: (i32 ->{e} i32) -> (i32 ->{e} i32) -> i32 ->{e} i32 {
    (f,g,x) => f(g(x))
}
inc :: (x) => x + 1;
main :: () {
    first := combine(inc);
    second := combine(trace);
    _ := trace(0);
    (first(trace,1),second(inc,2))
}
```

因为创建 `first` 和 `second` 时还没有提供全部实参，所以这两个操作都不会执行 `combine` 的函数体。程序会先记录 `0`。随后，第一次完整调用会记录 `1`，第二次完整调用会记录 `3`，最后程序会返回 `(2, 3)`。两次调用都会产生 `IO.ConsoleWrite` 效应。

说到返回函数的模式分支，[类型检查器](../compiler/src/join.eidos)会保留所有分支可能产生的效果。如果返回的函数还会接收一个回调，那么该回调必须能被每个分支接受。例如，一个分支要求纯回调，另一个分支允许回调执行 `IO`，所以调用者只能传入纯回调。数组元素和 `orelse` 两侧的函数值也会按照这条规则确定共同的函数类型。

至于嵌套的 `forall`，[特化测试](../tests/specialization.rs)已经覆盖了内外层量化参数同名的情况。当部分应用的结果被用于不同类型时，[原生后端](../src/llvm/partial.rs)会在对应的应用步骤建立调用表。因为剩余参数尚未提供，所以程序会保留已经求值的实参，并且会等到最后一个参数到达后再执行函数体。
