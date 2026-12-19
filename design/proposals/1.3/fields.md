# 具名字段的读取与部分解构

本项已经获准实施。[开发分支中的自举编译器](../../../changelogs/1.3.0.md)已经支持了直接读取字段、分支中的具名模式和局部部分解构。

[提案总览](README.md)中的第一项已经允许作者直接读取已经命名的字段，并且按名称匹配构造器的一部分。现有的构造器调用、位置模式和 `with` 更新都会保留原来的含义。

<a id="motivation"></a>

## 玩家获得分数时，哪些代码需要知道护盾的状态

在[坦克游戏的计分函数](../../../examples/tanks/arena.eidos#L171)中，作者只想增加分数，但是函数却需要知道五个字段的顺序。[碰撞判断](../../../examples/tanks/arena.eidos#L178)也要列出四个占位符才能取得坦克。类似的问题还出现在[编译器的作用域](../../../compiler/src/typing.eidos#L28)中。因为它的七个字段还没有名称，所以维护者要先给字段命名，才会从这项改动中受益。

下面的 1.2 程序已经利用了[访问器和记录更新](../../../docs/macros.md#如何更新记录的字段)。它会返回 `(50, 150, 5)`。

```eidos
@derive(Accessors)
Pilot :: union { Pilot(hull: i32, shield: i32, score: i32) }

award :: Pilot -> Pilot {
    (p) => p with { score = Pilot.score(p) + 100 },
}

main :: () {
    p := Pilot(5, 16, 50);
    next := award(p);
    (Pilot.score(p), Pilot.score(next), Pilot.hull(next))
}
```

现在，作者已经可以省去派生声明了。下面的程序还会把新分数绑定到局部名称 `total`，并且沿用 `hull` 作为另一个局部名称。

```eidos
Pilot :: union { Pilot(hull: i32, shield: i32, score: i32) }

award :: Pilot -> Pilot {
    (p) => p with { score = p.score + 100 },
}

main :: () {
    p := Pilot(5, 16, 50);
    Pilot { score = total, hull, .. } := award(p);
    (p.score, total, hull)
}
```

如果维护者给 `Pilot` 增加一个具名字段，构造值的代码仍然需要提供初值。上面的 `award` 和局部绑定将无需修改。相反，如果维护者删除了 `score`，编译器将会在读取或匹配这个名称的位置报告错误。

<a id="tradeoffs"></a>

## 现有的访问器已经解决了什么

假设维护者要给[游戏中的玩家](../../../examples/tanks/arena.eidos#L11)增加一个 `lives` 字段。我们会先看现有代码能做到什么，再判断是否值得增加语法。

| 操作 | 1.2 已经支持的写法 | 开发分支已经支持的写法 | 增加字段后的影响 |
| --- | --- | --- | --- |
| 作者读取分数 | `Pilot.score(p)` | `p.score` | 两种写法都不需要修改。左侧需要派生访问器或手写相应的函数。 |
| 作者一次增加 100 分 | `p with { score = Pilot.score(p) + 100 }` | `p with { score = p.score + 100 }` | 两种写法都会保留新增字段的原值。现有的 `with` 已经完成了更新工作。 |
| 作者只在玩家没有护盾时读取生命值 | `(Pilot(_, hp, 0, _, _)) => hp` | `(Pilot { hull = hp, shield = 0, .. }) => hp` | 位置模式必须补充占位符。具名模式将继续按字段名找到生命值和护盾。 |
| 作者创建玩家 | `Pilot(tank, hp, shield, freeze, score)` | 创建时仍会使用原有的位置参数。 | 两种写法都需要提供新字段的初值。 |

因为第三行的具名模式更长，所以我们还需要考虑使用场景。对于 `Some(x)` 这样的短模式，位置本身已经足够清楚。至于多个字段同为 `i32` 的玩家记录，交换护盾和冻结时间的位置后，旧模式仍然可能通过类型检查，却会在冻结时间归零时触发伤害。具名模式能够避免这种错误。相反，如果业务要求作者在新增字段时重新审查每个分支，作者就应当列全字段并且省去 `..`。

我们已经用 1.2 的解释器做了一个字段换序实验。实验把坦克简化成了一个编号，并且让护盾还剩 16 个时钟周期，冻结时间已经归零。下面的两个函数都会判断玩家现在是否会受到伤害。

```eidos
@derive(Accessors)
Pilot :: union { Pilot(tank: i32, hull: i32, shield: i32, freeze: i32, score: i32) }

positionHit :: Pilot -> bool {
    (Pilot(_, _, 0, _, _)) => true,
    (_) => false,
}

namedHit :: Pilot -> bool {
    (p) => Pilot.shield(p) == 0,
}

main :: () {
    p := Pilot(1, 5, 16, 0, 50);
    (positionHit(p), namedHit(p))
}
```

| 实验步骤 | 按位置匹配的结果 | 使用现有访问器的结果 |
| --- | --- | --- |
| 我们先运行了上面的程序。 | `false` | `false` |
| 随后，我们交换了声明里的 `shield` 和 `freeze`，同时把构造实参改成了 `Pilot(1, 5, 0, 16, 50)`。 | `true` | `false` |

两段代码都通过了类型检查。因为第三个位置已经变成了冻结时间，所以 `positionHit` 错误地允许玩家受伤。现有的访问器已经避免了这个错误。提案会让作者把同样的按名称检查写成 `(Pilot { shield = 0, .. }) => true`，同时保留分支匹配和覆盖检查。

[游戏的暂停逻辑](../../../examples/tanks/arena.eidos#L223)还需要同时判断模式和保留整个游戏值。下面两种候选写法分别展示了读取字段和匹配构造器的用途。

```eidos
pause :: Game -> Game {
    (game) if (game.mode == Active) => game with { mode = Paused },
    (game) => game,
}

activeScore :: Game -> Option(i32) {
    (Game { mode = Active, pilot = Pilot { score, .. }, .. }) => Some(score),
    (_) => None,
}
```

第一个函数仍然持有整个 `game`，所以它只需要读取一个字段就可以更新状态。第二个函数需要检查嵌套结构，因此它直接在模式中绑定了所需的分数。这里的 `if` 是现有的分支守卫，两种写法都不依赖第 2 项。

至于原有的调用方式，作者仍然可以将 `Pilot.score` 作为函数传递。因为 `p.score()` 会按链式调用规则查找函数，所以作者要调用限定名为 `Pilot.score` 的派生访问器时，可以先写出 `use Pilot.score;`。直接读取 `p.score` 时，编译器不会查找同名函数。

<a id="projection"></a>

## 点号后面的名称将怎样解析

我们将给[现有的后缀文法](../../language.md#5-表层语法的解析范围)增加字段读取，并且在构造器模式和局部绑定中加入具名模式。下面的 `fieldRead` 只在名称后面的下一个词法单元不是左圆括号时成立。

```ebnf
fieldRead    = "." lower ;
namedPattern = ctor "{" entry { "," entry } [ "," ".." ] [ "," ] "}" ;
entry        = lower [ "=" pattern ] ;
```

| 源码 | 编译器将怎样解释 |
| --- | --- |
| `p.tank.pos` | 编译器会从左向右读取字段，并且只对每一级的接收者求值一次。 |
| `p.score()` 和 `p.f(x)` | 编译器会沿用[链式调用](../../sugar.md#2-链式调用将会把数据放在哪里)的规则。查找失败时，编译器也不会改成读取字段。 |
| `(p.f)(x)` | 编译器会先读取函数字段，再把 `x` 传给它。格式化器会保留这对有语义的括号。 |
| `Pilot.score(p)` | 编译器会保留已有的限定路径解析。作者仍然可以把派生的 `Pilot.score` 作为函数传给 `map`。 |
| `p with { score = p.score + 100 }` | 更新表达式会保留原记录的其他字段。右侧的 `p` 仍然引用更新前的值。 |

编译器将先推断接收者的类型。如果接收者使用了[类型别名](type-aliases.md)，编译器还会展开已经确定的别名。随后，编译器将检查该类型是否只有一个构造器，并且确认调用者有权访问它。字段必须在这个构造器上显式命名。编译器将按接收者的类型实参替换字段类型中的参数，并且沿用[记录更新的可见性检查](../../../compiler/src/record_update.eidos#L5)。

因为多个类型可以同时声明 `score`，所以编译器不会根据字段名全局猜测类型。对于独立的 `read :: (p) => p.score;`，如果检查读取表达式时仍然无法确定接收者的类型，编译器就会在 `p.score` 处提示作者补充签名。这也是示例保留 `Pilot -> Pilot` 的原因。

<a id="patterns"></a>

## 模式将怎样绑定字段

`Pilot { hull, score = total, .. }` 会按字段声明的顺序被还原成 `Pilot(hull, _, total)`。其中，`hull` 会同时表示字段名和新绑定的变量名。等号右侧可以是任意合法模式。例如，`Game { mode = Active, pilot = Pilot { score, .. }, .. }` 将只会匹配正在进行的游戏。

| 情况 | 检查器将采用的规则 |
| --- | --- |
| 作者省略了字段 | 作者必须在最后写出一次 `..`。没有 `..` 时，模式必须列全字段。匿名字段只能被 `..` 忽略或通过原有的位置模式匹配。 |
| 联合类型有多个构造器 | 分支可以使用明确指定的构造器，例如 `Hit { damage, .. }`。检查器会继续检查其他构造器是否被覆盖。直接读取 `event.damage` 将会被拒绝。 |
| 作者在局部绑定中使用了具名模式 | 检查器会递归确认模式必定成功。变量、`_`、由这些模式组成的元组和单构造器的具名模式可以通过检查。含有字面量或可能失败的构造器选择时，作者需要使用 `match`。 |
| 作者重复或错写了字段 | 检查器会标出第二个同名字段或未知字段。不同字段绑定到同一局部名称时，检查器也会标出重复的绑定。 |
| 作者在定义模块之外读取不透明类型 | 检查器会对字段读取和具名模式报告 `E401`，并且不会在补全列表中显示私有字段。 |

<a id="validation"></a>

## 我们将怎样验证这项设计

[名称解析器](../../../compiler/src/resolve.eidos)会先检查构造器的可见性。随后，[字段检查器](../../../compiler/src/record_fields.eidos)会按声明顺序排列子模式，给 `..` 省略的位置填入 `_`，并且在局部绑定中递归检查每个子模式能否保证成功。[覆盖检查器](../../../compiler/src/patterns.eidos)和[代码生成器](../../../compiler/src/destructure.eidos)将继续处理位置模式。

[回归测试](../../../scripts/bootstrap/test_named_fields.py)会给计分示例增加 `lives` 字段，交换 `hull` 与 `shield` 的位置，并且同步修改构造实参。程序仍然会返回 `(50, 150, 5)`。[组合示例](../../../tests/fixtures/named_fields.eidos)会检查 `trace(game).player.score` 是否只记录一次，并且会分别调用函数字段和同名方法。

当作者在编辑器中把字段 `score` 改名为 `points` 时，[重命名功能](../../../compiler/src/lsp_rename.eidos)会将 `Pilot { score, .. }` 展开为 `Pilot { points = score, .. }`。因为局部变量仍然叫作 `score`，所以分支体中使用它的代码将保持原样。如果作者只把局部变量改名为 `total`，编辑器则会写出 `Pilot { score = total, .. }`，并且同步修改局部引用。

至于代价，字段名称将成为公开接口的一部分。重命名字段会影响直接读取它的调用者。对于需要隐藏内部表示的类型，作者仍应保留不透明类型及公开函数。仅使用派生访问器已经可以减少读取代码，但是派生函数无法让嵌套模式忽略无关字段。这是我建议同时增加部分解构的原因。
