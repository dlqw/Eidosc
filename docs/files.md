# 如何在作用域内读写文件

我们接下来会先运行[文件读取示例](../examples/files.eidos)，再检查回调的返回值。因为示例会从命令行接收路径，所以我们可以直接让它读取项目中的文件。

```powershell
cargo build --locked --release
.\target\release\eidosc.exe run examples/files.eidos -- examples/weather/src/station.eidos
```

示例中的 `read` 函数会返回 `Option(Text)`。如果文件打开失败，外层的 `File.withRead` 会返回 `None`。如果文件成功打开，但是内容无法被解码为 UTF-8，内层的 `File.readText` 就会返回 `None`。示例使用了 `orelse None`，所以这两种情况最终都会得到 `None`。需要区分失败原因的程序可以保留两层结果。

| 函数 | 程序执行时会发生什么 |
| --- | --- |
| `File.withRead(path, file => body)` | 程序会以二进制模式打开已有文件。打开成功后，程序会执行一次回调，并且会在回调返回时关闭文件。 |
| `File.readText(file)` | 程序会从当前位置读取到文件末尾。成功时，程序会返回 `Some(text)`。在文件末尾再次读取时，程序会得到 `Some("")`。 |
| `File.readBytes(file, count)` | 程序会从当前位置读取至多 `count` 个字节。成功时，程序会返回 `Some(bytes)`。如果长度为负数或者读取失败，程序就会返回 `None`。 |
| `File.writeBytes(file, bytes)` | 程序会把 `Array(u8)` 的内容原样写入文件，并且会在刷新成功后返回 `true`。 |
| `File.foldBytes(file, size, step, initial)` | 程序会依次把累积值和非空数据块交给 `step`，并且会在文件末尾返回 `Some` 包含的最终累积值。如果块大小不为正数或者读取失败，程序就会返回 `None`。 |
| `File.withCreate(path, file => body)` | 程序会独占创建新文件。如果路径已经存在或创建失败，程序就会跳过回调并且返回 `None`。 |
| `File.withWrite(path, file => body)` | 程序会创建新文件。如果指定路径已经有文件，程序会在调用回调之前清空文件内容。打开失败时，程序会跳过回调并且返回 `None`。 |
| `File.writeText(file, text)` | 程序会按 UTF-8 写入文本并且刷新输出缓冲区。写入或刷新失败时，程序会返回 `false`。 |

文件操作会产生 `IO` 效果。路径中的空字符会导致打开失败，文件内容中的空字符和原有的换行符则会被保留。`File.withWrite` 目前不会单独报告关闭操作的错误，也不会保证数据已经被写入持久存储。

[作用域检查器](../src/check/regions.rs)只允许回调把文件句柄直接交给相应的读写操作。程序可以在嵌套的文件作用域中使用外层句柄，但是不能把句柄放进容器、协议值或者返回的闭包中。编译器会对这些逃逸行为报告 `E402`。

[文件测试](../tests/files.rs)已经对比了解释器和两个原生后端的结果，并且使用[独立计数程序](../tests/fixtures/count_file.c)核对了打开和关闭的次数。测试也检查了回调使用 `?` 提前返回的情况。

## 如何按块处理二进制数据

[分块读取示例](../examples/chunks.eidos)会统计输入文件的块数和字节数。我们接下来会把示例的源文件作为输入。因为 `Array.size` 会返回 `usize`，所以示例会按目标平台的指针宽度累计字节数。

```powershell
.\target\release\eidosc.exe run examples/chunks.eidos -- examples/chunks.eidos
.\target\release\eidosc.exe emit examples/chunks.eidos --emit llvm --memory-report -o .codex/chunks.ll
```

至于单次读取，`File.readBytes` 会接收一个 `i32` 长度。零长度和已经到达文件末尾的读取都会返回 `Some([])`。负长度不会改变文件位置。如果实际读取过程中发生了错误，文件位置可能已经前移了。因为数据块可能在一个 UTF-8 字符中间结束，所以程序不能假定每个块都可以单独解码。需要完整文本的程序可以使用 `File.readText`。

[按块复制的示例](../tests/fixtures/stream.eidos)会在折叠回调中借用外层的写入句柄。程序会先计算初始值，随后才会读取首块数据。空文件不会触发回调，程序会直接返回原来的初始值。如果读取过程中发生了错误，之前写出的数据仍然会保留。因为写入作用域会清空目标文件，所以输入和输出必须指向不同的文件。

[原生后端](../src/llvm/file.rs)会在回调只读时复用同一个缓冲区。如果回调可能保存数据块，后端就会把当前数据块的所有权交给回调。此时回调可以把各个块保存在数组中。内存报告会分别显示 `reuse after read-only step` 和 `transfer each chunk`。

[嵌套文件测试](../tests/fixtures/scope_lifetime.eidos)会分别触发外层打开失败、内层打开失败、回调提前返回和正常返回。[宿主计数器](../tests/fixtures/scope_lifetime.c)会检查每轮的七次打开请求和五次成功打开后的关闭操作。每个已打开的句柄必须只关闭一次，并且内层句柄必须先于外层句柄关闭。宿主还会核对闭包捕获的共享数组是否已经全部释放。
