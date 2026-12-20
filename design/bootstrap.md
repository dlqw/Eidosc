# 我们怎样验证 Eidos 编译器的自举过程

项目已经弃用了 [Rust 种子编译器](../src/main.rs)。我们现在会从经过验收的独立 Eidos 工具包开始[重建编译器和运行时](../docs/compiler.md#我们怎样用-eidos-重建编译器)。下文涉及 Cargo 的步骤保留了首次自举的历史过程。

我们在 Windows x64 上进行隔离验收时，会先把 `$sdk` 指向已经解压并且经过核验的 Windows 工具包，再把 `$out` 指向尚未创建的输出目录。[验收脚本](../scripts/bootstrap/selfhost.py)会核对宿主平台、清单和编译器的导入库。随后，脚本会从当前仓库重新收集源码和测试输入。因为 1.3.1 还不能读取 `IO.Clock` 这样的标签，所以脚本会先使用已经核验的旧版内建表、预置定义和标准库来编译当前编译器。这个过渡阶段会单独保存输入清单。进入下一阶段时，脚本会同时切换到新表和新标准库。每一代编译器都会在隔离目录中重新构建运行时。Linux 的原生验收仍将分别在两个目标系统中进行。

```powershell
python -B scripts/bootstrap/selfhost.py --sdk $sdk $out
```

[打包脚本](../scripts/bootstrap/accept.py)会在自举验收完成后读取 [Rust 后端的源码清单](../compiler/src/rust_unit.eidos)。脚本会把生成 Rust 程序所需的源码片段放进工具包，并且把各个文件的摘要写进工具包清单。因为隔离自举只会使用原生后端，所以这些 Rust 片段不会进入自举环境。我们可以用[独立目录测试](../scripts/bootstrap/test_rust.py)核对工具包的完整性。

### 旧版工具包怎样构建使用了选择性导入的编译器

如果旧版工具包既不支持选择性导入，也不支持返回 `()` 的表达式语句，我们就需要按顺序构建两个过渡版本。我们将先取得[选择性导入](https://github.com/dlqw/Eidosc/commit/519a71cb779ad5087c3aeb1062c3b07c3d7b9555)和[表达式语句](https://github.com/dlqw/Eidosc/commit/1202699ebec6ef2ac8c9812b7127cdd35280c350)的提交，再用前一代编译器构建下一代。如果旧版编译器已经支持了选择性导入，我们就可以省略第一个 `--bridge` 参数和对应的提交标识。因为 1.2 工具包已经支持了这两项语法，所以使用该版本时，我们会保留文件元数据和 [1.3.1](https://github.com/dlqw/Eidosc/commit/698ad4158c68c4a6cb0a4dde029f5a2a879d5cc5) 这两个过渡步骤。脚本随后会自动处理 1.4.0 的效应语法。

```powershell
git fetch origin 1202699ebec6ef2ac8c9812b7127cdd35280c350
git fetch origin 4a8c6d5ce03d7a07ac4b9c063aed4adb87da3330
python -B scripts/bootstrap/selfhost.py --sdk --bridge 519a71cb779ad5087c3aeb1062c3b07c3d7b9555 --bridge 1202699ebec6ef2ac8c9812b7127cdd35280c350 --bridge 4a8c6d5ce03d7a07ac4b9c063aed4adb87da3330 --bridge 698ad4158c68c4a6cb0a4dde029f5a2a879d5cc5 $sdk $out
```

[验收脚本](../scripts/bootstrap/selfhost.py)会为每个过渡版本分别提取编译器、标准库和原生运行时的源码。因为当前运行时已经使用了新语法，所以旧版编译器需要先编译同一提交中的运行时。脚本会在各自的 `inputs.json` 中记录源码提交和输入摘要。最后两代编译器会使用当前工作区中的同一份源码。

我们在[自举经验记录](bootstrap-experience.md)中整理了编写编译器和运行时时遇到的便利与困难，并且给出了维护者可以复测的程序和改进建议。

下文中的摘要和完整回归统计来自 1.1.0 版本号更新前的自举验收。因为编译器会把版本号写入命令行输出、语言服务器响应、调试信息和缓存标识，所以更新版本号后，可执行文件的摘要也会改变。我们在复测时会比较同一份源码生成的两代文件。

## 我们怎样保存种子编译器

[快照脚本](../scripts/bootstrap/seed.py)会在捕获阶段通过 Cargo 锁定依赖并构建发布版编译器。脚本会从本次构建的消息中取得编译器和运行时目标文件的位置，再逐个核对目标文件的字节是否已经被编入编译器。因为开发分支可能还有未提交的修改，所以脚本会保存实际参与构建的源码和标准库文件，并且会计算这些文件的 SHA-256 摘要。

我们接下来会在仓库根目录中选择一个尚不存在的输出目录。下列命令会使用当前工具链的本机目标。如果还需要其他目标，我们会在捕获前按照[独立程序的构建说明](../docs/compiler.md#操作系统上的程序怎样独立链接)设置目标列表。

```powershell
$seed = "target/bootstrap/stage0"
python scripts/bootstrap/seed.py capture $seed
python scripts/bootstrap/seed.py verify $seed
python scripts/bootstrap/test_seed.py
```

| 快照内容 | 脚本将怎样使用它 |
| --- | --- |
| `manifest.json` | 清单会记录构建命令、目标平台、编译器和工具版本、运行参数与各文件的摘要。每次运行后，脚本都会打印清单本身的摘要，供开发者与先前保存的值核对。 |
| `bin` 和 `objects` | 脚本会保存种子编译器以及各目标平台的普通运行时和独立运行时。 |
| `source` | 这个目录会保存 Rust 版编译器、构建脚本、依赖锁文件、标准库和运行时的源码。重建 Rust 版编译器仍然需要 Rust 工具链及其依赖。 |
| `fixtures` 和 `results.json` | 脚本会保留输入文件，并且会分别记录程序的标准输出、标准错误、退出状态和错误位置。 |

## 我们怎样比较两个编译器

验证和比较阶段都不需要调用 Cargo。脚本会先核对快照和本机 LLVM 工具，再把测试输入分别复制到两个新目录。两个目录的名称和长度都不同，其中一个目录的名称还包含空格和中文。脚本会关闭对象缓存，离线编译[任务清单](../tasklist.md#第一阶段已经用-eidos-实现了编译器的前端)列出的程序，并且会对多包项目检查锁文件。脚本只会统一错误消息中的输入文件路径，诊断的位置和插入符仍然需要一致。

我们在构建新版本后会执行下面的比较命令。因为旧快照仍然是后续自举的对照依据，所以脚本会拒绝覆盖已有目录。

```powershell
python scripts/bootstrap/seed.py compare $seed --compiler target/release/eidosc.exe
```

[反向测试](../scripts/bootstrap/test_seed.py)会分别改变输出内容、退出状态、错误位置、工具信息和快照文件，验证脚本能否拒绝这些差异。这组测试只会使用临时目录。

## 我们怎样运行 Eidos 前端

编译器现在已经可以通过 [`Process.status`](../docs/compiler.md#程序入口如何确定类型) 显式返回退出码。因为最初的种子编译器还没有这个接口，所以我们会使用支持这个接口的新种子编译器构建[前端项目](../compiler/Eidos.toml)。我们会在仓库根目录运行以下命令。

```powershell
$compiler = ".\target\release\eidosc.exe"
& $compiler build compiler --standalone --locked --offline --no-cache -o target/eidos-front.exe
& .\target\eidos-front.exe tokens compiler/src/main.eidos
& .\target\eidos-front.exe parse examples/readings.eidos
& .\target\eidos-front.exe recover compiler/src/main.eidos
cargo test --locked --test bootstrap
```

[`tokens` 命令](../compiler/src/main.eidos)会逐行输出词法单元的类别、起始位置和结束位置。两个位置都会按字节计算，并且范围不包含结束位置。文件末尾的 `End` 标记会记录文件长度。[诊断模块](../compiler/src/source.eidos)会按 Unicode 标量值计算列号，并且会从 1 开始计算行号和列号。命令成功时会返回退出码 `0`，文件或词法错误会返回 `1`，命令行参数错误会返回 `2`。

接下来，`parse` 命令会输出一棵[语法树](../compiler/src/tree.eidos)。每个节点都会记录类别、起止字节位置、文本和子节点。严格解析遇到第一个错误就会停止。`recover` 命令会在[恢复阶段](../compiler/src/recovery.eidos)尝试补全缺失的分隔符，然后会继续处理后面的声明。如果存在语法错误，程序仍然会返回退出码 `1`。调用方可以分别从标准输出和标准错误取得部分语法树和诊断。

## 我们怎样验证本地项目和名称解析

我们会先在仓库根目录构建前端，再用同一份项目分别验证依赖和名称。因为前端会从源码读取[预声明](../src/prelude.eidos)、[内建签名](../src/builtins.txt)和[标准库](../stdlib)，所以从其他目录启动时，我们需要把 `EIDOS_SYSROOT` 设置为包含这些文件的仓库根目录。

```powershell
& .\target\eidos-front.exe deps examples/weather --offline --locked
& .\target\eidos-front.exe resolve examples/weather --offline --locked
& .\target\eidos-front.exe resolve compiler --offline --locked
```

[项目加载器](../compiler/src/project.eidos)会按名称排序后读取资源、模块和依赖。它会先记录子包，再记录引用子包的包。[摘要模块](../compiler/src/digest.eidos)已经实现了 [BLAKE3 的摘要计算](https://www.ietf.org/archive/id/draft-aumasson-blake3-00.html)。每个字符串都会带有八字节的小端长度前缀，子包则会直接提供 32 字节的摘要。`deps` 命令会逐行列出依赖的模块路径、包名、版本和摘要。`--locked` 选项会要求计算结果与[现有锁文件](../examples/weather/Eidos.lock)一致。

[名称解析器](../compiler/src/resolve.eidos)会在各自的作用域内查找声明，并且会检查包的归属、声明的可见性和不透明类型的构造函数。标准库宏已经使用了独立的名称索引。`resolve` 命令会输出用户项目及其依赖的声明。任务 48 将继续实现远程仓库、锁文件更新和缓存的兼容性检查。

## 我们怎样对照类型推断和效果检查的结果

我们接下来会先用种子编译器重新构建前端，再用这个前端分析[协议示例](../examples/constraints.eidos)和编译器项目。因为前端会从源码读取标准库，所以以下命令会在仓库根目录中执行。

```powershell
& .\target\release\eidosc.exe build compiler --standalone --offline --locked --no-cache -o target/eidos-front.exe
& .\target\eidos-front.exe kinds examples/constraints.eidos
& .\target\eidos-front.exe instances examples/constraints.eidos
& .\target\eidos-front.exe infer examples/constraints.eidos
& .\target\eidos-front.exe infer compiler --offline --locked
$env:EIDOS_TEST_INFER = (Resolve-Path target/eidos-front.exe).Path
cargo test --locked --test bootstrap --test check
Remove-Item Env:EIDOS_TEST_INFER
```

| 命令 | 前端会执行哪些检查 |
| --- | --- |
| `kinds` | [种类检查器](../compiler/src/kinds.eidos)会核对类型参数的种类，并且会拒绝循环的种类方程。 |
| `instances` | [实例检查器](../compiler/src/instances.eidos)会检查协议实例的归属、重叠和先决条件。 |
| `infer` | [类型检查器](../compiler/src/groups.eidos)会按递归组检查用户函数，并且会输出推断的签名。[方法检查器](../compiler/src/methods.eidos)还会核对协议实现。[借用检查器](../compiler/src/regions.eidos)会拒绝把内存块带出回调的代码，并且会检查底层操作是否获得了调用权限。 |

至于[分次传参的示例](../tests/fixtures/effect_union.eidos)，调用方可以在两个参数中的任意一个上允许输入输出。因此，[调用检查器](../compiler/src/application.eidos)会保留尚未确定的效果约束。等调用方传入其余参数后，[求解器](../compiler/src/rows.eidos)才会确定哪些效果能被允许。如果两个参数都要求纯函数，前端就会报告 `E304`。

[自举测试](../tests/bootstrap.rs)会独立构建前端，并且会对照种子编译器的签名和诊断。设置了 `EIDOS_TEST_INFER` 之后，[类型测试](../tests/check.rs)还会用[同一组输入](../tests/support/inference.rs)核对两个编译器的结果。`infer` 会展开宏并检查用户函数的类型。因为 `@noalloc` 和 `@tailrec` 需要检查基本块和调用关系，所以我们还会运行 `ir` 检查这两项约束。

## 我们怎样验证中间表示中的所有权

我们接下来会用前面构建的前端查看[链表示例](../examples/lists.eidos)的基本块，再检查[协议示例](../examples/constraints.eidos)和编译器自身。前端会在输出前验证每个函数。如果验证失败，前端就会把诊断写入标准错误，并且会以状态码 `1` 退出。

```powershell
& .\target\eidos-front.exe ir examples/lists.eidos
& .\target\eidos-front.exe ir examples/constraints.eidos
& .\target\eidos-front.exe ir compiler --offline --locked
$env:EIDOS_TEST_IR = (Resolve-Path target/eidos-front.exe).Path
cargo test --locked --test bootstrap --test check --test diagnostics
Remove-Item Env:EIDOS_TEST_IR
```

[生成器](../compiler/src/lower.eidos)会把每个闭包的捕获值放在显式参数之前。遇到模式匹配时，生成器会先判断构造函数，再取出对应字段。每个分支会把结果交给后继基本块的参数。至于递归调用，生成器会保留被调用函数的名称和签名，所以单个函数内的基本块仍然会构成有向无环图。

| 指令中的标记 | 程序运行时会怎样处理对应的值 |
| --- | --- |
| `take %0` | 当前操作会取得寄存器 `%0` 中的值，并且会清空该寄存器。 |
| `dup %0` | 当前操作会取得一份副本，并且会保留寄存器中的原值。 |
| `drop %0` | 程序会在指定的分支或指令处释放这个值。 |

[所有权分析器](../compiler/src/ownership.eidos)会从各个出口反向计算仍然需要的值。[转移验证器](../compiler/src/transfers.eidos)会从入口正向检查每次使用，核对各条路径到达汇合点时持有的值，并且会拒绝退出时仍持有值的函数。[类型验证器](../compiler/src/verify.eidos)会核对调用效果、参数类型和协议方法。[覆盖检查器](../compiler/src/coverage.eidos)还会检查是否有输入能够到达模式匹配失败的分支。

因为安排所有权转移、删除无用参数和合并范围操作都不会改变基本块的后继关系，所以这些步骤和验证器会共用[控制流分析器](../compiler/src/flow.eidos)计算的拓扑顺序。至于内联，[调用优化器](../compiler/src/saturate.eidos)会在插入基本块之后重新检查控制流。只有本轮刚刚验证过的函数体在优化后保持不变时，编译器才会直接复用原结果。增量检查复用的函数体仍然会经过原来的模块级检查。

[反向测试](../tests/support/ownership.eidos)会直接构造错误的基本块。因为测试会把这些基本块直接送入验证器，所以所有权分析器无法提前修复测试故意引入的错误。至于源码中的性能约束，[分配检查器](../compiler/src/allocation.eidos)会从 `@noalloc` 函数开始追踪调用路径，[尾调用检查器](../compiler/src/tail_calls.eidos)则会检查 `@tailrec` 函数所在的整个递归组。

## 我们怎样验证解释执行和宏展开

我们接下来会在仓库根目录里运行已经构建的前端。前端会从当前目录读取[预声明](../src/prelude.eidos)、[内置函数的签名](../src/builtins.txt)和[标准库](../stdlib)。如果我们从其他目录启动前端，我们会先把 `EIDOS_SYSROOT` 设置为包含这些文件的目录。

```powershell
& .\target\eidos-front.exe interpret examples/staged.eidos
& .\target\eidos-front.exe interpret examples/json_decode.eidos
& .\target\eidos-front.exe interpret examples/network.eidos
& .\target\eidos-front.exe ir compiler --locked --offline
```

[解释器](../compiler/src/machine.eidos)会按基本块中的指令读取寄存器，并且会在普通调用返回时继续执行调用方的指令。遇到尾调用时，解释器会替换当前栈帧。程序可以通过 `--` 后面的参数读取命令行输入，并且可以通过 `Process.status` 指定退出状态。至于文件和网络操作，[运行时](../compiler/src/runtime.eidos)会把请求交给[文件模块](../compiler/src/files.eidos)和[网络模块](../compiler/src/sockets.eidos)。标准库会在回调返回时撤销相应的操作权限。

| 验证对象 | 测试将会核对的行为 |
| --- | --- |
| [宏库的构建](../tests/support/macros.eidos) | [调度器](../compiler/src/schedule.eidos)会先隔离用户声明，再按依赖顺序构建[语法宏](../stdlib/syntax.eidos)和[派生宏](../stdlib/derive.eidos)。测试会用已经构建的宏库重新展开最初的源码，并且会逐项比较展开后的语法树、签名和基本块。 |
| [名称绑定](../compiler/src/hygiene.eidos) | 引号内的全局名称会在定义宏的模块中解析。调用方传入的语法会保留原有的绑定。即使宏拆分了词法单元组，生成的同名局部变量也不能捕获调用方的变量。 |
| [带类型的宏](../compiler/src/by_value.eidos) | 检查器会先确定实参的类型，再把对应的局部变量交给宏。程序在运行时会按源码顺序对每个实参求值一次，包括宏没有使用的实参。检查器还会核对展开结果的类型和借用范围。 |
| [编译期求值](../compiler/src/constants.eidos) | 检查器会拒绝运行时的局部变量和输入输出操作。[求值器](../compiler/src/eval.eidos)会把每次编译期求值限制在 100000 步内，并且会限制调用深度。[常量转换器](../compiler/src/reify.eidos)会把结果写入中间表示。 |
| [对照测试](../tests/bootstrap.rs) | 测试会比较解释器与种子编译器的输出、退出状态和错误位置。测试还会核对时区与区域配置的编号，因为运行时会按这些编号读取相应的数据表。 |

## Windows 上的原生构建实验

我们已经在 Windows x64 上用同一份编译器源码连续重建了两代编译器。我们先用种子编译器构建了第一代 Eidos 驱动，然后用这份驱动构建了第二代。最后，第二代又从相同的源码构建了第三代。第二代和第三代的可执行文件各有 9,814,528 字节，它们的 SHA-256 都是 `80cd6b1af53953c98ff1e8bbc61249fa4b5235cec92d3a520ab66ac0b82964e1`。第三代已经编译并且运行了[读数示例](../examples/readings.eidos)。

这次实验使用了开发机上的 LLVM 和 LLD。[构建驱动](../compiler/src/build.eidos)会通过 `EIDOS_SYSROOT` 读取[标准库](../stdlib)和 [LLVM 模板](../src/llvm)，并且会通过 `EIDOS_RUNTIME_ROOT` 读取任务 34 生成的清单。[目标模块](../compiler/src/targets.eidos)会先检查对象文件的目标架构和 SHA-256，然后[工具链模块](../compiler/src/toolchain.eidos)会将通过检查的字节写入独立的临时目录，再调用链接器。

我们可以在仓库根目录中用下面的命令复测当前版本。我们会先把 `EIDOS_RUNTIME_ROOT` 指向包含 `manifest.json` 和 `objects` 的种子目录。

```powershell
$env:EIDOS_SYSROOT = (Get-Location).Path
& .\target\release\eidosc.exe build compiler --locked --offline --standalone --no-cache -o target\stage1.exe
python scripts/bootstrap/test_native.py target\stage1.exe $env:EIDOS_RUNTIME_ROOT --oracle target\release\eidosc.exe
& .\target\stage1.exe build compiler --locked --offline --standalone --no-cache -o target\stage2.exe
& .\target\stage2.exe build compiler --locked --offline --standalone --no-cache -o target\stage3.exe
Get-FileHash -Algorithm SHA256 -LiteralPath target\stage2.exe,target\stage3.exe
```

因为编译器的源码还在变化，所以这次实验的摘要只适用于当时的源码。我们会在每次重建时比较同一份源码生成的两代产物。[原生测试](../scripts/bootstrap/test_native.py)已经检查了闭包、数组共享、十万个节点的列表、分块文件复制和链接失败后的清理。我们也已经检查了三个目标平台的文件格式。因为开发机上仍然装有 Rust 工具链，而且链接器仍然使用旧运行时的对象文件，所以[任务清单](../tasklist.md)中的隔离构建和跨平台验收仍然需要单独进行。

## 我们怎样验证原生后端

[特化模块](../compiler/src/specialize.eidos)会按照实际使用的类型实例化函数。[多态值的布局模块](../compiler/src/rank.eidos)会保留各个调用点需要的实例，并且[所有权检查器](../compiler/src/verify.eidos)会重新验证转换后的代码。[外部调用模块](../compiler/src/llvm_boundary.eidos)已经使用了[各目标的调用约定](../compiler/src/native_abi.eidos)。

我们已经在 Windows x64 上用新编译器复测了 51 个示例。每个原生程序的结果都已经与种子编译器的解释结果一致。[原生测试](../scripts/bootstrap/test_native.py)还已经检查了外部记录的传参和返回、Windows 的导入表以及两个 Linux 目标的 ELF 程序头。[虚拟机测试](../scripts/bootstrap/linux.py)还会在各自的目标系统中执行 Linux 程序。

我们可以用下面的命令复测[直接编译测试](../tests/direct_llvm.rs)。其中使用计数器的测试会让两个编译器分别生成 LLVM 代码，然后会用同一套测试服务核对分配次数和引用计数。其余测试仍会检查原有的后端。整组测试已经通过了全部 111 项检查。

```powershell
$env:EIDOS_TEST_NATIVE = (Resolve-Path target/stage1.exe).Path
cargo test --locked --test direct_llvm -- --test-threads=4
```

## 我们怎样在 Windows 上隔离 Stage 1

[重建脚本](../scripts/bootstrap/rebuild.py)会先核对种子目录的清单，再把编译器源码、标准库、LLVM 文本模板、对照程序、目标运行时对象、三个 LLVM 工具和五个系统导入库复制到新的目录。脚本会记录每个文件的 SHA-256。只有第一轮构建会启动种子编译器。

随后，[Windows 测试程序](../scripts/bootstrap/windows.py)会为每次验证创建独立的 AppContainer。测试程序没有给容器授予网络能力。容器只会获得输入目录的读取和执行权限以及空白工作目录的修改权限。每次验证开始时，编译器都会尝试读取容器外的同一份样例。只有操作系统返回了 `PermissionDenied`，测试才会继续。因为 [LLVM 获取程序路径时](https://github.com/llvm/llvm-project/blob/llvmorg-22.1.5/llvm/lib/Support/Windows/Process.inc#L182-L195)需要访问上级目录，所以脚本会临时给工具目录分配一个盘符，随后会删除这项映射。

我们已经用 Windows x64 的 Stage 1 通过了四个对照程序的检查、解释执行和原生执行测试。类型错误的诊断和位置已经与种子记录一致。我们还在另一个空目录中将整数从 `17` 改成了 `19`。新程序的摘要已经改变了，并且解释器和原生程序都已经输出了 `19`。

## 两代编译器已经在 Windows x64 上通过了哪些检查

我们在修正了首轮回归发现的问题后，已经从种子快照开始重新执行了隔离构建。两轮重建都使用了 LLVM 22.1.5 和同一份输入文件。我们在比较时保留了产物的全部字节。

| Windows x64 上的构建阶段 | 本次验收记录的 SHA-256 |
| --- | --- |
| Stage 0 的 `manifest.json` | `a4c92a70428f4561a032cbb518fcca6fa2cc0ac41bad3d8ef97423672b946020` |
| Stage 1 的可执行文件 | `8d5cbb47fc56b41aff0bdf2914c07d7c470d3ba3d84687599ba074d841107eba` |
| Stage 2 和 Stage 3 各自的可执行文件 | `6cc223f7be6d4ef9bc789824111248cbe05e0b1b8d7f9a400327985342fef89e` |

[重建脚本](../scripts/bootstrap/rebuild.py)会把每个进程的映像路径记录到 `*.trace.json` 中。除编译器和 Windows 启动的 `conhost.exe` 外，两轮构建都只启动了 `opt.exe`、`llc.exe` 和 `lld-link.exe`。验证程序会在进程执行第一条指令之前核对映像路径和容器权限。两轮构建都没有启动种子编译器、Cargo 或 rustc。

两代编译器都已经通过了四个程序的类型、效果、中间表示、程序摘要、运行输出和退出状态比较。测试还核对了类型错误、效果错误和错误参数。因为中间表示中的临时编号已经一致，所以脚本会直接比较完整的文本。我们还分别在编译器入口文件的开头插入了语法错误。两代编译器都已经在第 1 行第 15 列报告了 `E001`，而且工作目录中没有留下产物。

我们可以在 Windows x64 上运行下面的命令复测。第一个参数会指定已经记录的种子目录。第二个参数会指定尚未创建的输出目录。脚本会在全部检查成功之后写入 `verified.json`。

```powershell
python scripts/bootstrap/rebuild.py $env:EIDOS_RUNTIME_ROOT target/bootstrap-verified
```

因为这轮重建仍然使用了种子清单中的独立运行时对象，所以这次结果只能证明编译器自身已经能够重建。[运行时切换脚本](../scripts/bootstrap/selfhost.py)随后会从源码构建运行时，并且会为两个 Linux 平台分别生成种子编译器。

## 我们怎样先构建不依赖旧运行时的模块

编译器已经支持了 `--freestanding`。我们会先指定目标并且构建不需要动态分配的模块，然后再构建会使用这些服务的程序。指定 `--target` 的非可执行产物不需要旧运行时清单。普通目标文件和静态库可以分别使用 `--emit obj` 和 `--emit lib`。静态库的构建还会调用 LLVM 的 `llvm-ar`。

[宿主接口](../compiler/src/llvm_host.eidos)会检查五个服务。分配器需要提供 `eidos_host_alloc`、`eidos_host_realloc` 和 `eidos_host_free`。另外两个服务 `eidos_host_abort` 和 `eidos_host_putchar` 会处理异常终止和字节输出。编译器会检查每个服务的签名和 `@noalloc` 约束，还会拒绝重复定义以及直接或间接调用自身的服务入口。普通辅助函数仍然可以使用递归。

| 目标 | 运行时对象会提供哪些启动符号 | 启动代码怎样调用程序 |
| --- | --- | --- |
| Windows x64 | [启动代码](../src/llvm/entry_windows.ll)会提供栈探测函数 `__chkstk`。Eidos 模块会提供 `eidos_start`。 | 链接器会将 `eidos_start` 设为入口。该函数会调用程序提供的 `eidos_main`。 |
| Linux x86_64 | [启动代码](../src/llvm/entry_linux.ll)会提供 `_start` 和本地系统调用入口。 | `_start` 会保存初始栈地址，对齐栈指针，然后调用 Eidos 模块中的 `eidos_start`。 |
| Linux AArch64 | [启动代码](../src/llvm/entry_arm.ll)会提供 `_start` 和本地系统调用入口。 | `_start` 会将初始栈地址放入 `x0`，然后调用 Eidos 模块中的 `eidos_start`。 |

我们可以先用 `--freestanding --target TRIPLE --emit runtime` 构建包含启动代码和五项服务的对象，再用 `--standalone --target TRIPLE --runtime-object FILE` 编译并且链接程序。编译器会检查指定对象的文件格式和目标架构，然后只会将这份运行时的字节写入临时链接目录。链接器不会同时引入种子清单中的旧对象。

[构建顺序测试](../scripts/bootstrap/test_runtime.py)已经用[裸机分配器](../examples/freestanding/arena.eidos)验证了这一过程。三个目标都已经链接成功了。Windows 程序已经返回了预期的退出码 `42`。这次测试只会检查启动、分配和退出。任务 46 和 47 还将分别验证完整的操作系统服务和数据处理功能。

```powershell
python scripts/bootstrap/test_runtime.py target/stage1.exe -v
$env:EIDOS_TEST_NATIVE = (Resolve-Path target/stage1.exe).Path
cargo test --locked --test freestanding
```

## 我们怎样从源码构建完整的运行时

[三个运行时项目](../runtime/native)已经共用了内存管理、同步、文件、网络、压缩、宽整数和文本处理代码。Windows 项目会通过[平台模块](../runtime/native/windows.eidos)调用系统服务。两个 Linux 项目会通过[平台模块](../runtime/native/linux.eidos)和启动汇编调用内核。应用程序仍然会使用标准库中的文件、网络、异步任务和内存接口。

因为分配器必须先于程序的堆分配工作，所以[堆管理模块](../runtime/native/heap.eidos)已经用操作系统提供的内存页保存了分配记录。编译器会检查 `@noalloc` 函数调用的辅助函数。[平台接口表](../compiler/src/platform.eidos)会限制 `@platform` 声明的可见性、签名和目标平台。编译器只会在构建运行时对象时生成这些平台操作。`@workspace(n)` 会让运行时入口在每次调用时保留独立的栈空间。最后一个参数必须是 `usize`，编译器会把这块空间的地址传给函数，并且会从对外的调用约定中移除这个参数。该空间的大小必须在 1 到 65,536 字节之间，函数返回后地址就会失效。

我们可以在仓库根目录用下面的命令重建 Windows 运行时和编译器。这里的 `$compiler` 会指向已经支持运行时构建的 Eidos 编译器。两个 Linux 目标会分别使用 `runtime/native/linux-x64` 和 `runtime/native/linux-arm64`，并且会将目标改为 `x86_64-unknown-linux-gnu` 和 `aarch64-unknown-linux-gnu`。

```powershell
$target = "x86_64-pc-windows-msvc"
& $compiler build runtime/native/win64 --offline --locked --freestanding --target $target --emit runtime -o target/runtime.o
& $compiler build compiler --offline --locked --no-cache --standalone --target $target --runtime-object target/runtime.o -o target/next.exe
python scripts/bootstrap/test_runtime.py target/next.exe -v
```

[运行时测试](../scripts/bootstrap/test_runtime.py)已经在空目录中分别构建了三个目标的运行时。测试已经核对了 43 个 `eidos_rt_` 接口、宿主服务和系统依赖。两个 Linux 对象都只需要程序提供 `eidos_main`。Windows 程序只会从系统动态库导入函数。[综合程序](../tests/fixtures/runtime_services.eidos)已经在 Windows x64 和两个使用 QEMU 的 Linux 虚拟机中返回了 `Some(true)`。Windows 的两次编译器构建已经生成了相同的可执行文件，随后每代编译器生成的运行时对象也已经逐字节一致。这次本地检查仍然可以访问主机上的开发工具。任务 49 会单独验证隔离环境中的完整重建。

## 运行时怎样读取数据文件

编译器会从项目清单中读取[十六进制数据](../runtime/native/data)，并且会在解码之前核对小写十六进制文本的 SHA-256。编译器会忽略文件首尾的空白，并且会把解码后的字节放入按 16 字节对齐的私有常量。正常构建只需要仓库中的数据和 Eidos 源码。只有更新数据时才需要用 Python 3.13 运行下表的生成器。生成器会先检查源档案的 SHA-256，再同时生成原有工具和新运行时使用的表。

| 数据版本 | 生成器将读取的档案 | 项目已经保留的许可 |
| --- | --- | --- |
| Unicode 17.0.0 | [字符属性生成器](../runtime/generate_unicode.py)会读取 [UCD.zip](https://www.unicode.org/Public/17.0.0/ucd/UCD.zip)。 | [Unicode 许可](../runtime/UNICODE-LICENSE.txt) |
| IANA 2026f | [时区生成器](../runtime/generate_zones.py)会读取 [tzdata 2026.6](https://pypi.org/project/tzdata/2026.6/) 的通用 wheel 文件。 | [时区数据许可](../runtime/TZDATA-LICENSE.txt) |
| Unicode CLDR 49.0.0 | [区域生成器](../runtime/generate_locales.py)会读取 [CLDR JSON 49.0.0 的源码压缩包](https://github.com/unicode-org/cldr-json/archive/refs/tags/49.0.0.zip)。 | [CLDR 许可](../runtime/CLDR-LICENSE.txt) |

我们已经在 Windows x64 上运行了下表的对照测试。每个脚本的前三个参数依次为存档中的种子编译器、新编译器和新运行时对象的路径。

| 脚本 | 测试已经核对的内容 | 第四个参数 |
| --- | --- | --- |
| [压缩测试](../scripts/bootstrap/test_codec.py) | 测试已经比较了 20,387 个用例的输出字节、解压上限和错误位置。 | 该脚本无需其他参数。 |
| [浮点测试](../scripts/bootstrap/test_floats.py) | 测试已经在两种精度下核对了 56,853 个输入的解析和最短十进制表示。 | 该脚本无需其他参数。 |
| [整数测试](../scripts/bootstrap/test_integers.py) | 测试已经用种子运行时和 Python 整数核对了 60,724 个结果，其中包括 65,535 位的有符号和无符号整数。 | 该脚本无需其他参数。 |
| [字符测试](../scripts/bootstrap/test_unicode.py) | 测试已经核对了 405,840 个结果，其中包括官方规范化和字素边界用例。 | 脚本会读取 UCD 压缩包。 |
| [时区测试](../scripts/bootstrap/test_zones.py) | 测试已经核对了 94,343 个偏移值，其中包括历史切换前后的毫秒值和未来的夏令时规则。 | 脚本会读取 tzdata 的 wheel 文件。 |
| [区域测试](../scripts/bootstrap/test_locales.py) | 测试已经核对了 1,767 个标签的解析结果，并且已经用 57 个数字样本和 3 个日期验证了有效标签。 | 该脚本无需其他参数。 |

我们随后已经用 Eidos 编译器对新运行时执行了全部 10 组[独立程序测试](../tests/standalone.rs)。Windows 的调试程序已经生成了带有局部变量和字段偏移的 PDB 文件。两个 Linux 目标的 DWARF 记录已经通过了 `llvm-dwarfdump --verify` 的检查。我们可以将 `EIDOS_TEST_NATIVE` 设为新编译器的完整路径，并且将 `EIDOS_TEST_RUNTIME_DIR` 设为包含三个 `TRIPLE.o` 文件的目录，然后运行 `cargo test --locked --test standalone`。这里的 Cargo 只会运行旧项目的测试驱动程序。

## 任务 48 的工具兼容性检查

我们已经在 Windows x64 上用 Eidos 编译器重建了下表涉及的编译器和运行时。测试程序会从 `EIDOS_TEST_NATIVE` 读取待测编译器的路径。我们将继续使用 Rust 版本的库作为对照。因为库接口测试会直接调用该库，所以单独通过这些测试并不能证明新编译器已经实现了同一功能。

| 检查项目 | 已经验证的行为 |
| --- | --- |
| [文件和进程服务](../docs/system.md) | Windows 和两个 Linux 虚拟机已经分别验证了硬链接的身份、原子替换和进程输出重定向。调用方只会收到路径、文本标识和退出状态。 |
| [本地依赖和对象缓存](../tests/project.rs) | 普通解析会保留兼容版本，`lock` 会重新选择版本。测试已经逐字节比较了锁文件。编译器会根据 LLVM 工具版本、目标、各项参数和输入计算缓存键，并且会在读取时检查文件摘要。链接失败时，编译器不会发布新条目。 |
| [调试和报告](../tests/debug.rs) | 测试已经在 Windows 上核对了 PDB，并且已经用 `llvm-dwarfdump` 验证了两个 Linux 目标的调试信息。内存报告会记录代码生成时的静态选择，开启报告不会改变 LLVM 文本。向量化报告会重新运行优化器。 |
| [泛型特化](../tests/specialization.rs) | 同一泛型定义超过预算后，编译器会比较参数、返回类型和生成的指令。布局和指令相同的实例可以共用函数体，各个实例仍然会使用自己的调用表。测试已经核对了不同协议实例的结果、百万次递归和相互尾调用。 |
| [查询和展开](../scripts/bootstrap/test_native.py) | 测试已经逐字节比较了常量、宏和图操作示例的展开结果，并且已经核对了指定入口和含有空字符串的程序参数。 |
| [格式化](../tests/format.rs) | 格式化器会保留注释和字符串，并且会复核词元与语法。项目编辑会在替换前核对文件身份和文本。测试已经验证了依赖包、只读文件和硬链接的保护。每次文件替换都是原子的，但是多个文件的替换没有共同的事务。 |
| [向量指令](../compiler/src/simd_machine.eidos) | 编译器会在发布产物之前验证每个标注了 `@requireSimd` 的函数。目标文件的检查会调用 `llvm-objdump`。测试已经核对了两种 Linux 架构的汇编、目标文件和缓存命中，并且已经确认了优化器消除向量运算时会出现 `E602`。 |
| [检测器](../compiler/src/sanitizer.eidos) | 显式的 `--sanitize` 选项会让 LLVM 在生成目标文件时插入检测代码。只有链接这类可执行文件时才会引入 Clang 驱动、平台的启动代码和检测器运行库。编译器会用 `llvm-objcopy` 调整运行时副本的入口，独立构建会拒绝检测器选项。Windows 上的地址检测示例已经运行成功，Linux 目标已经通过了两种检测器的对象检查。 |
| [静态库](../tests/direct_llvm.rs) | 编译器会在调用方指定入口后加入运行时，并且会为 Windows 的链接器写入系统导入库的名称。主机程序已经成功链接了带入口的静态库。 |
| [软件包和依赖](../tests/remote.rs) | 新旧编译器已经交替发布了四个版本，并且已经逐字节比较了软件包、索引和传递依赖的锁文件。编译器会先检查文件清单和摘要，再用 `File.publish` 发布整个目录。编译器在离线读取时会重新检查缓存文件。 |
| [HTTPS 下载](../scripts/bootstrap/test_registry.py) | 本机测试服务器已经使用了临时证书。编译器已经拒绝了未受信任的证书和跳转响应，随后已经在指定证书后下载了软件包。测试程序已经在移除下载工具后用离线模式执行了程序。 |
| [语言服务器](../tests/lsp.rs) | 两个编译器已经在 Windows x64 上分别通过了 29 项进程测试。测试已经覆盖了增量编辑、未保存的依赖文件、跨模块导航、宏补全、签名提示、字段定位和重命名。 |
| [警告](../compiler/src/warnings.eidos) | 检查、解释和原生运行已经给出了与旧编译器逐字节相同的 `W103` 和 `W104` 诊断。编译器会在生成中间表示前排除模式检查已经判定为不可达的分支。 |

[语言服务器](../compiler/src/lsp.eidos)会通过标准输入和输出交换消息。[读取线程](../compiler/src/rpc_wire.eidos)会检查消息长度，并且会接收取消请求。编辑器提交增量修改时，[文档管理器](../compiler/src/editor.eidos)会检查版本和 UTF-16 位置。因为编辑中的源码可能没有通过类型检查，所以[语法恢复](../compiler/src/lsp_analysis.eidos)得到的结果只能用于只读查询。[重命名](../compiler/src/lsp_rename.eidos)会在内存里重新检查项目，并且会逐个确认标识符在修改前后仍然指向同一处声明。

[下载器](../compiler/src/registry_transport.eidos)只会在需要通过 HTTPS 获取缺失文件或更新索引时启动 [curl](https://curl.se/docs/manpage.html)。这个独立进程可能依赖 C 运行库。我们可以用 `EIDOS_CURL` 指定程序路径，并且可以用 `EIDOS_REGISTRY_CA_FILE` 指定私有证书颁发机构的 PEM 文件。下载器会保留证书验证并且会拒绝跳转。它会把索引限制在 1 MiB 以内，并且会把单个包限制在 32 MiB 以内。因为[本机的 HTTP 下载](../compiler/src/registry_http.eidos)只允许回环地址，所以这个分支会直接使用 Eidos 的网络服务，按照 [HTTP 消息格式](https://www.rfc-editor.org/rfc/rfc9112.html)读取字节并且检查分块边界。离线自举不会调用 curl。只有 HTTPS 测试的证书生成步骤会使用 OpenSSL 命令行工具。

两个 Linux 虚拟机已经分别运行了文件替换和进程重定向测试。调试信息、泛型、检测器和向量指令的测试使用了 Windows 主机上的编译器。任务 49 会在两个 Linux 目标上分别重建编译器并且执行完整回归。

### Rust 兼容后端已经通过了 Windows x64 测试

[Eidos 编译器](../compiler/src/rust_unit.eidos)会从特化后的中间表示生成独立的 Rust 源文件。我们可以用 `eidosc emit examples/readings.eidos --emit rust -o readings.rs` 导出源码。导出时，编译器会从 `EIDOS_SYSROOT` 读取所需的 Rust 支持代码。我们已经在删除原始输入并且禁用编译器进程中的 `RUSTC` 后，单独编译并且运行了导出的源码。

只有显式选择 `--backend rust` 并且要求生成机器码、汇编或 LLVM 中间表示时，[兼容驱动](../compiler/src/rust_driver.eidos)才会启动 `RUSTC` 指定的程序或 `rustc`。这条路径会使用 Rust 标准库和宿主的链接环境。独立模式会拒绝兼容后端。自举过程不会读取 Rust 模板。

我们已经用 `rustc --emit metadata` 检查了 56 个单文件示例和两个项目。[6 组兼容测试](../scripts/bootstrap/test_rust.py)已经核对了独立源码、15 个标准库示例、两种百万次尾调用、程序参数和退出状态、5 种输出格式以及工具失败时的输入保护。[项目测试](../tests/project.rs)已经通过了全部 37 项检查，其中天气项目已经分别用两个后端运行过了。

[宏测试](../tests/macros.rs)已经验证了 96 次连续绑定。编译器会分别统计每次调用的求值步数和整个展开过程生成的语法节点数与文本字节数。[原生测试](../scripts/bootstrap/test_native.py)已经验证了中间表示中的节点复用开关，并且已经验证了同一清单的硬链接会触发依赖循环诊断。因为 Windows 应用容器有时没有权限读取父目录的完整路径，所以[项目加载器](../compiler/src/project.eidos)会比较文件标识，错误消息仍然会列出依赖路径。

当用户用 `--link` 提供外部对象并且没有指定独立模式或运行时对象时，[宿主链接器](../compiler/src/hosted.eidos)会使用 Clang 和宿主启动代码，因此这类程序可能依赖 C 运行库。现有的[终端适配器](../packages/game-tui/terminal.c)已经通过了这种链接方式的回放测试。用户可以用 `--standalone --link FILE` 直接链接独立对象。我们已经在禁用 Clang 和 `llvm-objcopy` 后用这种方式运行了[外部调用测试](../tests/abi.rs)中的结构体示例。

## 任务 49 已经验证了三个平台的独立重建

[切换脚本](../scripts/bootstrap/selfhost.py)会先验证任务 44 产生的两个编译器和输入文件的 SHA-256，再把任务 44 的 Stage 2 编译器放进各自的 Windows 应用容器。每个容器都会用 `--freestanding --emit runtime` 编译一个[运行时项目](../runtime/native)，然后会用 `--standalone --runtime-object` 把新对象和编译器链接在一起。脚本会拒绝包含旧对象、旧运行时清单或 Rust 源码的输入。

我们会把每个平台的新种子编译器放入另一个干净的环境。因为新环境里没有初次构建的目标文件，所以编译器需要重新生成运行时，才能编译下一代编译器。我们会为第二次重建重新准备环境，并且只会从第一次重建中取出编译器。每次构建都会使用锁文件、离线模式和 `--no-cache`。脚本会分别记录编译器和运行时对象的 SHA-256、输入文件清单以及子进程的名称和参数。

我们在 Windows x64 主机上会先设置 `$work`，使它指向保存验收结果的目录。下列命令会读取[任务 44 的重建目录](../scripts/bootstrap/rebuild.py)，并且会创建新的输出目录。

```powershell
python scripts/bootstrap/selfhost.py "$work/rebuild" "$work/switch"
```

| 平台 | 构建时会执行的外部程序 | 启动和平台调用会使用的代码 |
| --- | --- | --- |
| Windows x64 | 编译器会执行 `opt`、`llc` 和 `lld-link`，并且会读取 Windows SDK 中的系统导入库。 | [运行时](../runtime/native/windows.eidos)会调用 Windows 系统服务。[栈探测汇编](../src/llvm/entry_windows.ll)会提供 `__chkstk`。 |
| Linux x86_64 | 编译器会执行 `opt`、`llc` 和 `ld.lld`。 | [x86_64 汇编](../src/llvm/entry_linux.ll)会处理初始栈、系统调用和线程入口。 |
| Linux AArch64 | 编译器会执行 `opt`、`llc` 和 `ld.lld`。 | [AArch64 汇编](../src/llvm/entry_arm.ll)会处理初始栈、系统调用和线程入口。 |

Windows x64 实机上的两次重建已经生成了相同的编译器和相同的运行时。两个 PE 文件都只导入了 `kernel32.dll`、`shell32.dll`、`ws2_32.dll`、`bcrypt.dll` 和 `api-ms-win-core-synch-l1-2-0.dll`。两个编译器都已经通过了类型、效果、诊断、解释执行、中间表示和原生程序的检查。编译器会在损坏的入口源码的第一行第十五列报告 `E001`，并且不会生成文件。测试把整数从 17 改为 19 后，解释器与重新编译的程序都已经输出了 19。

### Linux 虚拟机怎样隔离构建和测试

[工具准备脚本](../scripts/bootstrap/guest_tools.py)会从本地缓存读取 Alpine 的 Linux 内核及工具包。用户只有指定 `--download` 时才会触发下载。脚本会按[固定的 SHA-256 清单](../scripts/bootstrap/alpine.json)检查每个输入，再从包中取出指定的命令及其共享库。因为发行版会替换旧软件包或内核，所以我们需要保留已经验证过的缓存。脚本会拒绝摘要不符的下载。

[虚拟机启动脚本](../scripts/bootstrap/linux.py)会用 QEMU 启动没有网卡的虚拟机。每一轮都会使用新的内存文件系统。[虚拟机内的验证程序](../scripts/bootstrap/guest.sh)会把源码、种子编译器、LLVM 工具和工具需要的共享库以只读方式挂载到构建目录。它会在这个目录中用 `chroot` 运行编译器，并且会在外面用 `strace` 核对进程。BusyBox、`strace`、`llvm-nm` 和 `llvm-readobj` 只供验证程序使用。LLVM 工具和部分验证程序会使用 musl。编译器和独立程序本身不会链接 musl。验证程序会拒绝含有动态解释器、动态段、所需共享库或未解析符号的 ELF 文件，并且会核对运行时导出的完整符号集合。

我们首次用 2,560 MiB 的 AArch64 虚拟机重建编译器时，`opt` 已经完成了优化，但是 `llc` 在生成目标文件时收到了 `SIGKILL`。因为当时的记录没有保留内核消息，所以我们无法仅凭信号确定原因。[虚拟机启动脚本](../scripts/bootstrap/linux.py)现在会为 AArch64 的重建和行为检查默认分配 4,608 MiB 内存。我们可以通过 `--memory` 为每台虚拟机单独指定内存大小。验证程序遇到意外退出时会输出最近的内核消息。

我们会先为各个架构准备内核和工具，再构建两代编译器，并且会分别运行[行为测试](../scripts/bootstrap/guest_test.sh)。下面的示例会使用 Windows 的硬件虚拟化功能运行 x86_64，并且会用 QEMU 的 TCG 模拟 AArch64。变量 `$qemu` 会指向 QEMU 的安装目录。

```powershell
foreach ($arch in "x86_64", "aarch64") {
    $dir = "$work/tools-$arch"
    python scripts/bootstrap/guest_tools.py $arch "$work/cache" $dir --download
    if ($LASTEXITCODE) { throw "Tool verification failed" }
    $kernel = if ($arch -eq "aarch64") { "Image" } else { "x86_64-vmlinuz" }
    $accel = if ($arch -eq "aarch64") { "tcg" } else { "whpx" }
    $vm = @($arch, "--kernel", "$dir/$kernel", "--tools", "$dir/$arch-tools.tar",
            "--qemu", "$qemu/qemu-system-$arch.exe", "--accel", $accel, "--timeout", "28800")
    python scripts/bootstrap/linux.py "$work/switch" "$work/$arch" @vm
    if ($LASTEXITCODE) { throw "Rebuild failed" }
    python scripts/bootstrap/linux.py "$work/switch" "$work/test-$arch" @vm --regression "$work/$arch"
    if ($LASTEXITCODE) { throw "Regression failed" }
}
```

[Linux 回归脚本](../scripts/bootstrap/linux_cases.py)会复用[原有的测试输入和结果](../tests/cross_linux.py)，并且会在另一次启动后使用第二代编译器。我们可以通过 `--jobs` 把用例分配给多个独立的虚拟机。每台虚拟机都会从源码重新构建运行时，并且会核对它的摘要。因为其中五项外部函数测试需要调用方提供的对象，所以测试驱动程序会单独用 `zig cc` 编译原有的 C 测试文件，并且会拒绝引用 Eidos 接口以外符号的对象。这些文件只会进入回归测试镜像。向量指令的检查还会使用 `llvm-objdump`。[测试进程](../scripts/bootstrap/guest_cases.sh)会通过回环接口通信，并且会用普通用户的身份检查被拒绝的文件访问。

### 首轮回归发现的问题

[多态返回值](../tests/fixtures/quantified_results.eidos)曾经触发过变量名冲突。因为外层参数的名字和内层 `forall` 参数的名字相同，所以声明中的两个不同参数被当成了同一个类型。[签名生成器](../compiler/src/signatures.eidos)现在会先收集整份签名里已经使用的名字，再给外层变量命名。[特化阶段](../compiler/src/rank.eidos)会为纯函数返回的多态值和元组字段选择对应的具体类型。解释器会在[多态字段](../tests/fixtures/open_fields.eidos)被使用时确定它的具体类型。

[高阶函数测试](../tests/fixtures/ranked_effects.eidos)曾经在输出两行后崩溃。因为调用方和被调用方对带有效果转换的参数采用了不同的存储顺序，所以调用方会取出错误的函数。[适配器](../compiler/src/adapters.eidos)现在会让这些参数共用同一份布局，并且会按各自的声明恢复效果。普通函数和回调的类型标识仍然会区分效果。

在 Windows x64 上，[最大宽度整数测试](../tests/fixtures/max_integer.eidos)会把 65,535 位整数转换为 8,192 个字节。LLVM 在探测栈空间前把数组地址保存在了 `R11` 中。因为旧探测代码覆盖了这个寄存器，所以探测后的数组写入失败了。[Windows 启动汇编](../src/llvm/entry_windows.ll)和[种子运行时](../runtime/standalone/windows.rs)现在都会保存并恢复 `R10` 和 `R11`。这四个用例都已经通过了[解释执行和原生执行的对照测试](../scripts/bootstrap/test_native.py)。

### 我们怎样核对结果和整理工具包

[联合验收脚本](../scripts/bootstrap/accept.py)会重新读取各平台的构建记录并且检查文件。每个 Linux 目标的两代编译器都要给出相同的 23 项结果。因为不同平台的指令和对象格式存在差异，所以我们只在同一平台内逐字节比较编译器、运行时和示例程序。跨平台比较会核对四个示例的类型、中间表示和标准输出。脚本还会逐项核对回归记录，检查所有分组是否覆盖了全部用例。任一项失败时，脚本都会在创建工具包之前停止。[反向测试](../scripts/bootstrap/test_accept.py)已经验证了摘要错误、重复记录、缺失用例和中间表示差异的处理。

```powershell
python scripts/bootstrap/test_accept.py
python scripts/bootstrap/accept.py "$work/switch" "$work/dist" --x86_64 "$work/x86_64" "$work/test-x86_64" --aarch64 "$work/aarch64" "$work/test-aarch64"
```

每个工具包的 `bin` 目录会包含本机第二代编译器。工具包还会收录三个平台各自编译的运行时对象、编译器和运行时源码、标准库、LLVM 片段、数据、许可和文件摘要。我们从 Windows 把 Linux 工具包复制到 Linux 后，需要用 `chmod +x bin/eidosc` 设置执行权限。用户需要单独安装 LLVM 和 LLD。Windows 用户还需要提供 Windows SDK 的系统导入库。独立工具包不含用于生成 Rust 源码的模板。选择兼容后端时，用户可以将 `EIDOS_SYSROOT` 指向包含相应模板的完整源码目录。

### 修正后的验收结果

我们在 Windows x64 上已经执行了两轮 `cargo test --locked --no-fail-fast`。第一轮使用了仓库默认的参考实现。第二轮把 `EIDOS_TEST_NATIVE`、`EIDOS_TEST_INFER` 和 `EIDOS_TEST_IR` 指向了第二代编译器，并且把 `EIDOS_RUNTIME_ROOT` 指向了新运行时的清单目录。两轮测试的用例名称完全相同，每轮都通过了 647 项测试，没有忽略或过滤任何用例。因为直接调用 Rust 库的单元测试仍然会验证参考实现，所以只有读取了上述变量的测试才会调用第二代编译器。我们已经在独立的隔离环境中另外核对了自举时执行的外部程序。

Windows x64 实机已经用修正后的编译器和运行时通过了两代重建，并且已经通过了 33 项专项测试。这些测试包括四项种子检查、十六项原生程序测试、六项运行时构建测试、一项 HTTPS 下载测试和六项 Rust 兼容性测试。因为兼容性测试和参考结果对照需要外部工具，所以测试驱动程序会在独立构建环境之外调用它们。

| Windows 上的对照测试 | 第二代编译器和新运行时已经通过的检查 |
| --- | --- |
| [压缩](../scripts/bootstrap/test_codec.py) | 测试已经逐一核对了 20,387 个用例的压缩字节或错误结果。 |
| [整数](../scripts/bootstrap/test_integers.py) | 测试已经核对了八种宽度的 60,724 项结果。 |
| [浮点](../scripts/bootstrap/test_floats.py) | 测试已经分别用两种精度核对了 56,853 个用例。 |
| [区域](../scripts/bootstrap/test_locales.py) | 测试已经对照了 1,767 个区域键、57 个样本和三个日期。 |
| [时区](../scripts/bootstrap/test_zones.py) | 测试已经核对了 94,343 个时区偏移量。 |
| [Unicode](../scripts/bootstrap/test_unicode.py) | 测试已经核对了 405,840 项结果。 |

Linux x86_64 和 Linux AArch64 虚拟机上的两代编译器都已经分别通过了 23 项行为检查。在每个架构上，两代编译器的检查结果完全相同。四个对照程序的类型、中间表示和标准输出也已经与 Windows 的结果一致。两个架构的第二代编译器都已经通过了全部 78 项回归测试。[联合验收脚本](../scripts/bootstrap/accept.py)已经逐项核对了每台虚拟机的原始串口记录，并且已经核对了种子编译器、运行时和工具的摘要。我们还在两个架构上单独检查了 `open_fields`、`ranked_effects`、`quantified_results` 和 `max_integer` 的回归记录。

### 三个平台的两轮构建已经生成了哪些文件

我们在 Windows x64 实机、使用 WHPX 的 Linux x86_64 虚拟机和使用 QEMU TCG 的 Linux AArch64 虚拟机中，分别从源码重建了两代编译器和运行时。Windows 的 LLVM 和 LLD 版本是 22.1.5，Linux 的版本是 22.1.3。AArch64 虚拟机在增加内存后已经用原来的优化参数完成了两轮构建。我们已经逐字节核对了每个平台上两代编译器和运行时对象的内容。下表记录了每对文件共同的 SHA-256 摘要。

| 平台 | 两代编译器 | 两代运行时对象 |
| --- | --- | --- |
| Windows x64 | `a9b1795e100cfc41f34a8ef36a2fea1f356c8f86c642fd58dd21d8c903b39346` | `f6533b7dd7300a99013af744dc933509b4bc1f6972584107cd07a394390aab5b` |
| Linux x86_64 | `fe8c22051edfc30451ad87dc1e2866fc62aaba57a09385a72fc115f50a1799a1` | `2c3c05e8dba466f30ff3c5c7a25d8da3fe4ff979824bd62514131f5d5a77cf4f` |
| Linux AArch64 | `03ca043b7b3716cb57bee28cbd21aac00b97205ae8de8bc27721773314851f1e` | `f99670f3e6a3b18f2a9fe6980151d029e4fcd094d75de51ee895afb75773999d` |

### 独立工具包已经通过了哪些检查

[验收脚本](../scripts/bootstrap/accept.py)已经生成了三个本地工具包。我们已经核对了每份压缩包中的 319 个文件，并且已经从每个工具包中取出了该平台的编译器。我们在各自的系统中使用工具包的根目录作为当前目录，既没有设置 `EIDOS_SYSROOT`，也没有设置 `EIDOS_RUNTIME_ROOT`。两个 Linux 工具包各自使用了新启动的离线虚拟机。

三个编译器都已经检查了工具包中的编译器源码，并且用清单中的运行时对象编译了[示例程序](../examples/readings.eidos)。三个程序都已经输出了 `(42, [3, 7], [42, 43, 44])`。Windows 程序只导入了系统动态库。两个 Linux 程序都没有动态解释器或动态库依赖。Windows 工具包还已经为两个 Linux 架构分别生成了同一示例的 ELF 文件，两个文件的架构和依赖都已经通过了检查。我们已经在[使用说明](../docs/compiler.md#我们怎样使用独立工具包)中记录了复测命令。
