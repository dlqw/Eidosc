# 维护者怎样验证自举编译器

维护者在 1.7.0 中可以使用[自举脚本](../scripts/bootstrap/native_stages.py)分别重建三个目标。维护者需要先准备与宿主架构匹配的工具包、LLVM 和链接器，并且需要为输出指定一个新目录。脚本会依次构建三代运行时和编译器，然后核对后两代产物的摘要，并且使用最后一代编译器检查自身源码。每个目标只会和自身的前一代比较。

```sh
python scripts/bootstrap/native_stages.py /path/to/sdk/bin/eidosc linux-x64 /path/to/build
```

维护者在 Windows x64 上需要选择 `win64`，在 Linux AArch64 上需要选择 `linux-arm64`。维护者还需要使用相应平台的种子编译器。

## 维护者怎样比较检查耗时

我们可以用[对照程序](../scripts/bootstrap/test_fields.py)比较两个自举编译器。我们先把新版和旧版编译器的路径分别赋给 `$compiler` 和 `$previous`，再在仓库根目录执行下面的命令。程序会复制当前编译器的源码，并且会让两个版本交替检查同一份副本。每轮检查都会启动新进程，下一轮会交换两个版本的执行顺序。程序会分别报告类型求解、中间表示生成和完整检查等耗时的中位数。这些时间都没有计入原生代码生成和链接。

```powershell
python -B scripts/bootstrap/test_fields.py $compiler --baseline $previous --original-only --samples 6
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
