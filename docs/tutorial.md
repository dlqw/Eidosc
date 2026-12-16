# 我们将怎样用 Eidos 编写库存对账程序

[库存项目](../examples/inventory/Eidos.toml)会读取一份 UTF-8 文本，按交易编号去重，并且按商品汇总库存。我们将先运行完整程序，再通过修改输入观察每个模块怎样处理错误。最后，我们会把程序编译成可以单独运行的可执行文件。

## 我们将先生成一份对账报告

我们将在仓库根目录使用 PowerShell 执行以下命令。构建编译器需要 Rust 和 Clang。[编译器说明](compiler.md)已经列出了命令行选项和目标平台的限制。

```powershell
cargo build --release --locked
$compiler = ".\target\release\eidosc.exe"
$project = "examples/inventory"
& $compiler check $project --locked
& $compiler interpret $project --locked -- "$project/movements.txt" target/inventory.json
Get-Content -Raw -Encoding utf8 target/inventory.json | ConvertFrom-Json | ConvertTo-Json -Depth 8
```

[输入文件](../examples/inventory/movements.txt)中的每条交易会占一行。竖线会把交易编号、商品名称和有符号的变动量分开。程序会去掉字段两端的空白。字段本身不能包含竖线。程序会跳过空行，但是仍然会把空行计入行号。

| 输入位置 | 程序将怎样处理这些交易 |
| --- | --- |
| 第 1 至 3 行 | 程序会把梨的库存增加到 10，把 apple 的库存增加到 4，并且拒绝重复的 S01。 |
| 第 4 至 6 行 | 因为 S03 要扣除 5 件 apple，但是当前库存只有 4 件，所以程序会拒绝 S03。随后，S04 会把库存减少到 2。 |
| 第 7 至 9 行 | 程序会把梨的库存增加到 13，并且拒绝无法解析的数量。因为先前失败的 S03 没有占用编号，所以最后一行会将 apple 的库存减少到 1。 |

最终，报告中的 `Report.Summary` 会包含 5 条已经接受的交易。库存数组会先列出 apple，再列出梨。错误数组会依次列出第 3、4 和 8 行。

## 依赖包会怎样把一行文本转换为交易

[入口清单](../examples/inventory/Eidos.toml)已经把本地依赖包绑定到了 `Movement`。我们可以通过下面的命令查询[解析函数](../examples/inventory/movement/parse.eidos)的公开类型。

```powershell
& $compiler type $project --entry Movement.parse --locked
```

```text
Text -> Result(Text, Movement.Entry)
```

`Movement.parse` 会先用 `Text.split` 分隔字段，再用 `map` 逐项执行 `Text.trim`。随后，程序会同时匹配字段数和三次读取的结果。因为 `get` 在越界时会返回 `None`，所以缺少字段的输入不会导致越界访问。解析成功后，函数会返回 `Ok` 包装的交易。其余输入会得到携带错误原因的 `Err`。

我们可以在[接口参考](api.md)中查阅每个函数的参数顺序、效果和类型约束。如果我们修改了解析包，那么 `--locked` 将会检测到依赖内容的变化。我们确认变更后可以用 `& $compiler lock $project` 重新生成锁文件。

## 每条交易将怎样更新账本

[账本模块](../examples/inventory/src/ledger.eidos)会使用 `fold` 把上一行的状态传给下一行。私有类型 `Book` 保存了当前行号、已接受的交易编号、商品库存和错误队列。下面的函数会先检查输入格式，再调用库存检查函数。

```eidos
applyLine :: Set.Set(Text) -> Dict.Map(Text, i32) -> Text -> Result(Text, (Text, Text, i32)) {
    (seen, stock, line) => {
        entry := Movement.parse(line)?;
        update(seen, stock, entry)
    },
}
```

如果解析失败，`?` 会让函数提前返回原有的错误。解析成功后，`update` 会先调用 `Set.contains` 检查编号，再用 `Dict.get(stock, item) orelse 0` 取得当前库存。随后，`checkedAdd` 会检查加法是否溢出。只有数量合法且新库存非负时，`step` 才会同时更新集合和映射。否则，程序只会更新行号并且将错误放入队列。

我们接下来将用两笔交易复现整数溢出。下面的命令会通过 .NET 把不带字节顺序标记的 UTF-8 文本写入单独的测试文件。

```powershell
[IO.File]::WriteAllText("$PWD/target/limits.txt", "A|pear|2147483647`nB|pear|1`n")
& $compiler run $project --locked -- target/limits.txt target/limits.json
Get-Content -Raw -Encoding utf8 target/limits.json
```

报告会保留第一笔交易的数量 `2147483647`，并且会在第二行记录 `quantity overflow`。我们可以把第二笔的数量改成 `-1`，然后重新执行程序。此时库存将变成 `2147483646`，错误数组将为空。

## 报告将怎样写入文件

[报告模块](../examples/inventory/src/report.eidos)会按键的升序遍历映射，并且会按入队顺序读取错误。编译器会通过 `@derive(Serialize)` 生成记录的序列化实例。随后，`serialize` 会把完整的报告编码成 JSON。

[入口函数](../examples/inventory/src/main.eidos)会把[文件操作](files.md)限制在回调中。程序会先完整读取输入，再构造报告，所以输入文件的大小会影响峰值内存。读取失败时程序会保留原有的输出文件。省略输出路径时，程序会显示转义后的文本值。指定输出路径时，程序将会通过 `File.withCreate` 独占创建报告。因为已有的文件和链接都会使创建失败，所以再次运行时需要选择新的输出路径。

## 我们将怎样验证独立的程序

```powershell
& $compiler fmt $project --check
& $compiler build $project --locked -o target/inventory.exe
.\target\inventory.exe "$project/movements.txt" target/native.json
(Get-FileHash target/inventory.json).Hash -eq (Get-FileHash target/native.json).Hash
cargo test --locked --test project inventory_reconciles
```

因为两种执行方式会读取同一份输入，并且输出顺序已经由映射和队列确定了，所以哈希比较应当返回 `True`。[项目测试](../tests/project.rs)还会用独立的 JSON 解析器核对结果，并且会检查文件缺失、无效的 UTF-8、重复编号、整数溢出和失败后重试的行为。

## 我们将怎样读取之前写出的数据

我们接下来先运行[反序列化示例](../examples/json_decode.eidos)。程序会用 `serialize` 写出带有递归结构的记录，再用 `Json.decode` 把文本读回 `Packet(u257)`。当程序返回 `Ok(true)` 时，两次编码的文本已经完全相同了。随后，我们可以按[错误定位说明](json.md)读取字段路径和字节位置。

## 我们将怎样在本机传输一段文本

我们接下来会运行[异步数据报示例](../examples/async_datagram.eidos)。这个示例会在本机的两个线程之间传递 UTF-8 文本。因为操作系统会为接收方分配端口，所以运行示例时不需要提前选择端口。

```powershell
& $compiler interpret examples/async_datagram.eidos
& $compiler run examples/async_datagram.eidos
```

工作线程会在 `127.0.0.1` 上创建 UDP 套接字，并且会通过容量为一的通道把端口号发给调用线程。套接字会始终留在创建它的回调中。调用线程收到端口号后会创建自己的套接字，再发送经过 gzip 压缩和 Base64 编码的数据。

`Async.await` 会先返回任务的结果。因为接收操作本身也可能失败，所以程序会分别用 `Task` 和 `Network` 保存这两种错误。程序随后会检查 UTF-8、解码 Base64，并且会用原始文本的字节长度限制解压结果。两次执行都应当输出 `Ok(true)`。这表示接收方收到的内容在解码和解压后已经逐字节通过了验证。

至于面向真实用户的输出，程序可以采用[地区示例](../examples/locale.eidos)中的做法。程序会先用 `Locale.named` 选择地区，再用 `Locale.decimal` 显示十进制值。因为货币符号和业务上的舍入要求需要由应用程序决定，所以示例会保留输入值原有的小数位数。
