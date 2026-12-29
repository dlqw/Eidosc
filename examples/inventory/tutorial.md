# 用 Eidos 统计库存

仓库里只有 4 个苹果，出库单上却写了 5 个。因为库存不够，所以这次出库失败了。店员把数量改成 1 后，原来的出库单就能用了。

我们先运行[示例程序](Eidos.toml)，看看仓库里还剩多少水果，再看看为什么同一个单号可以用第二次。

## 查看每种商品还剩多少

我们先在 PowerShell 中[启用独立工具包](../../docs/compiler.md)，然后切换到仓库根目录。解释器可以直接运行示例。后面的 `run` 和 `build` 命令还会用到 LLVM 和 LLD。因为程序不会覆盖已有的报告，所以我们每次重新运行示例时都需要选择新的输出文件名。

```powershell
$compiler = "eidosc"
$project = "examples/inventory"
New-Item -ItemType Directory -Force -Path target | Out-Null
& $compiler check $project --locked
& $compiler interpret $project --locked -- "$project/movements.txt" target/inventory.json
Get-Content -Raw -Encoding utf8 target/inventory.json | ConvertFrom-Json | ConvertTo-Json -Depth 8
```

[输入文件](movements.txt)每行记录一次入库或出库。例如，`S04 | apple | -2` 表示按单号 `S04` 取走了 2 个苹果。正数表示入库，负数表示出库。程序会去掉每个字段两端的空白。因为竖线用来分隔字段，所以单号和商品名里都不能出现竖线。

| 输入位置 | 处理结果 |
| --- | --- |
| 第 1 至 3 行 | 仓库收到了 10 个梨和 4 个苹果。第 3 行重复了单号 `S01`，所以程序不会再加 10 个梨。 |
| 第 4 至 6 行 | 出库单 `S03` 上写了 5 个苹果，但是仓库只有 4 个，所以这次出库失败了。随后，仓库按出库单 `S04` 发出了 2 个苹果。程序会跳过第 6 行的空行，但是仍会把它计入行号。 |
| 第 7 至 9 行 | 仓库又收到了 3 个梨。第 8 行把香蕉的数量写成了 `n/a`，所以程序会报错。第 9 行再次使用了单号 `S03`，这次成功取走了 1 个苹果。 |

最后，仓库里还剩 **1 个苹果和 13 个梨**。程序只会记住成功更新库存的单号，所以第 9 行可以再次使用 `S03`。在 `Report.Summary` 中，`accepted` 会显示有 5 条记录生效了，`stock` 会列出剩余数量，`rejected` 会列出第 3、4、8 行的错误原因。

## 读出单号、商品名和数量

[入口清单](Eidos.toml)已经把本地依赖包绑定到了 `Movement`。我们可以通过下面的命令查询[解析函数](movement/parse.eidos)的公开类型。

```powershell
& $compiler type $project --entry Movement.parse --locked
```

```text
Text -> Result(Text, Movement.Entry)
```

`Movement.parse` 会先用 `Text.split` 分隔字段，再用 `map` 对每个字段调用 `Text.trim`。随后，数组模式 `[id, item, quantity]` 会同时检查字段数量并绑定三个值。编译器会生成长度检查和读取操作。业务代码只需要说明哪些字段可以为空、哪些数量有效，以及字段数量不符时应该返回什么错误。

我们可以在[接口参考](../../docs/api.md)中查阅每个函数的参数顺序、效果和类型约束。如果我们修改了解析包，那么 `--locked` 将会检测到依赖内容的变化。我们确认变更后可以用 `& $compiler lock $project` 重新生成锁文件。

## 逐行更新库存

[库存模块](src/ledger.eidos)会用 `fold` 把处理完上一行的结果传给下一行。每次处理一行时，`Book` 都会保存当前行号、已生效的单号、每种商品的库存和遇到的错误。下面的函数会先解析这一行，再检查能否更新库存。

```eidos
applyLine :: Set.Set(Text) -> Dict.Map(Text, i32) -> Text -> Result(Text, (Text, Text, i32)) {
    (seen, stock, line) => {
        entry := Movement.parse(line)?;
        update(seen, stock, entry)
    },
}
```

如果解析失败，`?` 会让函数提前返回原有的错误。解析成功后，`update` 会先调用 `Set.contains` 检查编号，再用 `Dict.get(stock, item) orelse 0` 取得当前库存。随后，`checkedAdd` 会检查加法是否溢出。只有数量合法且新库存非负时，`step` 才会同时更新集合和映射。否则，程序只会更新行号并且将错误放入队列。

接下来，我们会用两条入库记录测试整数溢出。第一条记录会把梨的数量设为 `i32` 的最大值，第二条记录会再加 1。

```powershell
[IO.File]::WriteAllText("$PWD/target/limits.txt", "A|pear|2147483647`nB|pear|1`n")
& $compiler run $project --locked -- target/limits.txt target/limits.json
Get-Content -Raw -Encoding utf8 target/limits.json
```

程序会保留第一行的数量 `2147483647`，并且会为第二行记录 `quantity overflow`。如果我们把第二行的数量改成 `-1`，再换一个输出文件名运行程序，库存就会变成 `2147483646`，程序也不会再报错。

## 把结果写入 JSON 文件

[报告模块](src/report.eidos)会用 `Dict.mapEntries(Balance, stock)` 把商品和库存数量交给 `Balance` 构造器。[标准库](../../stdlib/containers.eidos)会按键的升序遍历映射，并且会按入队顺序读取错误。编译器会通过 `@derive(Serialize)` 生成记录的序列化实例。随后，`serialize` 会把完整的报告编码成 JSON。

[入口函数](src/main.eidos)会把[文件操作](../../docs/files.md)限制在回调中。程序会先完整读取输入，再构造报告，所以输入文件的大小会影响峰值内存。读取失败时程序会保留原有的输出文件。省略输出路径时，程序会显示转义后的文本值。指定输出路径时，程序将会通过 `File.withCreate` 独占创建报告。因为已有的文件和链接都会使创建失败，所以再次运行时需要选择新的输出路径。

## 比较解释器和原生程序的输出

我们可以先用 `eidosc fmt examples/inventory --check` 检查排版。因为 1.11.0 开发版新增了[局部对齐规则](../../docs/projects.md#怎样对齐相邻的代码)，所以它可能会列出需要调整的文件并返回退出码 `1`。这项检查不会改写源码，也不会影响下面的构建。

```powershell
& $compiler build $project --locked -o target/inventory.exe
.\target\inventory.exe "$project/movements.txt" target/native.json
(Get-FileHash target/inventory.json).Hash -eq (Get-FileHash target/native.json).Hash
```

因为两种执行方式会读取同一份输入，并且输出顺序已经由映射和队列确定了，所以哈希比较应当返回 `True`。如果程序显示了 `cannot open input`，我们需要检查当前目录和输入路径。此时程序仍然会返回退出码 `0`，但是不会创建报告。

## 我们将怎样读取之前写出的数据

我们接下来先运行[反序列化示例](../json_decode.eidos)。程序会用 `serialize` 写出带有递归结构的记录，再用 `Json.decode` 把文本读回 `Packet(u257)`。当程序返回 `Ok(true)` 时，两次编码的文本已经完全相同了。随后，我们可以按[错误定位说明](../../docs/json.md)读取字段路径和字节位置。

## 我们将怎样在本机传输一段文本

我们接下来会运行[异步数据报示例](../async_datagram.eidos)。这个示例会在本机的两个线程之间传递 UTF-8 文本。因为操作系统会为接收方分配端口，所以运行示例时不需要提前选择端口。

```powershell
& $compiler interpret examples/async_datagram.eidos
& $compiler run examples/async_datagram.eidos
```

工作线程会在 `127.0.0.1` 上创建 UDP 套接字，并且会通过容量为一的通道把端口号发给调用线程。套接字会始终留在创建它的回调中。调用线程收到端口号后会创建自己的套接字，再发送经过 gzip 压缩和 Base64 编码的数据。

`Async.await` 会先返回任务的结果。因为接收操作本身也可能失败，所以程序会分别用 `Task` 和 `Network` 保存这两种错误。程序随后会检查 UTF-8、解码 Base64，并且会用原始文本的字节长度限制解压结果。两次执行都应当输出 `Ok(true)`。这表示接收方收到的内容在解码和解压后已经逐字节通过了验证。

至于面向真实用户的输出，程序可以采用[地区示例](../locale.eidos)中的做法。程序会先用 `Locale.named` 选择地区，再用 `Locale.decimal` 显示十进制值。因为货币符号和业务上的舍入要求需要由应用程序决定，所以示例会保留输入值原有的小数位数。
