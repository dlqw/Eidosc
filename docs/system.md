# 命令行程序怎样访问宿主系统

[系统信息示例](../examples/system_info.eidos)会先读取当前工作目录，再统计目录中的直接子项。随后，程序会检查环境变量 `EIDOS_PROFILE` 是否存在，并且会检查宿主能否提供当前时间和随机种子。程序不会输出环境变量的值。

```powershell
.\target\release\eidosc.exe interpret examples/system_info.eidos
.\target\release\eidosc.exe run examples/system_info.eidos
```

不同工作目录中的项目数量可能会变化。因为这些操作会依赖当前进程的状态，所以编译器会为它们记录 `IO` 效果，并且会拒绝在 `@eval` 中执行这些操作。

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

[宿主实现](../runtime/system.rs)会在 Windows 上通过 [FindFirstFileW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-findfirstfilew) 开始枚举，并且会把 [WIN32_FIND_DATAW](https://learn.microsoft.com/en-us/windows/win32/api/minwinbase/ns-minwinbase-win32_find_dataw) 中的宽字符名称转换为 UTF-8。Linux 的 64 位实现会通过 [readdir](https://man7.org/linux/man-pages/man3/readdir.3.html) 读取目录项。程序如果只需要合并或拆分路径，就可以使用[路径模块](files.md)提供的纯函数。

## 程序怎样启动子进程

`Process.run(program, arguments)` 会先启动指定的程序，再等待子进程结束。调用者会把程序路径和各个参数分开传入。程序不会自行对参数做变量展开、重定向或通配符替换。空参数会被保留。因为操作系统会用空字符标记字符串的结尾，所以程序名或参数含有空字符时，接口会返回 `Err(InvalidArgument)`。

| 运行结果 | 调用者将收到的值 |
| --- | --- |
| 子进程正常结束。 | `Ok(Process.Exited(code))` 会保留退出码。非零退出码也会被返回给调用者。 |
| Linux 子进程被信号终止。 | `Ok(Process.Signaled(signal))` 会保留信号编号。 |
| 操作系统找不到程序。 | `Err(System.NotFound)` 会表明启动失败。 |

Windows 实现会根据 [C 运行库的参数规则](https://learn.microsoft.com/en-us/cpp/c-language/parsing-c-command-line-arguments) 处理引号和反斜杠，并调用 [CreateProcessW](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createprocessw)。自行解析命令行的程序可能采用其他规则。Linux 上的文件作用域已经使用了 [fopen](https://man7.org/linux/man-pages/man3/fopen.3.html) 的 `e` 标记，因此新程序不会继承这些文件流。Linux 实现会通过 [posix_spawnp](https://man7.org/linux/man-pages/man3/posix_spawn.3.html) 传递参数数组，再用 [waitpid](https://man7.org/linux/man-pages/man2/waitpid.2.html) 等待指定的子进程。

[宿主测试](../tests/files.rs)已经用独立的子程序核对了空参数、中文、空格、引号、反斜杠和非零退出码。当前接口会同步等待子进程结束，暂时还没有提供输出捕获或取消操作。
