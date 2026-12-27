# 命令行程序怎样访问宿主系统

[系统信息示例](../examples/system_info.eidos)会先读取当前工作目录，再统计目录中的直接子项。随后，程序会检查环境变量 `EIDOS_PROFILE` 是否存在，并且会检查宿主能否提供当前时间和随机种子。程序不会输出环境变量的值。

```powershell
eidosc interpret examples/system_info.eidos
eidosc run examples/system_info.eidos
```

不同工作目录中的项目数量可能会变化。因为这些操作会依赖当前进程的状态，所以编译器会根据[具体接口](api.md)记录 `IO.Environment` 或 `IO.FileRead` 等效应，并且会拒绝在 `@eval` 中执行这些操作。

## 程序怎样读取环境变量

[环境变量接口](../stdlib/system.eidos)会保留缺少变量和变量值为空之间的区别。`Env.get` 会把缺少变量视为错误。配置项允许省略时，程序可以使用 `Env.lookup`。

| 变量的状态 | `Env.get(name)` 的返回值 | `Env.lookup(name)` 的返回值 |
| --- | --- | --- |
| 变量已经被设为 `"test"`。 | `Ok("test")` | `Ok(Some("test"))` |
| 变量已经被设为空字符串。 | `Ok("")` | `Ok(Some(""))` |
| 变量没有被定义。 | `Err(NotFound)` | `Ok(None)` |
| 变量名为空或者包含等号或空字符。 | `Err(InvalidName)` | `Err(InvalidName)` |

## 程序怎样操作目录

`Directory.current()` 会返回当前工作目录。`Directory.list(path)` 会返回直接子项的名称，结果会按文本升序排列，并且会排除 `.` 和 `..`。空目录会返回 `Ok([])`。如果一个名称无法被转换成有效的 Unicode 文本，整个操作就会返回 `Err(InvalidEncoding)`，调用者不会收到一个缺少部分文件的列表。

`Directory.create(path)` 只会创建指定的一层目录。路径已经存在时，调用者会收到 `Err(AlreadyExists)`。`Directory.removeEmpty(path)` 只会删除空目录。如果目录仍然包含文件，调用者就会收到 `Err(NotEmpty)`。`File.remove(path)` 会删除指定的文件。上述操作都会返回 `Result(System.Error, a)`。[文件读写接口](files.md)则会使用 `File.Error` 报告流的打开、读写和关闭错误。

[文件服务](../stdlib/file.eidos)还会提供以下四项操作。调用者只会传入路径，操作系统的句柄和调用编号都会保留在运行时内部。

| 操作 | 调用者将收到的结果 |
| --- | --- |
| `File.canonicalPath(path)` | 运行时会打开已有文件或目录，并且会返回解析符号链接后的绝对路径。Linux 运行时会读取 `/proc/self/fd`，所以运行环境需要挂载 proc 文件系统。Windows 的 Eidos 运行时已经封装了[扩展长度路径](https://learn.microsoft.com/en-us/windows/win32/fileio/maximum-file-path-limitation)的转换。运行时会先调用 [GetFullPathNameW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfullpathnamew) 解析长路径，随后会为驱动器路径或网络路径添加相应的前缀。 |
| `File.identity(path)` | 运行时会返回一个可供相等比较的文本标识。同一文件的硬链接会得到相同的标识。因为系统可能在删除文件后重新使用标识，所以调用者应当在文件仍然存在时完成比较。 |
| `File.sync(path)` | 运行时会请求系统将该文件的数据同步到存储设备，并且会报告同步失败。该操作不会同步父目录。 |
| `File.prepareEdit(original, temporary)` | 格式化器在写好临时文件后会调用这个接口。运行时将会拒绝只读文件和目录，并且会在 Linux 上把原文件的所有者、组和其他用户的读写执行权限复制到临时文件。这个操作不会复制文件所有权、访问控制列表或特殊权限位。 |
| `File.replace(src, dest)` | 运行时会把源文件移动到目标路径，并且会原子替换已有的目标文件。跨文件系统的操作将会失败。任何一条路径为空或含有空字符时，接口都会返回 `Err(System.InvalidPath)`。 |
| `File.publish(src, dest)` | 运行时会将文件或目录原子地移动到尚未使用的目标路径。目标已经存在时，运行时会保留源和目标，并且会报告冲突。Windows 版本会调用 `MoveFileExW`，Linux 版本会使用 [renameat2](https://man7.org/linux/man-pages/man2/rename.2.html) 的 `RENAME_NOREPLACE` 选项。 |
| `File.withExclusive(path, action)` | 运行时会在打开或者创建锁文件后取得排他锁，随后会调用 `action()`。回调返回后，运行时会关闭文件并且释放锁。回调无法取得原生句柄。Windows 版本会使用 [LockFileEx](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-lockfileex)，Linux 版本会使用 [flock](https://man7.org/linux/man-pages/man2/flock.2.html)。因为 Linux 上的锁需要进程之间相互配合，所以写入同一索引的程序都需要先锁定同一个文件。 |

替换成功后，原有的硬链接仍然会指向先前的文件。

[宿主实现](../runtime/system.rs)会在 Windows 上通过 [FindFirstFileW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-findfirstfilew) 开始枚举，并且会把 [WIN32_FIND_DATAW](https://learn.microsoft.com/en-us/windows/win32/api/minwinbase/ns-minwinbase-win32_find_dataw) 中的宽字符名称转换为 UTF-8。Linux 的 64 位实现会通过 [readdir](https://man7.org/linux/man-pages/man3/readdir.3.html) 读取目录项。程序如果只需要合并或拆分路径，就可以使用[路径模块](files.md)提供的纯函数。

## 程序怎样读取进程编号和暂停当前线程

`Process.id()` 会返回当前进程的 `u32` 编号。`Thread.sleepMillis(ms)` 会暂停当前线程，参数的类型为 `u32`，单位为毫秒。操作系统的调度会影响实际等待时间。因为这个调用会阻塞当前线程，所以异步任务需要让其他任务继续执行时，应当避免在共享工作线程上长时间等待。

```eidos
main :: () {
    id := Process.id();
    _ := Thread.sleepMillis(1);
    id
}
```

解释器会返回解释器进程的编号。原生程序会返回自身的编号。[运行时](../runtime/format.rs)已经封装了平台调用，所以调用方无须声明外部函数或使用 `unsafe`。这两个操作都需要宿主操作系统，因而[裸机程序](freestanding.md)无法使用它们。

## 独立程序怎样调用操作系统

当程序使用 `--freestanding` 时，[LLVM 后端](../compiler/src/llvm_system.eidos)会直接为 `Process.id` 和 `Thread.sleepMillis` 生成平台调用。Windows 版本会从 Kernel32 导入所需的函数。Linux 版本会使用 [x86_64 的系统调用表](https://github.com/torvalds/linux/blob/master/arch/x86/entry/syscalls/syscall_64.tbl)或 [AArch64 采用的通用系统调用表](https://github.com/torvalds/linux/blob/master/include/uapi/asm-generic/unistd.h)。如果信号中断了休眠，Linux 版本会按剩余时间继续等待。

[Linux 示例](../examples/freestanding/linux/process.eidos)会休眠一毫秒，然后返回进程编号。[入口汇编](../examples/freestanding/linux/start.S)会将正数转换为成功退出的状态码。我们接下来会在安装了 LLVM 工具的环境中生成独立程序，并且会检查动态依赖。我们可以将目标换成 `aarch64-unknown-linux-gnu` 来构建另一个版本。

```powershell
$target = "x86_64-unknown-linux-gnu"
& eidosc emit examples/freestanding/linux/process.eidos --freestanding --target $target --emit obj -o target/process.o
clang --target=$target -c examples/freestanding/linux/start.S -o target/start.o
ld.lld -static --no-undefined target/start.o target/process.o -o target/process
llvm-readobj --needed-libs target/process
```

在 `--freestanding` 模式下，这两个操作已经可以脱离 C 运行库执行。文件和网络操作仍然需要调用方提供[宿主服务](freestanding.md)。

## 独立程序怎样使用操作系统

如果程序需要文件、线程或网络服务，我们可以使用[独立链接模式](compiler.md#操作系统上的程序怎样独立链接)。编译器会通过 `--standalone` 提供程序入口和[平台实现](../runtime/standalone/mod.rs)。应用程序会继续使用[标准库接口](api.md)，平台模块会在内部管理系统句柄。

| 程序需要完成的操作 | 标准库和独立运行时会怎样处理 |
| --- | --- |
| 程序需要读写文件和目录。 | `Path` 会处理路径文本。[文件模块](../runtime/standalone/file.rs)会为 `File` 和 `Directory` 提供系统操作。`File.withCreate` 会独占创建文件。如果文件已经存在，程序就会跳过回调。 |
| 程序需要读取标准输入并且分别输出数据和诊断信息。 | `Console.readBytes` 会读取指定数量的字节，遇到输入结束时会提前返回。`Console.writeBytes` 和 `Console.errorBytes` 会分别向标准输出和标准错误写入原始字节。文本接口会使用 UTF-8 编码。 |
| 程序需要识别运行环境并且启动子进程。 | `Env.lookup` 会区分空值和缺失的变量。`Process.run` 会接收程序名和参数数组，并且会等待子进程退出。调用方可以把空字符串、中文文本和含有空格的文本分别作为一个参数传入。 |
| 程序需要读取时间和随机种子。 | `Clock` 会提供系统时间和单调时钟。`Random.systemSeed` 会在 Windows 上使用 `BCryptGenRandom`，在 Linux 上使用 `getrandom`。 |
| 程序需要并发收发网络数据。 | [网络模块](../runtime/net.rs)会使用非阻塞套接字，并且会通过 Windows 的 `WSAPoll` 或 Linux 的 `ppoll` 等待就绪。[异步示例](../examples/async_datagram.eidos)会在 `Async.withTask` 的工作线程上执行网络操作。 |

网络接口会接受数字形式的 IPv4 和 IPv6 地址。调用方需要另外处理域名解析和 TLS 加密。至于线程间的通知和超时，[同步示例](parallel.md)已经说明了等待条件和取消方式。

## 驱动怎样封装原生接口

[图形示例](../examples/triangle/main.eidos)已经将原生声明和句柄保留在 `Triangle` 模块内部。调用方会通过 `Triangle.run` 接收绘制的结果。模块会在 `unsafe` 中调用原生方法，并且会在绘制结束或失败时释放已经取得的资源。

| 私有声明上的属性 | 编译器会检查和生成的内容 |
| --- | --- |
| `@utf8z` 和 `@utf16z` | 编译器会拒绝内含空字符的字符串，并且会在 LLVM 应用程序和独立模式下生成以零结尾的只读数据。地址函数需要使用 `() ->{IO} usize` 签名。 |
| `@indirect` | LLVM 后端会把第一个参数作为函数地址，并且只会把后续参数传给目标函数。 |
| `@vtable(2)` | LLVM 后端会从对象的虚函数表中读取从零开始编号的第 2 项，并且会把对象本身作为首个参数传入。 |
| `@byRef` | LLVM 后端会为每个 `@repr(C)` 记录参数生成临时副本，并且会传入副本的地址。原生函数不能在返回后继续使用该地址。 |

后面三种属性只能用于私有的 `extern "C"` 声明。函数指针和虚函数表两种调用方式不能同时使用。两者的首个参数都必须使用 `usize` 或 `u64`。编译器会依据声明检查调用参数，但是驱动作者仍须保证原生地址有效，并且要保证声明与实际二进制接口一致。驱动在读取映射的图像时会使用 [Memory.withView](api.md)，因此编译器会阻止借用的视图离开回调。

## 程序怎样启动子进程

`Process.run(program, arguments)` 会先启动指定的程序，再等待子进程结束。调用者会把程序路径和各个参数分开传入。程序不会自行对参数做变量展开、重定向或通配符替换。空参数会被保留。因为操作系统会用空字符标记字符串的结尾，所以程序名或参数含有空字符时，接口会返回 `Err(InvalidArgument)`。

`Process.runToFile(program, arguments, path)` 会将子进程的标准输出写入新文件，并且会保留标准输入、标准错误和退出状态。如果目标文件已经存在，运行时就会返回 `Err(System.AlreadyExists)`，并且不会启动子进程。因为运行时可能在启动失败之前已经创建了文件，所以调用者需要自行清理这次运行产生的临时文件。

如果父进程正在用标准输入和标准输出与其他程序通信，我们可以调用 `Process.runTool(program, arguments)`。子进程会读到输入结束，并且它的标准输出和标准错误都会写入父进程的标准错误流。因此，子进程不会读走下一条请求，也不会把日志混入响应。

如果程序需要单独处理工具的输出，我们可以调用 `Process.captureToFile(program, arguments, path)`。子进程的标准输入同样会立即结束，但是它的标准输出会写入新文件，标准错误仍然会写入父进程的标准错误流。目标文件已经存在时，这个函数会返回 `Err(System.AlreadyExists)`。我们需要在收到退出状态后判断文件内容是否可用，因为启动或执行失败时，文件也可能已经被创建了。

| 运行结果 | 调用者将收到的值 |
| --- | --- |
| 子进程正常结束。 | `Ok(Process.Exited(code))` 会保留退出码。非零退出码也会被返回给调用者。 |
| Linux 子进程被信号终止。 | `Ok(Process.Signaled(signal))` 会保留信号编号。 |
| 操作系统找不到程序。 | `Err(System.NotFound)` 会表明启动失败。 |

Windows 实现会根据 [C 运行库的参数规则](https://learn.microsoft.com/en-us/cpp/c-language/parsing-c-command-line-arguments) 处理引号和反斜杠，并调用 [CreateProcessW](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createprocessw)。自行解析命令行的程序可能采用其他规则。Linux 上的文件作用域已经使用了 [fopen](https://man7.org/linux/man-pages/man3/fopen.3.html) 的 `e` 标记，因此新程序不会继承这些文件流。Linux 实现会通过 [posix_spawnp](https://man7.org/linux/man-pages/man3/posix_spawn.3.html) 传递参数数组，再用 [waitpid](https://man7.org/linux/man-pages/man2/waitpid.2.html) 等待指定的子进程。

这些接口都会同步等待子进程结束。当前接口还不支持取消正在运行的子进程。
