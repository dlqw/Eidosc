# 如何在作用域内读写文件

如果程序需要把读写函数保存在对象中，或者需要通过函数参数传递读写操作，就可以使用[标准库的字节读写接口](../stdlib/file.eidos)。`File.withByteReader` 会把读取函数传给回调。调用方传入 `Some(n)` 时，函数会读取最多 `n` 个字节。调用方传入 `None` 时，函数会读取剩余内容并验证 UTF-8 编码，然后返回原始字节。`File.withByteWriter` 的第二个参数会决定创建方式。调用方传入 `true` 时，标准库只会创建新文件。调用方传入 `false` 时，标准库会创建文件或清空已有文件。

同一个文件的读写函数会按顺序执行请求。回调返回后，标准库会等待已经开始的操作完成，再撤销读写权限并关闭文件。如果程序保存了读写函数，之后再调用它们就会得到 `Err(File.CloseFailed)`。

我们接下来会先运行[文件读取示例](../examples/files.eidos)，再检查回调的返回值。因为示例会从命令行接收路径，所以我们可以直接让它读取项目中的文件。

```powershell
eidosc run examples/files.eidos -- examples/weather/src/station.eidos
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

[文件接口](api.md)已经将读取和写入分别标为 `IO.FileRead` 和 `IO.FileWrite`。文件回调还会传播调用者提供的效应行。路径中的空字符会导致打开失败，文件内容中的空字符和原有的换行符则会被保留。`File.withWrite` 目前不会单独报告关闭操作的错误，也不会保证数据已经被写入持久存储。

### 如何把文件操作提取到辅助函数中

如果程序只在回调期间读取文件头，我们可以把读取操作写成具名函数。下面的程序会从当前目录的 `packet.bin` 中读取最多八个字节。

```eidos
readHeader :: (file) => File.tryReadBytes(file, 8);
main :: () => File.tryWithRead("packet.bin", readHeader);
```

`File.tryWithRead` 会在 `readHeader` 返回时关闭文件。因为编译器可以检查这个函数以及它直接调用的其他函数，所以我们也可以把读取逻辑放到另一个模块中。公开函数仍然需要写出类型签名。

辅助函数必须在同一次调用中接收全部参数。程序可以返回读取的字节，但是不能返回句柄、把句柄装进容器，或者让普通闭包和异步任务捕获句柄。如果程序通过局部函数值间接传递句柄，编译器也会报告 `E402`。这时我们可以直接调用具名函数，或者使用 `File.withByteReader` 提供的读取函数。

[文件读取器](../src/llvm/file_read.ll)会在缓冲区填满后先检查是否还有一个字节可读。因为文件的长度可能刚好等于缓冲区的容量，所以读取器只会在确实读到新字节时申请更大的空间。读取器会保留这个字节，并且不会读取超过调用者指定上限的数据。

[分块统计示例](../examples/chunks.eidos)只会读取每块的长度。原生程序可以在回调结束后把下一块读入同一片独占的存储空间。我们可以在[性能报告](compiler.md#我们怎样定位表达式的运行开销)中查看 `P306`。如果程序保存了某一块字节，后续读取就不会覆盖它。我们也可以在回调的 `match` 分支中直接调用文件读写操作。

## 程序怎样逐行读取文本文件

程序只需要逐行读取 UTF-8 文件时，我们可以直接使用 `File.foldLines`。程序会按 `Text.lines` 的规则识别换行符，并且会把最后一行没有换行符的文本也交给回调。空文件会返回 `Ok` 包含的初始值。下面的程序会统计非空行数。

```eidos
main :: () {
    File.foldLines("input.txt", fn(n, line) {
        match (line) {
            ("") => n,
            (_) => n + 1,
        }
    }, 0)
}
```

默认情况下，读取器会按 65536 字节分块。它会保留尚未读完的一行，所以单行特别长时仍会占用相应的内存。`File.tryFoldLines` 会在回调返回 `Err` 后停止调用回调。`File.tryFoldLinesSized` 还允许我们指定每个块的字节数。块大小为零时，函数会返回 `Err(File.InvalidCount)`。如果输入包含无效的 UTF-8 序列，函数会返回 `Err(File.InvalidUtf8(offset))`。偏移量会按字节计算，文件的第一个字节的位置为零。此前完整行上的回调已经产生的效果会保留下来。

## 如何按块处理二进制数据

[分块读取示例](../examples/chunks.eidos)会统计输入文件的块数和字节数。我们接下来会把示例的源文件作为输入。因为 `Array.size` 会返回 `usize`，所以示例会按目标平台的指针宽度累计字节数。

```powershell
eidosc run examples/chunks.eidos -- examples/chunks.eidos
eidosc emit examples/chunks.eidos --emit llvm --memory-report -o target/chunks.ll
```

至于单次读取，`File.readBytes` 会接收一个 `i32` 长度。零长度和已经到达文件末尾的读取都会返回 `Some([])`。负长度不会改变文件位置。如果实际读取过程中发生了错误，文件位置可能已经前移了。因为数据块可能在一个 UTF-8 字符中间结束，所以程序不能假定每个块都可以单独解码。需要完整文本的程序可以使用 `File.readText`。

[按块复制的示例](../tests/fixtures/stream.eidos)会在折叠回调中借用外层的写入句柄。程序会先计算初始值，随后才会读取首块数据。空文件不会触发回调，程序会直接返回原来的初始值。如果读取过程中发生了错误，之前写出的数据仍然会保留。因为写入作用域会清空目标文件，所以输入和输出必须指向不同的文件。

[原生后端](../compiler/src/llvm_files.eidos)会在回调只读时复用同一个缓冲区。如果回调可能保存数据块，后端就会把当前数据块的所有权交给回调。此时回调可以把各个块保存在数组中。内存报告会分别显示 `reuse after read-only step` 和 `transfer each chunk`。

当程序嵌套使用文件作用域时，标准库会先关闭内层文件，再关闭外层文件。即使内层文件打开失败，或者回调通过 `?` 提前返回，标准库也会关闭已经打开的文件。

## 程序怎样区分文件错误

[分块复制示例](../examples/file_results.eidos)会先打开源文件，再独占创建目标文件。我们可以在项目根目录执行下面的命令。首次复制成功后，程序会返回实际写入的字节数。因为目标路径已经存在，所以再次执行同一条命令时，程序会返回 `Err(AlreadyExists)`，并且会保留原文件。

```powershell
eidosc run examples/file_results.eidos -- examples/files.eidos files-copy.eidos
```

[文件模块](../stdlib/file.eidos)已经提供了 `File.readAllText`、`File.readAllBytes`、`File.writeAllText` 和 `File.writeAllBytes`。这四个函数会接收路径，并且会返回 `Result(File.Error, a)`。两个写入函数会清空已有文件，写入成功时会返回 `Ok(())`。需要保留已有文件的程序可以使用 `File.tryWithCreate`。

| 操作 | 程序将收到的结果 |
| --- | --- |
| `File.tryWithRead`、`File.tryWithWrite` 和 `File.tryWithCreate` | 空路径或包含空字符的路径会产生 `InvalidPath`。运行时会根据操作系统返回的错误报告 `NotFound`、`AlreadyExists`、`PermissionDenied` 或 `OpenFailed`。打开失败时，程序会跳过回调。 |
| `File.tryReadText` | 读取失败时，程序会收到 `ReadFailed`。如果字节序列不符合 UTF-8 编码，程序会收到 `InvalidUtf8(offset)`。偏移量从本次读取的第一个字节开始计算，并且从零开始计数。 |
| `File.tryReadBytes` 和 `File.tryFoldBytes` | 长度参数已经采用了 `usize`。如果长度超过了 `isize` 的最大值，两者都会在读取之前返回 `InvalidCount`。单次读取零字节会成功并且返回空数组，分块读取零字节则会产生 `InvalidCount`。读取失败会产生 `ReadFailed`。 |
| `File.tryWriteText` 和 `File.tryWriteBytes` | 写入或刷新失败会产生 `WriteFailed`。作用域不会撤销已经完成的写入。 |
| 回调退出 | 运行时会关闭文件。回调已经返回了错误时，程序会保留该错误。只有回调成功并且关闭失败时，程序才会收到 `CloseFailed`。 |

迁移时，程序可以保留原来的参数顺序，并把 `File.withRead` 和 `File.readText` 分别换成 `File.tryWithRead` 和 `File.tryReadText`。因为作用域会直接返回回调的 `Result`，所以程序可以在回调中用 `?` 提前返回。`File.tryFoldBytes` 的回调也会返回 `Result`。回调一旦失败，折叠就会停止，程序仍然可以在外层作用域中读取剩余数据。原来的 `Option` 和布尔值接口仍然可用。

## 程序怎样在不同平台上处理路径

[路径模块](../stdlib/path.eidos)会把 `Path.Posix` 或 `Path.Windows` 作为第一个参数。因为这些函数只会处理文本，所以程序可以在编译期使用它们，并且可以在同一台机器上处理两种路径。

| 调用 | 程序将得到的结果 |
| --- | --- |
| `Path.normalize(Path.Posix, "/a/../../b/./c")` | 函数会返回 `Ok("/b/c")`。绝对路径的上级目录不会超过根目录。 |
| `Path.join(Path.Posix, "a/b", "../../..")` | 函数会返回 `Ok("..")`。相对路径会保留无法抵消的上级目录。 |
| `Path.join(Path.Windows, "C:/a", "/b")` | 函数会返回 `Ok("C:\\b")`。没有盘符的根路径会沿用基础路径的卷。带有自己卷名的子路径会取代基础路径。 |
| `Path.isAbsolute(Path.Windows, "C:log")` | 函数会返回 `Ok(false)`。盘符后的路径仍然相对于该盘的当前目录。 |
| `Path.extension(Path.Posix, ".gitignore")` | 函数会返回 `Ok(None)`。只有开头的点不会形成扩展名。 |

`normalize` 会把空路径转换成当前目录 `"."`。`parent` 和 `fileName` 会先处理路径中的点和上级目录，再读取相应的部分。根目录没有父目录或文件名。Windows 的网络共享路径会把服务器和共享名一起作为根目录。缺少共享名时，函数会返回 `InvalidShare`。设备路径会返回 `DevicePath`，包含空字符的路径会返回 `InvalidPath`。

这些操作不会读取文件系统，也不会解析符号链接或验证操作系统保留的文件名。因为符号链接可能改变上级目录的实际位置，所以程序不能用字符串规范化结果判断文件是否位于某个指定目录中。
