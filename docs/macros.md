# 如何编写表达式宏和局部语法

编译器已经能在独立的编译期环境中检查和执行纯 Eidos 宏。我们接下来会先按照[编译器指南](compiler.md#从源文件运行程序)设置独立工具包的路径，再运行[示例程序](../examples/syntax.eidos)，检查其中的绑定和求值顺序。

```powershell
& $compiler expand examples/syntax.eidos
& $compiler interpret examples/syntax.eidos
& $compiler run examples/syntax.eidos --standalone
```

解释器和原生程序都会输出两行。

```console
7
((7, 7), Some(8))
```

## 宏怎样调用普通函数

我们接下来会先查看[分阶段求值的示例](../examples/staged.eidos)，再分别运行解释器和原生程序。

```powershell
& $compiler expand examples/staged.eidos
& $compiler interpret examples/staged.eidos
& $compiler run examples/staged.eidos --standalone
```

编译器会先检查 `addOne` 和 `adjust`。因为 `fixed` 的函数体调用了 `@adjust(scale(20))`，所以编译器会把这次调用展开成 `scale(20) + 1`，并且会检查展开后引用的 `scale`。接下来，编译器在展开 `@fixed(trace(1))` 时会算出偏移量 `41`。程序运行时会先记录一次 `1`，再输出 `(42, 6)`。其中的 `6` 来自运行时对 `scale(3)` 的调用。

普通的纯函数可以同时供宏和运行时程序调用。上例中的 `addOne` 使用了编译期的语法对象，所以编译器只会在编译期保留这个函数。至于 `quote` 内的自由名称，编译器会在模板被展开之后检查实际生成的引用。带类型的宏如果在检查函数体时引入了新引用，编译器也会把这些依赖加入检查范围。

普通函数之间可以相互递归。但是如果编译器在检查宏 `m` 时需要调用 `helper`，而检查 `helper` 又要求先展开 `@m`，那么[调度器](../compiler/src/schedule.eidos)会报告 `E502`。

## 编译器怎样执行宏和协议方法

[自举编译器的求值器](../compiler/src/machine.eidos)会执行经过验证的中间表示。宏调用、`@eval` 和解释运行的程序会共用同一套参数传递和分派规则。编译器仍然会限制编译期的效果和计算量。

[依赖分析器](../compiler/src/execution.eidos)会从当前阶段的宏和辅助函数出发，沿着函数引用查找需要执行的标准库函数。因为泛型调用和动态分派可能在执行时才能确定接收者，所以分析器会保留所引用协议的全部实现。带类型的宏可能在推断时引入新的调用，因此当分析器遇到尚未展开的带类型调用时，编译器会为这一阶段准备完整的函数集合。

在同一轮分层编译中，各层宏会共用类型和协议实例的环境，并且会复用前一层已经检查过的函数及其闭包。编译项目中的本地宏时，[调度器](../compiler/src/schedule.eidos)也会尝试复用已经检查过的标准库函数。如果项目改变了标准库的名称解析结果、覆盖了算术函数，或者声明了协议或实例，调度器就会重新检查这些函数。我们可以通过[计时结果中的 `inherited` 字段](compiler.md)查看本地宏复用了多少个标准库函数。

至于[常量求值](../compiler/src/constants.eidos)，编译器会先合并各处 `@eval` 的依赖，再为这些依赖生成一次中间表示。完整检查仍然会检查没有参与编译期求值的运行时函数。

我们可以在仓库根目录运行下面的命令。[计时结果](compiler.md)会列出标准库准备、项目准备和宏展开各自的耗时。

```powershell
& $compiler check examples/readings.eidos --offline --timings
```

## 用户类型和反射接口同名时会发生什么

在[反射示例](../examples/reflection.eidos)中，用户已经为 `Reading` 声明了一个名为 `Constructor` 的构造器。宏在匹配反射结果时会使用 `Reflection.Constructor`，而普通函数仍然会使用用户声明的类型和构造器。标准库的派生器也会保留自己引用的反射声明。

```powershell
& $compiler run examples/reflection.eidos --standalone
```

程序会输出 `(Constructor(42), 7, Raw(Expr(5)), Declaration)`。其中的 `42` 来自派生的 `map`。宏先通过反射取得了 `Reading` 的第一个构造器，并且生成了 `Constructor(41)`。随后，运行时程序会把构造器中的值增加一。

## 如何避免重复求值

```text
duplicate :: macro Syntax(Expr) -> Syntax(Expr) {
    (x) if (Syntax.isLiteral(x)) => quote { ($x, $x) },
    (x) => quote { saved := $x; (saved, saved) },
}
```

[编译期求值器](../compiler/src/eval.eidos)会把尚未求值的表达式交给宏。因为 `trace(saved)` 是一次函数调用，所以宏会选择第二个分支。运行时，程序会先求出这次调用的结果，再把结果放到元组的两个位置。至于字面量，宏会直接生成两个副本。

[宏展开器](../compiler/src/expand.eidos)会为模板引入的每个局部绑定分配独立的标识，并且会在定义模块中解析自由名称。插入的 `$x` 会保留调用方的作用域。因此，示例中的两个 `saved` 会分别指向模板的局部绑定和调用方的局部绑定。

## 视图怎样判断上次的结果能否复用

[1.11.0 开发版编译器](compiler.md#我们怎样用-eidos-重建编译器)已经提供了 `@tracked` 和 `@trackedExplain`。`@tracked(view)` 会根据视图读取的字段生成一个检查函数。我们先用原模型计算视图，再把新模型传给检查函数。

```text
Player :: union { Player(lyrics: bool, title: Text, line: Text, seconds: i32) }

view :: Player -> Text {
    (m) => match (m.lyrics) {
        (true) => m.line,
        (false) => m.title,
    },
}

main :: () {
    render := @tracked(view);
    first := Player(false, "Song", "Line", 3);
    (title, valid) := render(first);
    next := first with { line = "Next", seconds = 4 };
    (title, valid(next), valid(next with { lyrics = true }))
}
```

这段程序会返回 `("Song", true, false)`。因为第一次调用只读取了 `lyrics` 和 `title`，所以更新歌词和进度后，标题仍然可以复用。程序切换到歌词时，检查函数会返回 `false`。应用需要重新调用 `render`，并且同时保存新的结果和检查函数。下一次检查就会使用歌词分支读取的字段。

开发者可以传入单参数的纯函数或匿名函数。如果我们把上例中的 `m.title` 改成 `caption(m)`，并且定义了 `caption :: Player -> Text { (m) => m.title }`，那么检查函数仍然会在播放进度变化后返回 `true`。

编译器会跟踪部分参数齐全、定义可见并且没有副作用的辅助函数。如果递归调用、动态调用或无法比较的字段让编译器无法确定依赖，检查函数就会返回 `false`。应用仍然可以重新计算视图。

### 怎样定位视图重新计算的原因

开发者可以将上例中的 `main` 换成下面的函数，查看哪些字段使上次的结果失效。

```text
main :: () {
    first := Player(false, "Song", "Line", 3);
    (_, explain) := @trackedExplain(view)(first);
    (explain(first with { seconds = 4 }), explain(first with { title = "New" }))
}
```

第一次检查会返回空数组，表示视图可以复用上次的结果。第二次检查会报告 `title` 的变化。每条记录会依次给出字段路径、原因、文件路径、行号和列号。行号和列号都从 1 开始。如果编译器无法确定依赖，检查函数就会说明需要重新计算的原因，此时字段路径可能为空。因为解释信息会包含源码路径，所以只需要布尔结果的程序可以继续使用 `@tracked`。

## 怎样跳过不匹配的元素

使用[1.11.0 开发版编译器](compiler.md#我们怎样用-eidos-重建编译器)时，我们可以在 `@collect` 的生成器中用 `case` 筛选匹配的元素。如果我们正在使用 1.10.0，就可以改用 `Array.filterMap` 和 `match`。

```eidos
main :: () {
    tracks := [Some(1), None, Some(3)];
    @collect{ case Some(track) <- tracks; if track > 1; track }
}
```

这段程序会返回 `[3]`。因为 `None` 没有匹配到 `Some(track)`，所以程序会跳过这个元素的后续子句。普通生成器仍然要求模式能匹配每个元素。省略 `case` 后，编译器会报告 `E102`。

## 如何扩展局部语法

[解析器](../compiler/src/lexer.eidos)会检查 `@name{...}` 中的分隔符是否配对，并且会保留词法单元的源码位置。宏会通过 `Syntax(Tokens)` 接收这段输入，并且必须返回 `Syntax(Expr)`。下表列出了[示例](../examples/syntax.eidos)和[标准库](../stdlib/syntax.eidos)可以使用的操作。

| 操作 | 编译期求值器将会执行的工作 |
| --- | --- |
| `Syntax.split(input, separator)` | 求值器会在最外层第一次出现指定词法单元的位置分割输入。匹配成功时，求值器会返回 `Some((left, right))`。否则，求值器会返回 `None`。 |
| `Syntax.isEmpty(input)` | 求值器会检查词法树中是否还有词法单元。 |
| `Syntax.parse(input)` | 解析器会读取一个完整的表达式，并且会拒绝剩余的词法单元。 |
| `Syntax.error(input, message)` | 编译器会在输入的起始位置报告 `E502`。 |
| `Syntax.isLiteral(x)` 和 `Syntax.isIdentifier(x)` | 求值器会检查表达式的语法类别，并且会返回布尔值。 |
| `Syntax.apply(f, x)` | 求值器会构造一次函数调用，并且会保留两个表达式的来源。 |
| `Syntax.lambda(name, body)` | 求值器会使用传入的标识符为匿名函数引入一个参数。 |
| `Syntax.parsePattern(input)` | 1.6.0 的解析器会把完整的词法树解析成 `Syntax(Pattern)`，并且会拒绝多余的词法单元。 |
| `Syntax.bindPattern(pattern, body)` | 1.6.0 的求值器会构造一个接收单个参数的匿名函数。模式中的名字会在函数体中生效。 |
| `Syntax.matchPattern((pattern, body), fallback)` | 1.11.0 开发版的求值器会构造单参数函数。匹配成功时，函数会用绑定的名字计算 `body`。匹配失败时，函数会计算 `fallback`。 |

因为 `@pair` 只会在最外层分割输入，所以 `@do` 内部的分号会被保留。随后，[标准库中的顺序绑定宏](../stdlib/syntax.eidos)会收集绑定行，再从最后一行开始构造 `bind` 调用。运行时，具体的协议实现会决定是否执行后续计算。

在 1.6.0 中，[标准库](../stdlib/syntax.eidos)已经用 `Syntax.parsePattern` 和 `Syntax.bindPattern` 处理了 `<-` 和 `:=` 左侧的模式。`@do` 会用 `<-` 取出成功的值，`@collect` 会用 `<-` 逐个访问集合元素。两个宏都会用 `:=` 保存普通表达式的结果。程序每次执行到这个绑定时只会计算一次右侧表达式，绑定的名字会在后续子句中生效。

```eidos
main :: () {
    points := Queue.fromArray([(2, 3), (4, 5)]);
    sums := @collect{ (x, y) <- points; total := x + y; if total > 5; total };
    bonus := @do{ pair <- Some((2, 3)); (a, b) := pair; Some(a + b) };
    (sums, bonus)
}
```

这段程序会返回 `([9], Some(5))`。因为[绑定协议](../src/prelude.eidos)会保留回调的效应，所以我们可以在 `@do` 的成功分支中执行输出操作。如果前一步返回了 `None` 或 `Err`，程序就会跳过后面的绑定。在 `@do` 中，开发者仍然需要用 `match` 处理可能失败的模式。

说到错误定位，如果我们在[玩家示例](../examples/pattern_bindings.eidos)中把 `p.name` 写成了 `p.nmae`，编译器就会标出 `nmae`。如果我们把整数 `p.score` 直接用作筛选条件，编译器就会标出 `p.score`，并且会说明这里需要布尔值。两种诊断都会保留宏展开的位置。

因为普通绑定没有指定匹配失败后的处理方式，所以编译器会拒绝 `Some(x) <- xs` 并报告 `E102`。开发者可以使用 `match` 处理不同的构造器。宏模板里的绑定只会影响相应的函数体，调用者传入的表达式仍然会引用原来的变量。

## 如何用管道和数组推导式处理数据

我们接下来会先查看[数组推导式示例](../examples/comprehensions.eidos)的展开结果，再运行这个程序。

```powershell
& $compiler expand examples/comprehensions.eidos
& $compiler run examples/comprehensions.eidos --standalone
```

程序将会依次输出三个结果。

```console
1
2
[(2, 1), (3, 1), (3, 2)]
```

| 示例中的语法 | [标准库宏](../stdlib/syntax.eidos)生成的程序将会怎样执行 |
| --- | --- |
| `@pipe{ trace(1) \| offset(trace(saved)) }` | 程序会先保存 `trace(1)` 的结果，再计算 `offset(trace(saved))`，随后会把保存的值传给这个函数。每个竖线后面的表达式都将接收前一步的结果。 |
| `@collect{ x <- xs; y <- range(0, x); if y > 0; (x, y) }` | [标准库](../stdlib/collections.eidos)会通过 `Collections.foldLeft` 遍历数组、链表、队列、有序集合或哈希集合。程序会把通过筛选的结果追加到数组中。哈希集合不会保证排序。 |
| `@when(len(pairs) > 0, pairs, trace([]))` | 程序会求值一次条件，并且会通过匿名函数中的模式匹配选择一个分支。因为数组中已经有三个元素了，所以程序会跳过 `trace([])`。 |

当其他代码还在使用原数组时，[原生后端](../compiler/src/ownership.eidos)会为追加结果复制数组。至于独占的数组，后端会复用它的缓冲区，并且会在容量不足时扩容。

`fold` 和 `filter` 会按照数组的下标顺序执行回调。类型检查器会把回调的效果计入接收数组的那次调用。因为推导式会生成普通的匿名函数，所以推导式中的回调也会遵守相同的效果规则。至于分支或循环体内的 `?`，它将从最近的匿名函数返回。我们可以用 `expand` 查看这些函数的边界。

## 如何为联合类型生成协议实例

如果我们需要读写同一种 JSON 记录，就可以在 1.6.0 中使用 [`@derive(Json)`](json.md#我们怎样兼容旧数据)。编译器会分别调用 `Serialize` 和 `Deserialize`。如果当前作用域中已经定义了名为 `Json` 的派生宏，编译器就会优先调用该宏。宏作者可以通过 [`Syntax.jsonNames`、`Syntax.jsonSkip` 和 `Syntax.jsonDefault`](../compiler/src/stage.eidos) 读取字段的名称列表、跳过标记和默认表达式。

我们接下来会运行[声明宏示例](../examples/derive.eidos)。程序中的 `@derive(autoLabel, Functor)` 会为同一个类型生成两个实例。

```powershell
& $compiler expand examples/derive.eidos
& $compiler run examples/derive.eidos --standalone
```

程序将会打印下面的结果。

```console
("Packet(Text, i32)", Packet("data", 42))
```

[声明接口](../stdlib/reflection.eidos)会把限定类型名、参数名及其种类、构造器与字段类型传给宏。宏会返回 `Implementation` 值，其中包含协议名、实例所需的前提和各个方法的语法树。[编译器](../compiler/src/generated.eidos)会根据协议的种类确定实例的目标类型，并且会像检查手写实例一样检查生成的方法。

示例中的 `autoLabel` 会为完整的 `Packet(a, b)` 类型生成 `label`。至于[标准库的函子派生器](../stdlib/derive.eidos)，因为 `Functor` 需要一个还能接收一个参数的类型构造器，所以编译器会为 `Packet(a)` 注册实例。映射函数只会转换第二个字段。

[函数字段示例](../examples/derived_functions.eidos)已经给出了两种可以派生的函数类型。`Query(f, a)` 中的函数会接收一个整数，并且会返回 `f(a)`。因此，派生器会让新函数先调用原函数，再对返回值调用 `map`。因为原函数的调用仍然位于新函数的函数体中，所以构造 `scaled` 时程序不会执行输入输出。示例会先打印 `7`，然后才会依次打印查询的下标 `1`、`9` 和 `0`。

至于 `Visit(a)` 中的 `(a -> i32) -> i32`，调用方会提供一个处理元素的函数。假设映射函数 `g` 会把 `a` 转换为 `b`，而调用方提供的 `k` 会接收 `b`，那么派生器会把 `x => k(g(x))` 交给原函数。因为每进入一次函数的参数位置，转换的方向就会反转一次，所以这里的两次反转仍然允许使用 `g`。如果字段的类型是 `a -> i32`，那么转换就会需要一个从 `b` 到 `a` 的函数。[派生器](../stdlib/derive.eidos)会在该字段处报告 `E501`。

| 编译期操作 | 编译器将会提供的行为 |
| --- | --- |
| `Syntax.reflect(name)` | 编译器会解析类型名，并且会返回与声明宏相同的声明信息。 |
| `Syntax.variants(site, ty)` | 编译器会把实参代入字段类型，再返回可见的构造器。 |
| `Syntax.fresh()` | 编译器会分配一个新的局部标识符。 |
| `Syntax.call(f, args)` 和 `Syntax.tuple(items)` | 编译器会从表达式列表构造调用或元组。对于没有字段的构造器，派生器会传入空列表，编译器会直接保留构造器。 |
| `Syntax.cases(arms)` | 编译器会从参数模式列表和分支表达式构造匿名函数，并且会检查各分支的参数数量。 |
| `Syntax.failField(site, message)` 和 `Syntax.failDeclaration(message)` | 编译器会在字段或声明的位置报告 `E501`。字段位置由构造器的语法对象和从零开始的字段序号共同指定。 |

因为不透明类型只会公开类型名和种类，所以调用方在定义模块之外通过 `Syntax.reflect` 读取其构造器时，编译器会报告 `E401`。构造器模式和直接构造也会接受相同的[权限检查](../compiler/src/catalog.eidos)。

## 如何更新记录的字段

如果类型只有一个构造器，程序就可以直接用 `with` 更新一个或多个具名字段。这个操作不需要派生访问器。下面的程序会返回 `(11, 42, 21, 7, 9)`。

```eidos
@derive(Accessors, Updates)
Point :: union { Point(x: i32, y: i32) }

main :: () {
    original := Point(11, 42);
    moved := original with { y = 7, x = 21 };
    last := Point.withY(moved, 9);
    (Point.x(original), Point.y(original), Point.x(moved), Point.y(moved), Point.y(last))
}
```

[编译器](../compiler/src/record_update.eidos)会先对原记录求值一次，再按书写顺序对各个新值求值一次，最后按声明顺序构造新记录。如果 `?` 提前返回，程序就会跳过剩余的表达式。原记录和未指定的字段会保留原值。因为 `with` 会直接使用字段声明，所以单独使用这种语法时，类型无需派生任何函数。

至于[更新函数的派生器](../stdlib/derive.eidos)，`@derive(Updates)` 会为每个字段生成一个纯函数。上例中的 `Point.withY` 会依次接收原记录和新的 `y` 值。匿名字段会按位置获得 `withField0` 等函数名。对于 `opaque union`，只有声明模块内部可以直接更新字段或调用派生的更新函数。

| 条件 | 编译器将报告的错误 |
| --- | --- |
| 更新列表为空或同一个字段出现多次 | `E001` |
| 字段没有声明或类型具有多个构造器 | `E101` |
| 更新改变了记录的字段类型 | `E202` |
| 调用方无法访问类型的内部表示 | `E401` |
| 程序对多构造器类型派生了更新函数 | `E501` |

### 程序怎样根据字段的旧值更新记录

当新的库存量取决于旧的库存量时，开发者可以用 [`@derive(Modifiers)`](../examples/record_modifiers.eidos) 为每个字段生成更新函数。下面的 `Item.modifyStock` 会先接收记录，再把库存量交给回调处理一次。回调会返回同一类型的新值。更新函数会保留回调的效应，并且会让其余字段保持原样。

```eidos
@derive(Modifiers)
Item :: union { Item(name: Text, stock: i32) }

receive :: Item -> i32 -> Item {
    (item, amount) => Item.modifyStock(item, n => n + amount),
}

main :: () {
    original := Item("tea", 8);
    (original, receive(original, 5))
}
```

程序会返回 `(Item("tea", 8), Item("tea", 13))`。第一个值仍然保留了入库前的数量。至于没有名字的字段，编译器会按位置生成 `modifyField0` 等函数。只有声明模块可以调用不透明类型的派生更新函数。如果类型有多个构造器，编译器就会报告 `E501`。

我们可以先查看 `Item` 上的派生结果，再查询单个函数的签名。开发者给 `expand` 指定 `--macro` 后，编译器只会显示匹配的展开步骤。开发者还可以用 `--entry` 限定声明，并且可以用 `--json` 获得源码位置。如果指定的范围中没有匹配的展开，命令就会返回退出码 1。

```sh
eidosc expand examples/record_modifiers.eidos --entry Item --macro Modifiers --offline
eidosc type examples/record_modifiers.eidos --entry Item.modifyStock --offline
```

## 如何派生记录访问器和 JSON 序列化实例

我们接下来会用[记录和递归树的示例](../examples/serialization.eidos)检查两种派生。记录仍然会按照字段顺序构造和解构。开发者可以在字段的类型前面写出名称，编译器会检查同一构造器中的字段名是否重复。

```eidos
@derive(Accessors, Serialize)
Packet :: union(a) { Packet(label: Text, payload: a) }

main :: () {
    p := Packet("reading", [41, 42]);
    (Packet.label(p), Packet.payload(p), serialize(p))
}
```

[访问器派生器](../stdlib/derive.eidos)会为只有一个构造器的类型生成普通函数。上面的程序已经为每个字段生成了一个函数。没有显式名称的字段会按照从零开始的位置使用 `field0`、`field1` 等名称。公开且表示可见的记录会公开访问函数。至于 `opaque union`，访问器会留在声明模块内。编译器会在派生多构造器的访问器时报告 `E501`。

[序列化派生器](../stdlib/derive.eidos)会为每个构造器生成一个匹配分支，并且会为字段调用 `serialize`。上面程序的第三个返回值会包含以下 JSON 文本。

```json
{"Packet":{"label":"reading","payload":[41,42]}}
```

| 字段类型 | [标准库](../src/prelude.eidos)会怎样生成 JSON |
| --- | --- |
| 记录和递归联合类型 | 外层对象会以构造器的限定名为键，内层对象会按声明顺序保存字段。无字段构造器会使用空对象。 |
| 整数、浮点数和布尔值 | 序列化函数会输出数值或者布尔值。因为 JSON 没有非数和无穷大的表示，所以函数会把这些值转换为 `null`。 |
| 文本 | [文本模块](../stdlib/text.eidos)会转义引号、反斜杠和控制字符，并且会保留其他 UTF-8 字符。 |
| 数组和链表 | 序列化函数会按元素顺序生成 JSON 数组。 |
| 可选值和结果 | `None` 会生成 `null`，`Some(x)` 会直接使用内部值的表示。`Ok` 和 `Err` 会各自使用同名的键。 |

开发者需要为参与编码的其他字段类型提供 `Serialize` 实例。在 1.6.0 中，我们可以用 `@jsonSkip` 省略本地缓存等字段。函数和显式量化的字段如果参与编码，[反射接口](../compiler/src/reflect.eidos)就会把错误定位到对应的声明处。宏可以通过 `Syntax.fieldName` 读取可见的字段名，并且可以用 `Syntax.atField` 为生成的表达式指定字段位置。编译器会先验证构造器所属的类型和字段下标。

[反序列化示例](../examples/json_decode.eidos)已经同时使用了 `@derive(Serialize, Deserialize)`。派生的解码器会按照字段的声明顺序构造值，并且会拒绝未知字段。参与解码的字段所使用的泛型值参数会获得 `Deserialize` 约束。[数据交换说明](json.md)已经列出了错误位置、数值范围和可选值的规则。

### 我们怎样兼容旧版 JSON 记录

下面的 `Player` 已经把输出字段名改成了 `display_name`。因为 `@jsonAlias` 保留了旧名称，所以解码器仍然可以读取 `name`。如果输入中没有分数，解码器就会将分数设为零。编码器会跳过本地缓存。

```eidos
@derive(Json)
Player :: union {
    Player(
        @jsonName("display_name") @jsonAlias("name") name: Text,
        @jsonDefault(0) score: i32,
        @jsonSkip cache: Option(Text)
    )
}
```

## 程序怎样查找文本和解析词法单元

当程序在编译时就能确定所有键时，我们可以使用查找表。运行时的查询内容仍然可以来自文件或用户输入。下面的程序会把两种命令拼写识别为同一个动作，然后查询动作的代码和位置。

```eidos
transition :: i32 -> Text -> Text {
    (state, token) => @parseTable{
        state, token;
        0, "start" | "begin" => "open";
        1, "stop" => "close";
        _ => "error"
    },
}

main :: () {
    action := transition(0, "begin");
    code := @lookup{ action; "open" => 10; "close" => 20; _ => 0 };
    column := @staticIndex{ action; "open", "close" };
    level := @precedence{ "-"; "||"; "&&"; "+" | "-"; "*" | "/" };
    (code, column, level, transition(0, "stop"))
}
```

程序会返回 `(10, Some(0), 3, "error")`。

| 宏 | 命中时程序会返回什么 | 未命中时程序会返回什么 |
| --- | --- | --- |
| `@lookup` | 程序会计算 `=>` 后面的表达式。多个键可以用 `\|` 共用一个分支。 | 程序会选择最后的 `_` 分支。 |
| `@parseTable` | 程序会根据状态和词法单元共同选择动作。表中的状态必须使用非负整数字面量。 | 程序会选择最后的 `_` 分支。未知状态也会进入这个分支。 |
| `@staticIndex` | 程序会返回 `Some(i)`。下标 `i` 的类型为 `usize`，它会从零开始表示键在列表中的位置。 | 程序会返回 `None`。 |
| `@precedence` | 程序会返回从 1 开始的 `usize` 优先级。分号会把优先级从低到高分组。同一组中的键会共用优先级。 | 程序会返回零。 |

表中的键必须是文本字面量。同一个状态下的每个键只能出现一次。编译器会报告重复的键和动作表中缺少的默认分支。程序会精确比较文本，因此不同的 Unicode 编码序列可能得到不同的结果。

解析表会先求出状态，再求出词法单元。每个输入只会求值一次，并且只有选中的动作会执行。编译器会先按字节长度和有差异的字节对键进行分组。程序会在运行时核对完整的候选文本，因此不需要临时构造字典。

编译器解析这些表时会把每个输入的词法单元计入求值预算。括号内的分隔符和字符串中的分隔符都不会拆开表项。生成的表达式仍然会占用语法预算。如果大型表超出了限制，编译器就会在宏调用处报告 `E503`。

## 宏怎样根据联合类型生成代码

```eidos
Event :: union(a) { Idle, Received(a), Closed }

caseCount :: macro Typed(a) -> Typed(i32) {
    (x) => Syntax.integer(Int.wrapCast(List.size(Syntax.variantsOf(x)))),
}

main :: () {
    event := Received(17);
    (@caseName(event), @caseIndex(event), @caseCount(event))
}
```

程序会返回 `("Received", 1, 3)`。`@caseName` 和 `@caseIndex` 会查询当前值使用的构造器。编号会从零开始，并且会随声明顺序改变。`@caseCount` 会在展开时通过 `Syntax.variantsOf` 统计实参类型的全部构造器。实参本身在运行时仍然只会求值一次。

宏需要已经确定的联合类型，并且需要访问构造器。如果编译器还无法推断出类型参数，我们可以给实参补上类型。比如，`event: Event(i32) = Idle;` 会明确指定空闲事件的数据类型。其他模块无法通过反射读取不透明类型的私有构造器。

[记录指南](records.md)演示了程序怎样组合派生 JSON、二进制编解码和验证功能。自定义派生宏可以通过 `Syntax.fieldRules` 读取字段上的验证标注。`Syntax.letIn((pattern, value), body)` 会在生成的代码中引入局部绑定，并且会让 `?` 沿用外层函数的错误处理方式。

## 我们怎样检查宏展开的复用情况

我们可以先运行 `eidosc check . --cache-stats --explain-cache`，再修改一个宏实参并且重新运行相同的命令。当编译器需要展开宏时，`reusedExpansions` 会显示复用的调用次数，`executedExpansions` 会显示本次实际执行的次数。如果项目没有发生变化，编译器可能会直接复用整个检查结果。

编译器会核对宏的输入、带类型的实参、展开时实际读取的定义、反射信息和资源文件。例如，即使 `@derive` 所在的行没有发生变化，反射读取的字段发生变化后也可能需要重新派生。我们可以用 `--no-cache` 独立检查当前源码。

## 带类型的宏如何接收实参

[标准库](../stdlib/syntax.eidos)已经通过 `Typed(a) -> Typed(i32)` 声明了 `lanesOf`。当调用方传入 `Simd(f32, 8)` 类型的表达式时，[检查器](../compiler/src/typed.eidos)会先约束输入和输出类型，再把实参的值绑定到一个新的局部变量。宏会通过 `Syntax.typeOf` 查询该变量的类型，并且会通过 `Syntax.integer` 生成整数 `8`。

因为每个实参都已经有了独立的绑定，所以运行时会按照源码顺序求值一次。即使宏没有引用该变量，程序也会保留实参的效果。如果输入类型依赖尚未生成的表达式，检查器会报告 `E502`。

## 编译器会检查哪些限制

[编译期环境](../compiler/src/stage.eidos)会分别检查宏函数和普通程序。宏无法直接读取任意文件，也无法通过生成 `unsafe` 块获得调用方未授予的权限。编译器会在调用方的模块中重新检查生成的表达式，并且会在展开失败时报告相关的宏定义位置。

依赖分析器会沿调用路径追踪传入数组读取函数的下标。下标经过局部绑定、带类型的宏和普通函数转发后，如果分析器仍然能确定下标，就只会记录对应元素可能调用的方法。如果下标仍然未知，分析器就会保留所有可能被选中的元素所需的方法。

[阶段调度器](../compiler/src/schedule.eidos)会在后续阶段重新检查之前的带类型宏。因为这些检查会重新生成同一批节点，所以调度器只会在最后一轮计入这部分消耗。已经保留的语法展开仍然会占用预算。复用派生缓存时，编译器会一并恢复生成的函数、协议实例和已消耗的预算。

如果宏超出了预算，编译器会在调用处报告 `E503`，并且会列出宏的定义位置。

| 预算 | 编译器将会怎样统计消耗 |
| --- | --- |
| 宏展开的深度 | [展开器](../compiler/src/expand.eidos)会允许最多 48 层嵌套调用。带类型的宏会沿用已有的展开深度。 |
| 编译期求值的步数 | 每次宏调用将会获得 100000 步，并且求值的嵌套深度不能超过 96 层。求值器会按调用和中间表示的指令计数，并且会按元素数量统计区间生成和共享数组的复制开销。求值器还会统计结构比较访问的值对、文本比较中较短一方的字节数以及显示结果和读取内容的字节数。相互尾调用会复用执行栈帧。诊断会显示消耗步数最多的调用路径，其中连续的尾调用只会保留入口和当前执行的函数。 |
| 生成的语法节点数 | 每次编译将会共享 200000 个节点的预算。[计数器](../compiler/src/expand.eidos)会在复制语法树之前核对剩余数量，并且会按宏的展开路径累计消耗。因为不同的调用可能共用同一条展开路径，所以消耗最多的路径与触发报错的路径可能不同。 |

[展开器](../compiler/src/expand.eidos)还会单独统计生成的名称和字面量所占的字节数。每次编译最多可以生成 25600000 字节的这类文本。因为多次插入同一份语法时需要复制文本，所以每次插入都会消耗预算。

[`@eval` 的常量转换器](../compiler/src/constants.eidos)会在求值后检查展开的结果。每个结果最多可以包含 100000 个值和 100000 字节的文本，并且嵌套深度不能超过 256 层。即使多个字段在求值时共享同一个值，转换器也会逐次统计展开后的大小。

## 如何检查按值传递的次数

下面的宏会把一个整数使用两次。[类型检查器](../compiler/src/typed.eidos)会先推断实参的类型，再把实参绑定到一个新的局部变量。因为两次插入都会引用同一个变量，所以程序只会执行一次 `trace(21)`。随后，类型检查器会核对展开结果与声明的返回类型。

```eidos
twice :: macro Typed(i32) -> Typed(i32) {
    (x) => quote { $x + $x }
}

main :: () => @twice(trace(21));
```

如果实参的类型必须等到宏展开之后才能确定，编译器就会报告 `E502`。至于声明宏，调用方已经可以在 `@derive` 中使用模块限定名。编译器会在定义宏的模块中解析引用代码里的协议方法。
