# Eidos 的标准库接口

每个签名中的小写字母会独立表示类型、类型构造器或向量宽度。相同的效应变量会保留回调的效应。我们可以在项目中运行[类型查询命令](compiler.md#从源文件运行程序)，并用 `--entry` 指定要核对的运行时函数。至于宏使用的 [`Syntax` 接口](../compiler/src/stage.eidos)，编译器已经单独定义了这些操作。

[基础声明](../src/prelude.eidos)已经定义了 `Option(a)` 的 `None` 与 `Some(a)`、`Result(e, a)` 的 `Err(e)` 与 `Ok(a)`，以及 `List(a)` 的 `Nil` 与 `Cons(a, List(a))`。调用者可以用模式匹配拆解这些值。对于队列、映射和集合，调用者将通过模块的公开函数读写数据。编译器已经将这些模块的声明保留给了标准库。用户如果通过源文件或项目清单重新声明同名模块，编译器就会报告 `E401`。

运算符 `==` 和 `!=` 将会按出队顺序比较队列，按键值对比较映射，并且按成员比较集合。插入顺序、树的形状和队列内部的存储方式都不会影响结果。嵌套容器也会遵守同一规则。浮点数的比较仍会保留 `NaN` 不等于自身的行为。因为比较可能会使用与元素数量成正比的临时内存，所以 `@noalloc` 会拒绝这些比较。

当程序使用 `show`、`trace`、`print`、`println` 或直接返回结果时，每个不透明值都会显示为 `<opaque>`。如果程序需要展示业务内容，定义模块可以通过公开函数返回可见的数据。

## 开发者怎样阅读输入输出接口的签名

[语言指南](../design/language.md#4-效果与封装)已经介绍了效应行。每条箭头都会说明对应的那次应用可以执行哪些操作。因为接口可以先保存回调，稍后再执行回调，所以开发者需要分别查看回调签名和外层函数的签名。

| 效应成员 | 1.4.0 的接口会执行哪些操作 |
| --- | --- |
| `IO.Arguments` | `args` 会读取程序参数。 |
| `IO.Clock` | `Clock` 会读取系统时间或单调时钟。 |
| `IO.ConsoleRead` | `Console.readBytes` 会读取标准输入。 |
| `IO.ConsoleWrite` | `print`、`println`、`trace` 和控制台输出函数会向输出流写入内容。 |
| `IO.Entropy` | `Random.fromSystem` 和 `Random.systemSeed` 会向系统请求种子。固定种子的计算会保持纯净。 |
| `IO.Environment` | `Env` 会读取环境变量。`Directory.current` 会读取当前工作目录。 |
| `IO.FileRead` | 文件读取、目录枚举、路径查询和元数据查询都会读取文件系统的信息。 |
| `IO.FileWrite` | 文件写入、目录修改、文件发布和独占文件锁都可能会改变文件系统的状态。 |
| `IO.Hardware` | 处理器控制、内存映射的设备访问和端口操作都会访问硬件。 |
| `IO.Memory` | 显式分配和原始内存操作会访问内存。 |
| `IO.Network` | 套接字操作以及带作用域的 TCP 和 UDP 接口会使用网络。 |
| `IO.Process` | 进程查询和子进程执行会访问宿主系统。程序把输出重定向到文件时，还会需要 `IO.FileWrite`。 |
| `IO.Shared` | 原子操作、互斥量和条件通知会访问共享状态。 |
| `IO.Sleep` | `Thread.sleepMillis` 会让当前线程休眠。 |
| `IO.Wait` | 条件等待会阻塞线程。`Async.waitForChange` 还会使用 `IO.Shared` 和 `IO.Clock`。 |

文件的字节读写回调和可传递的网络服务都会使用共享锁，并且可能会在等待锁时休眠，所以它们的公开签名已经列出了这两项效应。`Async.withTask` 和 `Async.withChannel` 仍然会接受带有 `IO` 的回调。因为取消检查可以执行任意 `IO` 操作，所以调用这项检查的接口也会保留 `IO`。

## 协议与序列化

[协议方法](protocols.md)会根据接收者选择实例。`map` 会转换容器内的值，`bind` 会把成功的结果传给下一步。`serialize` 会生成 JSON 文本。[标准实例](../src/prelude.eidos)会把非有限浮点数和 `None` 编码成 `null`。

```text
bind :: f(a) -> (a ->{e} f(b)) ->{e} f(b) where Bind(f)
Collections.append :: a -> f(a) -> f(a) where Collections.Appendable(f)
Collections.at :: usize -> f(a) -> Option(a) where Collections.Indexable(f)
Collections.contains :: k -> t -> bool where Collections.Contains((k, t))
Collections.foldLeft :: (s -> a ->{e} s) -> s -> f(a) ->{e} s where Collections.Foldable(f)
Collections.isEmpty :: t -> bool where Collections.Sized(t)
Collections.member :: t -> bool where Collections.Contains(t)
Collections.reverse :: t -> t where Collections.Reversible(t)
Collections.size :: t -> usize where Collections.Sized(t)
map :: (a -> b) -> f(a) -> f(b) where Functor(f)
serialize :: a -> Text where Serialize(a)
mapEffect :: (a ->{e0} b) -> c(a) ->{e0} c(b) where Traverse(c)
```

[通用遍历示例](../examples/traverse.eidos)会让 `mapEffect` 依次访问数组、链表、可选值和结果。回调的效果会被保留在遍历函数的返回箭头中。原有 `Functor` 的 `map` 仍然要求纯回调。

## 二进制记录与数据验证

我们可以[在记录声明上派生编解码和验证方法](records.md)，也可以为自定义类型实现 `BinaryCodec` 和 `Validate` 协议。解码函数不会自动调用 `validate`。

`Binary.decode` 要求输入恰好包含一个值。`Binary.decodeWithLimits(depth, items, bytes)` 还会限制嵌套深度和所有集合的元素总数。默认上限分别为 256 层和 16,777,216 个元素。`Binary.At(offset, reason)` 会报告从零开始计算的字节偏移量。如果输入包含多个连续的值，我们可以把 `readBinary` 返回的 `Binary.Input` 传给下一次读取。`Binary.startText` 会读取所给文本的 UTF-8 字节。我们调用 `enter`、`readTag` 或 `readCount` 并且成功进入下一层后，还需要在读完这一层时调用 `leave`。

```text
Binary.encode :: a -> Array(u8) where BinaryCodec(a)
Binary.decode :: Array(u8) -> Result(Binary.Error, a) where BinaryCodec(a)
Binary.decodeWithLimits :: usize -> usize -> Array(u8) -> Result(Binary.Error, a) where BinaryCodec(a)
Binary.start :: Array(u8) -> Binary.Input
Binary.startText :: Text -> Binary.Input
Binary.offset :: Binary.Input -> usize
Binary.done :: Binary.Input -> bool
Binary.enter :: Binary.Input -> Result(Binary.Error, Binary.Input)
Binary.leave :: Binary.Input -> Binary.Input
Binary.putIndex :: Array(u8) -> usize -> Array(u8)
Binary.readIndex :: Binary.Input -> Result(Binary.Error, (Binary.Input, usize))
Binary.readTag :: Binary.Input -> Result(Binary.Error, (Binary.Input, usize))
Binary.unknownTag :: Binary.Input -> usize -> Binary.Error
Binary.putText :: Array(u8) -> Text -> Array(u8)
Binary.readText :: Binary.Input -> Result(Binary.Error, (Binary.Input, Text))
Binary.putBytes :: Array(u8) -> Array(u8) -> Array(u8)
Binary.readBytes :: Binary.Input -> Result(Binary.Error, (Binary.Input, Array(u8)))
Binary.readFixed :: Binary.Input -> Result(Binary.Error, (Binary.Input, a)) where ScalarInteger(a)
Binary.readFlag :: Binary.Input -> Result(Binary.Error, (Binary.Input, bool))
Binary.putFlag :: Array(u8) -> bool -> Array(u8)
Binary.readCount :: Binary.Input -> Result(Binary.Error, (Binary.Input, usize))
Binary.readArray :: Binary.Input -> Result(Binary.Error, (Binary.Input, Array(a))) where BinaryCodec(a)
Binary.writeArray :: Array(u8) -> Array(a) -> Array(u8) where BinaryCodec(a)
writeBinary :: Array(u8) -> a -> Array(u8) where BinaryCodec(a)
readBinary :: Binary.Input -> Result(Binary.Error, (Binary.Input, a)) where BinaryCodec(a)
Binary.At :: usize -> Binary.Reason -> Binary.Error
Binary.InvalidTag :: usize -> Binary.Reason
Binary.Truncated :: Binary.Reason
Binary.InvalidInteger :: Binary.Reason
Binary.InvalidText :: Binary.Reason
Binary.TrailingData :: Binary.Reason
Binary.DepthLimit :: Binary.Reason
Binary.ItemLimit :: Binary.Reason
Binary.InvalidValue :: Binary.Reason
```

`validate` 会返回第一个错误。`Validation.At` 会保存从最外层字段到出错位置的路径，`Validation.path` 会将这条路径显示为 `lines[1].quantity` 这样的文本。下标会从零开始计算。我们调用 `minimum`、`maximum`、`minLength` 或 `maxLength` 时，需要先传入边界值，再传入待检查的数值。等于边界值的输入也会通过检查。

```text
validate :: a -> Result(Validation.Error, ()) where Validate(a)
Validation.path :: Validation.Error -> Text
Validation.atField :: Text -> Result(Validation.Error, ()) -> Result(Validation.Error, ())
Validation.atIndex :: usize -> Result(Validation.Error, ()) -> Result(Validation.Error, ())
Validation.minimum :: a -> a -> Result(Validation.Error, ()) where Ordered(a)
Validation.maximum :: a -> a -> Result(Validation.Error, ()) where Ordered(a)
Validation.nonEmpty :: usize -> Result(Validation.Error, ())
Validation.minLength :: usize -> usize -> Result(Validation.Error, ())
Validation.maxLength :: usize -> usize -> Result(Validation.Error, ())
Validation.require :: bool -> Result(Validation.Error, ())
Validation.element :: usize -> a -> Result(Validation.Error, usize) where Validate(a)
Validation.entry :: usize -> a -> b -> Result(Validation.Error, usize) where Validate(a), Validate(b)
Validation.array :: Array(a) -> usize -> Result(Validation.Error, ()) where Validate(a)
Validation.list :: List(a) -> usize -> Result(Validation.Error, ()) where Validate(a)
Validation.At :: List(Validation.Segment) -> Validation.Reason -> Validation.Error
Validation.Field :: Text -> Validation.Segment
Validation.Item :: usize -> Validation.Segment
Validation.Below :: Text -> Validation.Reason
Validation.Above :: Text -> Validation.Reason
Validation.Empty :: Validation.Reason
Validation.TooShort :: usize -> Validation.Reason
Validation.TooLong :: usize -> Validation.Reason
Validation.Rejected :: Validation.Reason
```

## Unicode 与 JSON

[文本转换和解码说明](json.md)已经列出了字节偏移、错误路径、数值精度和派生规则。`Json.decode` 会根据预期的结果类型选择相应的 `Deserialize` 实例。

`Unicode.validPrefix(bytes)` 会返回数组开头有效的 UTF-8 序列所占的字节数。如果输入末尾只有一个字符的部分字节，返回值就会停在这个字符之前。

```text
Json.At :: usize -> List(Json.Segment) -> Json.Reason -> Json.Error
Json.Boolean :: Json.Kind
Json.DepthLimit :: Json.Reason
Json.DuplicateKey :: Text -> Json.Reason
Json.Expected :: Text -> Json.Reason
Json.Field :: Text -> Json.Segment
Json.Index :: usize -> Json.Segment
Json.IntegerError :: Int.ParseError -> Json.Reason
Json.InvalidEscape :: Json.Reason
Json.InvalidNumber :: Json.Reason
Json.InvalidUnicode :: Json.Reason
Json.MissingField :: Text -> Json.Reason
Json.Null :: Json.Kind
Json.Number :: Json.Kind
Json.Object :: Json.Kind
Json.OutOfRange :: Json.Reason
Json.Sequence :: Json.Kind
Json.String :: Json.Kind
Json.TrailingInput :: Json.Reason
Json.TypeMismatch :: Text -> Json.Reason
Json.UnknownField :: Text -> Json.Reason
Json.UnknownVariant :: Text -> Json.Reason
Json.asArray :: Json.Value -> Result(Json.Error, Array(Json.Value))
Json.asBool :: Json.Value -> Result(Json.Error, bool)
Json.asDecimalWithLimit :: i32 -> Json.Value -> Result(Json.Error, Decimal.Decimal)
Json.asF32 :: Json.Value -> Result(Json.Error, f32)
Json.asF64 :: Json.Value -> Result(Json.Error, f64)
Json.asNumber :: Json.Value -> Result(Json.Error, Text)
Json.asText :: Json.Value -> Result(Json.Error, Text)
Json.bigInteger :: Json.Value -> Result(Json.Error, BigInt.BigInt)
Json.decode :: Text -> Result(Json.Error, a) where Deserialize(a)
Json.decodeArray :: Json.Value -> Result(Json.Error, Array(a)) where Deserialize(a)
Json.decodeField :: Text -> Json.Value -> Result(Json.Error, a) where Deserialize(a)
Json.decodeMapped :: Text -> List(Text) -> Option(() -> a) -> Json.Value -> Result(Json.Error, a) where Deserialize(a)
Json.decodeRecord :: Json.Value -> List(Text) -> (Json.Value -> Result(Json.Error, a)) -> Result(Json.Error, a)
Json.decodeTagged :: Json.Value -> (Text -> usize -> Json.Value -> Result(Json.Error, a)) -> Result(Json.Error, a)
Json.entries :: Json.Value -> Result(Json.Error, Array((Text, usize, Json.Value)))
Json.field :: Text -> Json.Value -> Result(Json.Error, Json.Value)
Json.integer :: Json.Value -> Result(Json.Error, a) where ScalarInteger(a)
Json.kind :: Json.Value -> Json.Kind
Json.offset :: Json.Error -> usize
Json.parse :: Text -> Result(Json.Error, Json.Value)
Json.parseWithDepth :: usize -> Text -> Result(Json.Error, Json.Value)
Json.path :: Json.Error -> Array(Json.Segment)
Json.position :: Json.Value -> usize
Json.prepend :: Json.Segment -> Json.Error -> Json.Error
Json.reason :: Json.Error -> Json.Reason
Json.render :: Json.Value -> Text
Unicode.EndOfInput :: usize -> Unicode.Error
Unicode.InvalidBoundary :: usize -> Unicode.Error
Unicode.InvalidScalar :: usize -> u32 -> Unicode.Error
Unicode.NFC :: Unicode.Form
Unicode.NFD :: Unicode.Form
Unicode.NFKC :: Unicode.Form
Unicode.NFKD :: Unicode.Form
Unicode.UnpairedSurrogate :: usize -> Unicode.Error
Unicode.appendScalar :: Array(u8) -> u32 -> Option(Array(u8))
Unicode.caseFold :: Text -> Text
Unicode.decodeAt :: Text -> usize -> Result(Unicode.Error, (u32, usize))
Unicode.foldScalars :: (a -> u32 ->{e1} a) -> a -> Text ->{e1} a
Unicode.fromScalar :: u32 -> Result(Unicode.Error, Text)
Unicode.fromScalars :: Array(u32) -> Result(Unicode.Error, Text)
Unicode.fromUtf16 :: Array(u16) -> Result(Unicode.Error, Text)
Unicode.graphemes :: Text -> Array(Text)
Unicode.graphemeCount :: Text -> usize
Unicode.foldGraphemes :: (a -> Text ->{e1} a) -> a -> Text ->{e1} a
Unicode.isScalar :: u32 -> bool
Unicode.validPrefix :: Array(u8) -> usize
Unicode.normalize :: Unicode.Form -> Text -> Text
Unicode.scalars :: Text -> Array(u32)
Unicode.surrogatePair :: u16 -> u16 -> Option(u32)
Unicode.toLower :: Text -> Text
Unicode.toUpper :: Text -> Text
Unicode.toUtf16 :: Text -> Array(u16)
deserialize :: Json.Value -> Result(Json.Error, a) where Deserialize(a)
```

## 可选值与结果

[可选值和结果模块](../stdlib/option_result.eidos)会把转换函数或备用值放在容器参数之前。`map` 会在成功时转换值，而 `andThen` 会在成功时调用已经返回容器的函数。`Result.mapError` 只会处理错误。`zip` 和 `zipWith` 遇到两个错误时会保留左侧的错误。因为函数的实参会被提前求值，所以需要按条件运行的备用计算应当通过 `unwrapOrElse` 或 `orElse` 传入回调。

`Option.toResult` 会为 `None` 提供错误值，而 `Result.toOption` 会舍弃错误内容。两个模块中的 `transpose` 会交换嵌套的可选值和结果类型，并保留错误内容。函数体中的 [问号运算符](../design/sugar.md)仍然会在遇到 `None` 或 `Err` 时提前返回。

```text
Option.andThen :: (a ->{e0} Option(b)) -> Option(a) ->{e0} Option(b)
Option.filter :: (a ->{e0} bool) -> Option(a) ->{e0} Option(a)
Option.flatten :: Option(Option(a)) -> Option(a)
Option.isNone :: Option(a) -> bool
Option.isSome :: Option(a) -> bool
Option.map :: (a ->{e0} b) -> Option(a) ->{e0} Option(b)
Option.orElse :: (() ->{e0} Option(a)) -> Option(a) ->{e0} Option(a)
Option.toResult :: a -> Option(b) -> Result(a, b)
Option.toResultElse :: (() ->{e0} a) -> Option(b) ->{e0} Result(a, b)
Option.transpose :: Option(Result(a, b)) -> Result(a, Option(b))
Option.unwrapOr :: a -> Option(a) -> a
Option.unwrapOrElse :: (() ->{e0} a) -> Option(a) ->{e0} a
Option.zip :: Option(a) -> Option(b) -> Option((a, b))
Option.zipWith :: (a -> b ->{e1} c) -> Option(a) -> Option(b) ->{e1} Option(c)
Result.andThen :: (a ->{e0} Result(b, c)) -> Result(b, a) ->{e0} Result(b, c)
Result.error :: Result(a, b) -> Option(a)
Result.flatten :: Result(a, Result(a, b)) -> Result(a, b)
Result.isErr :: Result(a, b) -> bool
Result.isOk :: Result(a, b) -> bool
Result.map :: (a ->{e0} b) -> Result(c, a) ->{e0} Result(c, b)
Result.mapError :: (a ->{e0} b) -> Result(a, c) ->{e0} Result(b, c)
Result.orElse :: (a ->{e0} Result(b, c)) -> Result(a, c) ->{e0} Result(b, c)
Result.toOption :: Result(a, b) -> Option(b)
Result.transpose :: Result(a, Option(b)) -> Option(Result(a, b))
Result.unwrapOr :: a -> Result(b, a) -> a
Result.unwrapOrElse :: (a ->{e0} b) -> Result(a, b) ->{e0} b
Result.zip :: Result(a, b) -> Result(a, c) -> Result(a, (b, c))
Result.zipWith :: (a -> b ->{e1} c) -> Result(d, a) -> Result(d, b) ->{e1} Result(d, c)
```

## 命令行与文本

`args` 会按顺序返回程序的参数。`print` 和 `println` 会分别写出显示文本和带换行的显示文本。`trace` 还会返回原值。`show` 会生成显示文本，`parseInt` 会在转换失败时返回 `None`。至于[文本操作](text.md)，`slice` 会使用左闭右开的字节区间，`fromBytes` 会验证 UTF-8，`jsonString` 会加上引号并且转义控制字符。查找和拆分函数都会先接收模式，再接收原文。

当程序只需要统计行数时，开发者可以直接调用 `Text.lineCount(s)`。同样，`Text.splitCount(p, s)` 会保留空字段的计数，`Unicode.graphemeCount(s)` 会统计扩展字素簇。开发者需要逐段计算时，可以用 `Text.foldLines`、`Text.foldSplit` 和 `Unicode.foldGraphemes`。这些函数会遵循原来的分段规则，并且会按原文顺序调用 `step(累积值, 当前文本)`。

这个程序会返回 `(2, 4, 8)`。因为逗号之间和末尾的空字段都会被计入，所以字段数量是四个。归约函数只会累计各个字段的字节数。

```eidos
main :: () {
    fields := "tea,,water,";
    lengths := Text.foldSplit(fn(n, field) { n + Text.byteLength(field) }, 0, ",", fields);
    (Text.lineCount("a\r\nb\n"), Text.splitCount(",", fields), lengths)
}
```

我们也可以用 `size(Text.lines(s))` 统计行数，或者用 `Text.split("|", " tea | milk ").map(Text.trim)[0]` 取出第一个字段。第二个表达式会返回 `Some("tea")`。这两种写法都可以让原生编译器省去中间数组。我们可以在[性能报告](compiler.md#我们怎样定位表达式的运行开销)中查看 `P301` 的说明。

```text
Text.byteLength :: Text -> usize
Text.bytes :: Text -> Array(u8)
Text.concat :: Array(Text) -> Text
Text.contains :: Text -> Text -> bool
Text.endsWith :: Text -> Text -> bool
Text.fromBytes :: Array(u8) -> Option(Text)
Text.isEmpty :: Text -> bool
Text.join :: Text -> Array(Text) -> Text
Text.jsonString :: Text -> Text
Text.lines :: Text -> Array(Text)
Text.lineCount :: Text -> usize
Text.foldLines :: (a -> Text ->{e1} a) -> a -> Text ->{e1} a
Text.replace :: Text -> Text -> Text -> Text
Text.scalarCount :: Text -> usize
Text.slice :: Text -> usize -> usize -> Option(Text)
Text.split :: Text -> Text -> Array(Text)
Text.splitCount :: Text -> Text -> usize
Text.foldSplit :: (a -> Text ->{e1} a) -> a -> Text -> Text ->{e1} a
Text.startsWith :: Text -> Text -> bool
Text.trim :: Text -> Text
args :: () ->{IO.Arguments} Array(Text)
parseInt :: Text -> Option(i32)
print :: a ->{IO.ConsoleWrite} ()
println :: a ->{IO.ConsoleWrite} ()
show :: a -> Text
trace :: a ->{IO.ConsoleWrite} a
```

## 数组与链表

[数组](arrays.md)和[链表](lists.md)会按照输入顺序查找元素。`foldLeft` 会从左向右处理输入，而 `foldRight` 会从右向左处理输入。`mapReverse` 会反向存放映射结果。`get` 和 `Array.get` 在下标越界时都会返回 `None`。`range` 会排除右端点。`Array.modify` 会先检查下标，`tryFold` 和 `tryMap` 遇到第一个错误时都会停止。`partitionPoint` 会要求满足条件的元素集中在前缀。`buildArray` 会把 `push` 的效果限制在构建回调中。

当程序只需知道每个键出现了多少次时，`Array.countBy` 会直接返回键和计数。至于需要累计金额或合并记录的场合，`Array.foldBy` 会为每个新键使用同一个初始值。函数会按输入顺序先计算当前元素的键，再调用一次 `step(当前组的累积值, 当前元素)`。两种操作都会按键首次出现的顺序返回结果，并且都不需要保留各组的元素数组。

程序会先遇到奇数，所以奇数组会排在前面。程序会返回 `([(1, 3), (0, 2)], [(1, 15), (0, 6)])`。与 `Array.groupBy` 一样，每个非数都会单独成组，正零和负零会被分到同一组。

```eidos
main :: () {
    xs := [7, 4, 3, 2, 5];
    byParity := x => x % 2;
    (Array.countBy(byParity, xs), Array.foldBy(byParity, fn(n, x) { n + x }, 0, xs))
}
```

当每一组的第一个元素就可以作为初始值时，我们可以使用 `Array.reduceBy`。例如，`Array.reduceBy(byParity, fn(a, b) { a + b }, xs)` 会得到 `[(1, 15), (0, 6)]`。程序会为每个元素计算一次键，并且只会从同组的第二个元素开始调用合并函数。空数组会得到 `[]`。

当 `range` 只用作 `Array.countBy`、`Array.foldBy` 或 `Array.reduceBy` 的输入时，原生编译器可以省去区间数组。例如，`Array.countBy(x => x % 2, range(0, 5))` 会返回 `[(0, 3), (1, 2)]`。程序仍然会为每个不同的键保存一组结果。

`Array.concat(left, right)` 会按顺序连接两个数组。原生编译器也可以把 `fold(Array.append, left, right)` 变换成同一次批量操作。如果程序仍然持有原来的数组，程序就仍然可以读取其中的旧值。

下面的程序会把偶数乘以二，然后计算总和，得到 `12`。如果程序只使用总和，LLVM 后端就可以在一次遍历中完成筛选、乘法和求和。如果程序还会用到筛选后的数组，编译器就会保留它。

```eidos
main :: () {
    xs := [1, 2, 3, 4];
    fold(fn(s, x) { s + x }, 0, map(x => x * 2, filter(x => x % 2 == 0, xs)))
}
```

```text
Array.all :: (a ->{e0} bool) -> Array(a) ->{e0} bool
Array.any :: (a ->{e0} bool) -> Array(a) ->{e0} bool
Array.append :: Array(a) -> a -> Array(a)
Array.concat :: Array(a) -> Array(a) -> Array(a)
Array.binarySearch :: a -> Array(a) -> Option(usize) where Ordered(a)
Array.distinct :: Array(a) -> Result(Dict.KeyError, Array(a)) where Hashable(a), Equatable(a)
Array.drop :: usize -> Array(a) -> Array(a)
Array.dropWhile :: (a ->{e0} bool) -> Array(a) ->{e0} Array(a)
Array.filterMap :: (a ->{e0} Option(b)) -> Array(a) ->{e0} Array(b)
Array.find :: (a ->{e0} bool) -> Array(a) ->{e0} Option(a)
Array.flatMap :: (a ->{e0} Array(b)) -> Array(a) ->{e0} Array(b)
Array.foldLeft :: (a -> b ->{e1} a) -> a -> Array(b) ->{e1} a
Array.foldRight :: (a -> b ->{e1} b) -> b -> Array(a) ->{e1} b
Array.get :: Array(a) -> usize -> Option(a)
Array.groupBy :: (a ->{e0} b) -> Array(a) ->{e0} Array((b, Array(a))) where Ordered(b)
Array.countBy :: (a ->{e0} b) -> Array(a) ->{e0} Array((b, usize)) where Ordered(b)
Array.foldBy :: (a ->{e0} b) -> (c -> a ->{e0} c) -> c -> Array(a) ->{e0} Array((b, c)) where Ordered(b)
Array.reduceBy :: (a ->{e0} b) -> (a -> a ->{e0} a) -> Array(a) ->{e0} Array((b, a)) where Ordered(b)
Array.isEmpty :: Array(a) -> bool
Array.lowerBound :: a -> Array(a) -> usize where Ordered(a)
Array.mapIndexed :: (usize -> a ->{e0} b) -> Array(a) ->{e0} Array(b)
Array.modify :: (a ->{e0} a) -> usize -> Array(a) ->{e0} Option(Array(a))
Array.partition :: (a ->{e0} bool) -> Array(a) ->{e0} (Array(a), Array(a))
Array.partitionPoint :: (a -> bool) -> Array(a) -> usize
Array.replace :: Array(a) -> usize -> a -> Option(Array(a))
Array.reverse :: Array(a) -> Array(a)
Array.scanLeft :: (a -> b ->{e1} a) -> a -> Array(b) ->{e1} Array(a)
Array.scanRight :: (a -> b ->{e1} b) -> b -> Array(a) ->{e1} Array(b)
Array.size :: Array(a) -> usize
Array.slice :: Array(a) -> usize -> usize -> Option(Array(a))
Array.sort :: Array(a) -> Array(a) where Ordered(a)
Array.sortBy :: (a ->{e0} b) -> Array(a) ->{e0} Array(a) where Ordered(b)
Array.span :: (a ->{e0} bool) -> Array(a) ->{e0} (Array(a), Array(a))
Array.take :: usize -> Array(a) -> Array(a)
Array.takeWhile :: (a ->{e0} bool) -> Array(a) ->{e0} Array(a)
Array.tryFold :: (a -> b ->{e1} Result(c, a)) -> a -> Array(b) ->{e1} Result(c, a)
Array.tryFold2 :: ((a, b, c) ->{e0} Result(d, a)) -> a -> Array(b) -> Array(c) ->{e0} Result(d, a)
Array.tryForEach :: (a ->{e0} Result(b, c)) -> Array(a) ->{e0} Result(b, ())
Array.tryMap :: (a ->{e0} Result(b, c)) -> Array(a) ->{e0} Result(b, Array(c))
Array.unzip :: Array((a, b)) -> (Array(a), Array(b))
Array.upperBound :: a -> Array(a) -> usize where Ordered(a)
Array.zip :: Array(a) -> Array(b) -> Array((a, b))
Array.zipWith :: (a -> b ->{e1} c) -> Array(a) -> Array(b) ->{e1} Array(c)
List.all :: (a ->{e0} bool) -> List(a) ->{e0} bool
List.any :: (a ->{e0} bool) -> List(a) ->{e0} bool
List.append :: List(a) -> a -> List(a)
List.drop :: usize -> List(a) -> List(a)
List.dropWhile :: (a ->{e0} bool) -> List(a) ->{e0} List(a)
List.filterMap :: (a ->{e0} Option(b)) -> List(a) ->{e0} List(b)
List.find :: (a ->{e0} bool) -> List(a) ->{e0} Option(a)
List.flatMap :: (a ->{e0} List(b)) -> List(a) ->{e0} List(b)
List.foldLeft :: (a -> b ->{e1} a) -> a -> List(b) ->{e1} a
List.foldRight :: (a -> b ->{e1} b) -> b -> List(a) ->{e1} b
List.fromArray :: Array(a) -> List(a)
List.get :: List(a) -> usize -> Option(a)
List.groupBy :: (a ->{e0} b) -> List(a) ->{e0} List((b, List(a))) where Ordered(b)
List.isEmpty :: List(a) -> bool
List.mapIndexed :: (usize -> a ->{e0} b) -> List(a) ->{e0} List(b)
List.mapReverse :: (a ->{e0} b) -> List(a) ->{e0} List(b)
List.partition :: (a ->{e0} bool) -> List(a) ->{e0} (List(a), List(a))
List.reverse :: List(a) -> List(a)
List.scanLeft :: (a -> b ->{e1} a) -> a -> List(b) ->{e1} List(a)
List.scanRight :: (a -> b ->{e1} b) -> b -> List(a) ->{e1} List(b)
List.size :: List(a) -> usize
List.sort :: List(a) -> List(a) where Ordered(a)
List.sortBy :: (a ->{e0} b) -> List(a) ->{e0} List(a) where Ordered(b)
List.span :: (a ->{e0} bool) -> List(a) ->{e0} (List(a), List(a))
List.take :: usize -> List(a) -> List(a)
List.takeWhile :: (a ->{e0} bool) -> List(a) ->{e0} List(a)
List.toArray :: List(a) -> Array(a)
List.unzip :: List((a, b)) -> (List(a), List(b))
List.zip :: List(a) -> List(b) -> List((a, b))
List.zipWith :: (a -> b ->{e1} c) -> List(a) -> List(b) ->{e1} List(c)
buildArray :: (Builder(a) ->{Build} ()) -> Array(a)
filter :: (a ->{e0} bool) -> Array(a) ->{e0} Array(a)
fold :: (a -> b ->{e1} a) -> a -> Array(b) ->{e1} a
get :: Array(a) -> i32 -> Option(a)
len :: Array(a) -> i32
push :: Builder(a) -> a ->{Build} ()
range :: i32 -> i32 -> Array(i32)
```

## 队列、映射与集合

`tryFold` 会按照 `foldLeft` 的顺序遍历元素，并且会在步骤函数第一次返回 `Err` 时停止。队列会先访问队首。`Dict` 和 `Set` 会按键的升序遍历。哈希映射和哈希集合的遍历顺序可能会变化。空集合会直接返回 `Ok(start)`，因此步骤函数不会被调用。

[队列](../stdlib/containers.eidos)会按先进先出的顺序返回元素。`dequeue` 会同时返回队首和剩余队列，空队列会返回 `None`。沿着同一个版本连续入队和出队时，每次操作的均摊时间为常数。程序如果保留了旧队列，入队时就可能复制底层数组。出队时，队列有时会复制剩余元素，以便释放已经用过的存储空间。

[有序映射与集合](../stdlib/containers.eidos)通常会使用 AVL 树。查找、插入和删除会沿树高访问节点，并且保留旧版本。相同键的新值会覆盖旧值。如果程序从数组批量建立整数键字典，随后只按键查找，LLVM 后端就可以为[键值对建立索引](containers.md)。集合会忽略重复元素。因为非数无法参与全序比较，所以带有错误返回值的接口会报告 `Err(InvalidKey)`。当 `Dict.insert`、`Set.insert` 或 `Dict.update` 可能遇到非数时，编译器会给出 `W104` 警告。`entries`、`foldLeft` 和集合的 `toArray` 都会按键的升序访问元素。队列、有序映射和集合的 `size` 都会直接读取计数。

```text
Dict.InvalidKey :: Dict.KeyError
Dict.contains :: Dict.Map(a, b) -> a -> bool where Ordered(a)
Dict.difference :: Dict.Map(a, b) -> Dict.Map(a, c) -> Dict.Map(a, b) where Ordered(a)
Dict.empty :: () -> Dict.Map(a, b)
Dict.entries :: Dict.Map(a, b) -> Array((a, b))
Dict.mapEntries :: (a -> b ->{e1} c) -> Dict.Map(a, b) ->{e1} Array(c)
Dict.filter :: (a -> b ->{e1} bool) -> Dict.Map(a, b) ->{e1} Dict.Map(a, b) where Ordered(a)
Dict.foldLeft :: (a -> b -> c ->{e2} a) -> a -> Dict.Map(b, c) ->{e2} a
Dict.tryFold :: (a -> b -> c ->{e2} Result(d, a)) -> a -> Dict.Map(b, c) ->{e2} Result(d, a)
Dict.fromArray :: Array((a, b)) -> Result(Dict.KeyError, Dict.Map(a, b)) where Ordered(a)
Dict.get :: Dict.Map(a, b) -> a -> Option(b) where Ordered(a)
Dict.insert :: Dict.Map(a, b) -> a -> b -> Dict.Map(a, b) where Ordered(a)
Dict.insertIfAbsent :: Dict.Map(a, b) -> a -> b -> Dict.Map(a, b) where Ordered(a)
Dict.intersection :: Dict.Map(a, b) -> Dict.Map(a, c) -> Dict.Map(a, b) where Ordered(a)
Dict.isEmpty :: Dict.Map(a, b) -> bool
Dict.keys :: Dict.Map(a, b) -> Array(a)
Dict.mapValues :: (a -> b ->{e1} c) -> Dict.Map(a, b) ->{e1} Dict.Map(a, c)
Dict.remove :: Dict.Map(a, b) -> a -> Dict.Map(a, b) where Ordered(a)
Dict.size :: Dict.Map(a, b) -> usize
Dict.tryGet :: Dict.Map(a, b) -> a -> Result(Dict.KeyError, Option(b)) where Ordered(a)
Dict.tryInsert :: Dict.Map(a, b) -> a -> b -> Result(Dict.KeyError, Dict.Map(a, b)) where Ordered(a)
Dict.tryInsertIfAbsent :: Dict.Map(a, b) -> a -> b -> Result(Dict.KeyError, Dict.Map(a, b)) where Ordered(a)
Dict.update :: Dict.Map(a, b) -> a -> (Option(b) ->{e2} Option(b)) ->{e2} Dict.Map(a, b) where Ordered(a)
Dict.updateWith :: Dict.Map(a, b) -> a -> b -> (b ->{e2} b) ->{e2} Dict.Map(a, b) where Ordered(a)
Dict.Map.update :: a -> b -> (b ->{e2} b) -> Dict.Map(a, b) ->{e2} Dict.Map(a, b) where Ordered(a)
Dict.tryUpdate :: Dict.Map(a, b) -> a -> (Option(b) ->{e2} Option(b)) ->{e2} Result(Dict.KeyError, Dict.Map(a, b)) where Ordered(a)
Dict.tryUpdateWith :: Dict.Map(a, b) -> a -> b -> (b ->{e2} Option(b)) ->{e2} Result(Dict.KeyError, Dict.Map(a, b)) where Ordered(a)
Dict.Map.tryUpdate :: a -> b -> (b ->{e2} Option(b)) -> Dict.Map(a, b) ->{e2} Result(Dict.KeyError, Dict.Map(a, b)) where Ordered(a)
Dict.tryRemove :: Dict.Map(a, b) -> a -> Result(Dict.KeyError, Dict.Map(a, b)) where Ordered(a)
Dict.unionWith :: (a -> a ->{e1} a) -> Dict.Map(b, a) -> Dict.Map(b, a) ->{e1} Dict.Map(b, a) where Ordered(b)
Dict.unite :: Dict.Map(a, b) -> Dict.Map(a, b) -> Dict.Map(a, b) where Ordered(a)
Dict.values :: Dict.Map(a, b) -> Array(b)
Queue.dequeue :: Queue.Queue(a) -> Option((a, Queue.Queue(a)))
Queue.empty :: () -> Queue.Queue(a)
Queue.enqueue :: Queue.Queue(a) -> a -> Queue.Queue(a)
Queue.foldLeft :: (a -> b ->{e1} a) -> a -> Queue.Queue(b) ->{e1} a
Queue.tryFold :: (a -> b ->{e1} Result(c, a)) -> a -> Queue.Queue(b) ->{e1} Result(c, a)
Queue.fromArray :: Array(a) -> Queue.Queue(a)
Queue.isEmpty :: Queue.Queue(a) -> bool
Queue.map :: (a ->{e0} b) -> Queue.Queue(a) ->{e0} Queue.Queue(b)
Queue.peek :: Queue.Queue(a) -> Option(a)
Queue.size :: Queue.Queue(a) -> usize
Queue.toArray :: Queue.Queue(a) -> Array(a)
Set.contains :: Set.Set(a) -> a -> bool where Ordered(a)
Set.difference :: Set.Set(a) -> Set.Set(a) -> Set.Set(a) where Ordered(a)
Set.empty :: () -> Set.Set(a)
Set.foldLeft :: (a -> b ->{e1} a) -> a -> Set.Set(b) ->{e1} a
Set.tryFold :: (a -> b ->{e1} Result(c, a)) -> a -> Set.Set(b) ->{e1} Result(c, a)
Set.fromArray :: Array(a) -> Result(Dict.KeyError, Set.Set(a)) where Ordered(a)
Set.insert :: Set.Set(a) -> a -> Set.Set(a) where Ordered(a)
Set.intersection :: Set.Set(a) -> Set.Set(a) -> Set.Set(a) where Ordered(a)
Set.isEmpty :: Set.Set(a) -> bool
Set.isSubset :: Set.Set(a) -> Set.Set(a) -> bool where Ordered(a)
Set.remove :: Set.Set(a) -> a -> Set.Set(a) where Ordered(a)
Set.size :: Set.Set(a) -> usize
Set.symmetricDifference :: Set.Set(a) -> Set.Set(a) -> Set.Set(a) where Ordered(a)
Set.toArray :: Set.Set(a) -> Array(a)
Set.tryContains :: Set.Set(a) -> a -> Result(Dict.KeyError, bool) where Ordered(a)
Set.tryInsert :: Set.Set(a) -> a -> Result(Dict.KeyError, Set.Set(a)) where Ordered(a)
Set.tryRemove :: Set.Set(a) -> a -> Result(Dict.KeyError, Set.Set(a)) where Ordered(a)
Set.unite :: Set.Set(a) -> Set.Set(a) -> Set.Set(a) where Ordered(a)
```

## 哈希映射与哈希集合

[哈希容器](../stdlib/hash.eidos)已经支持内置的哈希函数和自定义的纯哈希函数。程序可以通过 [容器教程](containers.md)了解键相等时的约束、哈希冲突和非法键的处理方式。LLVM 后端会在条件允许时复用独占的存储。保留旧版本时，较大的表可以只复制修改涉及的部分，但是调整容量仍然可能重建整张表。

我们可以在有序映射和哈希映射上直接使用 `counts.update(word, 0, n => n + 1)`。映射会在一次查找中取出旧值。只有键不存在时，回调才会收到初始值 `0`。下面的程序会返回 `(Some(1), Some(2))`，所以我们仍然可以从旧映射中读到更新前的计数。

```eidos
main :: () {
    before := Dict.insert(Dict.empty(), "tea", 1);
    after := before.update("tea", 0, n => n + 1);
    (Dict.get(before, "tea"), Dict.get(after, "tea"))
}
```

如果回调可能放弃修改，我们可以调用 `counts.tryUpdate(word, 0, n => Some(n + 1))`。回调返回 `None` 时，方法会返回 `Ok` 包含的原映射，原先不存在的键也会继续缺失。键无效时，`tryUpdate` 方法会返回 `Err(Dict.InvalidKey)`，`update` 方法会返回原映射，两者都会跳过回调。我们也可以使用 `Dict.updateWith`、`Dict.tryUpdateWith`、`HashMap.updateWith` 和 `HashMap.tryUpdateWith` 的函数形式。

至于不带初始值的三参数函数，`Dict.update`、`HashMap.update` 以及各自的 `tryUpdate` 都会把 `Option` 交给回调。在这些函数里，回调返回 `None` 会删除已有的键。如果我们只希望补入缺失的键，可以使用 `Dict.insertIfAbsent`、`Dict.tryInsertIfAbsent` 或 `HashMap.tryInsertIfAbsent`。

```text
Hash.bytes :: Array(u8) -> u64
Hash.integer :: a -> u64 where ScalarInteger(a)
HashMap.contains :: HashMap.Map(a, b) -> a -> bool where Equatable(a)
HashMap.difference :: HashMap.Map(a, b) -> HashMap.Map(a, c) -> HashMap.Map(a, b) where Equatable(a)
HashMap.empty :: () -> HashMap.Map(a, b) where Hashable(a)
HashMap.entries :: HashMap.Map(a, b) -> Array((a, b))
HashMap.mapEntries :: (a -> b ->{e1} c) -> HashMap.Map(a, b) ->{e1} Array(c)
HashMap.equal :: HashMap.Map(a, b) -> HashMap.Map(a, b) -> bool where Equatable(a), Equatable(b)
HashMap.filter :: (a -> b ->{e1} bool) -> HashMap.Map(a, b) ->{e1} HashMap.Map(a, b) where Equatable(a)
HashMap.foldLeft :: (a -> b -> c ->{e2} a) -> a -> HashMap.Map(b, c) ->{e2} a
HashMap.tryFold :: (a -> b -> c ->{e2} Result(d, a)) -> a -> HashMap.Map(b, c) ->{e2} Result(d, a)
HashMap.fromArray :: Array((a, b)) -> Result(Dict.KeyError, HashMap.Map(a, b)) where Equatable(a), Hashable(a)
HashMap.get :: HashMap.Map(a, b) -> a -> Option(b) where Equatable(a)
HashMap.intersection :: HashMap.Map(a, b) -> HashMap.Map(a, c) -> HashMap.Map(a, b) where Equatable(a)
HashMap.isEmpty :: HashMap.Map(a, b) -> bool
HashMap.size :: HashMap.Map(a, b) -> usize
HashMap.tryGet :: HashMap.Map(a, b) -> a -> Result(Dict.KeyError, Option(b)) where Equatable(a)
HashMap.tryInsert :: HashMap.Map(a, b) -> a -> b -> Result(Dict.KeyError, HashMap.Map(a, b)) where Equatable(a)
HashMap.tryInsertIfAbsent :: HashMap.Map(a, b) -> a -> b -> Result(Dict.KeyError, HashMap.Map(a, b)) where Equatable(a)
HashMap.update :: HashMap.Map(a, b) -> a -> (Option(b) ->{e2} Option(b)) ->{e2} HashMap.Map(a, b) where Equatable(a)
HashMap.updateWith :: HashMap.Map(a, b) -> a -> b -> (b ->{e2} b) ->{e2} HashMap.Map(a, b) where Equatable(a)
HashMap.Map.update :: a -> b -> (b ->{e2} b) -> HashMap.Map(a, b) ->{e2} HashMap.Map(a, b) where Equatable(a)
HashMap.tryUpdate :: HashMap.Map(a, b) -> a -> (Option(b) ->{e2} Option(b)) ->{e2} Result(Dict.KeyError, HashMap.Map(a, b)) where Equatable(a)
HashMap.tryUpdateWith :: HashMap.Map(a, b) -> a -> b -> (b ->{e2} Option(b)) ->{e2} Result(Dict.KeyError, HashMap.Map(a, b)) where Equatable(a)
HashMap.Map.tryUpdate :: a -> b -> (b ->{e2} Option(b)) -> HashMap.Map(a, b) ->{e2} Result(Dict.KeyError, HashMap.Map(a, b)) where Equatable(a)
HashMap.tryRemove :: HashMap.Map(a, b) -> a -> Result(Dict.KeyError, HashMap.Map(a, b)) where Equatable(a)
HashMap.unite :: HashMap.Map(a, b) -> HashMap.Map(a, b) -> HashMap.Map(a, b) where Equatable(a)
HashMap.withHasher :: (a -> u64) -> HashMap.Map(a, b)
HashSet.contains :: HashSet.Set(a) -> a -> bool where Equatable(a)
HashSet.difference :: HashSet.Set(a) -> HashSet.Set(a) -> HashSet.Set(a) where Equatable(a)
HashSet.empty :: () -> HashSet.Set(a) where Hashable(a)
HashSet.equal :: HashSet.Set(a) -> HashSet.Set(a) -> bool where Equatable(a)
HashSet.foldLeft :: (a -> b ->{e1} a) -> a -> HashSet.Set(b) ->{e1} a
HashSet.tryFold :: (a -> b ->{e1} Result(c, a)) -> a -> HashSet.Set(b) ->{e1} Result(c, a)
HashSet.fromArray :: Array(a) -> Result(Dict.KeyError, HashSet.Set(a)) where Equatable(a), Hashable(a)
HashSet.intersection :: HashSet.Set(a) -> HashSet.Set(a) -> HashSet.Set(a) where Equatable(a)
HashSet.isEmpty :: HashSet.Set(a) -> bool
HashSet.isSubset :: HashSet.Set(a) -> HashSet.Set(a) -> bool where Equatable(a)
HashSet.size :: HashSet.Set(a) -> usize
HashSet.symmetricDifference :: HashSet.Set(a) -> HashSet.Set(a) -> HashSet.Set(a) where Equatable(a)
HashSet.toArray :: HashSet.Set(a) -> Array(a)
HashSet.tryContains :: HashSet.Set(a) -> a -> Result(Dict.KeyError, bool) where Equatable(a)
HashSet.tryInsert :: HashSet.Set(a) -> a -> Result(Dict.KeyError, HashSet.Set(a)) where Equatable(a)
HashSet.tryRemove :: HashSet.Set(a) -> a -> Result(Dict.KeyError, HashSet.Set(a)) where Equatable(a)
HashSet.unite :: HashSet.Set(a) -> HashSet.Set(a) -> HashSet.Set(a) where Equatable(a)
HashSet.withHasher :: (a -> u64) -> HashSet.Set(a)
hash :: a -> u64 where Hashable(a)
```

## 图与节点

[图示例](../examples/graph.eidos)已经演示了节点删除和槽位复用。`insert` 会返回新图和节点标识。`connect` 会建立单向边，并且忽略重复的边和失效的标识。`neighbors` 会过滤已删除的目标。调用者应当在同一张图的版本之间使用节点标识。`nodes` 会按槽位顺序返回当前有效的节点，`edges` 会保留每个节点的出边顺序。`size` 会扫描槽位并统计有效节点。`update` 和 `disconnect` 都会检查节点的版本，`transpose` 会保留节点标识并且反转所有有效边。

```text
Graph.connect :: Graph(a) -> NodeId -> NodeId -> Graph(a)
Graph.contains :: Graph(a) -> NodeId -> bool
Graph.disconnect :: Graph(a) -> NodeId -> NodeId -> Graph(a)
Graph.edges :: Graph(a) -> Array((NodeId, NodeId))
Graph.empty :: () -> Graph(a)
Graph.foldLeft :: (a -> NodeId -> b ->{e1} a) -> a -> Graph(b) ->{e1} a
Graph.get :: Graph(a) -> NodeId -> Option(a)
Graph.hasEdge :: Graph(a) -> NodeId -> NodeId -> bool
Graph.insert :: Graph(a) -> a -> (Graph(a), NodeId)
Graph.neighbors :: Graph(a) -> NodeId -> Array(NodeId)
Graph.nodes :: Graph(a) -> Array(NodeId)
Graph.remove :: Graph(a) -> NodeId -> Graph(a)
Graph.size :: Graph(a) -> usize
Graph.transpose :: Graph(a) -> Graph(a)
Graph.update :: Graph(a) -> NodeId -> a -> Graph(a)
```

## 浮点数的位表示

`Float.bits32` 和 `Float.bits64` 会返回浮点数的 IEEE 754 位表示。`Float.fromBits32` 和 `Float.fromBits64` 会把相同的位解释为浮点数。程序使用相同位宽的函数往返转换时，零的符号和 NaN 携带的数据都会保留。

```text
Float.bits32 :: f32 -> u32
Float.bits64 :: f64 -> u64
Float.fromBits32 :: u32 -> f32
Float.fromBits64 :: u64 -> f64
```

## 如何把精确数值编码成二进制浮点数

[FloatFormat 模块](../stdlib/float_format.eidos)会把带符号的十进制或十六进制文本直接编码成小端字节数组。例如，`FloatFormat.encode(FloatFormat.extended80(), FloatFormat.NearestEven, "0x1p-16445")` 会返回 `Ok`，其中第一个字节是 `1`，其余九个字节都是 `0`。调用者已经持有两个有符号大整数时，可以将它们传给 `encodeRatio`。如果分母为零，函数就会返回 `Err(DivisionByZero)`。编码器会在确定目标精度后只舍入一次。

```text
FloatFormat.DivisionByZero :: FloatFormat.Error
FloatFormat.Format :: i32 -> i32 -> i32 -> bool -> FloatFormat.Format
FloatFormat.InvalidFormat :: FloatFormat.Error
FloatFormat.InvalidLiteral :: FloatFormat.Error
FloatFormat.NearestAway :: FloatFormat.Rounding
FloatFormat.NearestEven :: FloatFormat.Rounding
FloatFormat.OutOfRange :: FloatFormat.Error
FloatFormat.TowardNegative :: FloatFormat.Rounding
FloatFormat.TowardPositive :: FloatFormat.Rounding
FloatFormat.TowardZero :: FloatFormat.Rounding
FloatFormat.binary128 :: () -> FloatFormat.Format
FloatFormat.binary16 :: () -> FloatFormat.Format
FloatFormat.binary32 :: () -> FloatFormat.Format
FloatFormat.binary64 :: () -> FloatFormat.Format
FloatFormat.extended80 :: () -> FloatFormat.Format
FloatFormat.encode :: FloatFormat.Format -> FloatFormat.Rounding -> Text -> Result(FloatFormat.Error, Array(u8))
FloatFormat.encodeRatio :: FloatFormat.Format -> FloatFormat.Rounding -> BigInt.BigInt -> BigInt.BigInt -> Result(FloatFormat.Error, Array(u8))
```

调用者可以选择 `binary16()`、`binary32()`、`binary64()`、`extended80()` 或 `binary128()`。其中 `extended80()` 会显式保存整数位，并且只占十个字节。调用者需要按照目标平台的要求补齐存储空间。调用者也可以使用 `Format(precision, minExponent, maxExponent, explicitInteger)`。有效位数会包含首位，取值范围为 2 至 65536。正规数的最小指数和最大指数必须依次落在 −65535 至 65535 之间。指数编码零会表示零或非正规数，正规数的编码将从一开始递增，随后一个编码会表示无穷大。符号位会位于指数字段的高位一侧，剩余的高位将被填零。

`NearestEven` 和 `NearestAway` 都会选择最近的可表示值。遇到中点时，前者会选择最低位为零的结果，后者会选择绝对值较大的结果。`TowardZero`、`TowardPositive` 和 `TowardNegative` 将分别向零、正无穷和负无穷舍入。十进制文本可以带 `e` 指数，以 `0x` 开头的十六进制文本可以带 `p` 二进制指数。编码器会接受大写字母，但是会对空白、类型后缀和非有限值的拼写返回 `InvalidLiteral`。格式参数无效时，编码器会返回 `InvalidFormat`。如果中间指数超出了实现所用的整数范围，编码器可能会返回 `OutOfRange`。

## 运行时任意精度整数

[BigInt 模块](../stdlib/bigint.eidos)已经提供了可以随数值增长的有符号整数类型 `BigInt.BigInt`。调用者可以使用 `BigInt.parse` 读取十进制文本，也可以使用 `BigInt.fromInt` 从定宽整数精确转换。`BigInt.divRem` 会返回向零取整的商和与被除数同号或为零的余数。除数等于零时，函数会返回 `Err(BigInt.DivisionByZero)`。[任意精度示例](../examples/bigint.eidos)已经展示了乘法、除余和序列化。

```text
BigInt.DivisionByZero :: BigInt.DivisionError
BigInt.abs :: BigInt.BigInt -> BigInt.BigInt
BigInt.add :: BigInt.BigInt -> BigInt.BigInt -> BigInt.BigInt
BigInt.checkedCast :: BigInt.BigInt -> Option(a) where ScalarInteger(a)
BigInt.compare :: BigInt.BigInt -> BigInt.BigInt -> i32
BigInt.divRem :: BigInt.BigInt -> BigInt.BigInt -> Result(BigInt.DivisionError, (BigInt.BigInt, BigInt.BigInt))
BigInt.divide :: BigInt.BigInt -> BigInt.BigInt -> Result(BigInt.DivisionError, BigInt.BigInt)
BigInt.fromInt :: a -> BigInt.BigInt where ScalarInteger(a)
BigInt.isNegative :: BigInt.BigInt -> bool
BigInt.isZero :: BigInt.BigInt -> bool
BigInt.multiply :: BigInt.BigInt -> BigInt.BigInt -> BigInt.BigInt
BigInt.negate :: BigInt.BigInt -> BigInt.BigInt
BigInt.parse :: Text -> Result(Int.ParseError, BigInt.BigInt)
BigInt.remainder :: BigInt.BigInt -> BigInt.BigInt -> Result(BigInt.DivisionError, BigInt.BigInt)
BigInt.saturatingCast :: BigInt.BigInt -> a where ScalarInteger(a)
BigInt.subtract :: BigInt.BigInt -> BigInt.BigInt -> BigInt.BigInt
BigInt.timesPowerOfTen :: BigInt.BigInt -> usize -> BigInt.BigInt
BigInt.toText :: BigInt.BigInt -> Text
BigInt.wrapCast :: BigInt.BigInt -> a where ScalarInteger(a)
BigInt.zero :: () -> BigInt.BigInt
```

## 任意精度十进制数

[Decimal 模块](../stdlib/decimal.eidos)会分别保存整数系数和小数位数。加法和减法会保留两个输入中较多的小数位数。乘法会将两个输入的小数位数相加。程序员可以通过 `Decimal.divide` 和 `Decimal.rescale` 指定小数位数，也可以通过 `Decimal.roundSignificant` 指定有效数字的位数。[数值教程](arithmetic.md)已经说明了舍入规则和错误类型。

```text
Decimal.AwayFromZero :: Decimal.Rounding
Decimal.Ceiling :: Decimal.Rounding
Decimal.DivisionByZero :: Decimal.Error
Decimal.EmptyInput :: Decimal.Error
Decimal.Exact :: Decimal.Rounding
Decimal.Floor :: Decimal.Rounding
Decimal.HalfDown :: Decimal.Rounding
Decimal.HalfEven :: Decimal.Rounding
Decimal.HalfUp :: Decimal.Rounding
Decimal.Inexact :: Decimal.Error
Decimal.InvalidDigit :: usize -> Decimal.Error
Decimal.Overflow :: Decimal.Error
Decimal.ScaleOverflow :: Decimal.Error
Decimal.TowardZero :: Decimal.Rounding
Decimal.ZeroPrecision :: Decimal.Error
Decimal.abs :: Decimal.Decimal -> Decimal.Decimal
Decimal.add :: Decimal.Decimal -> Decimal.Decimal -> Decimal.Decimal
Decimal.coefficient :: Decimal.Decimal -> BigInt.BigInt
Decimal.compare :: Decimal.Decimal -> Decimal.Decimal -> i32
Decimal.divide :: Decimal.Decimal -> Decimal.Decimal -> usize -> Decimal.Rounding -> Result(Decimal.Error, Decimal.Decimal)
Decimal.fromBigInt :: BigInt.BigInt -> Decimal.Decimal
Decimal.fromInt :: a -> Decimal.Decimal where ScalarInteger(a)
Decimal.multiply :: Decimal.Decimal -> Decimal.Decimal -> Result(Decimal.Error, Decimal.Decimal)
Decimal.negate :: Decimal.Decimal -> Decimal.Decimal
Decimal.parse :: Text -> Result(Decimal.Error, Decimal.Decimal)
Decimal.rescale :: Decimal.Decimal -> usize -> Decimal.Rounding -> Result(Decimal.Error, Decimal.Decimal)
Decimal.roundSignificant :: Decimal.Decimal -> usize -> Decimal.Rounding -> Result(Decimal.Error, Decimal.Decimal)
Decimal.scale :: Decimal.Decimal -> usize
Decimal.scaleByPowerOfTen :: Decimal.Decimal -> i32 -> Result(Decimal.Error, Decimal.Decimal)
Decimal.subtract :: Decimal.Decimal -> Decimal.Decimal -> Decimal.Decimal
Decimal.toBigInt :: Decimal.Decimal -> Decimal.Rounding -> Result(Decimal.Error, BigInt.BigInt)
Decimal.toInt :: Decimal.Decimal -> Decimal.Rounding -> Result(Decimal.Error, a) where ScalarInteger(a)
Decimal.toText :: Decimal.Decimal -> Text
```

## 数值和向量

[整数转换示例](../examples/integer_bytes.eidos)已经展示了 `Int.parse`、字节序转换和三种缩窄方式。程序员可以通过 `ScalarInteger(a)` 限定标量整数。编译器会根据返回类型推断目标位宽和符号。`Int.parse` 会在失败时返回 `Err`，其中的 `Int.ParseError` 会区分空输入、非法数字、溢出和无符号整数的负号。[数值教程](arithmetic.md)已经说明了错误位置与填充位的规则。

[整数检查函数](arithmetic.md)会在溢出时返回 `None`，饱和函数会把结果限制在整数范围内。`fma` 会对乘加结果做一次舍入。[向量示例](../examples/simd.eidos)已经演示了广播、逐通道选择和转换。`load` 会在剩余元素不足时返回 `None`。

`Int.toF32` 会将定宽整数直接转换为最接近的单精度浮点数。两个候选值与原数等距时，转换会选择有效数字最低位为零的值。例如，`16777217` 会被舍入为 `16777216.0`，而 `16777219` 会被舍入为 `16777220.0`。结果溢出时，转换会保留符号并返回无穷大。`Int.toF32Vector` 会按相同规则转换每个通道，并且会保留通道数。两个函数都不会先把输入转换为双精度浮点数。

```text
Ord.clamp :: a -> a -> a -> Option(a) where Ordered(a)
Ord.max :: a -> a -> a where Ordered(a)
Ord.min :: a -> a -> a where Ordered(a)
Int.EmptyInput :: Int.ParseError
Int.InvalidDigit :: usize -> Int.ParseError
Int.NegativeUnsigned :: Int.ParseError
Int.Overflow :: usize -> Int.ParseError
Int.bitAnd :: a -> a -> a where ScalarInteger(a)
Int.bitNot :: a -> a where ScalarInteger(a)
Int.bitOr :: a -> a -> a where ScalarInteger(a)
Int.bitXor :: a -> a -> a where ScalarInteger(a)
Int.checkedAbs :: a -> Option(a) where ScalarInteger(a)
Int.checkedCast :: a -> Option(b) where ScalarInteger(a), ScalarInteger(b)
Int.checkedPow :: a -> usize -> Option(a) where ScalarInteger(a)
Int.fromBytesBE :: Array(u8) -> Option(a) where ScalarInteger(a)
Int.fromBytesLE :: Array(u8) -> Option(a) where ScalarInteger(a)
Int.gcd :: a -> a -> Option(a) where ScalarInteger(a)
Int.lcm :: a -> a -> Option(a) where ScalarInteger(a)
Int.maxValue :: () -> a where ScalarInteger(a)
Int.minValue :: () -> a where ScalarInteger(a)
Int.parse :: Text -> Result(Int.ParseError, a) where ScalarInteger(a)
Int.pow :: a -> usize -> a where ScalarInteger(a)
Int.saturatingCast :: a -> b where ScalarInteger(a), ScalarInteger(b)
Int.shiftLeft :: a -> usize -> a where ScalarInteger(a)
Int.shiftRight :: a -> usize -> a where ScalarInteger(a)
Int.sqrt :: a -> Option(a) where ScalarInteger(a)
Int.toBytesBE :: a -> Array(u8) where ScalarInteger(a)
Int.toBytesLE :: a -> Array(u8) where ScalarInteger(a)
Int.toF32 :: a -> f32 where ScalarInteger(a)
Int.toF32Vector :: Simd(a, n) -> Simd(f32, n) where ScalarInteger(a)
Int.width :: a -> usize where ScalarInteger(a)
Int.wrapCast :: a -> b where ScalarInteger(a), ScalarInteger(b)
checkedAdd :: a -> a -> Option(a) where Integer(a)
checkedMul :: a -> a -> Option(a) where Integer(a)
checkedSub :: a -> a -> Option(a) where Integer(a)
fma :: a -> a -> a -> a where Floating(a)
lanes :: Simd(a, b) -> Array(a)
load :: Array(a) -> usize -> Option(Simd(a, b))
saturatingAdd :: a -> a -> a where Integer(a)
saturatingMul :: a -> a -> a where Integer(a)
saturatingSub :: a -> a -> a where Integer(a)
select :: Mask(a) -> Simd(b, a) -> Simd(b, a) -> Simd(b, a)
splat :: a -> Simd(a, b)
```

## 日期、时间和时区

[时间教程](time.md)已经说明了时间戳和时区偏移量的单位，以及日期范围和时钟的使用方法。

```text
Calendar.InvalidDate :: Calendar.Error
Calendar.InvalidOffset :: Calendar.Error
Calendar.InvalidTime :: Calendar.Error
Calendar.InvalidTransition :: usize -> Calendar.Error
Calendar.OutOfRange :: Calendar.Error
Calendar.addDays :: Calendar.Date -> i32 -> Result(Calendar.Error, Calendar.Date)
Calendar.date :: i32 -> i32 -> i32 -> Result(Calendar.Error, Calendar.Date)
Calendar.datePart :: Calendar.DateTime -> Calendar.Date
Calendar.dateTime :: Calendar.Date -> i32 -> i32 -> i32 -> i32 -> i32 -> Result(Calendar.Error, Calendar.DateTime)
Calendar.dayOfYear :: Calendar.Date -> i32
Calendar.daysBetween :: Calendar.Date -> Calendar.Date -> i32
Calendar.daysInMonth :: i32 -> i32 -> Result(Calendar.Error, i32)
Calendar.fromUnixMillis :: i64 -> i32 -> Result(Calendar.Error, Calendar.DateTime)
Calendar.isLeapYear :: i32 -> bool
Calendar.parts :: Calendar.Date -> (i32, i32, i32)
Calendar.timeParts :: Calendar.DateTime -> (i32, i32, i32, i32, i32)
Calendar.toUnixMillis :: Calendar.DateTime -> i64
Calendar.weekday :: Calendar.Date -> i32
Clock.monotonicNanos :: () ->{IO.Clock} Option(u64)
Clock.unixMillis :: () ->{IO.Clock} Option(i64)
TimeZone.at :: TimeZone.Zone -> i64 -> Result(Calendar.Error, Calendar.DateTime)
TimeZone.fixed :: i32 -> Result(Calendar.Error, TimeZone.Zone)
TimeZone.fromTransitions :: i32 -> Array((i64, i32)) -> Result(Calendar.Error, TimeZone.Zone)
TimeZone.named :: Text -> Option(TimeZone.Zone)
TimeZone.offsetAt :: TimeZone.Zone -> i64 -> i32
TimeZone.utc :: () -> TimeZone.Zone
TimeZone.version :: () -> Text
```

## 随机数

[随机数模块](../stdlib/random.eidos)会显式传递生成器的状态。程序可以使用固定种子复现实验，也可以通过 `Random.fromSystem` 从宿主系统读取种子。

```text
Random.below :: u64 -> Random.State -> Option((u64, Random.State))
Random.choose :: Array(a) -> Random.State -> Option((a, Random.State))
Random.fromSystem :: () ->{IO.Entropy} Option(Random.State)
Random.nextBool :: Random.State -> (bool, Random.State)
Random.nextU64 :: Random.State -> (u64, Random.State)
Random.seed :: u64 -> Random.State
Random.shuffle :: Array(a) -> Random.State -> (Array(a), Random.State)
Random.systemSeed :: () ->{IO.Entropy} Option(u64)
```

## 环境变量、目录和进程

如果父进程正在通过标准输入和标准输出收发消息，我们可以用 `Process.runTool(program, args)` 启动工具。子进程读取标准输入时会立即遇到文件结束符，并且它的标准输出和标准错误都会写入父进程的标准错误。`Process.captureToFile(program, args, path)` 也会让子进程读到输入结束，但是会将标准输出写入新文件，诊断信息仍会写入标准错误。如果目标文件已经存在，函数就会返回错误。

入口函数可以直接返回 [`Process.status(code)`](compiler.md#程序入口如何确定类型) 来指定退出码。这个函数只会构造状态值，因此调用它不会提前结束进程。`Process.run` 则会返回子进程的实际退出结果。

`Process.id()` 会返回进程编号。`Thread.sleepMillis(ms)` 会暂停当前线程。两者都需要操作系统。[LLVM 后端](system.md)已经支持在 Windows 和 Linux 的独立程序中直接执行这两个操作，程序无须链接 C 运行库。

[系统接口](system.md)会通过 `System.Error` 报告无效输入、权限、路径和编码错误。`Env.lookup` 会把缺少变量和空字符串分别表示为 `Ok(None)` 和 `Ok(Some(""))`。

`Console.readBytes` 会从标准输入读取指定数量的字节。如果输入提前结束，它会返回已经读到的字节。负数长度和读取错误会使它返回 `None`。`Console.writeBytes` 和 `Console.errorBytes` 会分别写入标准输出和标准错误。对应的文本接口会使用 UTF-8 编码。

```text
Console.readBytes :: i32 ->{IO.ConsoleRead} Option(Array(u8))
Console.writeBytes :: Array(u8) ->{IO.ConsoleWrite} bool
Console.errorBytes :: Array(u8) ->{IO.ConsoleWrite} bool
Console.writeText :: Text ->{IO.ConsoleWrite} bool
Console.errorText :: Text ->{IO.ConsoleWrite} bool
Directory.create :: Text ->{IO.FileWrite} Result(System.Error, ())
Directory.current :: () ->{IO.Environment} Result(System.Error, Text)
Directory.list :: Text ->{IO.FileRead} Result(System.Error, Array(Text))
Directory.removeEmpty :: Text ->{IO.FileWrite} Result(System.Error, ())
Env.get :: Text ->{IO.Environment} Result(System.Error, Text)
Env.lookup :: Text ->{IO.Environment} Result(System.Error, Option(Text))
Process.Exited :: u32 -> Process.Exit
Process.Signaled :: i32 -> Process.Exit
Process.id :: () ->{IO.Process} u32
Process.run :: Text -> Array(Text) ->{IO.Process} Result(System.Error, Process.Exit)
Process.runToFile :: Text -> Array(Text) -> Text ->{IO.FileWrite, IO.Process} Result(System.Error, Process.Exit)
Process.runTool :: Text -> Array(Text) ->{IO.Process} Result(System.Error, Process.Exit)
Process.captureToFile :: Text -> Array(Text) -> Text ->{IO.FileWrite, IO.Process} Result(System.Error, Process.Exit)
Process.status :: u8 -> Process.Status
Thread.sleepMillis :: u32 ->{IO.Sleep} ()
System.AlreadyExists :: System.Error
System.InvalidArgument :: System.Error
System.InvalidEncoding :: System.Error
System.InvalidName :: System.Error
System.InvalidPath :: System.Error
System.NotDirectory :: System.Error
System.NotEmpty :: System.Error
System.NotFound :: System.Error
System.Other :: System.Error
System.PermissionDenied :: System.Error
System.Unavailable :: System.Error
```

## 裸机内存

[内存模块](../stdlib/memory.eidos)会使用不透明类型 `Memory.Address` 保存起始地址和剩余字节数。因为编译器无法验证物理地址的有效性，所以调用方必须在 `unsafe` 中调用 `Memory.region` 或 `Memory.value`。创建内存区域时，调用方必须保证这段内存在使用期间始终有效，并且必须防止并发读写冲突。

`Memory.region` 会拒绝零地址、零长度和末地址溢出的范围。`Memory.offset` 会以字节为单位移动地址并缩短范围，超出末尾或刚好到达末尾时会返回 `None`。读写函数会检查边界和自然对齐。检查失败时，读取会返回 `None`，写入会返回 `false`，两者都不会访问内存。实际读写需要独立模式下的 LLVM 后端。设备寄存器仍然需要使用 `Mmio`。

[原生回调](compiler.md#应用程序怎样引用原生回调)会使用不透明类型 `Memory.FunctionAddress(f)` 保留导出函数的签名。调用者只能在 `unsafe` 中使用 `Memory.functionValue` 取出机器地址。因为整数地址已经丢失了签名信息，所以调用者需要核对接收方所用的 C 接口，并且要在卸载模块之前注销回调并等待正在执行的调用结束。

驱动程序可以在 `unsafe` 中调用 `Memory.withView` 来借用一段可读的内存。调用方必须保证这段内存在回调结束前一直有效。如果地址范围无效，函数将会直接返回 `None`。编译器会拒绝返回或保存视图的代码，并且会阻止普通闭包捕获视图。

在 [`--standalone` 模式](compiler.md#操作系统上的程序怎样独立链接)下，`Memory.withPages` 会向操作系统申请虚拟内存。`Memory.withBuffer` 会使用[通用分配器](../runtime/native/heap.eidos)，其中的小块内存会共用 64 KiB 的区域。两个接口都会按字节接收长度，并且会提供已经清零、至少按 16 字节对齐的内存。长度为零或分配失败时，函数会跳过回调并且返回 `None`。

当某个大小类别只剩一页可分配的内存时，[原生分配器](../runtime/native/heap.eidos)会保留这一页供后续请求复用。因为分配器共有 10 个大小类别，所以它最多会为小对象保留 640 KiB 的空页。分配器还会为较大的请求保留最多 15 个内存区域。这些区域的申请长度合计最多为 2,573,248 字节，操作系统可能会按页向上取整。分配器会在交给 `Memory.withBuffer` 的回调之前将复用的内存清零。

回调会通过 `Memory.Block` 访问内存。读写函数会检查边界和自然对齐。编译器会拒绝让内存块离开回调的代码，因为运行时会在回调返回时释放内存。

```text
Memory.functionValue :: Memory.FunctionAddress(f) -> usize
Memory.withBuffer :: usize -> (Memory.Block ->{e0} a) ->{IO.Memory, ..e0} Option(a)
Memory.withPages :: usize -> (Memory.Block ->{e0} a) ->{IO.Memory, ..e0} Option(a)
Memory.blockRead8 :: Memory.Block -> usize ->{IO.Memory} Option(u8)
Memory.blockWrite8 :: Memory.Block -> usize -> u8 ->{IO.Memory} bool
Memory.blockRead16 :: Memory.Block -> usize ->{IO.Memory} Option(u16)
Memory.blockWrite16 :: Memory.Block -> usize -> u16 ->{IO.Memory} bool
Memory.blockRead32 :: Memory.Block -> usize ->{IO.Memory} Option(u32)
Memory.blockWrite32 :: Memory.Block -> usize -> u32 ->{IO.Memory} bool
Memory.blockRead64 :: Memory.Block -> usize ->{IO.Memory} Option(u64)
Memory.blockWrite64 :: Memory.Block -> usize -> u64 ->{IO.Memory} bool
Memory.withView :: usize -> usize -> (Memory.View ->{e0} a) ->{e0} Option(a)
Memory.viewRead8 :: Memory.View -> usize ->{IO.Memory} Option(u8)
Memory.viewRead16 :: Memory.View -> usize ->{IO.Memory} Option(u16)
Memory.viewRead32 :: Memory.View -> usize ->{IO.Memory} Option(u32)
Memory.viewRead64 :: Memory.View -> usize ->{IO.Memory} Option(u64)
Memory.offset :: Memory.Address -> usize -> Option(Memory.Address)
Memory.region :: usize -> usize -> Option(Memory.Address)
Memory.size :: Memory.Address -> usize
Memory.value :: Memory.Address -> usize
Memory.read8 :: Memory.Address -> usize ->{IO.Memory} Option(u8)
Memory.read16 :: Memory.Address -> usize ->{IO.Memory} Option(u16)
Memory.read32 :: Memory.Address -> usize ->{IO.Memory} Option(u32)
Memory.read64 :: Memory.Address -> usize ->{IO.Memory} Option(u64)
Memory.write8 :: Memory.Address -> usize -> u8 ->{IO.Memory} bool
Memory.write16 :: Memory.Address -> usize -> u16 ->{IO.Memory} bool
Memory.write32 :: Memory.Address -> usize -> u32 ->{IO.Memory} bool
Memory.write64 :: Memory.Address -> usize -> u64 ->{IO.Memory} bool
```

## 处理器与设备寄存器

普通程序可以调用 `Cpu.spinHint` 和 `Cpu.memoryBarrier`。其余操作会要求调用方使用 `unsafe`，并且 LLVM 后端只会为[裸机目标](freestanding.md)生成相应的指令。`IoPort` 模块只支持 x86_64 架构。

```text
Cpu.disableInterrupts :: () ->{IO.Hardware} ()
Cpu.enableInterrupts :: () ->{IO.Hardware} ()
Cpu.memoryBarrier :: () ->{IO.Hardware} ()
Cpu.spinHint :: () ->{IO.Hardware} ()
Cpu.waitForInterrupt :: () ->{IO.Hardware} ()
IoPort.read8 :: u16 ->{IO.Hardware} u8
IoPort.read16 :: u16 ->{IO.Hardware} u16
IoPort.read32 :: u16 ->{IO.Hardware} u32
IoPort.write8 :: u16 -> u8 ->{IO.Hardware} ()
IoPort.write16 :: u16 -> u16 ->{IO.Hardware} ()
IoPort.write32 :: u16 -> u32 ->{IO.Hardware} ()
Mmio.read8 :: usize ->{IO.Hardware} u8
Mmio.read16 :: usize ->{IO.Hardware} u16
Mmio.read32 :: usize ->{IO.Hardware} u32
Mmio.read64 :: usize ->{IO.Hardware} u64
Mmio.write8 :: usize -> u8 ->{IO.Hardware} ()
Mmio.write16 :: usize -> u16 ->{IO.Hardware} ()
Mmio.write32 :: usize -> u32 ->{IO.Hardware} ()
Mmio.write64 :: usize -> u64 ->{IO.Hardware} ()
```

## 路径

[路径模块](../stdlib/path.eidos)会根据显式传入的路径规则处理字符串。程序可以在编译期使用这些纯函数。[文件教程](files.md)已经说明了盘符、共享目录和相对路径的处理规则。

```text
Path.DevicePath :: Path.Error
Path.InvalidPath :: Path.Error
Path.InvalidShare :: Path.Error
Path.Posix :: Path.Style
Path.Windows :: Path.Style
Path.extension :: Path.Style -> Text -> Result(Path.Error, Option(Text))
Path.fileName :: Path.Style -> Text -> Result(Path.Error, Option(Text))
Path.isAbsolute :: Path.Style -> Text -> Result(Path.Error, bool)
Path.join :: Path.Style -> Text -> Text -> Result(Path.Error, Text)
Path.normalize :: Path.Style -> Text -> Result(Path.Error, Text)
Path.parent :: Path.Style -> Text -> Result(Path.Error, Option(Text))
Path.separator :: Path.Style -> Text
```

## 文件、并行计算与外部回调

程序可以把 `File.Reader` 和 `File.Writer` 传给[同步辅助函数](files.md#如何把文件操作提取到辅助函数中)。编译器会检查具名函数对句柄的使用。调用方必须一次传入全部参数，并且不能让句柄离开文件作用域。

下面的程序将从 `packet.bin` 中读取最多八个字节，然后在 `readHeader` 返回时关闭文件。

```eidos
readHeader :: (file) => File.tryReadBytes(file, 8);
main :: () => File.tryWithRead("packet.bin", readHeader);
```

[文件接口](files.md)会在回调结束后关闭句柄。读取失败时程序会得到 `None`，写入失败时程序会得到 `false`。[并行接口](parallel.md)会按参数顺序返回两个纯回调的结果。[外部回调](callbacks.md)会通过句柄登记和注销，`withRegistered` 会在用户回调返回后注销句柄。

[文件模块](../stdlib/file.eidos)会通过同一个句柄读取一份元数据。`metadata` 和 `modifiedTime` 会跟随符号链接。`symlinkMetadata` 会读取路径末尾的链接本身，即使目标已经被删除，程序仍能查询这个链接。`File.Metadata` 的 `size` 会用 `u64` 表示字节数，`modified` 会保存 `File.Timestamp`，`isFile`、`isDirectory` 和 `isSymlink` 会分别标明普通文件、目录和符号链接。其他类型的文件可能会让这三个字段都为假。

`File.Timestamp` 的 `seconds` 会用 `i64` 表示从 Unix 纪元起向下取整的秒数，`nanoseconds` 会用 `u32` 表示 0 至 999999999 之间的纳秒余数。文件系统的实际精度可能会更低。如果路径为空或包含空字符，查询就会返回 `System.InvalidPath`。如果文件已经被删除，查询就会返回 `System.NotFound`。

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

```text
Callback.invokeScoped :: Callback.Scoped(a ->{e0} b) -> a ->{FFI, ..e0} Option(b)
Callback.invoke :: Callback(a ->{e0} b) -> a ->{FFI, ..e0} Option(b)
Callback.register :: (a ->{e0} b) ->{FFI} Option(Callback(a ->{e0} b))
Callback.unregister :: Callback(a ->{e0} b) ->{FFI} bool
Callback.withScoped :: (a ->{e0} b) -> (Callback.Scoped(a ->{e0} b) ->{e3} c) ->{FFI, ..e3} Option(c)
Callback.withRegistered :: (a ->{e0} b) -> (Callback(a ->{e0} b) ->{e3} c) ->{FFI, ..e3} Option(c)
File.AlreadyExists :: File.Error
File.CloseFailed :: File.Error
File.InvalidCount :: File.Error
File.InvalidPath :: File.Error
File.InvalidUtf8 :: usize -> File.Error
File.NotFound :: File.Error
File.OpenFailed :: File.Error
File.PermissionDenied :: File.Error
File.ReadFailed :: File.Error
File.WriteFailed :: File.Error
File.Metadata :: u64 -> File.Timestamp -> bool -> bool -> bool -> File.Metadata
File.Timestamp :: i64 -> u32 -> File.Timestamp
File.canonicalPath :: Text ->{IO.FileRead} Result(System.Error, Text)
File.foldBytes :: File.Reader -> i32 -> (a -> Array(u8) ->{e} a) -> a ->{IO.FileRead, ..e} Option(a)
File.foldLines :: Text -> (a -> Text ->{e1} a) -> a ->{IO.FileRead, ..e1} Result(File.Error, a)
File.identity :: Text ->{IO.FileRead} Result(System.Error, Text)
File.metadata :: Text ->{IO.FileRead} Result(System.Error, File.Metadata)
File.modifiedTime :: Text ->{IO.FileRead} Result(System.Error, File.Timestamp)
File.symlinkMetadata :: Text ->{IO.FileRead} Result(System.Error, File.Metadata)
File.prepareEdit :: Text -> Text ->{IO.FileRead, IO.FileWrite} Result(System.Error, ())
File.publish :: Text -> Text ->{IO.FileWrite} Result(System.Error, ())
File.readAllBytes :: Text ->{IO.FileRead} Result(File.Error, Array(u8))
File.readAllText :: Text ->{IO.FileRead} Result(File.Error, Text)
File.readBytes :: File.Reader -> i32 ->{IO.FileRead} Option(Array(u8))
File.readText :: File.Reader ->{IO.FileRead} Option(Text)
File.remove :: Text ->{IO.FileWrite} Result(System.Error, ())
File.replace :: Text -> Text ->{IO.FileWrite} Result(System.Error, ())
File.sync :: Text ->{IO.FileWrite} Result(System.Error, ())
File.tryFoldBytes :: File.Reader -> usize -> (a -> Array(u8) ->{e} Result(File.Error, a)) -> a ->{IO.FileRead, ..e} Result(File.Error, a)
File.tryFoldLines :: Text -> (a -> Text ->{e1} Result(File.Error, a)) -> a ->{IO.FileRead, ..e1} Result(File.Error, a)
File.tryFoldLinesSized :: Text -> usize -> (a -> Text ->{e1} Result(File.Error, a)) -> a ->{IO.FileRead, ..e1} Result(File.Error, a)
File.tryReadBytes :: File.Reader -> usize ->{IO.FileRead} Result(File.Error, Array(u8))
File.tryReadText :: File.Reader ->{IO.FileRead} Result(File.Error, Text)
File.tryWithCreate :: Text -> (File.Writer ->{e} Result(File.Error, a)) ->{IO.FileWrite, ..e} Result(File.Error, a)
File.tryWithRead :: Text -> (File.Reader ->{e} Result(File.Error, a)) ->{IO.FileRead, ..e} Result(File.Error, a)
File.tryWithWrite :: Text -> (File.Writer ->{e} Result(File.Error, a)) ->{IO.FileWrite, ..e} Result(File.Error, a)
File.tryWriteBytes :: File.Writer -> Array(u8) ->{IO.FileWrite} Result(File.Error, ())
File.tryWriteText :: File.Writer -> Text ->{IO.FileWrite} Result(File.Error, ())
File.withByteReader :: Text -> ((Option(usize) ->{IO.FileRead, IO.Shared, IO.Sleep} Result(File.Error, Array(u8))) ->{e0} Result(File.Error, a)) ->{IO.FileRead, IO.Shared, IO.Sleep, ..e0} Result(File.Error, a)
File.withByteWriter :: Text -> bool -> ((Array(u8) ->{IO.FileWrite, IO.Shared, IO.Sleep} Result(File.Error, ())) ->{e0} Result(File.Error, a)) ->{IO.FileWrite, IO.Shared, IO.Sleep, ..e0} Result(File.Error, a)
File.withCreate :: Text -> (File.Writer ->{e} a) ->{IO.FileWrite, ..e} Option(a)
File.withExclusive :: Text -> (() ->{e0} a) ->{IO.FileWrite, ..e0} Result(File.Error, a)
File.withRead :: Text -> (File.Reader ->{e} a) ->{IO.FileRead, ..e} Option(a)
File.withWrite :: Text -> (File.Writer ->{e} a) ->{IO.FileWrite, ..e} Option(a)
File.writeAllBytes :: Text -> Array(u8) ->{IO.FileWrite} Result(File.Error, ())
File.writeAllText :: Text -> Text ->{IO.FileWrite} Result(File.Error, ())
File.writeBytes :: File.Writer -> Array(u8) ->{IO.FileWrite} bool
File.writeText :: File.Writer -> Text ->{IO.FileWrite} bool
Parallel.join :: (() -> a) -> (() -> b) -> (a, b)
```

## 网络通信

`Net.withTcp` 和 `Net.withListener` 会分别建立 TCP 连接和监听套接字。`Net.withAccepted` 会在监听套接字上接收连接。`Net.withUdp` 会创建 UDP 套接字。调用者需要传入数字形式的 IPv4 或 IPv6 地址。端口号为零时，系统会为监听套接字和 UDP 套接字分配端口号。程序可以通过 `Net.port` 或 `Net.udpPort` 获取实际的端口号。

连接、接收和发送接口都会按照毫秒计算超时。`Net.read` 每次最多会返回 65536 个字节，连接正常关闭时会返回 `EndOfStream`。`Net.writeAll` 会持续发送数据，直到全部字节发送完毕或发生错误。`Net.Failed` 会报告失败原因和本次操作已经发送的字节数。`Net.receiveFrom` 会返回来源地址、端口和完整的数据报。

解释器等需要跨栈帧传递操作的程序可以使用 `Net.Service`。标准库会在回调结束时拒绝新的请求，并且会等正在进行的操作返回后关闭套接字。保留的服务值在关闭后会返回 `Net.Failed(Net.CloseFailed, 0)`。调用方无法从服务值取得底层描述符。

```text
Net.AcceptFailed :: Net.Reason
Net.BindFailed :: Net.Reason
Net.Cancelled :: Net.Reason
Net.ClockFailed :: Net.Reason
Net.CloseFailed :: Net.Reason
Net.ConnectFailed :: Net.Reason
Net.Datagram :: Text -> u16 -> Array(u8) -> Net.Packet
Net.EndOfStream :: Net.Reason
Net.Failed :: Net.Reason -> usize -> Net.Error
Net.InvalidAddress :: Net.Reason
Net.InvalidSize :: Net.Reason
Net.ListenFailed :: Net.Reason
Net.LocalAddressFailed :: Net.Reason
Net.OpenFailed :: Net.Reason
Net.ReadFailed :: Net.Reason
Net.Timeout :: Net.Reason
Net.WaitFailed :: Net.Reason
Net.WriteFailed :: Net.Reason
Net.port :: Net.Listener ->{IO.Network} Result(Net.Error, u16)
Net.read :: Net.Stream -> usize -> u32 ->{IO.Network} Result(Net.Error, Array(u8))
Net.receiveFrom :: Net.Socket -> u32 ->{IO.Network} Result(Net.Error, Net.Packet)
Net.sendTo :: Net.Socket -> Text -> u16 -> Array(u8) -> u32 ->{IO.Network} Result(Net.Error, ())
Net.servicePort :: Net.Service(a) ->{IO.Network, IO.Shared, IO.Sleep} Result(Net.Error, u16)
Net.serviceRead :: Net.Service(Net.Stream) -> usize -> u32 ->{IO.Network, IO.Shared, IO.Sleep} Result(Net.Error, Array(u8))
Net.serviceReadFor :: Net.Service(Net.Stream) -> usize -> Async.Token -> u64 ->{IO} Result(Net.Error, Array(u8))
Net.serviceReceiveFrom :: Net.Service(Net.Socket) -> u32 ->{IO.Network, IO.Shared, IO.Sleep} Result(Net.Error, Net.Packet)
Net.serviceSendTo :: Net.Service(Net.Socket) -> Text -> u16 -> Array(u8) -> u32 ->{IO.Network, IO.Shared, IO.Sleep} Result(Net.Error, ())
Net.serviceWriteAll :: Net.Service(Net.Stream) -> Array(u8) -> u32 ->{IO.Network, IO.Shared, IO.Sleep} Result(Net.Error, ())
Net.serviceWriteAllFor :: Net.Service(Net.Stream) -> Array(u8) -> Async.Token -> u64 ->{IO} Result(Net.Error, ())
Net.udpPort :: Net.Socket ->{IO.Network} Result(Net.Error, u16)
Net.withAccepted :: Net.Listener -> u32 -> (Net.Stream ->{e0} Result(Net.Error, a)) ->{IO.Network, ..e0} Result(Net.Error, a)
Net.withAcceptedService :: Net.Service(Net.Listener) -> u32 -> (Net.Service(Net.Stream) ->{e0} Result(Net.Error, a)) ->{IO.Network, IO.Shared, IO.Sleep, ..e0} Result(Net.Error, a)
Net.withAcceptedServiceFor :: Net.Service(Net.Listener) -> Async.Token -> u64 -> (Net.Service(Net.Stream) ->{IO} Result(Net.Error, a)) ->{IO} Result(Net.Error, a)
Net.withListener :: Text -> u16 -> (Net.Listener ->{e0} Result(Net.Error, a)) ->{IO.Network, ..e0} Result(Net.Error, a)
Net.withListenerService :: Text -> u16 -> (Net.Service(Net.Listener) ->{e0} Result(Net.Error, a)) ->{IO.Network, IO.Shared, IO.Sleep, ..e0} Result(Net.Error, a)
Net.withTcp :: Text -> u16 -> u32 -> (Net.Stream ->{e0} Result(Net.Error, a)) ->{IO.Network, ..e0} Result(Net.Error, a)
Net.withTcpService :: Text -> u16 -> u32 -> (Net.Service(Net.Stream) ->{e0} Result(Net.Error, a)) ->{IO.Network, IO.Shared, IO.Sleep, ..e0} Result(Net.Error, a)
Net.withUdp :: Text -> u16 -> (Net.Socket ->{e0} Result(Net.Error, a)) ->{IO.Network, ..e0} Result(Net.Error, a)
Net.withUdpService :: Text -> u16 -> (Net.Service(Net.Socket) ->{e0} Result(Net.Error, a)) ->{IO.Network, IO.Shared, IO.Sleep, ..e0} Result(Net.Error, a)
Net.writeAll :: Net.Stream -> Array(u8) -> u32 ->{IO.Network} Result(Net.Error, ())
```

程序可以将 `Net.Stream`、`Net.Listener` 和 `Net.Socket` 直接传给同步调用的具名函数。编译器会检查这些函数是否只在回调期间使用句柄。如果另一个任务需要执行网络操作，程序可以改用相应的 `Net.Service` 接口。

[异步数据报示例](../examples/async_datagram.eidos)会通过通道传递端口号，再用 UDP 传输经过 gzip 压缩和 Base64 编码的字节。[网络示例](../examples/network.eidos)会在本机先创建监听套接字，再建立连接并交换二进制数据。套接字的生命周期会在对应的回调返回时结束。开发者可以嵌套使用这些回调，但是不能把套接字保存到普通闭包中。关闭失败时，如果回调已经返回了错误，程序就会保留原来的错误。否则程序会报告 `CloseFailed`。当前接口不解析域名，也不提供加密传输。Windows 的 MSVC 目标文件已经包含了 Winsock 导入库的链接指令。使用 MinGW 在外部链接静态库时，调用者需要为链接器添加 `-lws2_32`。

## 异步任务和通道

[同步示例](parallel.md)会用 `Async.atomic` 保存计数器。交换、比较交换和加法操作都会返回修改前的值。`Async.modify` 会在互斥锁保护下运行纯函数。调用方会先通过 `Async.observe` 读取通知次数，再检查共享状态。如果条件还没有满足，调用方可以通过 `Async.waitForChange` 等待通知次数发生变化，并且在唤醒后重新检查共享状态。

如果回调只应在任务期间更新共享状态，调用方可以使用[共享槽](parallel.md#共享槽何时会关闭)。`Async.withSlot` 会在回调返回时清空并关闭槽，即使返回值是 `Err`。关闭之后，`Async.modifySlot` 会直接返回 `Err(Async.Closed)`，并且不会执行更新函数。只有首次关闭槽的 `Async.closeSlot` 调用才会返回 `true`。

```eidos
main :: () {
    (first, later) := Async.withSlot(40, slot => {
        increment := fn() { Async.modifySlot(slot, n => (n + 1, n + 1)) };
        (increment(), increment)
    });
    (first, later())
}
```

这个示例将返回 `(Ok(41), Err(Closed))`。因为第二次调用 `increment` 时共享槽已经关闭了，所以 `Async.modifySlot` 将跳过更新函数。

`Async.withTask` 会在工作线程上执行第一个回调，并且会在调用线程上执行第二个回调。两个回调都可以使用 `IO` 效果。调用线程离开作用域时会请求取消尚未完成的任务，并且会等待工作线程退出。因为取消采用了协作方式，所以执行长时间计算的工作线程需要定期调用 `Async.cancelled`。`Async.runFor` 的时间限制只约束等待结果的时间。调用线程还会等待工作线程完成清理。线程创建失败时，两个回调都不会执行，调用者会收到 `SpawnFailed`。

[1.11.0](compiler.md#我们怎样使用独立工具包)已经提供了 `Async.withResourceTask(work, release, body)`，用于管理工作线程返回的、需要显式释放的资源。程序会把任务交给 `body`。只有一次 `Async.takeResource(task, wait)` 可以成功接管结果。接管成功后，调用方将负责释放资源。在作用域内再次接管同一个已完成的结果时，调用方会收到 `Closed`。等待超时后，调用方仍然可以重试。

如果调用方没有接管资源，程序就会在工作线程退出后、作用域返回前，在调用线程上执行一次 `release`。即使 `body` 返回了错误，或者工作线程在 `Async.cancelResource(task)` 请求取消后才返回资源，这条规则仍然适用。取消需要工作线程配合。任务创建失败时，程序会返回 `SpawnFailed`，并且不会调用这三个回调。

`Async.withChannel` 会创建指定容量的先进先出通道。容量为零时，程序会返回 `InvalidCapacity`。`Async.close` 会拒绝后续发送，但是接收方仍然可以取出通道中的数据。作用域结束时，程序会清空通道并且释放剩余数据。`Async.await`、`Async.send` 和 `Async.receive` 的最后一个参数会决定等待方式。[并发示例](../examples/async_tasks.eidos)演示了任务与通道的组合。

```text
Async.atomic :: u64 ->{IO.Shared} Async.Atomic
Async.load :: Async.Atomic ->{IO.Shared} u64
Async.fetchAdd :: Async.Atomic -> u64 ->{IO.Shared} u64
Async.exchange :: Async.Atomic -> u64 ->{IO.Shared} u64
Async.compareExchange :: Async.Atomic -> u64 -> u64 ->{IO.Shared} u64
Async.mutex :: a ->{IO.Shared} Async.Mutex(a)
Async.modify :: Async.Mutex(a) -> (a -> (a, b)) ->{IO.Shared} b
Async.withSlot :: a -> (Async.Slot(a) ->{e1} b) ->{IO.Shared, ..e1} b
Async.modifySlot :: Async.Slot(a) -> (a -> (a, b)) ->{IO.Shared} Result(Async.Error, b)
Async.closeSlot :: Async.Slot(a) ->{IO.Shared} bool
Async.condition :: () ->{IO.Shared} Async.Condition
Async.observe :: Async.Condition ->{IO.Shared} u64
Async.notifyAll :: Async.Condition ->{IO.Shared} ()
Async.waitForChange :: Async.Condition -> u64 -> u32 ->{IO.Clock, IO.Shared, IO.Wait} Result(Async.Error, ())
Async.Cancelled :: Async.Error
Async.ClockFailed :: Async.Error
Async.Closed :: Async.Error
Async.ForMillis :: u64 -> Async.Wait
Async.ForTask :: Async.Token -> u64 -> Async.Wait
Async.Forever :: Async.Wait
Async.InvalidCapacity :: Async.Error
Async.NoWait :: Async.Wait
Async.SpawnFailed :: Async.Error
Async.Timeout :: Async.Error
Async.UntilCancelled :: Async.Token -> Async.Wait
Async.WouldBlock :: Async.Error
Async.await :: Async.Task(a) -> Async.Wait ->{IO} Result(Async.Error, a)
Async.cancel :: Async.Task(a) ->{IO.Shared} bool
Async.cancelled :: Async.Token ->{IO} bool
Async.close :: Async.Channel(a) ->{IO.Shared} bool
Async.receive :: Async.Channel(a) -> Async.Wait ->{IO} Result(Async.Error, a)
Async.runFor :: u64 -> (Async.Token ->{IO} a) ->{IO} Result(Async.Error, a)
Async.send :: Async.Channel(a) -> a -> Async.Wait ->{IO} Result(Async.Error, ())
Async.withChannel :: usize -> (Async.Channel(a) ->{IO} b) ->{IO} Result(Async.Error, b)
Async.withTask :: (Async.Token ->{IO} a) -> (Async.Task(a) ->{IO} b) ->{IO} Result(Async.Error, b)
Async.withResourceTask :: (Async.Token ->{IO} a) -> (a ->{IO} ()) -> (Async.ResourceTask(a) ->{IO} b) ->{IO} Result(Async.Error, b)
Async.takeResource :: Async.ResourceTask(a) -> Async.Wait ->{IO} Result(Async.Error, a)
Async.cancelResource :: Async.ResourceTask(a) ->{IO.Shared} bool
```

## 地区格式和复数规则

`Locale.named` 会查询 [Unicode CLDR 49](https://github.com/unicode-org/cldr-json/tree/49.0.0) 的地区数据。查询会忽略英文字母的大小写，并且会把下划线当作连字符。当前版本已经收录了 657 个地区标识。加上默认文字和地区的别名，查询共能识别 1758 种名称。`Locale.name` 会返回数据表中的标识。例如，`en-US` 会对应 `en`。未收录的名称会返回 `None`。程序不会读取主机的默认地区设置。

`Locale.integer`、`Locale.bigInt` 和 `Locale.decimal` 会按照当地的分组规则、数字字符、负号和小数点显示数字。十进制格式化会保留原来的小数位数。调用者可以先用 `Decimal.rescale` 指定舍入方式。`Locale.shortDate` 会使用当地的公历短日期格式。因为部分地区只显示年份的末两位，所以程序在交换日期时应当使用完整的年份。

`Locale.cardinal` 和 `Locale.ordinal` 会按照 [Unicode 的复数规则](https://unicode.org/reports/tr35/tr35-79/tr35-numbers.html#Language_Plural_Rules)分别返回基数和序数的类别。调用者可以根据类别选择译文。例如，英语基数 `1` 的类别是 `One`，但是 `1.0` 的类别是 `Other`。[地区示例](../examples/locale.eidos)已经演示了数值、日期和序数类别的用法。

```text
Locale.Few :: Locale.Category
Locale.Many :: Locale.Category
Locale.One :: Locale.Category
Locale.Other :: Locale.Category
Locale.Two :: Locale.Category
Locale.Zero :: Locale.Category
Locale.bigInt :: Locale.Locale -> BigInt.BigInt -> Text
Locale.cardinal :: Locale.Locale -> Decimal.Decimal -> Locale.Category
Locale.decimal :: Locale.Locale -> Decimal.Decimal -> Text
Locale.integer :: Locale.Locale -> a -> Text where ScalarInteger(a)
Locale.name :: Locale.Locale -> Text
Locale.named :: Text -> Option(Locale.Locale)
Locale.ordinal :: Locale.Locale -> Decimal.Decimal -> Locale.Category
Locale.shortDate :: Locale.Locale -> Calendar.Date -> Text
Locale.version :: () -> Text
```

区域设置模块使用了 [Unicode CLDR 49](https://codeload.github.com/unicode-org/cldr-json/zip/refs/tags/49.0.0) 的数据。

## 压缩和解压

`Compression.compress` 已经支持了 [DEFLATE](https://www.rfc-editor.org/rfc/rfc1951)、[zlib](https://www.rfc-editor.org/rfc/rfc1950) 和 [gzip](https://www.rfc-editor.org/rfc/rfc1952)。编码器会在固定霍夫曼编码和未压缩块之间选择较短的结果，并且会把 gzip 的修改时间写为零。解码器还会读取动态霍夫曼编码。当前接口会一次性接收完整的字节数组。

`Compression.decompress` 的第二个参数规定了解压后的最大字节数。解码器会先检查数据结构和总长度，再分配输出空间并校验内容。多个连续的 gzip 成员会共用一个上限，但是每个成员都会使用独立的历史窗口和校验值。原始 DEFLATE 数据没有校验和。解码器会拒绝带有预设字典的 zlib 数据和多余的尾部数据。

`Compression.At` 会记录解码器发现错误时的输入字节位置和原因。位置会从零开始计算。输入提前结束时，位置会等于输入的总长度。校验失败时，位置会指向对应的校验字段。[压缩示例](../examples/compression.eidos)已经演示了三个格式的往返验证。

```text
Compression.At :: usize -> Compression.Reason -> Compression.Error
Compression.ChecksumMismatch :: Compression.Reason
Compression.Deflate :: Compression.Format
Compression.Gzip :: Compression.Format
Compression.InvalidBlock :: Compression.Reason
Compression.InvalidDistance :: Compression.Reason
Compression.InvalidHeader :: Compression.Reason
Compression.InvalidTree :: Compression.Reason
Compression.OutputLimit :: Compression.Reason
Compression.TrailingInput :: Compression.Reason
Compression.Truncated :: Compression.Reason
Compression.UnsupportedDictionary :: Compression.Reason
Compression.Zlib :: Compression.Format
Compression.compress :: Compression.Format -> Array(u8) -> Result(Compression.Error, Array(u8))
Compression.decompress :: Compression.Format -> usize -> Array(u8) -> Result(Compression.Error, Array(u8))
```

## 常用编码转换

[编码示例](../examples/encoding.eidos)已经展示了二进制数据、URI 组件和 UTF-16 字节序的转换。[编码模块](../stdlib/encoding.eidos)会按照 [RFC 4648](https://www.rfc-editor.org/rfc/rfc4648)的规则生成大写的 Base16、带填充的 Base32 和 Base64，以及省略填充的 Base64Url。解码器会接受小写十六进制数字，但是会拒绝非法字符、错误长度、不规范的填充和非零的剩余位。

`Encoding.percentEncode` 会保留 [RFC 3986](https://www.rfc-editor.org/rfc/rfc3986#section-2.3)中规定的非保留字符。`Encoding.percentDecode` 会把加号当成普通字节。UTF-16 接口会按照调用者选择的字节序转换数据，并且会保留输入中的字节顺序标记。错误位置会从输入的第零个字节开始计算。

`Encoding.appendLE(out, n)` 和 `Encoding.appendBE(out, n)` 会分别按小端和大端字节序追加整数。`n` 的类型会决定追加的字节数。我们可以把返回的数组传给下一次写入。如果程序还会读取原数组，原数组的内容就会保持不变。

我们可以用 `Encoding.readLE(bytes, offset)` 按小端字节序读取整数，也可以用 `Encoding.readBE(bytes, offset)` 按大端字节序读取整数。偏移量会从零开始计算，结果类型会决定要读取的字节数。缓冲区还可以包含其他数据。

```eidos
main :: () {
    bytes: Array(u8) = [99, 1, 2, 3, 4];
    little: Option(u32) = Encoding.readLE(bytes, 1);
    big: Option(u32) = Encoding.readBE(bytes, 1);
    missing: Option(u32) = Encoding.readLE(bytes, 2);
    (little, big, missing, Array.slice(bytes, 1, 3))
}
```

这段程序会返回 `(Some(67305985), Some(16909060), None, Some([1, 2]))`。因为从偏移量二开始只剩下三个字节，所以程序无法再读取一个 `u32`。如果字节不足或者填充位中存在非零值，这两个函数都会返回 `None`。

`Array.slice(xs, first, end)` 会返回从 `first` 开始到 `end` 之前的元素。对于合法的空区间，这个函数会返回 `Some([])`。如果下标越界或者起点大于终点，这个函数就会返回 `None`。

```text
Encoding.At :: usize -> Encoding.Reason -> Encoding.Error
Encoding.Base16 :: Encoding.Alphabet
Encoding.Base32 :: Encoding.Alphabet
Encoding.Base64 :: Encoding.Alphabet
Encoding.Base64Url :: Encoding.Alphabet
Encoding.InvalidCharacter :: Encoding.Reason
Encoding.InvalidLength :: Encoding.Reason
Encoding.InvalidPadding :: Encoding.Reason
Encoding.InvalidSurrogate :: Encoding.Reason
Encoding.NonZeroPadBits :: Encoding.Reason
Encoding.decode :: Encoding.Alphabet -> Text -> Result(Encoding.Error, Array(u8))
Encoding.encode :: Encoding.Alphabet -> Array(u8) -> Text
Encoding.fromUtf16BE :: Array(u8) -> Result(Encoding.Error, Text)
Encoding.fromUtf16LE :: Array(u8) -> Result(Encoding.Error, Text)
Encoding.percentDecode :: Text -> Result(Encoding.Error, Array(u8))
Encoding.percentEncode :: Array(u8) -> Text
Encoding.readBE :: Array(u8) -> usize -> Option(a) where ScalarInteger(a)
Encoding.readLE :: Array(u8) -> usize -> Option(a) where ScalarInteger(a)
Encoding.appendLE :: Array(u8) -> a -> Array(u8) where ScalarInteger(a)
Encoding.appendBE :: Array(u8) -> a -> Array(u8) where ScalarInteger(a)
Encoding.utf16BE :: Text -> Array(u8)
Encoding.utf16LE :: Text -> Array(u8)
```

## 正则表达式

[正则表达式示例](../examples/regex.eidos)已经演示了模式编译、查找和替换。`Regex.find` 会优先选择起始位置最靠前的匹配。多个结果从相同位置开始时，函数会选择最长的结果。返回值会使用左闭右开的 UTF-8 字节范围。`Regex.matches` 会要求匹配整个输入，`Regex.isMatch` 会检查输入中是否存在匹配。`Regex.findAll` 在空匹配后会前进一个 Unicode 标量，并且会保留末尾的空匹配。

[模式编译器](../stdlib/regex.eidos)已经支持了分组、选择、点号、字符类、否定类、范围、首尾锚点、单词边界和重复次数。`*`、`+`、`?`、`{n}`、`{n,}` 和 `{n,m}` 会作用于前一个原子或分组。点号会排除换行符 U+000A。`\d`、`\w` 和 `\s` 会使用 ASCII 分类，转义的大写形式会表示相应的补集。普通字符和范围会按 Unicode 标量匹配。分组不会捕获文本。当前语法没有提供反向引用、环视和惰性量词。模式中显式指定的重复次数和编译后的指令数各自被限制在 65535 以内，结束指令会被单独计算。

`Regex.split` 会保留空片段。`Regex.replaceAll` 会按字面量替换匹配内容。`Regex.replaceWith` 会按输入顺序调用转换函数，并且会保留函数的效果。编译失败时，`Regex.At` 会报告模式中的字节偏移量及原因。

```text
Regex.At :: usize -> Regex.Reason -> Regex.Error
Regex.EmptyClass :: Regex.Reason
Regex.InvalidBoundary :: Regex.Reason
Regex.InvalidEscape :: Regex.Reason
Regex.InvalidRange :: Regex.Reason
Regex.InvalidRepeat :: Regex.Reason
Regex.MissingOperand :: Regex.Reason
Regex.TooLarge :: Regex.Reason
Regex.UnclosedClass :: Regex.Reason
Regex.UnclosedGroup :: Regex.Reason
Regex.UnexpectedClose :: Regex.Reason
Regex.compile :: Text -> Result(Regex.Error, Regex.Regex)
Regex.find :: Regex.Regex -> Text -> Option((usize, usize))
Regex.findAll :: Regex.Regex -> Text -> Array((usize, usize))
Regex.isMatch :: Regex.Regex -> Text -> bool
Regex.matches :: Regex.Regex -> Text -> bool
Regex.replaceAll :: Regex.Regex -> Text -> Text -> Text
Regex.replaceWith :: Regex.Regex -> (Text ->{e0} Text) -> Text ->{e0} Text
Regex.split :: Regex.Regex -> Text -> Array(Text)
```

## 解析组合子

[结构化解析器](../stdlib/parser.eidos)已经增加了可选项、至少一次的重复、固定次数的重复、分隔列表、成对定界符、字面量、向前查看和输入结束检查。`tryOptional` 和 `trySepBy` 只会在当前位置发生普通的匹配失败时接受空输入。分隔符后面缺少元素时，解析器会返回元素的错误位置。`tryLookAhead` 会在成功后保留原来的位置。`tryMany1` 和 `trySepBy1` 会对没有前进的重复步骤返回 `NoProgress`。因为 `tryCount` 的次数已经确定，所以它允许重复执行不消耗输入的解析器。

[解析器](parsers.md)会返回解析结果和下一个下标。`satisfy` 会检查一个元素，`token` 会匹配指定值。`pair` 会依次执行两个解析器，`choice` 会在失败时回到原下标。`map` 会转换结果，`bind` 会根据结果选择后续解析器。`run` 会检查位置，`many` 会拒绝没有前进的成功结果，`parseAll` 会拒绝剩余输入。

```text
Parser.At :: usize -> Parser.Reason -> Parser.Error
Parser.EndOfInput :: Parser.Reason
Parser.Expected :: Text -> Parser.Reason
Parser.InvalidCursor :: usize -> Parser.Reason
Parser.InvalidPosition :: Parser.Reason
Parser.NoProgress :: Parser.Reason
Parser.TrailingInput :: Parser.Reason
Parser.UnexpectedToken :: Parser.Reason
Parser.bind :: (Array(a) -> usize -> Option((b, usize))) -> (b -> Array(a) -> usize -> Option((c, usize))) -> Array(a) -> usize -> Option((c, usize))
Parser.choice :: (Array(a) -> usize -> Option((b, usize))) -> (Array(a) -> usize -> Option((b, usize))) -> Array(a) -> usize -> Option((b, usize))
Parser.fromOption :: Text -> (Array(a) -> usize -> Option((b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (b, usize))
Parser.label :: Text -> (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (b, usize))
Parser.many :: (Array(a) -> usize -> Option((b, usize))) -> Array(a) -> usize -> Option((Array(b), usize))
Parser.map :: (a -> b) -> (Array(c) -> usize -> Option((a, usize))) -> Array(c) -> usize -> Option((b, usize))
Parser.pair :: (Array(a) -> usize -> Option((b, usize))) -> (Array(a) -> usize -> Option((c, usize))) -> Array(a) -> usize -> Option(((b, c), usize))
Parser.parseAll :: (Array(a) -> usize -> Option((b, usize))) -> Array(a) -> Option(b)
Parser.run :: (Array(a) -> usize -> Option((b, usize))) -> Array(a) -> usize -> Option((b, usize))
Parser.satisfy :: (a -> bool) -> Array(a) -> usize -> Option((a, usize))
Parser.token :: a -> Array(a) -> usize -> Option((a, usize)) where Equatable(a)
Parser.tryBetween :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> (Array(a) -> usize -> Result(Parser.Error, (c, usize))) -> (Array(a) -> usize -> Result(Parser.Error, (d, usize))) -> Array(a) -> usize -> Result(Parser.Error, (c, usize))
Parser.tryBind :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> (b -> Array(a) -> usize -> Result(Parser.Error, (c, usize))) -> Array(a) -> usize -> Result(Parser.Error, (c, usize))
Parser.tryChoice :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (b, usize))
Parser.tryCount :: usize -> (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (Array(b), usize))
Parser.tryEnd :: Array(a) -> usize -> Result(Parser.Error, ((), usize))
Parser.tryLiteral :: Array(a) -> Array(a) -> usize -> Result(Parser.Error, (Array(a), usize)) where Equatable(a)
Parser.tryLookAhead :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (b, usize))
Parser.tryMany :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (Array(b), usize))
Parser.tryMany1 :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (Array(b), usize))
Parser.tryMap :: (a -> b) -> (Array(c) -> usize -> Result(Parser.Error, (a, usize))) -> Array(c) -> usize -> Result(Parser.Error, (b, usize))
Parser.tryOptional :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (Option(b), usize))
Parser.tryPair :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> (Array(a) -> usize -> Result(Parser.Error, (c, usize))) -> Array(a) -> usize -> Result(Parser.Error, ((b, c), usize))
Parser.tryParseAll :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> Result(Parser.Error, b)
Parser.tryRun :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (b, usize))
Parser.trySatisfy :: (a -> bool) -> Array(a) -> usize -> Result(Parser.Error, (a, usize))
Parser.trySepBy :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> (Array(a) -> usize -> Result(Parser.Error, (c, usize))) -> Array(a) -> usize -> Result(Parser.Error, (Array(b), usize))
Parser.trySepBy1 :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> (Array(a) -> usize -> Result(Parser.Error, (c, usize))) -> Array(a) -> usize -> Result(Parser.Error, (Array(b), usize))
Parser.tryToken :: a -> Array(a) -> usize -> Result(Parser.Error, (a, usize)) where Equatable(a)
```

## 编译期语法和反射

[宏接口](macros.md)会在编译期间处理语法树。`isLiteral`、`isIdentifier` 和 `isEmpty` 会检查输入。`split` 会在最外层切分词法树，`parse` 会把词法树转换为表达式。`fresh` 会产生独立的名称。`integer`、`text`、`tuple`、`lambda`、`apply`、`call` 和 `cases` 会构造对应的语法节点。`resource` 会读取清单中声明的文本资源。

`reflect`、`variants`、`typeOf` 和 `fieldName` 会使用[反射数据类型](../stdlib/reflection.eidos)描述声明、构造器与字段。`atField` 会把生成的表达式定位到字段。`error`、`fail`、`failDeclaration` 和 `failField` 会分别报告词法树、表达式、声明和字段的错误。

宏可以用 `literalText` 和 `literalInteger` 提取文本或 `i32` 字面量。`letIn` 会引入局部绑定。依赖类型的宏可以通过 `variantsOf` 获取构造器。派生宏可以通过 `fieldRules` 读取验证规则。[宏指南](macros.md)提供了使用示例。

1.11.0 已经提供了 `Syntax.matchPattern`。它生成的函数会在模式匹配失败时计算备用表达式。[`case` 的筛选示例](macros.md#怎样跳过不匹配的元素)展示了这种用法。

```text
Syntax.apply :: Syntax(Expr) -> Syntax(Expr) -> Syntax(Expr)
Syntax.atField :: (Syntax(Expr), i32) -> Syntax(Expr) -> Syntax(Expr)
Syntax.bindPattern :: Syntax(Pattern) -> Syntax(Expr) -> Syntax(Expr)
Syntax.call :: Syntax(Expr) -> List(Syntax(Expr)) -> Syntax(Expr)
Syntax.cases :: List((List(Syntax(Expr)), Syntax(Expr))) -> Syntax(Expr)
Syntax.error :: Syntax(Tokens) -> Text -> Syntax(Expr)
Syntax.fail :: Text -> Syntax(Expr)
Syntax.failDeclaration :: Text -> Implementation(Syntax(Expr))
Syntax.failField :: (Syntax(Expr), i32) -> Text -> Syntax(Expr)
Syntax.fieldName :: (Syntax(Expr), i32) -> Text
Syntax.fieldRules :: (Syntax(Expr), i32) -> List((Text, Option(Syntax(Expr))))
Syntax.fresh :: () -> Syntax(Expr)
Syntax.integer :: i32 -> Syntax(Expr)
Syntax.isEmpty :: Syntax(Tokens) -> bool
Syntax.isIdentifier :: Syntax(Expr) -> bool
Syntax.isLiteral :: Syntax(Expr) -> bool
Syntax.jsonDefault :: (Syntax(Expr), i32) -> Option(Syntax(Expr))
Syntax.jsonNames :: (Syntax(Expr), i32) -> List(Text)
Syntax.jsonSkip :: (Syntax(Expr), i32) -> bool
Syntax.lambda :: Syntax(Expr) -> Syntax(Expr) -> Syntax(Expr)
Syntax.letIn :: (Syntax(Expr), Syntax(Expr)) -> Syntax(Expr) -> Syntax(Expr)
Syntax.literalInteger :: Syntax(Expr) -> Option(i32)
Syntax.literalText :: Syntax(Expr) -> Option(Text)
Syntax.matchPattern :: (Syntax(Pattern), Syntax(Expr)) -> Syntax(Expr) -> Syntax(Expr)
Syntax.parse :: Syntax(Tokens) -> Syntax(Expr)
Syntax.parsePattern :: Syntax(Tokens) -> Syntax(Pattern)
Syntax.reflect :: Syntax(Expr) -> Declaration(Syntax(Expr))
Syntax.resource :: Text -> Text
Syntax.split :: Syntax(Tokens) -> Text -> Option((Syntax(Tokens), Syntax(Tokens)))
Syntax.text :: Text -> Syntax(Expr)
Syntax.textCases :: Syntax(Tokens) -> bool -> Syntax(Expr)
Syntax.textLevels :: Syntax(Tokens) -> bool -> Syntax(Expr)
Syntax.textTable :: Syntax(Expr) -> List((Text, i32)) -> Syntax(Expr)
Syntax.tuple :: List(Syntax(Expr)) -> Syntax(Expr)
Syntax.typeOf :: Syntax(Expr) -> FieldType
Syntax.variants :: (Syntax(Expr), i32) -> FieldType -> List(Variant(Syntax(Expr)))
Syntax.variantsOf :: Syntax(Expr) -> List(Variant(Syntax(Expr)))
```

我们在编写宏时，可以用 `Syntax.textCases(input, false)` 处理 `@lookup` 的表体。如果程序需要按状态和词法单元选择动作，就可以传入 `true` 来处理 `@parseTable` 的表体。这两个调用都会生成选择相应表达式的代码。

`Syntax.textLevels(input, true)` 会读取 `@staticIndex` 中用逗号分隔的键。传入 `false` 时，编译器会按 `@precedence` 的写法读取分组。两种调用生成的代码都会从 `1` 开始编号，并且会在未命中时返回零。标准宏 `@staticIndex` 会将编号转换成从零开始的可选下标。

如果宏已经有了键和编号的列表，就可以用 `Syntax.textTable` 直接生成查找代码。每个键只能出现一次，并且编号必须是正整数。生成的表达式只会计算一次查询键，并且会在查找失败时返回零。[宏指南](macros.md)已经列出了这些表的用法。

[标准语法宏](../stdlib/syntax.eidos)已经提供了顺序绑定 `@do`、管道 `@pipe`、短路选择 `@when`、数组推导 `@collect` 和向量宽度查询 `@lanesOf`。[声明宏](../stdlib/derive.eidos)会通过 `@derive` 派生 `Functor`、`Accessors`、`Updates`、`Serialize`、`Deserialize`、`Binary` 和 `Validate`。我们可以在[同一份记录声明](records.md)中同时指定 `Binary`、`Json` 和 `Validate`。[编译器](macros.md)还会处理常量求值 `@eval`、类型名称查询 `@typeName` 和动态协议封装 `@pack`。
