# Eidos 0.1.0 的标准库接口

[编译器测试](../src/expand/stage.rs)会把下列签名与实际注册的公开函数、协议方法和宏接口逐项比较。每个签名中的小写字母会独立表示类型、类型构造器或向量宽度。相同的效果变量会保留回调的效果。调用方可以在[类型查询命令](compiler.md)中使用 `--entry` 指定名称。

[基础声明](../src/prelude.eidos)已经定义了 `Option(a)` 的 `None` 与 `Some(a)`、`Result(e, a)` 的 `Err(e)` 与 `Ok(a)`，以及 `List(a)` 的 `Nil` 与 `Cons(a, List(a))`。调用者可以用模式匹配拆解这些值。对于队列、映射和集合，调用者将通过模块的公开函数读写数据。编译器已经将这些模块的声明保留给了标准库。用户如果通过源文件或项目清单重新声明同名模块，编译器就会报告 `E401`。

运算符 `==` 和 `!=` 将会按出队顺序比较队列，按键值对比较映射，并且按成员比较集合。插入顺序、树的形状和队列内部的链表划分都不会影响结果。嵌套容器也会遵守同一规则。浮点数的比较仍会保留 `NaN` 不等于自身的行为。因为比较可能会使用与元素数量成正比的临时内存，所以 `@noalloc` 会拒绝这些比较。

当程序使用 `show`、`trace`、`print`、`println` 或直接返回结果时，每个不透明值都会显示为 `<opaque>`。如果程序需要展示业务内容，定义模块可以通过公开函数返回可见的数据。

## 协议与序列化

[协议方法](protocols.md)会根据接收者选择实例。`map` 会转换容器内的值，`bind` 会把成功的结果传给下一步。`serialize` 会生成 JSON 文本。[标准实例](../src/prelude.eidos)会把非有限浮点数和 `None` 编码成 `null`。

```text
bind :: a(b) -> (b -> a(c)) -> a(c) where Bind(a)
map :: (a -> b) -> f(a) -> f(b) where Functor(f)
serialize :: a -> Text where Serialize(a)
```

## 命令行与文本

`args` 会按顺序返回程序的参数。`print` 和 `println` 会分别写出显示文本和带换行的显示文本。`trace` 还会返回原值。`show` 会生成显示文本，`parseInt` 会在转换失败时返回 `None`。至于[文本操作](text.md)，`slice` 会使用左闭右开的字节区间，`fromBytes` 会验证 UTF-8，`jsonString` 会加上引号并且转义控制字符。查找和拆分函数都会先接收模式，再接收原文。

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
Text.replace :: Text -> Text -> Text -> Text
Text.scalarCount :: Text -> usize
Text.slice :: Text -> usize -> usize -> Option(Text)
Text.split :: Text -> Text -> Array(Text)
Text.startsWith :: Text -> Text -> bool
Text.trim :: Text -> Text
args :: () ->{IO} Array(Text)
parseInt :: Text -> Option(i32)
print :: a ->{IO} ()
println :: a ->{IO} ()
show :: a -> Text
trace :: a ->{IO} a
```

## 数组与链表

[数组](arrays.md)和[链表](lists.md)会按照输入顺序调用查找和折叠函数。`mapReverse` 会反向存放映射结果。`get` 和 `Array.get` 在下标越界时都会返回 `None`。`range` 会排除右端点。`Array.modify` 会先检查下标，`tryFold` 和 `tryMap` 遇到第一个错误时都会停止。`partitionPoint` 会要求满足条件的元素集中在前缀。`buildArray` 会把 `push` 的效果限制在构建回调中。

```text
Array.append :: Array(a) -> a -> Array(a)
Array.find :: (a ->{e0} bool) -> Array(a) ->{e0} Option(a)
Array.get :: Array(a) -> usize -> Option(a)
Array.modify :: (a ->{e0} a) -> usize -> Array(a) ->{e0} Option(Array(a))
Array.partitionPoint :: (a -> bool) -> Array(a) -> usize
Array.replace :: Array(a) -> usize -> a -> Option(Array(a))
Array.size :: Array(a) -> usize
Array.tryFold :: (a -> b ->{e1} Result(c, a)) -> a -> Array(b) ->{e1} Result(c, a)
Array.tryMap :: (a ->{e0} Result(b, c)) -> Array(a) ->{e0} Result(b, Array(c))
List.find :: (a ->{e0} bool) -> List(a) ->{e0} Option(a)
List.foldLeft :: (a -> b ->{e1} a) -> a -> List(b) ->{e1} a
List.fromArray :: Array(a) -> List(a)
List.mapReverse :: (a ->{e0} b) -> List(a) ->{e0} List(b)
List.reverse :: List(a) -> List(a)
List.toArray :: List(a) -> Array(a)
buildArray :: (Builder(a) ->{Build} ()) -> Array(a)
filter :: (a ->{e0} bool) -> Array(a) ->{e0} Array(a)
fold :: (a -> b ->{e1} a) -> a -> Array(b) ->{e1} a
get :: Array(a) -> i32 -> Option(a)
len :: Array(a) -> i32
push :: Builder(a) -> a ->{Build} ()
range :: i32 -> i32 -> Array(i32)
```

## 队列、映射与集合

[队列](../stdlib/containers.eidos)会按先进先出的顺序返回元素。`dequeue` 会同时返回队首和剩余队列，空队列会返回 `None`。沿着同一个版本连续入队和出队时，每次操作的均摊时间为常数。重复从同一旧版本出队可能会多次反转同一条链表。

[映射与集合](../stdlib/containers.eidos)已经采用了 AVL 树。查找、插入和删除会沿树高访问节点，并且保留旧版本。相同键的新值会覆盖旧值。集合会忽略重复元素。浮点数中的非数无法参与全序比较，所以容器会忽略这类键。`entries`、`foldLeft` 和集合的 `toArray` 都会按键的升序访问元素。所有容器的 `size` 都会直接读取计数。

```text
Dict.empty :: () -> Dict.Map(a, b)
Dict.entries :: Dict.Map(a, b) -> Array((a, b))
Dict.foldLeft :: (a -> b -> c ->{e2} a) -> a -> Dict.Map(b, c) ->{e2} a
Dict.get :: Dict.Map(a, b) -> a -> Option(b) where Ordered(a)
Dict.insert :: Dict.Map(a, b) -> a -> b -> Dict.Map(a, b) where Ordered(a)
Dict.remove :: Dict.Map(a, b) -> a -> Dict.Map(a, b) where Ordered(a)
Dict.size :: Dict.Map(a, b) -> usize
Queue.dequeue :: Queue.Queue(a) -> Option((a, Queue.Queue(a)))
Queue.empty :: () -> Queue.Queue(a)
Queue.enqueue :: Queue.Queue(a) -> a -> Queue.Queue(a)
Queue.size :: Queue.Queue(a) -> usize
Queue.toArray :: Queue.Queue(a) -> Array(a)
Set.contains :: Set.Set(a) -> a -> bool where Ordered(a)
Set.empty :: () -> Set.Set(a)
Set.insert :: Set.Set(a) -> a -> Set.Set(a) where Ordered(a)
Set.remove :: Set.Set(a) -> a -> Set.Set(a) where Ordered(a)
Set.size :: Set.Set(a) -> usize
Set.toArray :: Set.Set(a) -> Array(a)
```

## 图与节点

[图示例](../examples/graph.eidos)已经演示了节点删除和槽位复用。`insert` 会返回新图和节点标识。`connect` 会建立单向边，并且忽略重复的边和失效的标识。`neighbors` 会过滤已删除的目标。调用者应当在同一张图的版本之间使用节点标识。

```text
Graph.connect :: Graph(a) -> NodeId -> NodeId -> Graph(a)
Graph.empty :: () -> Graph(a)
Graph.get :: Graph(a) -> NodeId -> Option(a)
Graph.insert :: Graph(a) -> a -> (Graph(a), NodeId)
Graph.neighbors :: Graph(a) -> NodeId -> Array(NodeId)
Graph.remove :: Graph(a) -> NodeId -> Graph(a)
```

## 数值和向量

[整数检查函数](arithmetic.md)会在溢出时返回 `None`，饱和函数会把结果限制在整数范围内。`fma` 会对乘加结果做一次舍入。[向量示例](../examples/simd.eidos)已经演示了广播、逐通道选择和转换。`load` 会在剩余元素不足时返回 `None`。

```text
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

## 文件、并行计算与外部回调

[文件接口](files.md)会在回调结束后关闭句柄。读取失败时程序会得到 `None`，写入失败时程序会得到 `false`。[并行接口](parallel.md)会按参数顺序返回两个纯回调的结果。[外部回调](callbacks.md)会通过句柄登记和注销，`withRegistered` 会在用户回调返回后注销句柄。

```text
Callback.invokeScoped :: Callback.Scoped(a ->{e0} b) -> a ->{FFI, ..e0} Option(b)
Callback.invoke :: Callback(a ->{e0} b) -> a ->{FFI, ..e0} Option(b)
Callback.register :: (a ->{e0} b) ->{FFI} Option(Callback(a ->{e0} b))
Callback.unregister :: Callback(a ->{e0} b) ->{FFI} bool
Callback.withScoped :: (a ->{e0} b) -> (Callback.Scoped(a ->{e0} b) ->{e3} c) ->{FFI, ..e3} Option(c)
Callback.withRegistered :: (a ->{e0} b) -> (Callback(a ->{e0} b) ->{e3} c) ->{FFI, ..e3} Option(c)
File.foldBytes :: File.Reader -> i32 -> (a -> Array(u8) ->{e1} a) -> a ->{IO, ..e1} Option(a)
File.readBytes :: File.Reader -> i32 ->{IO} Option(Array(u8))
File.readText :: File.Reader ->{IO} Option(Text)
File.withCreate :: Text -> (File.Writer ->{e0} a) ->{IO, ..e0} Option(a)
File.withRead :: Text -> (File.Reader ->{e0} a) ->{IO, ..e0} Option(a)
File.withWrite :: Text -> (File.Writer ->{e0} a) ->{IO, ..e0} Option(a)
File.writeBytes :: File.Writer -> Array(u8) ->{IO} bool
File.writeText :: File.Writer -> Text ->{IO} bool
Parallel.join :: (() -> a) -> (() -> b) -> (a, b)
```

## 解析组合子

[解析器](parsers.md)会返回解析结果和下一个下标。`satisfy` 会检查一个元素，`token` 会匹配指定值。`pair` 会依次执行两个解析器，`choice` 会在失败时回到原下标。`map` 会转换结果，`bind` 会根据结果选择后续解析器。`run` 会检查位置，`many` 会拒绝没有前进的成功结果，`parseAll` 会拒绝剩余输入。

```text
Parser.bind :: (Array(a) -> usize -> Option((b, usize))) -> (b -> Array(a) -> usize -> Option((c, usize))) -> Array(a) -> usize -> Option((c, usize))
Parser.choice :: (Array(a) -> usize -> Option((b, usize))) -> (Array(a) -> usize -> Option((b, usize))) -> Array(a) -> usize -> Option((b, usize))
Parser.many :: (Array(a) -> usize -> Option((b, usize))) -> Array(a) -> usize -> Option((Array(b), usize))
Parser.map :: (a -> b) -> (Array(c) -> usize -> Option((a, usize))) -> Array(c) -> usize -> Option((b, usize))
Parser.pair :: (Array(a) -> usize -> Option((b, usize))) -> (Array(a) -> usize -> Option((c, usize))) -> Array(a) -> usize -> Option(((b, c), usize))
Parser.parseAll :: (Array(a) -> usize -> Option((b, usize))) -> Array(a) -> Option(b)
Parser.run :: (Array(a) -> usize -> Option((b, usize))) -> Array(a) -> usize -> Option((b, usize))
Parser.satisfy :: (a -> bool) -> Array(a) -> usize -> Option((a, usize))
Parser.token :: a -> Array(a) -> usize -> Option((a, usize)) where Equatable(a)
```

## 编译期语法和反射

[宏接口](macros.md)会在编译期间处理语法树。`isLiteral`、`isIdentifier` 和 `isEmpty` 会检查输入。`split` 会在最外层切分词法树，`parse` 会把词法树转换为表达式。`fresh` 会产生独立的名称。`integer`、`text`、`tuple`、`lambda`、`apply`、`call` 和 `cases` 会构造对应的语法节点。`resource` 会读取清单中声明的文本资源。

`reflect`、`variants`、`typeOf` 和 `fieldName` 会使用[反射数据类型](../stdlib/reflection.eidos)描述声明、构造器与字段。`atField` 会把生成的表达式定位到字段。`error`、`fail`、`failDeclaration` 和 `failField` 会分别报告词法树、表达式、声明和字段的错误。

```text
Syntax.apply :: Syntax(Expr) -> Syntax(Expr) -> Syntax(Expr)
Syntax.atField :: (Syntax(Expr), i32) -> Syntax(Expr) -> Syntax(Expr)
Syntax.call :: Syntax(Expr) -> List(Syntax(Expr)) -> Syntax(Expr)
Syntax.cases :: List((List(Syntax(Expr)), Syntax(Expr))) -> Syntax(Expr)
Syntax.error :: Syntax(Tokens) -> Text -> Syntax(Expr)
Syntax.fail :: Text -> Syntax(Expr)
Syntax.failDeclaration :: Text -> Implementation(Syntax(Expr))
Syntax.failField :: (Syntax(Expr), i32) -> Text -> Syntax(Expr)
Syntax.fieldName :: (Syntax(Expr), i32) -> Text
Syntax.fresh :: () -> Syntax(Expr)
Syntax.integer :: i32 -> Syntax(Expr)
Syntax.isEmpty :: Syntax(Tokens) -> bool
Syntax.isIdentifier :: Syntax(Expr) -> bool
Syntax.isLiteral :: Syntax(Expr) -> bool
Syntax.lambda :: Syntax(Expr) -> Syntax(Expr) -> Syntax(Expr)
Syntax.parse :: Syntax(Tokens) -> Syntax(Expr)
Syntax.reflect :: Syntax(Expr) -> Declaration(Syntax(Expr))
Syntax.resource :: Text -> Text
Syntax.split :: Syntax(Tokens) -> Text -> Option((Syntax(Tokens), Syntax(Tokens)))
Syntax.text :: Text -> Syntax(Expr)
Syntax.tuple :: List(Syntax(Expr)) -> Syntax(Expr)
Syntax.typeOf :: Syntax(Expr) -> FieldType
Syntax.variants :: (Syntax(Expr), i32) -> FieldType -> List(Variant(Syntax(Expr)))
```

[标准语法宏](../stdlib/syntax.eidos)已经提供了顺序绑定 `@do`、管道 `@pipe`、短路选择 `@when`、数组推导 `@collect` 和向量宽度查询 `@lanesOf`。[声明宏](../stdlib/derive.eidos)会通过 `@derive` 派生 `Functor`、`Accessors` 和 `Serialize`。[编译器](macros.md)还会处理常量求值 `@eval`、类型名称查询 `@typeName` 和动态协议封装 `@pack`。
