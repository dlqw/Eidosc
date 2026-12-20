# Eidos 1.3 的语法示例与运行结果

开发者可以把下列每个代码块单独保存成一个源文件，再使用[自举编译器](../../docs/compiler.md)的 `interpret` 命令执行它。[语言规范](../language.md)已经说明了相应的规则，[语法测试](../../scripts/bootstrap/test_language_13.py)和[字段测试](../../scripts/bootstrap/test_named_fields.py)会直接运行下列示例。

## 具名字段的读取与部分解构

第一份程序会通过派生的访问器读取分数和生命值。

<a id="accessors"></a>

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

接下来，第二份程序会直接读取字段，并且只解构所需的两个字段。两份程序都会返回 `(50, 150, 5)`。

<a id="named-fields"></a>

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

第三份程序会返回 `(false, false)`。因为 `shield` 与 `freeze` 的类型相同，所以交换它们的位置后，位置模式仍然会检查第三个参数。具名模式会继续检查 `shield`。[字段测试](../../scripts/bootstrap/test_named_fields.py)会换序并且核对这两种写法。

<a id="field-order"></a>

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

## 泛型类型别名

第一份程序会把解析结果与下一个位置放在同一个元组里。

<a id="expanded"></a>

```eidos
number :: i32 -> Result(Text, (i32, i32)) {
    (at) => Ok((42, at + 1)),
}

flag :: i32 -> Result(Text, (bool, i32)) {
    (at) => Ok((true, at + 1)),
}

main :: () => (number(0), flag(1));
```

第二份程序会使用 `Parsed` 缩短返回类型。因为别名保留了原有的类型身份，所以 `accept` 可以直接接受解析结果。两份程序都会返回 `(Ok((42, 1)), Ok((true, 2)))`。

<a id="aliased"></a>

```eidos
Parsed :: alias(a) Result(Text, (a, i32));

number :: i32 -> Parsed(i32) {
    (at) => Ok((42, at + 1)),
}

flag :: i32 -> Parsed(bool) {
    (at) => Ok((true, at + 1)),
}

accept :: Result(Text, (i32, i32)) -> Result(Text, (i32, i32)) {
    (value) => value,
}

main :: () => (accept(number(0)), flag(1));
```

## 字符串插值

第一份程序会显式拼接文本并且转换数值。

<a id="concat"></a>

```eidos
status :: Text -> i32 -> Text {
    (sector, hp) => Text.concat([sector, "  HULL ", show(hp), "/5"]),
}

main :: () => status("SALT PIER", 3);
```

第二份程序会把表达式写在字符串中。两份程序都会输出 `"SALT PIER  HULL 3/5"`。

<a id="interpolate"></a>

```eidos
status :: Text -> i32 -> Text {
    (sector, hp) => f"{sector}  HULL {hp}/5",
}

main :: () => status("SALT PIER", 3);
```

## 备选模式与守卫

第一份程序会分别检查两种允许通行的地形。

<a id="separate"></a>

```eidos
walk :: i32 -> bool -> i32 -> i32 -> i32 {
    (0, free, dest, _) if (free) => dest,
    (3, free, dest, _) if (free) => dest,
    (_, _, _, pos) => pos,
}

main :: () => (
    walk(0, true, 42, 9),
    walk(3, true, 42, 9),
    walk(3, false, 42, 9),
    walk(2, true, 42, 9)
);
```

第二份程序会让两个模式共用守卫和结果。两份程序都会返回 `(42, 42, 9, 9)`。

<a id="combined"></a>

```eidos
walk :: i32 -> bool -> i32 -> i32 -> i32 {
    (0 | 3, free, dest, _) if (free) => dest,
    (_, _, _, pos) => pos,
}

main :: () => (
    walk(0, true, 42, 9),
    walk(3, true, 42, 9),
    walk(3, false, 42, 9),
    walk(2, true, 42, 9)
);
```

以下程序会从两种构造器中取得同名的绑定，因此程序会返回 `(1, 2, 0)`。

<a id="binding"></a>

```eidos
Side :: union { Left(i32), Right(i32), Empty }

value :: Side -> i32 {
    (Left(x) | Right(x)) => x,
    (Empty) => 0,
}

main :: () => (value(Left(1)), value(Right(2)), value(Empty));
```

最后一个程序会返回 `2`。因为第一个模式已经把 `x` 绑定到了 `1`，所以守卫失败后程序将进入下一条分支。程序不会重试同一分支的第二个模式。

<a id="guard"></a>

```eidos
Pair :: union { Pair(i32, i32) }

selectPair :: Pair -> i32 {
    (Pair(0, x) | Pair(x, 1)) if (x == 0) => 1,
    (_) => 2,
}

main :: () => selectPair(Pair(0, 1));
```
