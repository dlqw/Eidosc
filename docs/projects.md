# 如何构建多文件项目

## 如何创建项目

从 Eidos 1.4.1 开始，编译器已经支持了 `new` 和 `init` 命令。我们会先把 `$sdk` 设为解压后的 [Windows 工具包](compiler.md#我们怎样使用独立工具包)的绝对路径。如果我们使用 Linux 工具包，编译器的相对路径会是 `bin/eidosc`。

```powershell
$compiler = Join-Path $sdk "bin/eidosc.exe"
$env:EIDOS_SYSROOT = $sdk
$env:EIDOS_RUNTIME_ROOT = $sdk
& $compiler new --help
& $compiler new hello
& $compiler check hello --locked --offline
& $compiler interpret hello --locked --offline
```

解释器将会输出一行 `Hello, World!`。此时，`hello` 目录中已经有了以下三个文件。

```text
hello/
├── Eidos.toml
├── Eidos.lock
└── src/
    └── main.eidos
```

其中，`Eidos.toml` 会记录包名、初始版本和入口文件的相对路径。

```toml
[package]
name = "hello"
version = "0.1.0"
entry = "src/main.eidos"
```

因为新项目没有依赖，所以编译器会把空的依赖列表写入 `Eidos.lock`。此后，我们添加依赖时会用 [`lock` 命令](#如何管理依赖版本和资源)更新这个文件。至于入口文件，编译器会将下面的程序写入 `src/main.eidos`。

```eidos
main :: () {
    _ := Console.writeText("Hello, World!\n");
}
```

如果我们要创建一个库，就可以运行 `& $compiler new libs/math --lib`。编译器会创建缺少的父目录，并且会在 `src/lib.eidos` 中定义公开的 `add` 函数。随后，我们可以运行 `& $compiler check libs/math --locked --offline` 来检查这个库。

### 我们怎样使用项目向导

我们启用了 Eidos 1.5.0 或后续版本的工具包后，就可以在交互终端中运行 `eidosc new`。向导会询问项目目录、包名和模板，并且会在写入前显示文件列表。我们输入 `y` 后，编译器才会创建文件。如果我们在最后一次确认时直接按回车键，向导就会取消操作。

至于已有目录，我们可以用 `eidosc init --interactive` 启动向导。预览中的 `+` 会标出新文件，`=` 会标出原样保留的源码。如果我们只想查看预览，就可以为 `new` 或 `init` 指定 `--dry-run`。当脚本已经重定向了输入或输出时，编译器只会在我们明确指定了 `--interactive` 时启动向导。

接下来，我们会用[配套的 VS Code 扩展](../editors/vscode/README.zh-CN.md)打开新项目的 `src/main.eidos`。我们把光标放在 `Console` 上并按下 F12 后，编辑器会打开[标准库中的模块声明](../stdlib/system.eidos)。如果我们把光标移到 `writeText` 上再按下 F12，编辑器就会打开同一文件中的函数定义。我们还可以把 `eidosc doctor` 显示的标准库路径与 VS Code 状态栏中的工具提示进行核对。

### 我们怎样创建并运行项目测试

我们会先运行下面的命令，也可以在向导里选择附带测试的应用程序或库。编译器会把两个示例测试写进入口文件，并且会在预览中说明这一点。

```powershell
eidosc new hello --with-tests
eidosc test hello --list
eidosc test hello
eidosc test hello --filter greeting --fail-fast
```

测试函数的名称需要以 `test_` 开头，并且函数需要接受 `()` 和返回 `bool`。测试程序会先检查整个项目，再按名称顺序运行当前包中的测试。每个测试都会使用单独的解释器会话，但是测试写入的文件仍然会保留在磁盘上。测试程序不会自动运行 `main` 或依赖包里的测试。

我们省略路径时，测试程序会使用当前目录。使用 `--filter` 时，测试程序会匹配完整名称中的一段文字。使用 `--list` 时，测试程序只会列出名称。测试失败后，测试程序会继续运行其余测试，除非我们指定了 `--fail-fast`。如果没有匹配的测试，或者有任何测试失败了，测试程序就会返回退出码 1。

连续修改同一个项目时，我们可以运行 `eidosc test hello --changed --offline`。如果选中的纯测试已经通过，并且代码及其依赖没有变化，运行器就会沿用上一次的结果。我们也可以加上 `--list` 来[查看需要重新执行的测试](compiler.md#我们怎样只运行受影响的测试)。当全部结果都可以复用时，命令会返回退出码 0。

开发者需要了解测试的耗时时，可以运行 `eidosc test hello --timings --json`。测试程序会在标准错误流中分别报告发现测试、运行每个测试和执行整个命令所用的纳秒数。标准输出仍然会包含原来的 JSON 报告。因为 `--list` 不会执行测试，所以报告中不会出现单个测试的耗时。使用 `--fail-fast` 时，被跳过的测试也不会产生计时记录。

### 怎样单独重跑失败的测试

我们可以先列出测试，再用完整名称运行其中一项。

```powershell
eidosc test hello --list --json
eidosc test hello --exact test_greeting
eidosc test hello --fail-fast --json
```

如果测试位于模块中，我们将使用 `--exact Suite.test_sum` 这样的完整名称。`--exact` 和 `--filter` 只能选择其中一个。参数有误时，命令将返回退出码 2。

测试返回 `false` 时，编译器会用 `T001` 标出失败的位置。如果返回值来自比较表达式，解释器会直接显示这次执行得到的两个操作数，并且不会再次执行表达式。至于无法确定具体表达式的情况，报告会指向测试声明。

| JSON 字段 | 工具将会读到哪些内容 |
| --- | --- |
| `ok`、`passed`、`failed`、`skipped` | 报告会列出整体结果和各项计数。仅列出名称时，三个计数都会为零。 |
| `tests` | 每一项都会包含完整的 `name`、`status`、`output` 和 `error`。状态可以是 `listed`、`passed`、`failed` 或 `skipped`。 |
| `path`、`startByte`、`endByte` | 这些字段会标识测试声明或错误所在的源码范围。UTF-8 字节偏移量会从零开始，并且范围会排除终点。 |
| `diagnostics` | 如果项目无法通过检查或没有匹配的测试，报告会列出原因，并且命令会返回退出码 1。 |

编译器会把单行 JSON 写入标准输出。测试的打印内容、控制台的标准输出以及 `Process.run` 启动的子进程的标准输出都会被收集到相应测试的 `output` 字段中。标准错误仍会单独输出。

## 如何初始化已有目录

如果我们已经在 `demo` 目录里编写了 `hello.eidos`，就可以在它的上一级目录运行下面的命令。编译器会直接把已有文件登记为入口，并且会保留文件的内容和位置。

```powershell
& $compiler init demo --entry hello.eidos
& $compiler interpret demo --locked --offline
```

如果我们已经进入了项目目录，就可以省略 `init` 后面的目录路径。下表说明了[编译器](../compiler/src/scaffold.eidos)将会怎样选择入口。

| 我们使用的命令 | 编译器将会怎样处理入口 |
| --- | --- |
| `eidosc new PATH` | 编译器会创建应用程序。目标路径已经存在时，编译器会拒绝创建项目。 |
| `eidosc init [PATH]` | 编译器会在已有目录及其 `src` 子目录中查找 `main.eidos` 和 `lib.eidos`。如果它只找到了一个候选文件，就会使用这个文件。如果它没有找到候选文件，就会创建应用程序。 |
| `--bin` 或 `--lib` | 两个命令都会按照指定的类型创建项目。初始化已有目录时，编译器会分别只查找 `main.eidos` 或 `lib.eidos`。 |
| `init --entry FILE` | 编译器会使用相对于项目目录的已有 `.eidos` 文件。路径不能包含父目录或符号链接。这个选项会与 `--bin` 和 `--lib` 互斥。 |

如果编译器找到了多个候选文件，它就会列出这些文件，并且要求我们用 `--entry` 指定入口。编译器会把其他源文件保留在原处。我们可以在[模块配置](#编译器如何找到模块)中声明项目需要的其他模块。

两个命令都会默认使用目标目录的名称作为包名。[清单解析器](../compiler/src/manifest.eidos)只会接受由英文字母、数字、下划线和连字符组成的非空包名。因此，我们在目录名称中使用空格或中文时，可以运行 `& $compiler new "示例 项目" --name demo`。如果目录名以连字符开头，我们可以把路径放在 `--` 后面。

## 编译器如何保护已有文件

[写入程序](../compiler/src/scaffold_files.eidos)会先在临时目录里准备文件。`new` 会一次性将整个目录移到目标位置。`init` 会先以独占方式创建锁文件，再按需添加源码，最后写入清单。如果目标目录已经有了 `Eidos.toml` 或 `Eidos.lock`，编译器就会停止初始化。因为编译器会在撤销写入前核对文件标识和内容，所以它会保留已经被其他进程修改的文件，并且报告清理失败的原因。

这两个命令都会离线运行。命令成功后，编译器会返回退出码 `0`。如果参数有误，编译器会返回 `2`。如果目标路径发生冲突或文件操作失败，编译器会返回 `1`。

## 如何运行多文件示例

我们接下来会在仓库根目录运行[温度换算项目](../examples/weather/Eidos.toml)。这个项目已经包含了一个入口文件、一个独立的模块和一个本地依赖包。我们会先把 `$sdk` 设为独立工具包的根目录，再把 `$compiler` 设为[从当前源码重建的编译器](compiler.md#我们怎样用-eidos-重建编译器)的路径。

```powershell
$env:EIDOS_SYSROOT = (Get-Location).Path
$env:EIDOS_RUNTIME_ROOT = $sdk
& $compiler deps examples/weather --locked --offline
& $compiler check examples/weather --locked --offline
& $compiler interpret examples/weather --locked --offline
& $compiler run examples/weather --locked --offline --standalone --cache-stats
& $compiler run examples/weather --locked --offline --standalone --cache-stats
```

解释器和原生程序都会输出以下结果。编译器会把缓存统计写入标准错误流，所以程序的标准输出会保持不变。

```console
(("daily", "°C"), [0, 10, 20, 30])
```

## 编译器如何找到模块

[项目加载器](../compiler/src/project.eidos)会接受源文件、项目目录或者 `Eidos.toml` 的路径。传入单个源文件时，编译器会按原有方式处理该文件。传入项目目录时，编译器会读取目录中的清单，并且会相对于清单所在的目录解析文件路径。

```toml
[package]
name = "weather"
version = "0.1.0"
entry = "src/main.eidos"

[modules]
Station = "src/station.eidos"

[dependencies]
Units = { path = "units", package = "units", version = "^1.0" }
```

[入口文件](../examples/weather/src/main.eidos)会通过 `Station.readings()` 调用[测站模块](../examples/weather/src/station.eidos)的公开函数。至于 `Units.celsius`，加载器会先在[依赖包的清单](../examples/weather/units/Eidos.toml)中检查包名和版本，再把[依赖包的入口](../examples/weather/units/temperatures.eidos)绑定到 `Units`。模块与依赖的名称都必须以大写字母开头。因为每个文件会被单独解析，所以跨文件的宏错误会分别指出调用位置和定义位置。

## 源文件怎样导入名称

自举编译器已经支持选择性导入。我们可以在文件或模块中用 `use` 列出需要的名称，并且可以用 `as` 给单个名称指定别名。[完整示例](../tests/fixtures/short_names.eidos)已经同时使用了类型别名、函数别名和链式调用。

```eidos
use Array.{get as fetch, size};
use Text.concat;

main :: () {
    words := ["a", "b"];
    (size(words), fetch(words, 0), concat(words), Array.size(words))
}
```

程序将会返回 `(2, Some("a"), "ab", 2)`。这里的 `size` 已经明确指向了 `Array.size`。如果我们希望同一个名称也能接受列表和字典，就可以只导入 `Array.get as fetch`，让 `size` 使用[集合协议](protocols.md#集合操作怎样选择实现)。

| 源码中的情况 | 编译器将会怎样处理 |
| --- | --- |
| 文件或模块已经声明了导入 | 导入会覆盖当前作用域及其子模块。另一个文件不会继承这些名称，外部调用者也无法通过模块限定名访问这些别名。声明的书写顺序不会影响可见性。 |
| 局部变量和导入使用了相同的名称 | 局部绑定会优先。内层模块也可以用自己的声明或导入覆盖外层名称。 |
| 两个导入或同层声明占用了同一名称空间中的同一个名称 | 编译器会报告 `E302`。我们可以给其中一个名称指定别名，也可以在调用处写出完整路径。 |
| 导入了公开类型 | 编译器会同时绑定同名的公开构造器。因为不透明类型隐藏了内部表示，所以导入这种类型时，调用方仍然无法使用它的私有构造器。 |
| 导入的模块或名称不存在，或者调用方没有权限 | [名称解析器](../compiler/src/imports.eidos)会分别报告 `E200` 或 `E401`。导入不会改变包的访问权限。 |

别名的首字母会沿用原名称的大小写类别。编译器只会在声明开头把 `use` 识别为导入标记，所以已有的 `use :: (x) => x;` 仍然会定义一个函数。至于宏，引用定义处名称的引用表达式会使用宏定义文件中的导入。

## 我们怎样选择函数的调用写法

开发者在选择写法时，需要先确认调用目标、参数类型和求值顺序。下表中的几种写法可以在同一个文件中配合使用。

| 我们在什么情况下选择这种写法 | 我们将会怎样写 |
| --- | --- |
| 多种集合已经提供了语义一致的操作 | 我们会优先使用 `size(xs)` 或者 `xs.reverse().at(0)`。如果我们需要保存取首项的函数，就会使用 `first := at(0);`。 |
| 同一个模块的函数被多次调用，或者多个模块提供了同名函数 | 我们会在使用这些名称的文件或模块里声明 `use Tree.{end, start, value};`。两个同名函数都要使用时，我们会用 `as` 区分它们。 |
| 已知的实参类型能够确定唯一的公开函数 | 我们可以使用 `magnitude(sample)` 或者 `sample.magnitude()`。因为单独传递函数值时没有实参可供查找，所以我们会先导入该函数，或者直接传递 `Samples.magnitude`。 |
| 模块名能够说明操作的含义，或者具体实现的开销更小 | 我们会保留限定名。例如，`List.isEmpty(xs)` 只会检查首个构造器，而通用的 `isEmpty(xs)` 会遍历整个链表。 |

因为[链式调用](../design/sugar.md#2-链式调用将会把数据放在哪里)会先求值接收者，再把它作为最后一个参数传入，所以 `Array.append(read(), next())` 改写为 `read().append(next())` 后仍然会先调用 `read`。如果我们写成 `append(next(), read())`，程序就会先调用 `next`。

## 如何管理依赖版本和资源

当前的包管理器已经支持本地路径依赖，并且会递归检查版本范围和依赖环。我们在确认依赖变更之后可以执行下面的命令。编译器会先检查项目，再原子地替换[锁文件](../examples/weather/Eidos.lock)。

```powershell
& $compiler lock examples/weather
& $compiler build examples/weather --locked -o target/weather.exe
```

锁文件会记录每个依赖的模块路径、包名、版本和内容摘要。因为摘要包含清单、源文件、已声明的资源和下游依赖的摘要，所以即使包的版本号没有变化，`--locked` 也会拒绝内容已经变化的依赖。开发者在不同平台之间交换项目时，需要保留参与计算的文件字节，包括换行符。

如果多个包共享同一份本地仓库，根项目可以在 `[package]` 中写入 `registry = "vendor"`，随后在 `[dependencies]` 中写入 `Lib = { package = "lib", version = "^1" }`。[加载器](../compiler/src/registry.eidos)会在 `vendor/lib` 中查找版本目录，例如 `vendor/lib/1.2.3/Eidos.toml`。所有间接依赖都会沿用根项目指定的仓库。

普通构建会优先选择仍然符合要求的锁定版本。如果该版本已经缺失，加载器会报告缺失的包、版本和路径。开发者确认需要更新依赖后，可以执行 `eidosc lock`，让加载器重新选择符合要求的最新版本。

[温度换算包](../examples/weather/units/Eidos.toml)已经在 `[resources]` 中把 `label` 绑定到了一个 UTF-8 文本文件。该包的宏会通过 `Syntax.resource("label")` 读取文本，再通过 `Syntax.text` 构造文本字面量。编译器会按照宏定义所在包的清单解析资源名称。调用包即使声明了同名资源，也无法替换该值。模板直接生成的资源引用会使用模板定义所在包的清单。通过插值传入的引用会保留原表达式所在包的资源权限。宏请求未声明的资源时，编译器会报告 `E502`。

## 如何打包并使用远程依赖

我们接下来会先用[温度换算包](../examples/weather/units/Eidos.toml)生成静态仓库。下面的第一条命令会把文件写入本地目录。第二条命令会在本机启动测试服务器。

```powershell
& $compiler package examples/weather/units -o target/registry
python -m http.server 8765 --bind 127.0.0.1 --directory target/registry
```

接下来，我们会在另一个终端中使用[示例项目](../examples/weather/Eidos.toml)的副本。我们会在副本的清单中保留入口和模块配置，并且把仓库地址写入根项目的 `[package]` 表。因为依赖将由仓库提供，所以我们会从 `Units` 的配置中删除 `path`。

```toml
[package]
name = "weather"
version = "0.1.0"
entry = "src/main.eidos"
registry = "http://127.0.0.1:8765"

[modules]
Station = "src/station.eidos"

[dependencies]
Units = { package = "units", version = "^1.0" }
```

我们会在项目副本中执行 `eidosc lock .`。编译器会选择满足版本条件的最新版本，并且会在检查成功后更新锁文件。此后，即使我们关闭了服务器，`eidosc run . --locked --offline` 也会使用已经验证的本地副本。

| 使用场景 | [包管理器](../compiler/src/registry_http.eidos)会怎样处理 |
| --- | --- |
| 维护者准备发布文件 | `package` 会先检查项目，再把清单、入口、模块和资源写入按包名和版本命名的 UTF-8 JSON 文件。文件中的键为相对路径，值为文件内容。命令会先写入包文件，再原子替换版本索引。维护者可以重复打包相同的内容，但是修改内容后必须更换版本号。 |
| 维护者托管仓库 | 维护者会把 `units/1.0.0.json` 和 `units/index.json` 放在同一个 HTTPS 站点上。索引会把版本号映射到包文件原始字节的 BLAKE3 十六进制摘要。索引上限为 1 MiB，单个包的上限为 32 MiB。只有本机回环地址可以使用 HTTP。客户端不会跟随重定向。 |
| 项目首次取包 | 根项目会指定所有依赖的仓库。客户端会信任这个仓库提供的首份索引，随后会检查包名、版本和摘要。远程包只能声明仓库依赖。编译器会拒绝绝对路径、上级路径和未声明的文件。 |
| 项目复用锁文件 | 锁文件会同时保存来源地址、包文件的摘要和完整依赖树的摘要。编译器会直接读取锁定版本，并且会再次检查缓存中的文件。项目需要检查整棵依赖树时，开发者可以使用 `--locked`。 |
| 项目离线构建 | `--offline` 会禁止联网。编译器会从 `target/eidos-registry` 中读取已经验证的版本。没有锁定版本时，编译器会查询缓存中的索引。缺少文件或者内容不符时，编译器会报告错误。 |

## 编译器会复用哪些结果

开发者再次运行 `eidosc check .` 时，编译器可以复用先前进程已经验证过的结果。我们可以加上 `--cache-stats` 查看本次检查是否复用了整个项目或部分函数。[检查命令](compiler.md#如何检查执行能力和重复检查的开销)还支持同一进程中的连续检查。

原生构建会在 `target/eidos-cache` 中单独保存[目标文件](../compiler/src/artifact.eidos)。编译器会核对 LLVM 输入、工具版本、选项和目标文件的摘要，并且会重新链接指定的运行时和外部文件。两种命令都可以使用 `--cache-dir DIR` 和 `--no-cache`。

开发者修改一个模块后，可以运行 `eidosc build . --incremental --cache-stats` 查看编译器复用了多少个目标文件。[模块构建说明](compiler.md#怎样在局部编辑后复用模块)介绍了所需的 LLVM 工具和适用范围。

## 如何在编辑器中使用 Eidos

我们接下来会先预览[气象站模块](../examples/weather/src/station.eidos)的排版，再检查整个示例项目。因为第三条命令会改写本地源文件，所以我们可以先在项目副本里试用该命令。

```powershell
& $compiler fmt examples/weather/src/station.eidos --stdout
& $compiler fmt examples/weather --check
& $compiler fmt examples/weather
```

[格式化工具](../compiler/src/format.eidos)会先解析源码，再调整缩进、空格和换行。工具会逐个核对词法单元和注释，并且会重新解析输出。`--stdout` 会输出指定文件或项目入口的格式化结果。`--check` 会列出需要改动的路径，并且会在存在差异时返回非零退出码。项目格式化会处理入口文件和清单列出的本地模块，依赖包的文件会保持原样。

### 怎样对齐相邻的代码

[1.11.0 编译器](compiler.md#我们怎样使用独立工具包)已经支持列对齐、`eidosfmt.toml` 配置文件、标准输入和选区格式化。默认情况下，`eidosc fmt` 会把同一缩进层级的相邻绑定排到同一列。下面的例子使用了默认设置。因为 `lastSuccessfulRefresh` 的名称比相邻的名称长了十多个字符，所以格式化工具会分别对齐它前后的两组绑定。

```eidos
main :: () {
    playing := true;
    queued  := false;
    lastSuccessfulRefresh := 0;
    id    := 1;
    count := 2;
    (playing, queued, lastSuccessfulRefresh, id, count)
}
```

空行、独占一行的注释和缩进变化都会结束当前分组。开发者还可以在左括号或逗号后换行，让参数、字段或列表元素分行显示。

| 代码位置 | 格式化工具会对齐的内容 |
| --- | --- |
| 局部绑定和声明 | `:=` 和 `::` 会分别对齐。 |
| 带类型的字段和绑定 | 字段名后的冒号会紧跟名称，类型名和初始值的等号会分别对齐。 |
| 记录构造和 `with` 更新 | `=`、`+=`、`-=`、`*=` 和 `/=` 中的等号会对齐。 |
| 模式分支和生成器 | `=>` 和 `<-` 会分别对齐。 |
| 行尾注释 | 相邻行的 `//` 会对齐。 |

我们可以在项目的 `Eidos.toml` 旁边创建 `eidosfmt.toml`。下面的配置列出了默认值。

```toml
align = true
max_padding = 12
line_width = 100
indent_width = 4
```

| 设置 | 命令行选项 | 作用 |
| --- | --- | --- |
| `align` | `--align` 或 `--no-align` | 关闭对齐后，工具仍会调整缩进、空格和换行。 |
| `max_padding` | `--max-padding N` | 每行各处对齐所增加的空格总数最多为 `N`。取值范围为 0 到 40，设为 0 会关闭对齐。 |
| `line_width` | `--line-width N` | 工具会按 40 到 240 列的目标宽度安排换行。长字符串和注释仍可能超过该宽度。 |
| `indent_width` | `--indent-width N` | 每增加一级缩进，工具会添加 1 到 8 个空格。 |

如果对齐会超过指定的行宽或空格上限，工具就会从当前行重新分组。工具会按两列估算常见汉字和部分表情符号的宽度，实际显示效果会受字体影响。

工具会从每个源文件所在的目录向上查找，直到包含 `Eidos.toml` 的目录或文件系统的根目录。工具只会读取最近的一个 `eidosfmt.toml`，缺少的设置会采用默认值。开发者可以用 `--config FILE` 指定另一份配置，命令行选项会覆盖对应的配置项。工具遇到未知、重复或超出范围的设置时会报告错误，并且会保留原文件。

```powershell
& $compiler fmt examples/weather --check --max-padding 6
& $compiler fmt examples/weather/src/station.eidos --stdout --no-align
& $compiler fmt . --config ./eidosfmt.toml
```

如果我们希望脚本处理尚未写入文件的代码，就可以运行 `eidosc fmt -`。工具会从当前目录开始查找配置，读取标准输入中的 UTF-8 源码，并且将结果写入标准输出。`eidosc fmt - --check` 会在输入需要调整时输出 `<stdin>` 并返回退出码 1。

### 怎样在编辑器里格式化选区

[VS Code 扩展](../editors/vscode/README.zh-CN.md)提供了 `Eidos: Format Document` 和 `Eidos: Format Selection`。Neovim 的 `eidos.nvim` 和 `eidosc.nvim` 插件都可以用 `:EidosFormat` 格式化整个缓冲区，也可以用 `:3,8EidosFormat` 只处理第 3 行到第 8 行。开发者可以在 VS Code 中设置 `editor.formatOnSave`，也可以在 Neovim 中设置 `format_on_save`，让插件在保存时格式化代码。

这两个编辑器都会使用尚未保存的内容和项目的格式化配置。插件里显式指定的选项会覆盖对应的项目设置。选区结束在某一行的第 0 列时，工具会保留该行。如果编辑器仍在使用 1.10.0，我们可以把编译器的路径改为1.11.0 工具包中的 `bin/eidosc` 或 `bin/eidosc.exe`，再对选区进行格式化。

如果另一个函数还没有写完，开发者仍然可以选中已经写好的函数进行格式化。语言服务器无法单独解析选区所在的声明时，会保留选区原文。格式化整个文件时，服务器仍然会检查整个文件的语法。

开发者在 VS Code 中启用 `editor.formatOnType` 后，扩展会在输入 `;` 或 `}` 时尝试格式化当前行。注释和字符串里的这两个字符不会触发修改。

### 怎样连接语言服务器

编辑器可以通过标准输入和输出启动 `eidosc lsp`。我们会把文件扩展名设置为 `.eidos`，并且把语言标识符设置为 `eidos`。[语言服务器](../compiler/src/lsp.eidos)已经实现了[语言服务器协议](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/specification.md)中的下列功能。

| 编辑操作 | 服务器会怎样处理 |
| --- | --- |
| 打开和修改文件 | 服务器会按 UTF-16 的位置应用修改，并且会用内存里的文档覆盖磁盘上的同名文件。服务器会忽略过期的文档版本。 |
| 检查项目 | 服务器会查找上级目录中最近的 `Eidos.toml`，并且会把没有列入项目的文件作为单文件程序检查。服务器会把诊断发送给对应的文件。 |
| 查询名称 | 服务器会提供文档符号、补全、悬停提示、定义跳转和引用查询。类型与同名构造器的引用会分别列出。 |
| 调用签名 | 服务器会按照[调用签名的规范](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/language/signatureHelp.md)标出当前参数。编辑器可以在输入左圆括号或逗号后请求提示，并且可以在输入右圆括号后重新查询外层调用。 |
| 重命名 | 当项目通过检查后，服务器会按照[重命名规范](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/language/rename.md)提供名称范围和跨文件修改建议。服务器会使用编辑器中尚未保存的内容，并且会把实际修改留给编辑器。 |
| 格式化和关闭文件 | 服务器会向编辑器返回文本修改建议。关闭文件后，服务器会移除内存中的副本，并且会重新检查仍然打开的项目。 |

对于 `add(1, 2)` 和 `add(1)(2)`，当光标位于 `2` 前面时，[签名提示](../compiler/src/lsp_signature.eidos)都会标出第二个参数。因为方法调用会在显式实参之后加上接收者，所以 `x.add(2)(3)` 中的 `3` 会对应第三个参数。至于包含元组、数组或其他调用的实参，内部的逗号不会改变外层参数的位置。

如果当前文件还没有写完，那么语言服务器会另外检查已经解析成功的声明。例如，当程序已经通过 `step := add(3);` 绑定了一个局部函数，并且开发者刚刚输入了 `step(1,` 时，服务器会尝试根据当前文档里的局部绑定推断第二个参数的类型。

如果检查失败了，服务器仍然可以使用当前文档中的显式签名。因为这次检查只会服务于当前的提示请求，所以服务器会保留原来的错误诊断，并且不会把临时结果用于构建和重命名。如果程序还没有提供足够的信息来确定局部函数的类型，那么编辑器可能无法显示该函数的签名。

服务器已经将项目检查移到了独立的工作线程。输入线程会继续读取消息，并且会接收 `$/cancelRequest`。工作线程会按文档版本的先后顺序处理请求。对于已经取消的查询，服务器会跳过尚未开始的查询，或者在当前查询结束后丢弃结果。编辑器的语法索引会在遇到非法字符、无效字符串或错误声明后尝试定位同一模块中的下一条声明。服务器已经可以同时报告多处错误，并且可以在部分出错的文件中跳转到后面的声明。当圆括号、方括号和大括号发生错配时，[恢复逻辑](../compiler/src/recovery.eidos)会尝试在声明边界补齐缺失的分隔符。因为未完成的输入可能有多种解释，所以编辑器有时仍然无法定位后续名称。严格编译不会使用这些修复。

当文档中缺少结束分隔符时，[编辑器索引](../compiler/src/recovery.eidos)会在文件末尾补齐分隔符。随后，服务器会单独展开能够解析的声明，并且会保留原来的诊断。如果开发者只输入了标识符的前几个字母，服务器仍会根据已经展开的作用域提供补全和定义跳转。只有通过了正式检查的项目才能用于重命名。

至于宏引入的局部变量，[语言服务器](../compiler/src/lsp_bindings.eidos)会根据宏展开后的匿名函数定位由 `Syntax.lambda` 引入的源码绑定。例如，`@collect{ x <- [x]; x }` 的数组表达式会引用外层的 `x`，最后的表达式则会引用推导式的参数。仅由模板生成的临时变量没有对应的源码标识符，所以服务器不会为它们提供跳转位置。

## 包之间怎样解析名称

依赖包会先查找当前模块和上级模块中的声明。编译器已经禁止依赖包访问调用包的声明，也已经禁止源文件通过同名内联模块重新打开其他文件的模块。标准库提供的类型和协议仍然可以直接使用。我们可以在项目测试中查看通过函数、构造器、类型、协议和宏访问其他包的反例。

## 如何调试原生程序

我们接下来会先用 `-g` 编译示例项目，再检查生成的调试信息。[调试信息生成器](../compiler/src/debug_meta.eidos)会把 Eidos 的函数名、源码行列、变量和复合类型的字段布局写入 [LLVM 的调试元数据](https://llvm.org/docs/LangRef.html#disubprogram)。调试构建会关闭 LLVM 优化，并且会保留帧指针。常规构建仍然会使用 `-O3`。

```powershell
& $compiler build examples/weather --locked -g -o target/weather.exe
llvm-readobj --coff-debug-directory target/weather.exe
llvm-pdbutil dump -symbols -l -modi=0 target/weather.pdb
```

在 Windows MSVC 目标上，链接器会生成与可执行文件同名的 PDB 文件。我们可以在支持 PDB 的调试器里打开程序，再在[温度转换函数](../examples/weather/units/temperatures.eidos#L4)中设置断点。调试符号会保留形参 `fahrenheit` 的名称和寄存器位置。[复合类型的调试信息](../compiler/src/debug_types.eidos)已经覆盖了元组、记录、向量和带标签的联合类型。调试器会保留记录中的字段名，并且会把未命名的字段按顺序显示为 `_0`、`_1` 等名称。数组的 `length` 字段会记录元素个数，`data` 字段会指向元素存储区域的起点。调试器查看非空链表时，可以沿 `payload` 和 `Cons` 字段访问首项与尾部指针。调试构建会为内联复合值保留固定的栈空间，并且不会为调试副本增加引用计数。[存活分析](../compiler/src/ownership.eidos)会排除已经失效的绑定。随后，[代码生成器](../compiler/src/debug_meta.eidos)会在最后一次使用或者分支释放时终止相关变量的位置记录。因此，即使调试副本仍然占用栈空间，调试器也不会继续把它标注为有效值。调试器已经能够显示宏模板中具名的局部变量，并且能够按实际布局显示多态函数的适配参数。编译器仍会省略没有对应源码名称的临时值和没有存储空间的参数。

至于 Linux 目标，我们可以通过下面的命令核对 DWARF 信息。

```powershell
& $compiler build examples/weather -g --emit obj --target aarch64-unknown-linux-gnu -o target/weather.o
llvm-dwarfdump --verify target/weather.o
llvm-dwarfdump --debug-info --debug-line target/weather.o
```

## 哪个包可以实现协议

[实例检查器](../compiler/src/instances.eidos)已经会根据声明所属的包检查每个实例。声明协议的包或者声明最外层名义类型的包可以添加实现。假设依赖包 `Lib` 声明了协议 `Key` 和类型 `Item`，当前项目就可以为自己的类型 `Local` 实现 `Lib.Key`，也可以为 `Lib.Item` 实现自己的协议。但是当前项目无法为 `Lib.Item` 实现 `Lib.Key`，也无法通过 `Array(Local)` 取得数组类型的所有权。

编译器还会分析实例所需的其他约束。如果一组实例能够递归地互相依赖，那么每个递归前提都需要具有更小的类型结构。类型变量在前提中出现的次数也不能超过它在实例目标中出现的次数。因为替换类型变量可能会放大重复的部分，所以检查器会同时核对这两个条件。

[重命名检查器](../compiler/src/lsp_rename.eidos)会先在内存中应用建议的修改，再检查修改后的项目。随后，检查器会按源文件和词法单元的顺序核对声明与引用的对应关系。即使修改后的项目仍然符合类型要求，只要原来的名称指向了另一个声明，检查器就会拒绝这次修改。内置函数、依赖包中的声明、外部函数和显式导出的函数都不会被列为可直接改名的目标。

如果客户端支持带版本的[工作区修改](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/types/workspaceEdit.md)，服务器就会在 `documentChanges` 中附上已打开文档的版本号。其他客户端会收到按文档地址分组的 `changes`。多个模块共用一个文件时，语言服务器会先核对各个模块所需的修改是否一致。如果修改一致，服务器就只会发送一组修改，否则服务器会拒绝这次重命名。
