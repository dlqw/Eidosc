# Eidos 程序怎样处理 UTF-8 文本

[文本示例](../examples/text.eidos)会从两行数据中去掉首尾的空白字符，随后将两行合并成一段文字。我们接下来会先在解释器中执行示例，再运行独立后端生成的程序。

```powershell
cargo build --release --locked
$compiler = ".\target\release\eidosc.exe"
& $compiler interpret examples/text.eidos
& $compiler run examples/text.eidos
```

两个程序都会输出相同的结果。

```text
("海 风 / 🌱 雨", Some("海"), 9, 18, true)
```

## 程序怎样确定切片的位置

因为 UTF-8 会用不同数量的字节表示不同的 Unicode 标量值，所以示例中的 9 个标量值占用了 18 个字节。程序可以用 `Text.byteLength(s)` 读取字节数，也可以用 `Text.scalarCount(s)` 统计标量值。一个字母和随后的组合附加符号可能会共同显示成一个字形，但是程序仍会统计到两个标量值。

`Text.slice(s, start, end)` 会保留从起始字节到结束位置之前的内容。两个位置的类型都是 `usize`。因为汉字“海”占用了前三个字节，所以示例中的 `Text.slice(names, 0, 3)` 会返回 `Some("海")`。如果程序把结束位置改成 2，函数就会返回 `None`。起始位置超过结束位置、结束位置越界或者任一位置落在多字节编码内部时，函数也会返回 `None`。相同的合法位置会得到 `Some("")`。

## 程序怎样查找和组合文本

| 调用方式 | 函数将会怎样处理输入 |
| --- | --- |
| `Text.isEmpty(s)` | 函数会检查字节数是否为零。 |
| `Text.startsWith(p, s)`、`Text.endsWith(p, s)`、`Text.contains(p, s)` | 函数会按照原始的 UTF-8 内容匹配前缀、后缀或子串。空模式总会匹配成功。 |
| `Text.trim(s)` | 函数会删除两端的 Unicode 空白字符，并且会保留中间的空白字符。 |
| `Text.lines(s)` | 函数会按换行符或回车加换行符分行。末尾的换行符不会额外产生一行。空文本会得到空数组。 |
| `Text.split(p, s)` | 函数会从左到右匹配互不重叠的分隔符，并且会保留空字段。空分隔符会在每个标量值的边界处拆分文本，因此两端都会出现空字段。 |
| `Text.join(sep, parts)`、`Text.concat(parts)` | 前一个函数会在相邻的两段文本之间插入分隔符，后一个函数会直接拼接。空数组会得到空文本。 |
| `Text.replace(p, replacement, s)` | 函数会从左到右替换互不重叠的匹配项。模式为空时，函数会在每个 Unicode 标量值的边界处插入替换文本，包括输入的两端。 |

[LLVM 后端](../src/llvm/text/replace.ll)会先通过[运行时](../runtime/text.rs)计算结果需要的字节数，再把原文中的保留部分和替换内容直接写入同一个结果缓冲区。因为函数不需要把原文拆成多个独立字符串，所以匹配次数不会增加中间字符串的分配次数。没有匹配项或者替换内容与模式相同时，函数会共享原文。[分配计数测试](../tests/direct_llvm.rs)已经核对了这两种路径。[编译期求值器](../src/eval/text.rs)会在分配前检查结果的字节数，防止短输入在重复替换后超出预算。

## 程序怎样转换字节数组

`Text.bytes(s)` 会返回 `Array(u8)`。数组会保留文本中间的零字节。`Text.fromBytes(xs)` 会检查整个数组，并且会在遇到无效的 UTF-8 序列时返回 `None`。

[原生后端](../src/llvm/text/operations.rs)会在转换时转移同一块存储空间的所有权。因为[数组更新操作](../src/llvm/update.rs)会在修改共享数组或静态数组之前复制数据，所以程序追加字节后仍然可以读取原来的文本。[分配计数测试](../tests/direct_llvm.rs)已经验证了静态文本、类型名称和已有文本的字节往返转换都不会申请堆内存。

[编译期求值器](../src/eval/text.rs)也能执行这些纯函数。因为拼接时分隔符可能会出现多次，所以求值器会在申请结果缓冲区之前把所有分隔符的长度计入预算。如果总开销超过了编译期的求值预算，编译器就会报告 `E503`。

## 程序怎样处理规范化和字素

[Unicode 示例](../examples/unicode.eidos)已经使用了 Unicode 17.0.0 的数据。程序可以用 `Unicode.normalize` 选择 NFC、NFD、NFKC 和 NFKD。前两种形式会保留兼容字符之间的差别，后两种形式会进行兼容分解。例如，NFKC 会把带圈的数字 ① 转换成 1。[规范化实现](../runtime/unicode.rs)会按照 [Unicode 规范化规则](https://www.unicode.org/reports/tr15/tr15-57.html)处理组合类、组合排除项和韩文音节。

`Unicode.toLower` 和 `Unicode.toUpper` 会使用默认的大小写映射。小写转换会根据前后文处理希腊字母 Σ。默认映射没有采用某种特定语言的地区规则。`Unicode.caseFold` 会使用完整的默认大小写折叠，程序可以用它比较 `Straße` 和 `STRASSE`。需要同时处理规范等价的程序可以先把两端转换成 NFD，再对折叠后的结果做一次 NFD 规范化。

`Unicode.graphemes` 会按 [Unicode 扩展字素簇规则](https://www.unicode.org/reports/tr29/tr29-47.html)分割文本。例如，字符串 `👩‍💻` 包含三个标量，但是分割结果只会包含一个字素簇。至于[正则表达式](api.md#正则表达式)，它会按标量执行匹配，并且会返回原文中的 UTF-8 字节范围。程序在切片时可以把范围的起点和终点直接传给 `Text.slice`。

## 我们将怎样复核 Unicode 数据

我们接下来先把 [Unicode 17.0.0 官方数据包](https://www.unicode.org/Public/17.0.0/ucd/UCD.zip)保存在 `target/ucd/UCD.zip`。随后，[生成器](../runtime/generate_unicode.py)会先检查 SHA-256 摘要，再生成[查找表](../runtime/unicode_data.rs)。构建编译器时不需要下载数据。数据的授权条款已经被保存在 [Unicode 许可证](../runtime/UNICODE-LICENSE.txt)中。

```powershell
python -B runtime/generate_unicode.py target/ucd/UCD.zip
tar.exe -xf target/ucd/UCD.zip -C target/ucd NormalizationTest.txt auxiliary/GraphemeBreakTest.txt CaseFolding.txt
rustc --edition 2024 -O tests/unicode/verify.rs -o target/ucd/verify.exe
target/ucd/verify.exe target/ucd
```

[独立验证程序](../tests/unicode/verify.rs)会逐项核对规范化测试文件中的五列输入和四种目标形式，并且会检查默认完整折叠映射和字素断点。Unicode 17.0.0 的这三组数据已经通过了 403031 项检查。
