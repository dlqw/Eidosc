# 如何使用 eidosc

独立工具包已经包含了[自举编译器](../compiler/src/main.eidos)。我们可以运行 `eidosc --version` 确认当前使用的版本。如果我们要运行标有 1.11.0 的示例，就需要从当前仓库的源码[构建开发版编译器](#我们怎样用-eidos-重建编译器)。如果程序需要生成 Rust 源码，开发者仍然可以使用 `--emit rust`。

## 我们怎样使用独立工具包

我们先从 [Eidos 1.10.0 发布页](https://github.com/dlqw/Eidosc/releases/tag/eidosc-v1.10.0)下载适用于 Windows x64、Linux x64 或 Linux ARM64 的工具包，然后将它解压到一个新目录中。

如果我们使用 Windows，就可以在解压目录中打开 PowerShell 并运行 `& .\Enable-Eidos.ps1`。这个脚本会为当前会话选择工具包，并且会运行 `eidosc doctor`。如果 PowerShell 仍然调用了旧的启动脚本，我们可以用 `Get-Command eidosc -All` 检查命令的查找顺序。第一项应当指向当前工具包中的 `bin\eidosc.exe`。

如果我们使用 Linux，就会在解压目录中运行下面的命令。我们启用了工具包后，就可以在当前终端中切换到项目目录，再运行 `eidosc help` 或 `eidosc learn`。即使我们还没有安装 LLVM，解释器也能运行这些练习。

```sh
export EIDOS_SYSROOT="$PWD" EIDOS_RUNTIME_ROOT="$PWD"
export PATH="$PWD/bin:$PATH"
eidosc doctor
```

我们可以在解压后的工具包根目录中运行下面的命令。编译器会先检查工具包中的编译器源码，再使用清单中的本机运行时对象构建应用程序。当程序没有通过 `--link` 添加外部文件，并且没有启用检测器时，LLVM 后端会默认使用独立运行时。我们也可以用 `--standalone` 显式选择这个模式。我们可以把[示例源码](../examples/readings.eidos)放在工具包外面，并且将命令中的路径换成它的实际位置。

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

我们可以运行 `eidosc doctor --check-native` 来检查普通的编译和链接环境。工具包通过检查后，编译器会显示 `OPT`、`LLC` 和链接器的配置，然后在临时目录中编译并链接一个内置的小程序。编译器会跳过构建缓存，并且会在检查后清理临时文件。这个过程不会加载当前项目，也不会运行生成的程序。

这项检查不会验证调试信息。我们在 Linux 上使用 `--debug` 或 `-g` 时，可以选用 LLVM 19.1 或 20.1。即使普通构建已经成功，LLVM 18.1 的 `opt` 仍会在 `#dbg_value` 处报告 `expected instruction opcode`。如果系统中安装了多个版本，我们可以把 `OPT` 和 `LLC` 分别指向同一版本的 `opt` 和 `llc`。如果我们正在使用 1.10.0，编译器就会拒绝同时启用 `--debug` 和 `--incremental`。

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

检查成功时，编译器会返回退出码 0，并且会列出警告。检查失败时，编译器会返回退出码 1，并且可以一次报告多处相互独立的错误。如果一项声明有误，编译器可能无法继续检查依赖它的代码。因此，我们修复了这些错误后还需要再次检查。`--json` 不能与 `--timings` 或 `--incremental` 同时使用。

#### 我们怎样查看和应用修复建议

```sh
eidosc check . --offline --json
eidosc check . --offline --fix --json
```

第一条命令会保留源码原样。如果编译器可以给出修复建议，诊断中就会包含 `fix`。其中的 `title` 会说明修改内容，`replacement` 会给出替换文本，`automatic` 会说明编译器是否可以自动修改。编辑器需要用 `fix` 内的 `startByte` 和 `endByte` 确定替换范围。这个范围会包含起点并且排除终点。诊断本身可能指向下一个词，所以两处范围可能不同。

第二条命令会修改项目的源文件。编译器只会补上缺失的分号，或者在文件末尾补上缺失的右括号。编译器会先确认整个文件已经能够解析，再写入修改并重新检查项目。如果编译器修改了文件，报告就会在 `fixedFiles` 中列出这些文件。如果程序仍有类型错误，命令仍会返回退出码 1。对于 IO 效应名称的拼写等其他问题，开发者需要先审阅建议，再决定是否采用。我们还可以在 VS Code 的诊断位置选择快速修复，或者对当前文档运行 **Fix All Safe Syntax Errors**。

#### 我们怎样简化模式和字段操作

使用 1.11.0 开发版时，我们可以先用 `--check` 查看当前项目中哪些文件可以简化，再用 `--write` 写入修改。我们也可以把 `.` 换成单个 `.eidos` 文件的路径。

```sh
eidosc simplify . --check
eidosc simplify . --write
```

第一条命令会列出可以简化的文件，并且会保留源码原样。如果编译器发现了可以简化的写法，命令就会返回退出码 1。如果检查通过并且没有需要修改的文件，命令就会返回退出码 0。

第二条命令会检查修改前后的程序。如果检查失败或者编译器推断出的函数签名发生了变化，编译器就不会写入修改。检查通过后，编译器只会更新当前项目的源码，并且会保留依赖包的源码原样。

| 原来的写法 | 编译器简化后的写法 |
| --- | --- |
| `third :: (_, _, item) => item;` | `third :: (2.., item) => item;` |
| `Track { title = title, plays = 0 }` | `Track { title, plays = 0 }` |
| `map(t => t.title, tracks)` | `map(.title, tracks)` |
| `p with { track = p.track with { plays = p.track.plays + 1 } }` | `p with { track.plays += 1 }` |
| `(Row(id, name)) => (id, Row(id, name))` | `(Row(id, name) as whole) => (id, whole)` |
| `match (row) { (Row(_, _)) => true, (_) => false }` | `row is Row(2..)` |
| `Array.filterMap(match { (Row(id, _)) => Some(id), (_) => None }, rows)` | `@collect{ case Row(id, _) <- rows; id }` |
| `x => digits(1, x, 3)` | `digits(1, _, 3)` |
| `p with { x = 4 } with { y = 5 }` | `p with { x = 4, y = 5 }` |

编译器会跳过宏参数和可能丢失注释的改写。因为两次调用 `read()` 可能会得到不同的结果，所以编译器会保留 `read() with { plays = read().plays + 1 }` 中的两次调用。

编译器会检查原有绑定和求值顺序。对于 `as`，工具只会改写当前模块中按原参数重建的非泛型构造器。对于连续更新，工具只会合并互不重叠的顶层字段。例如，如果后一次更新需要读取前一次更新的结果，开发者就需要保留两次更新。命令行工具会检查集合函数的来源，因此编辑器只分析单个文档时可能会少显示一些建议。

如果我们只想修改一处代码，就可以在支持 Eidos 语言服务器的编辑器中选中这段代码，然后查看重构建议。编辑器会根据当前文档提供建议。应用建议后，我们可以运行 `eidosc check .` 检查整个项目。

## 我们怎样用 Eidos 重建编译器

我们可以在仓库根目录使用 Python 3.11 或更高版本运行[原生构建脚本](../scripts/bootstrap/native_stages.py)。我们将先选择适用于本机的 Eidos 1.7、1.8、1.9 或 1.10 工具包。在 Windows x64 上，我们将把 `$sdk` 设为工具包的目录，把 `$out` 设为尚不存在的输出目录。系统需要能从搜索路径中找到 LLVM 的 `opt`、`llc` 和 `lld-link`，并且要能通过 `LIB` 找到 Windows SDK 的导入库。

```powershell
$seed = Join-Path $sdk "bin/eidosc.exe"
python -B scripts/bootstrap/native_stages.py $seed win64 $out
& "$out/stage3/eidosc.exe" --version
```

在 Linux 上，我们将使用 `bin/eidosc`，并且会按照本机架构把 `win64` 换成 `linux-x64` 或 `linux-arm64`。系统还需要提供 `ld.lld`。如果旧版本需要过渡编译器，脚本就会先在临时目录中生成它。脚本会在每轮构建时重新生成运行时对象，然后核对第二轮和第三轮的产物，再检查编译器项目。Linux 上生成的编译器位于 `stage3/eidosc`。

构建成功后，我们会在仓库根目录把 `$out` 设为输出目录的绝对路径，然后在当前终端中启用开发版。脚本已经把本机的运行时对象和清单写入了输出目录下的 `runtime` 目录。接下来，我们将用 `eidosc --version` 确认版本为 1.11.0，再用 `doctor` 检查运行时的路径。

```powershell
$compiler = Join-Path $out "stage3/eidosc.exe"
$env:EIDOS_SYSROOT = $PWD.Path
$env:EIDOS_RUNTIME_ROOT = Join-Path $out "runtime"
$env:PATH = "$out\stage3;$env:PATH"
eidosc --version
eidosc doctor
```

```sh
export EIDOS_SYSROOT="$PWD" EIDOS_RUNTIME_ROOT="$out/runtime"
export PATH="$out/stage3:$PATH"
eidosc --version
eidosc doctor
```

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

运行入口会接收一个 `()` 参数。默认入口是 `main`。如果返回值的类型是 `()`，程序只会输出计算过程中产生的日志。否则启动代码还会按调试格式打印返回值。前端会在诊断中给出文件名、行列号和错误编号。例如，`E102` 表示分支没有覆盖所有输入，`E304` 表示效果不匹配。我们已经在诊断测试中保存了对应的反例。

## 怎样逐步显示宏的展开结果

我们可以先运行 `eidosc expand examples/pattern_bindings.eidos --entry main --step`。编译器会依次显示展开 `main` 时遇到的宏调用和最终的函数定义。如果目标是模块成员，我们就需要写出完整的限定名。省略 `--entry` 但保留 `--step` 时，编译器只会显示项目中的展开步骤。如果我们直接运行 `expand`，编译器仍然会显示通过检查的完整程序。

我们加上 `--json` 后，[报告程序](../compiler/src/expansion_report.eidos)会返回 `ok`、`entry`、`expanded`、`steps` 和 `diagnostics`。每个步骤都会记录所属声明、宏名、调用位置、定义位置和嵌套宏展开前的结果。源码范围会使用 UTF-8 字节偏移量，并且会包含起点、排除终点。如果编译器无法确定具体的模板，它就会在能够找到宏声明时标出该声明。类型检查失败后，编译器会返回退出码 `1`，并且会保留已经完成的步骤。诊断信息还会指出引入错误的宏模板。

增量检查时，如果输入、作用域中的名称和宏读取的依赖都没有变化，编译器就可以复用宏展开结果。辅助函数、被反射的类型或文本资源发生变化时，编译器可能需要重新展开相关的宏。使用磁盘缓存时，如果编译器进入了展开阶段，`--cache-stats` 就可以通过 `reusedExpansions` 和 `executedExpansions` 分别报告复用和重新执行的次数。如果编译器直接复用了整个检查结果，就不需要再次展开宏。我们还可以用 `--explain-cache` 调查没有复用的原因。

## 如何检查执行能力和重复检查的开销

我们可以先用 `--help` 核对命令接受的参数，再用 `--capabilities` 查看编译器已经识别的宿主服务及其执行限制。`check --no-cache` 会执行完整的检查，并且不会读写磁盘缓存。`check` 默认会在成功时保持静默。[构建命令](../compiler/src/build.eidos)会从同一组选项定义生成帮助文本并检查参数。

[解释器](../compiler/src/runtime.eidos)在执行入口函数之前，会沿直接调用和无条件跳转检查裸机操作和外部函数。因此，即使程序先写文件再通过辅助函数执行裸机指令，解释器也会在写入前报告错误。至于条件分支和间接调用，[执行器](../compiler/src/machine.eidos)会在程序实际选中操作时检查权限。编译期求值仍然会拒绝带有外部效果的调用。

```sh
eidosc --capabilities
eidosc check examples/readings.eidos --offline --timings
eidosc check examples/readings.eidos --offline --incremental --timings
eidosc ir examples/readings.eidos --explain-ownership
eidosc ir examples/readings.eidos --explain-ownership --no-node-reuse
```

单次检查会把各阶段的纳秒数和输入数量写到标准错误。`project` 会统计项目文件，`parse` 和 `library` 会分别统计用户声明和标准库声明。`resolve` 会统计两组声明，`expand` 会统计用户声明，`solve` 与 `ir` 会统计函数定义。`ir` 还包含了[完整检查](../design/language.md#编译器会在哪个阶段检查每项约束)中的分配和尾调用分析。

我们可以在同一个项目目录中连续运行以下两条命令。每条命令都会启动一个新的编译器进程。

```sh
eidosc check . --offline --cache-stats
eidosc check . --offline --cache-stats
```

如果输入没有变化，第二个进程就可以报告 `unchanged`。开发者修改声明后，编译器会检查哪些函数实际使用了这个声明。只要调用方依赖的类型、约束和调用关系仍然适用，编译器就可以复用这些函数的检查结果。更改类型别名、数据布局或协议实例时，编译器会重新检查受影响的声明。需要从调用方推断字段类型等情况仍然可能触发完整检查。检查失败时，编译器会保留上次成功的结果。

我们可以给 `check`、`build` 或 `run` 加上 `--explain-cache`。编译器会在标准错误流中说明本次复用了哪些结果，或者指出哪些声明和依赖项已经发生了变化。因为系统工具、编译选项和缓存文件也会影响复用，所以部分原因只会涉及构建配置或整个项目。

局部修改后，如果编译器可以沿用已有的依赖关系，`--cache-stats` 就会用 `reusedDependencyModules` 显示复用了依赖分析结果的源文件数。编译器仍然会检查受影响的函数，所以这个数字和 `reusedFunctions` 的含义不同。

编译器会在当前用户的缓存目录中保存结果。开发者可以用 `--cache-dir DIR` 选择可信目录，也可以用 `--no-cache` 停用磁盘缓存。编译器会把 `--cache-stats` 的统计结果写入标准错误流，因此 `--json` 的标准输出仍然只包含诊断报告。单独使用 `--timings` 时，编译器会按阶段统计完整检查的时间。开发者同时使用 `--cache-stats` 时，编译器会报告包含缓存读写的总时间。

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
| `partial` | 编译器已经复用了部分函数的检查结果，并且重新检查了受影响的代码。 |
| `error` | 本次检查已经失败了，编译器会保留上一次成功的快照。 |

在 `--incremental` 会话中，编译器还会在内存中复用解析结果和中间表示。即使开发者使用了 `--no-cache`，同一进程仍然可以复用这些结果。构建命令会使用单独的目标文件缓存。

开发者还可以给 `type`、`interpret` 和 `expand` 加上 `--timings`。编译器会把命令的总耗时写入标准错误流，并且会使用纳秒作为单位。对于 `interpret`，`prepare` 会记录加载和检查程序的耗时，并且 `execute` 会记录执行程序和格式化结果的耗时。[测试命令](projects.md)还会分别报告各个测试的耗时。

程序统计行数、字段数或字素簇数量时，如果编译器已经省去了中间数组，`--memory-report` 就会显示 `fused count`。如果 `fused loop` 后面标有 `one text at a time`，归约函数就会逐段接收文本，并且可以把当前文本保存在返回值中。如果报告中出现了 `byte lengths only`，原生程序就会直接使用每段文本的字节数，并且会省去构造各段文本的开销。

当程序还会在其他地方使用分段数组时，编译器仍然可以保留该数组。开发者可以在[文本操作](text.md)中查看分段规则。

[原生后端](../compiler/src/memory_report.eidos)在启用 `--memory-report` 后会列出源文件、行列、基本块和寄存器。我们可以先运行下面的命令，再比较两份报告。报告会说明被调用的函数是否只借用参数，以及数组的所有后续路径是否都会在读取前覆盖同一下标。如果数组在执行时仍有其他所有者，程序就可能需要复制元素。报告只描述静态判断，实际分配次数仍需由运行时测量。

```sh
eidosc build examples/readings.eidos --offline --no-cache --emit llvm --memory-report -o shared.ll
eidosc build examples/updates.eidos --offline --no-cache --emit llvm --memory-report -o updates.ll
```

## 我们怎样测量大型值的复制和主线程的栈用量

使用 1.11.0 开发版时，我们可以先把[大型记录示例](#我们怎样查看大型记录的传递和更新)保存为 `style.eidos`，再运行下面的命令。编译器默认会关闭运行时测量。启用 `--runtime-metrics` 后，程序会在正常退出时向标准错误流写入两行统计，标准输出仍会显示 `(10, 15)`。

```sh
eidosc run style.eidos --offline --runtime-metrics
```

第一行的 `kind=dynamic` 会汇总所有线程在运行时执行的复制操作。示例中的 `recordUpdates=2` 表示程序执行了两次记录更新。因为第二次更新可以复用输入的存储空间，所以报告会显示 `recordCopies=1` 和 `recordBytes=32`。如果我们把最后的表达式改为 `(original.x, first.x, last.x)`，程序就需要保留 `first` 的原值，因此会复制两次，共计 64 字节。

`totalCopies` 和 `totalBytes` 只会统计编译器在 LLVM 中间表示中标记的大型值复制操作，包括记录快照、共享堆对象的复制、字段复制、返回值复制和写入数组快照时复制的连续区间。一次数组追加可能会复制多个区间，`arraySpanCopies` 会分别计数。报告不会统计引用计数操作、数组扩容或处理器实际执行的搬移指令。

程序还会用 `zeroFills` 和 `zeroBytes` 分别报告已标记的清零操作次数和字节数。清零操作不会计入 `totalCopies` 和 `totalBytes`。

第二行的 `kind=sampled` 会报告主线程的采样次数 `samples` 和观测到的最大栈用量 `sampledPeakBytes`。程序会以 `eidos_main` 中的栈指针为基准，在进入 Eidos 函数的首个基本块时采样。循环可能会多次进入该基本块。因为采样会改变栈布局，并且可能遗漏两次采样之间的峰值，所以该数值不能用作线程栈容量的上限。

`build` 和 `run` 只会在整程序构建 LLVM 可执行文件时接受 `--runtime-metrics`。开发者可以同时使用 `--memory-report` 查看编译阶段的静态判断。编译器会拒绝同时使用 `--incremental` 或 `--adaptive`，并且 `run` 还会拒绝同时使用 `--performance-json`。

开发者可以运行 `eidosc run style.eidos --offline --runtime-copy-sites` 定位开销。程序会在汇总后分别输出 `runtime copy-site` 和 `runtime zero-site` 记录。`copies` 和 `fills` 会分别给出复制和清零的执行次数。开发者可以按 `bytes` 找到累计字节数最大的操作，再根据 `function`、`file`、`line` 和 `column` 定位源码。因为报告会包含文件路径并且计数会增加运行开销，所以开发者可以在排查问题时单独启用这个选项。

开发者还可以运行 `eidosc build style.eidos --offline --function-report` 查看目标文件中的引用。`object memory relocations` 会分别列出应用的目标文件中引用 `memcpy`、`memmove` 和 `memset` 的重定位项数量。这个统计不会包含已经内联的操作，也无法反映运行时的执行次数。如果报告显示 `unavailable`，开发者可以将环境变量 `LLVM_OBJDUMP` 设为可用的 `llvm-objdump` 路径后重试。

## 编辑器和构建工具怎样共用编译器进程

我们可以在可信的工作目录中启动 `eidosc serve`。客户端随后就能使用同一份项目检查结果来检查源码、运行测试和构建程序。服务会依次读取标准输入中的请求。每一行都需要包含一条带 `id` 的 JSON-RPC 2.0 请求。客户端需要使用 UTF-8 编码，每行在结尾的 LF 之前最多可以包含 1 MiB 的数据。服务会将每条响应单独写入标准输出的一行。客户端还需要单独读取标准错误流，以便接收构建工具的消息、耗时和缓存报告。

我们可以先运行 `eidosc new demo --with-tests`，再在同一目录启动服务，然后向标准输入发送下面五行内容。

```jsonl
{"jsonrpc":"2.0","id":1,"method":"eidos/check","params":{"path":"demo","args":["--offline"]}}
{"jsonrpc":"2.0","id":2,"method":"eidos/test","params":{"path":"demo","args":["--offline","--changed"]}}
{"jsonrpc":"2.0","id":3,"method":"eidos/build","params":{"path":"demo","output":"demo.exe","args":["--offline","--standalone","--incremental"]}}
{"jsonrpc":"2.0","id":4,"method":"eidos/clear"}
{"jsonrpc":"2.0","id":5,"method":"shutdown"}
```

| 方法 | 服务会返回的结果 |
| --- | --- |
| `eidos/check` | 服务会检查当前源码，并且会通过 `status` 和 `diagnostics` 返回状态与诊断。 |
| `eidos/test` | 服务会在 `report` 中列出测试或返回运行结果。客户端可以用 `--changed` 跳过之前已经通过并且依赖没有变化的纯测试。 |
| `eidos/build` | 客户端需要提供 `output`。服务会在构建成功后返回原生产物的路径。 |
| `eidos/clear` | 服务会清除内存中的项目快照并且返回 `null`。磁盘上的文件会保持原样。 |
| `shutdown` | 服务会返回 `null` 并退出。客户端也可以关闭标准输入来结束服务。 |

客户端可以用 `path` 指定目录、项目清单或源文件，并且需要把每个选项和参数作为独立字符串放入 `args`。服务会以启动目录为基准解析相对路径。测试客户端还可以用 `cwd` 指明所需的工作目录。如果这个目录与启动目录不同，并且选中的测试带有效应，服务就可能在执行测试前将 `requiresProcess` 设为 `true`。此时，客户端可以在指定目录单独运行 `eidosc test`。如果连接意外中断，客户端就无法据此判断测试是否已经执行了。

如果我们需要在修改后继续调试，就可以把 `--debug` 加入上例的 `eidos/build` 请求参数 `args` 中。即使上次生成的程序仍在磁盘上，本次类型检查也可能失败。因此，客户端只有在 `result.status` 为零时才应启动 `result.output` 指向的程序。

如果请求格式有误，服务会返回 JSON-RPC 的 `error`。如果程序有误，服务就会在 `result` 中返回非零的 `status`。即使客户端请求了测试或构建，`cache` 和 `reusedFunctions` 也只会描述项目检查的复用情况。`reusedExpansions` 和 `executedExpansions` 会分别统计本次检查复用和重新执行的宏展开次数。如果项目没有变化，这两个数字都可能为零。服务可以计时时，`elapsedNanos` 会给出请求耗时。

可信的编辑器可以在初始化语言服务器时把 `initializationOptions.compilerService` 设为 `true`，再检查 `capabilities.experimental.eidosCompilerService` 是否已经启用。编辑器通过语言服务器调用上述四个 `eidos/*` 方法时，仍需按照 LSP 的方式传输消息。检查和测试发现可以使用尚未保存的缓冲区。构建程序和执行测试前，我们需要先保存已经修改的项目源码。

## 怎样加快同一项目的重复构建

开发者可以在仓库根目录连续运行两次 `eidosc build examples/inventory --offline --cache-stats`。编译器默认会把项目的目标文件保存在 `target/eidos-cache` 中。开发者编译单个文件时，可以用 `--cache-dir DIR` 指定可信目录。开发者也可以用 `--no-cache` 执行完整构建。

构建成功后，编译器可以在当前用户的缓存目录中保存一份摘要。如果源码、资源、工具包、目标平台、代码生成选项和 LLVM 工具都没有变化，编译器就可以直接校验并复用目标文件。生成可执行文件时，编译器仍然会使用本次指定的运行时和链接输入重新链接。如果摘要缺失或损坏，编译器会按正常流程编译。

`LLVM cache hit` 表示编译器已经复用了目标文件。即使编译器重新生成了 LLVM 代码，只要生成的内容相同，目标文件缓存也可能命中。当程序有警告或需要验证 SIMD 指令时，编译器仍然会执行相应的检查。开发者要求生成调试信息、启用检测工具或输出分析报告时，编译器也会重新处理源码。

## 怎样在局部编辑后复用模块

开发者反复修改多模块项目时，可以在 `build` 或 `run` 命令中加上 `--incremental`。这两条命令每次都会执行一次构建。开发者需要安装与 `opt` 和 `llc` 配套的 `llvm-extract`，并且可以用环境变量 `LLVM_EXTRACT` 指定它的路径。

```sh
eidosc build examples/inventory --offline --incremental --cache-stats --timings
eidosc run examples/inventory --offline --incremental --cache-stats
```

开发者在使用 `build`、`run` 或 `emit` 进行原生构建时，可以加上 `--timings`。编译器会把各个阶段的耗时写入标准错误流，单位为纳秒。例如，`build solve 12000000 ns` 表示类型检查用了 12 毫秒。`total` 会统计整个构建过程的耗时。使用 `run` 时，编译器会在启动程序之前结束计时。编译器命中目标文件缓存后，可能会跳过部分阶段。

当构建复用了原生代码时，`nativeReuse` 会包含 `nativeOptimize`、`nativePlan` 和 `nativeReplay` 的时间。`verify` 也会包含本次执行的指纹计算、目标文件检查、代码输出和 LLVM 校验。因为这些计时会嵌套，所以我们可以直接查看 `total` 来了解总耗时。

我们可以通过 `nativeClosures` 查看回调特化阶段的耗时。如果函数、引用的回调和相关声明都没有变化，编译器就可以在下次增量构建时复用分析结果，即使上次编译的进程已经退出。我们可以用 `eidosc ir . --optimized` 查看哪些调用已经变成了直接调用。

开发者修改源码后，编译器会检查当前的声明。对于没有变化的函数，编译器可以复用类型信息。对于相互递归的函数，编译器会将它们作为一组处理。如果推断出的接口、宏展开结果或类型布局发生了变化，编译器可能会扩大检查范围。编译器会在使用之前验证从缓存中读回的中间表示。因为错误诊断依赖源码位置，所以即使开发者只修改了空格，编译器也可能会重新生成这个文件的中间表示。

如果特化后的函数和调用约定仍然兼容，编译器还可以复用已经生成的 LLVM 代码。如果缓存缺失或损坏，编译器会重新执行受影响的工作。开发者可以用 `--no-cache` 停用这些磁盘缓存，同时保留分模块构建的方式。

开发者使用 `--cache-stats` 时，编译器可能会报告下表中的统计字段。如果编译器跳过了某个阶段，或者相应的缓存不可用，输出中就可能没有对应的字段。

| 统计字段 | 字段的含义 |
| --- | --- |
| `irModules` | 编译器按源文件统计了含有函数体的模块，其中包括用到的标准库文件。 |
| `reusedIrModules` | 编译器已经从缓存中恢复并验证了这些模块的中间表示。 |
| `reusedIrChecks` | 编译器已经为这些模块复用了上一次的验证结果。只有声明、类型和缓存内容都符合上次验证的条件时，编译器才会跳过重复的检查。 |
| `loweredIrModules` | 编译器已经为这些模块重新生成了中间表示。 |
| `typeFunctions`、`reusedTypeFunctions`、`inferredTypeFunctions` | 这三个字段会分别显示有多少个函数参与了类型缓存、复用了类型信息和重新执行了类型推断。 |
| `saturationCandidates`、`reusedSaturations` | 这两个字段会分别显示编译器为多少个函数分析了调用改写的条件，以及其中有多少个函数复用了已有的分析结果。 |
| `closureCandidates`、`reusedClosures` | 编译器会分别报告参与回调特化分析的函数数量，以及其中复用了上次分析结果的函数数量。如果上次分析保留了间接调用，编译器也可以复用这个决定。 |
| `plannedInstances`、`reusedInstances` | 编译器分别统计了特化方案中的函数实例数和已经复用的实例数。 |
| `llvmFunctions`、`reusedLlvmFunctions`、`generatedLlvmFunctions` | 这三个字段会分别显示有多少个函数实例参与了 LLVM 代码缓存、复用了代码和重新生成了代码。 |
| `skippedExtractions` | 编译器已经核对了生成的代码和目标文件，因此省去了相应的 `llvm-extract` 调用。 |

当我们给私有函数增加一个参数时，编译器会重新检查调用这个函数的代码，并且可以复用其他函数的类型信息和原生代码。如果我们把原来一次接收两个参数的函数改成先接收一个参数，再返回一个闭包，那么函数的类型签名可能保持不变，但是调用方式已经改变了。我们可以在连续两次构建中加上 `--incremental --cache-stats`，查看 `reusedIrChecks` 和 `generatedLlvmFunctions` 的变化。

在生成机器码时，编译器会按源文件分别进行优化。编译器会把公共代码放在共享单元中，并且会为字符串常量单独生成目标文件。在大型程序中，编译器还可能会把自动生成的辅助函数分到多个单元中。因此，`modules` 会计入这些单元，`reusedModules` 和 `compiledModules` 会分别列出本次复用和重新编译的单元数。`LLVM cache partial` 表示编译器只复用了部分目标文件。因为类型布局、泛型实例或共享常量也可能发生变化，所以修改一个文件可能会触发多个单元的重新编译。

我们可以在修改源码前、修改后和撤销修改后分别用 `--incremental --cache-stats` 构建项目。撤销修改后，如果源码与依赖已经恢复原样，构建选项与工具没有变化，并且缓存中的目标文件都通过了校验，编译器就可以复用第一次构建的目标文件。此时，输出中的 `LLVM cache hit` 和 `compiledModules=0` 表示编译器没有重新生成机器码。编译器仍然会链接可执行文件。

如果我们撤销修改后又编辑了另一个函数，编译器可以接着复用已恢复版本的类型信息和 LLVM 代码。我们可以查看 `inferredTypeFunctions` 和 `generatedLlvmFunctions`，了解编译器这次重新推断了多少个函数，并且重新生成了多少个函数实例的代码。

对于同一个项目的同一种构建配置，编译器最多会保留两份完整的目标文件清单。因此，如果我们连续修改并构建了多个版本，然后再恢复最初的源码，编译器仍然可能需要重新编译部分模块。

默认情况下，`build` 会一起优化整个程序。对于启用了磁盘缓存的多文件项目，`run` 会自动选择构建方式。我们可以给 `build` 加上 `--adaptive` 来使用同样的选择方式。编译器会分别记录局部修改和大范围修改后的成功构建耗时，并且会比较近期耗时的中位数。计时会在程序开始运行前结束。因为首次构建还没有可供比较的历史记录，所以编译器会先根据项目大小选择构建方式。如果系统中缺少 `llvm-extract`，自动选择时就会改用全程序构建。

如果我们希望固定构建方式，就可以使用 `--incremental` 强制分模块构建，或者使用 `--no-incremental` 强制全程序构建。分模块构建会增加工具的启动开销，并且可能限制跨模块内联。`--incremental` 和 `--adaptive` 只适用于原生可执行文件，并且不能与检测工具、内存报告或向量化报告一起使用。如果程序要求验证 SIMD 指令，编译器会把程序作为一个单元处理，并且会验证机器指令。

```sh
eidosc check examples/inventory --offline --explain-cache
eidosc build examples/inventory --offline --adaptive --explain-cache --cache-stats
eidosc run examples/inventory --offline --no-incremental
```

### 1.11.0 开发版怎样支持增量调试构建和并行编译

我们可以用 `eidosc build . --debug --incremental --cache-stats` 查看调试构建复用了哪些构建结果。如果编译器直接复用了全部目标文件，输出中就可能没有函数统计。调试构建和优化构建会分别保存缓存。调试构建仍然不支持 `--adaptive`。

编译器复用特化方案时，`plannedInstances` 会显示方案中的实例总数，`reusedInstances` 会显示其中复用的实例数。我们可以用 `reusedLlvmFunctions` 和 `generatedLlvmFunctions` 查看编译器复用和重新生成了多少个 LLVM 函数。如果我们只移动了源码行，编译器可能会重新处理受影响的实例，但是仍然可以复用它们的 LLVM 函数体。

如果开发者只在文件末尾追加注释，并且代码的位置和其他构建输入都没有变化，编译器就可以直接复用已经校验过的目标文件。开发者可以加上 `--explain-cache` 查看原因。如果注释改变了代码的行号，编译器就会更新受影响的调试信息。

如果我们正在频繁修改界面，就可以用 `eidosc build . --opt-level 1 --timings` 试用较低的优化级别。`--opt-level` 会同时设置 LLVM 的优化级别和机器码生成级别。可选值为 `0`、`1`、`2` 和 `3`，默认值仍然是 `3`。不同级别会分别保存缓存。因为降低优化级别可能会影响程序的运行速度和体积，所以我们应该用实际应用比较结果。

`--opt-level 0` 会关闭常规优化，并且不会生成调试信息。如果我们需要设置断点，就应该单独使用 `--debug` 或 `-g`。调试构建和 Rust 后端都不接受 `--opt-level`。并行生成机器码至少需要级别 `1`，向量化报告至少需要级别 `2`。

整程序构建可执行文件时，开发者可以用 `--timings` 查看编译器省略了哪些工作。`LLVM early` 会报告跳过的函数体和包装函数数量。`LLVM unreachable` 会报告生成 LLVM IR 后才移除的定义数量和字节数。因为 `--function-report` 需要统计全部定义，所以这个选项会关闭提前裁剪。

我们可以用 `eidosc build . --codegen-units auto --timings` 并行生成机器码。当优化级别为 `3`、LLVM IR 至少为 8 MiB，并且没有强制 SIMD 检查时，编译器会先在整个程序上优化全局定义并内联函数，再调用 `llvm-split` 拆分位码。多个进程随后会分别优化各个部分并生成机器码。计时报告会分别列出 `llvmPreOpt`、`llvmSplit` 和 `llvmOpt`。其他并行构建仍然会先完成全部优化，再拆分位码。我们可以通过 `LLVM_SPLIT` 指定工具路径。默认值 `1` 会保留串行构建。`auto` 最多会使用四个并行任务，并且会在找不到工具时改用串行构建。我们也可以指定 2 到 16 个任务。因为并行任务会增加内存占用，所以内存不足时我们可以减少任务数。

并行构建只支持经过优化的 LLVM 可执行文件，并且不能与 `--incremental`、`--adaptive`、`--sanitize`、`--function-report` 或 `--vector-report` 同时使用。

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

[向量示例](../examples/simd.eidos)中的 `affine4` 会对四个单精度浮点数分别进行乘法和加法。我们可以在 LLVM 中间代码中查找 `fmul <4 x float>` 和 `fadd <4 x float>`，并且可以在 x86-64 目标的 `ed_affine4` 汇编中查找 `mulps` 和 `addps`。`--native` 会启用当前处理器支持的指令集。其他机器可能无法运行这种构建产物。

在 Windows 和 Linux 的 x86-64 平台上，默认的 LLVM 构建可以为部分整数归约生成两份循环代码。首次处理短数组时，程序可以直接执行基础版本。处理较长的数组时，程序会检查处理器和操作系统是否支持 AVX2，并且会保存检查结果。如果两者都支持 AVX2，程序就会选择允许使用 AVX2 的版本。其他机器会执行基础版本。因此，同一个可执行文件可以在两类机器上运行，但是文件可能会稍大。`--native` 会直接针对本机生成代码。`--scalar` 和 `--debug` 都会关闭这项自动选择。

`--scalar` 会关闭 LLVM 的循环向量化和基本块向量化。因为示例要求使用 SIMD，所以运行 `& $compiler run examples/simd.eidos --scalar` 时，编译器将会报告 `E602`。独立后端遇到 `@requireSimd` 时，会调用 `llvm-objdump` 检查实际生成或者从缓存恢复的目标文件。用户可以用环境变量 `LLVM_OBJDUMP` 指定工具路径。输出汇编时，编译器会直接检查生成的汇编。如果同一条返回路径上多次出现运算符、类型和有序操作数都相同的向量表达式，检查器就会将这些表达式计为一次计算。其他路径仍会独立接受检查。`check` 和 `--emit rust` 都不会执行汇编检查。

[路径检查器](../compiler/src/simd_machine.eidos)会先从带类型的中间表示中统计每条正常返回路径上的向量运算、元素类型和次数，再沿着目标函数中的跳转和顺序执行路径检查实际指令。每条机器代码的返回路径都必须满足至少一组源码要求，并且每组要求都必须有对应的返回路径。因为优化器可能把两个分支都改成无条件计算，所以同一条机器路径可以满足多组要求。检查器不会将互斥分支中的指令相加，也不会计入无条件跳转跳过的指令。

程序仍然可以在向量运算后用标量处理剩余元素。如果某条源码返回路径完全没有可核对的向量运算，或者检查器无法解析跳转目标，那么编译器会报告 `E602`。为了限制复杂控制流的检查成本，两次分析各自最多会访问 131,072 个不同的位置与计数组合。超过限制时，编译器同样会报告 `E602`。因为检查器核对的是指令种类和次数，所以它无法证明每条指令与源码表达式的操作数一一对应。优化器消除重复计算时，检查器也可能因为指令数量不足而拒绝程序。

## 编译器怎样检查堆分配

我们可以给函数加上 `@noalloc`，让编译器检查它是否可能使用堆存储。[分配检查器](../compiler/src/allocation.eidos)会从这个函数出发，在中间表示中追踪直接调用、已知的回调和协议实现。检查器也会检查结构比较是否需要临时存储。如果检查器无法排除分配，例如无法确定间接调用的目标，编译器就会报告 `E601` 并且说明原因。对于能够追踪的调用，诊断还会列出调用路径。

例如，`Array.foldLeft` 或 `List.foldLeft` 的回调可以直接读取外层的整数。只要折叠过程和回调都不需要分配，检查就能通过。如果回调创建了数组，`E601` 会指出数组存储的位置。即使 `buildArray` 的回调可以直接调用，输出数组仍然需要存储空间。

这项检查会采用内建操作和平台服务的既定行为。编译器无法据此判断自行替换的外部运行时是否分配了内存。至于程序实际执行了多少次分配，我们仍然需要在目标平台上测量。

## 我们怎样定位表达式的运行开销

如果我们希望知道一段代码还会在哪些位置创建数组、复制数据或重复遍历集合，就可以先查看性能报告。以下命令会分析[库存程序](../examples/inventory/src/ledger.eidos)，并且会把报告写入标准错误流。

```sh
eidosc emit examples/inventory --offline --entry main --performance-report -o inventory.ll
eidosc emit examples/inventory --offline --entry main --performance-json -o inventory.ll 2> performance.json
```

| 报告中的编号 | 我们可以从中了解什么 |
| --- | --- |
| `P101` 至 `P105` | 编译器会标出分配或装箱、可能的分配、条件复制、闭包存储和间接调用的位置。 |
| `P106` | 编译器会把这个值写入栈上的临时空间，以便直接调用的函数读取它。 |
| `P201` 与 `P202` | 报告会标出中间集合和同一条执行路径上可能重复的遍历。 |
| `P301` 至 `P304` | 报告会说明编译器已经合并的遍历和按键操作，也会标出可能复用的节点和可以直接调用的回调。 |
| `P305` | 编译器会根据输入长度或包含不同整数键的范围，为哈希表选择初始容量。 |
| `P306` | 回调只会借用字节块。如果程序仍然独占这块内存，下一次读取就可以复用它。 |
| `P307` | 编译器会指出数组构建器第一次执行 `push` 时可以为多少个元素预留空间。 |
| `P308` | 函数会按地址读取大型参数或嵌套字段，也可以把结果直接写入调用方的存储空间。数组追加操作也可以按地址读取元素。 |
| `P309` | 编译器会减少调用时传递的字段。报告还会指出哪些递归调用可以从原记录读取未变化的字段，并且单独传递更新后的字段。 |
| `P310` | 编译器会复用栈上的存储空间。循环也可以保留原记录，并且单独传递变化的字段。 |
| `P311` | 程序可以只写入变化的字段，也可以把更新后的记录直接写入数组。 |

当我们用 `counts.update(word, 0, n => n + 1)` 统计词频时，`P302` 表示程序只需查找一次 `word` 就能完成这次更新。即使编译器已经内联了 `Dict` 或 `HashMap` 的更新函数，报告仍然可以标出调用位置。哈希表扩容时仍然需要搬移已有的条目。

例如，库存程序只会把 `Text.lines(input)` 的结果交给 `fold`。编译器可以逐行调用 `step`，所以程序无需先保存所有行。

[库存示例的输出函数](../examples/inventory/src/main.eidos)会把 `report` 交给 `File.withCreate` 的回调。因为这段代码只在创建文件时使用回调，所以原生编译器可以直接传入 `report`。性能报告中的 `P304` 表示编译器已经省去了这个回调的闭包堆分配。文件操作本身仍然可能分配内存。

[分块复制示例](../examples/file_results.eidos)在打开两个文件后会调用 `File.tryFoldBytes`。编译器可以直接调用内层的处理函数。即使程序把某一块字节保存了下来，后续读取也不会覆盖这些字节。如果程序把回调存入容器或者返回给调用者，编译器就可能需要单独保存它捕获的值。

[库存示例的解析函数](../examples/inventory/movement/parse.eidos)会用 `[id, item, quantity]` 匹配 `Text.split("|", line).map(Text.trim)` 的结果。因为程序需要拒绝多出一个字段的输入，所以编译器会统计所有字段，并且只会保留前三个字段的内容。此时，`P301` 的说明中会出现 `counts all fields`。如果程序只读取第一个字段，编译器就可以提前停止扫描。此时，报告中会出现 `stops after the last requested field`。

原生编译器可以为 `Text.lines`、`Text.split` 和 `Unicode.graphemes` 省去中间数组。当程序只查询长度或按下标取值时，这项优化一次最多会合并 32 个下标。编译器会合并对同一个常量或同一个变量的重复读取。如果下标数量超出这个范围，或者程序在分段之后才计算出下标，编译器就会保留数组和原来的求值顺序。程序需要返回整个数组时，编译器仍然可以先用 `Text.trim` 去掉首尾的空白，再把结果存入数组。

至于节点复用，程序运行时还会检查旧值是否被共享，以及原来的存储空间是否足够。报告描述的是 LLVM 优化前项目代码中的静态位置，因此报告条数不能代表程序运行时的分配次数或耗时。

`build`、`run` 和 `emit` 的 LLVM 后端都支持这两种报告。程序需要解析结果时，可以单独使用 `--performance-json`。报告中的 `sites` 会列出每个位置的文件路径、函数、编号、分类和说明。行号和按 Unicode 标量计算的列号都会从一开始，`startByte` 会从零开始计算 UTF-8 的字节偏移。报告中的 `diagnostics` 会保留编译警告。其他输出选项和程序自身也可能使用标准错误流。

我们可以运行 `eidosc ir examples/inventory --offline --optimized --explain-ownership`，查看编译器合并链表遍历和特化回调之后的中间表示及所有权决策。我们省略 `--optimized` 后，就能查看较早阶段的中间表示。生成原生代码时，编译器还可能继续优化程序。

## 我们怎样查看大型记录的传递和更新

我们可以把窗口样式作为参数传给函数，并且用 `with` 更新字段。我们先把下面的代码保存为 `style.eidos`，然后运行 `eidosc run style.eidos --offline --performance-report`。

```eidos
Style :: union {
    Style(x: i32, y: i32, width: i32, height: i32,
        padding: i32, border: i32, radius: i32, opacity: i32)
}

shift :: Style -> i32 -> Style {
    (style, dx) => style with { x = style.x + dx }
}

main :: () {
    original := Style(10, 20, 320, 180, 8, 1, 4, 100);
    first := shift(original, 2);
    last := shift(first, 3);
    (original.x, last.x)
}
```

程序会输出 `(10, 15)`。因为程序最后还会读取 `original.x`，所以第一次更新必须保留原值。第二次调用 `shift` 时，程序会最后一次读取 `first`。这次调用处的 `P310` 表示编译器会把 `last` 写入 `first` 占用的栈空间。

如果我们把最后一行表达式改成 `(original.x, first.x, last.x)`，程序就会输出 `(10, 12, 15)`。因为程序还要读取 `first.x`，所以第二次调用处的 `P310` 会消失。`with` 表达式处仍然会出现 `P311`。它只说明当结果能够覆盖输入时，程序可以只写入发生变化的字段。

调试构建可能会为局部变量保留单独的空间。因为性能报告显示的是 LLVM 优化前的决定，所以我们无法根据报告条数推算最终的栈帧大小。

### 我们怎样检查历史记录的复制

我们先在 `style.eidos` 中保留 `Style` 和 `shift`，用下面的代码替换 `main`，然后再次运行 `eidosc run style.eidos --offline --performance-report`。

```eidos
@tailrec
history :: Style -> i32 -> Array(Style) -> Array(Style) {
    (_, 0, saved) => saved,
    (s, n, saved) => history(shift(s, 2), n - 1, saved.append(s)),
}

main :: () {
    original := Style(10, 20, 320, 180, 8, 1, 4, 100);
    saved := history(original, 3, []);
    (map(s => s.x, saved), original.x)
}
```

程序会输出 `([10, 12, 14], 10)`。因为 `saved.append(s)` 保存的是本次移动之前的样式，所以数组保留了三个不同的位置，并且 `original.x` 仍然等于 `10`。

我们可以查看 `history` 递归调用所在行的四条说明。`P310` 表示循环会保留原记录，并且单独传递变化的 `x`。`P308` 表示 `append` 会从原记录的地址读取数据。`P311` 表示程序会把每次保存的样式直接写入数组，省去一条完整的临时记录。

数组仍然需要为每个样式保留独立的存储空间。`P103` 提醒我们，如果数组仍被其他代码共享，或者容量已经用完，追加操作就可能复制数组或为它扩容。

我们也可以把更新直接写在递归调用里。下面这行代码与上面的分支会产生相同的输出和四条性能说明。把 `saved.append(s)` 换成 `Array.append(saved, s)` 也会得到相同的结果。

```eidos
    (s, n, saved) => history(s with { x = s.x + 2 }, n - 1, saved.append(s)),
```

如果我们还用 `match` 在当前样式和另一个样式之间做选择，循环就可能需要保留完整的当前样式。当 `P310` 提示循环会复用一个私有存储位置时，程序会先复制一次初始样式，随后只在这个位置写入变化的字段。

### 我们怎样检查递归调用中的字段传递

我们接下来将用同一个样式计算嵌套控件的右边界。我们先在 `style.eidos` 中保留 `Style` 定义，用下面的代码替换其他定义，然后再次运行 `eidosc run style.eidos --offline --performance-report`。

```eidos
rightEdge :: Style -> usize -> i32 {
    (s, 0) => s.x + s.width,
    (s, depth) => {
        child := rightEdge(s with { x = s.x + s.padding }, depth - 1);
        child + s.border
    },
}

main :: () {
    original := Style(10, 20, 320, 180, 8, 1, 4, 100);
    (rightEdge(original, 2), original.x)
}
```

程序会输出 `(348, 10)`。因为每一层只改变了 `x`，所以递归调用处的 `P309` 会说明编译器将单独传递更新后的字段。程序会从原样式读取 `width`、`padding` 和 `border`。

如果我们把更新表达式改成 `s with { x = s.x + s.padding, padding = s.padding + 1 }`，程序就会输出 `(349, 10)`。报告仍然会标出 `P309`，但是这次它只会说明递归调用保留了计算或管理所有权所需的字段。

因为 `rightEdge` 还要在递归调用返回后加上边框宽度，所以每层调用仍然会占用栈空间。如果控件树的深度没有上限，我们就需要限制输入深度，或者改用显式的栈来遍历控件。

## 如何定位闭包分配和节点复用

我们接下来先让编译器生成[链表程序](../examples/lists.eidos)的内存报告，再关闭节点复用并且比较同一个函数的报告。

```powershell
& $compiler emit examples/lists.eidos --entry main --memory-report -o target/lists.ll 2> target/memory.txt
& $compiler emit examples/lists.eidos --entry main --memory-report --no-node-reuse -o target/lists-copy.ll 2> target/copy.txt
Select-String -Path target/memory.txt,target/copy.txt -Pattern 'bumpHead|reuse candidate|heap node'
```

[代码生成器](../compiler/src/ownership.eidos)会按构造器生成释放函数，并且会把函数地址保存在节点头部。当程序复用独占节点时，[分配函数](../src/llvm/rc.ll)会先调用旧的释放函数，再写入新构造器的释放函数。因为共享节点还可能被其他调用方读取，所以程序会保留原节点的头部，并且会另外分配新节点。只有物理类型相同的节点才会参与复用。不同构造器的字段可能占用不同大小的空间，所以即使节点由当前调用方独占，程序也会检查新值能否放进原来的空间。如果空间不足，程序就会另外分配节点。

[报告生成器](../compiler/src/memory_report.eidos)会把每个函数实例的源码位置、基本块和寄存器写到标准错误流。行号和字节列号会从一开始计算。

| 报告中的操作 | 编译器已经确定了什么 |
| --- | --- |
| `inline environment` | 数组循环会按值接收回调的捕获字段。LLVM 仍然可以选择寄存器或者栈上的存储空间。 |
| `fused loop` | [区间循环](../examples/ranges.eidos)将直接遍历整数区间。回调自身仍然可能分配存储，映射和筛选也会分配结果数组。 |
| `heap environment` | 程序会为闭包保存捕获值。报告还会列出捕获字段和调用表入口的数量。 |
| `stack context` | 并行调用会在调用方的栈上保存工作线程的回调和结果。回调本身仍然可能持有堆上环境。 |
| `retain` 和 `release` | 后端已经为这个值生成了引用复制或者释放操作。一个复合值可能包含多个引用。 |
| `reuse candidate` | 构造器会检查节点是否独占以及容量是否足够。共享节点或容量不足的节点仍然需要重新分配。 |
| `array update` | 数组操作会在输入共享时复制数据。即使数组独占，追加元素时也可能需要扩大存储空间。 |

因为报告记录了 LLVM 优化前的静态操作位置，所以报告行数无法表示程序执行时的分配次数。运行时辅助函数内部的操作也可能没有单独的源码位置。开发者可以对照生成的汇编代码核对实际行为。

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

如果我们已经有了描述头文件的 JSON 数据，就可以用[绑定生成器](bindgen.md)生成函数声明，并且用 C 编译器核对结构体的布局。

我们接下来会使用 Clang 编译 [C 代码](../examples/ffi/layout.c)，再把目标文件链接到 [Eidos 程序](../examples/ffi/layout.eidos)。C 函数将会调用 Eidos 导出的 `ed_transpose`，并且把交换字段后的结构体返回给 Eidos。程序将会打印 `(7, 42)`。

```powershell
clang -std=c11 -c examples/ffi/layout.c -o target/device.obj
& $compiler run examples/ffi/layout.eidos --link target/device.obj
& $compiler build examples/ffi/layout.eidos --emit lib -o target/layout.lib
```

`--emit obj` 和 `--emit lib` 会从类型已经确定的公开函数和要求验证 SIMD 的函数开始生成代码，并且编译它们依赖的实现。显式指定 `--entry` 时，编译器还会生成程序入口。[交叉编译教程](cross-linux.md)已经给出了面向 Linux 的可执行文件和静态库的构建示例。如果目标没有操作系统，我们可以按照[宿主接口说明](freestanding.md)提供分配器和终止处理函数。调用方需要为最终程序提供外部符号。导出给 C 的函数需要使用 `@export` 和 `pub`，结构体需要使用 `@repr(C)`。普通的 `pub` 函数没有承诺 C 调用约定。对于没有 `main` 的源文件，`rust`、`llvm` 和 `asm` 也可以直接输出库代码。

## 应用程序怎样选择链接范围

开发者可以运行 `eidosc build app --standalone --entry-only`，让编译器从程序入口、显式导出和需要检查的 `@requireSimd` 函数开始确定依赖。开发者可以同时使用 `--entry NAME` 指定入口。默认构建仍会保留公开的非泛型函数。因为库的调用方可能来自其他项目，所以编译器只会对可执行程序接受 `--entry-only`。如果入口调用了图形接口，开发者仍然需要链接相应的库。

当多个模块引用同名的外部 C 函数时，LLVM 后端会按目标平台的调用约定、参数和返回值的 ABI 分类合并相容的声明。如果声明不相容，诊断会列出符号和两个源文件中的位置。重复定义和保留符号冲突仍然会被拒绝。

## 应用程序怎样引用原生回调

在 LLVM 后端中，开发者可以为同一模块内具有具体签名的 `@export` 函数声明私有地址函数。编译器会检查参数、返回值和效应，并且会引用导出的 C 包装函数。[窗口示例](../tests/fixtures/grafo_window.eidos)已经演示了窗口类的注册、消息处理和注销。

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

在独立和裸机模式下，[LLVM 后端](../compiler/src/llvm_numeric.eidos)会为浮点取余生成内部函数。因为目标平台上的 LLVM 可能会把取余指令转换为对 `fmod` 或 `fmodf` 的调用，所以内部函数会直接计算每个标量或向量元素的余数。

在这两种模式下，[融合乘加的实现](../src/llvm/fma.ll)会用 128 位整数保存单精度或双精度浮点数的精确乘积。它会对齐加数，并且会保留被移出部分是否非零的信息。它在完成加法后才会舍入一次，因此程序无需链接数学库的 `fma` 和 `fmaf`。即使单独计算乘积会溢出，乘积与加数抵消之后的结果仍然可能是有限值。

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
| 默认模式 | 普通的 LLVM 可执行文件会使用独立运行时。通过 `--link` 添加文件时，如果我们没有指定 `--standalone` 或 `--runtime-object`，编译器就会改用宿主的启动代码。启用检测器也需要宿主的启动代码。 |
| `--standalone` | LLVM 后端会将[独立运行时](../runtime/native)链接到可执行文件中。Windows 版本会使用 LLD 和 Windows SDK 的系统导入库。Linux 版本会使用 LLD 生成静态 ELF 文件。 |
| `--freestanding` | 编译器会将服务交给调用方提供，适合[裸机映像](freestanding.md)和自定义启动代码。 |

独立工具包已经包含了三个目标平台的运行时对象。编译器会按目标平台从清单中选择对应的文件。因为独立运行时已经提供了宿主服务，所以这个模式不能与 `@host`、`--freestanding` 或检测器运行库同时使用。调用方通过 `--link` 添加的外部代码仍然可能引入额外依赖。

我们接下来会使用工具包中的 AArch64 运行时对象，并且会检查程序是否依赖动态加载器。

```powershell
& $compiler build examples/standalone.eidos --standalone --target aarch64-unknown-linux-gnu -o target/standalone-arm64
llvm-readobj --needed-libs --program-headers target/standalone-arm64
```

### 如何启动裸机程序

裸机目标需要显式指定 `--freestanding`。我们接下来会使用 Clang 的汇编器和 LLD 生成 [AArch64 串口示例](../examples/freestanding/virt/main.eidos)的映像。启动代码会设置栈指针，随后 Eidos 会向串口写入 `Eidos` 和换行符。虚拟机等待中断时，我们可以按下 `Ctrl+C` 结束模拟。

```powershell
New-Item -ItemType Directory -Force -Path target | Out-Null
$board = "examples/freestanding/virt"
$compiler = "eidosc"
& $compiler emit "$board/main.eidos" --freestanding --emit obj --target aarch64-none-elf -o target/boot.o
clang --target=aarch64-none-elf -c "$board/start.S" -o target/start.o
ld.lld --no-undefined -T "$board/virt.ld" target/start.o target/boot.o -o target/virt.elf
llvm-nm --undefined-only target/virt.elf
qemu-system-aarch64 -M virt -cpu cortex-a53 -display none -monitor none -serial stdio -nic none -kernel target/virt.elf
```

### 如何验证中断返回

[定时器示例](../examples/freestanding/timer/schedule.eidos)会在一个虚拟处理器上运行两个任务。第一次中断会启动第二个任务，接下来的两次中断会依次恢复两个任务。示例会检查恢复后的寄存器和栈，并且会在检查成功时输出 `OK`。

### 程序怎样提供内存服务

[单线程分配器](../examples/freestanding/arena.eidos)已经通过 `@host` 提供了[动态数组示例](../examples/freestanding/managed.eidos)所需的内存服务。我们将会把两个目标文件链接到一起，再检查未解析的符号。这次链接只会验证依赖关系。程序要在裸机上启动，还需要[启动代码和内存布局](freestanding.md)。

```powershell
New-Item -ItemType Directory -Force -Path target | Out-Null
$target = "x86_64-unknown-none-elf"
$compiler = "eidosc"
& $compiler emit examples/freestanding/managed.eidos --freestanding --emit obj --target $target -o target/managed.o
& $compiler emit examples/freestanding/arena.eidos --freestanding --emit obj --target $target -o target/arena.o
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

## 如何运行测试

我们可以用下面的命令创建一个包含测试的项目，然后查看测试名称并运行测试。

```sh
eidosc new demo --with-tests
eidosc test demo --locked --offline --list
eidosc test demo --locked --offline
```

如果我们只需要运行一个测试，就可以把 `--exact` 和上一步得到的测试名称传给 `eidosc test`。自动化工具可以用 `--json` 读取每个测试的结果和失败原因。

### 我们怎样只运行受影响的测试

```sh
eidosc test demo --changed --offline --cache-stats
eidosc test demo --changed --offline --explain-cache --json
```

第一次使用空缓存时，运行器会执行选中的测试。如果某个纯测试上次已经通过，并且它的代码和依赖都没有变化，运行器这次就可以跳过它。辅助函数、协议实例、数据布局或宏资源的变化都可能让测试重新执行。运行器仍会执行上次失败的测试、尚未通过的测试和带有效应的测试。如果相应的缓存条目缺失或无法读取，运行器就会重新执行受影响的测试。

我们可以将 `--changed` 与 `--exact` 或 `--filter` 一起使用来缩小范围，也可以加上 `--list` 预览待运行的测试。预览不会记录新的通过结果。JSON 报告会用 `unchanged` 统计沿用的结果，用 `skipped` 统计首次失败后没有执行的测试。`--cache-stats` 会统计匹配和复用的数量。`--explain-cache` 最多会列出 32 项测试需要执行的原因。我们可以用 `--cache-dir DIR` 选择可信的测试缓存目录。这三个缓存选项都需要与 `--changed` 一起使用。如果我们需要重新执行所有选中的测试，就可以同时省略 `--changed` 和这些缓存选项。

## 程序入口如何确定类型

如果入口函数直接返回 `Process.status(17)`，程序将会在释放作用域内的资源后向操作系统返回退出码 `17`，并且会保留程序主动写出的内容。这个接口会接受一个 `u8`。普通整数的返回行为没有改变，例如 `main :: () => 17;` 仍然会打印 `17` 并且返回退出码 `0`。

编译器会先保留函数签名中可以推广的变量。因为可执行程序的入口没有调用者提供类型实参，所以[入口检查器](../compiler/src/kind.eidos)会为剩余的无约束值类型选用 `()`，并且会将未指定的效果行尾设为空行。局部表达式中无法再获得类型信息的单态变量也会使用这个规则。例如 `@typeName(None)` 在没有其他上下文时将会返回 `"Option(())"`。如果编译器仍然需要选择具体的协议实例，入口检查器将会报告 `E303`。

[局部类型推断器](../compiler/src/infer.eidos)会一起检查同一个解构模式引入的名字。对于已经证明具有空效果行的右侧表达式，检查器会推广没有被外层环境或数值字面量限定的变量。函数和数据都已经支持这种推广。如果所有使用位置都要求同一个具体类型，编译器会直接采用这个类型。程序员可以在[局部值示例](control-flow.md#编译器怎样传递多态数据)中查看不同类型的使用方式。

## 泛型函数如何比较值

[类型检查器](../compiler/src/constraints.eidos)已经可以从比较表达式推断约束。显式签名需要列出相应的约束。因为两个向量的逐通道比较会返回掩码，所以返回布尔值的通用比较函数不能直接接收向量。

```text
same :: a -> a -> bool where Equatable(a) { (x,y) => x == y }
before :: a -> a -> bool where Ordered(a) { (x,y) => x < y || same(x,y) }
equalArrays :: Array(a) -> Array(a) -> bool where StructuralEq(a) { (xs,ys) => same(xs,ys) }
```

数值、文本和布尔值已经支持 `Ordered`。这个约束也会满足 `Equatable` 的要求。数组、元组和代数数据类型的相等比较会检查当前值中实际存在的字段。字段类型需要满足 `StructuralEq`。当字段本身是向量时，只有所有通道都相等，字段比较才会返回真。

至于相互调用的函数，[递归组的推断器](../compiler/src/groups.eidos)会先检查整个递归组，再统一确定数值字面量的类型，并且检查每个函数公开的约束。这样一来，调用者从任何一个函数进入递归组时，检查器都会核对组内用到的约束。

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

至于嵌套的 `forall`，如果内外两层使用了同一个类型参数名，内层的参数就会在自己的作用域中遮蔽外层的同名参数。当部分应用的结果被用于不同类型时，[原生后端](../compiler/src/llvm_calls.eidos)会在对应的应用步骤建立调用表。因为剩余参数尚未提供，所以程序会保留已经求值的实参，并且会等到最后一个参数到达后再执行函数体。
