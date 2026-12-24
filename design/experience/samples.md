# Eidos 1.1.0 的语法示例与诊断

下表记录了 Windows x64 上的运行结果。开发者可以将每一行的源码单独保存为文件，再执行对应的命令。诊断中的行号和列号会从 1 开始计算。`∅` 表示程序没有写入标准输出。

## 字段与解构

| 样例名 | 完整源码 | 观察命令 | 状态码 | 诊断和位置或输出 |
| --- | --- | --- | ---: | --- |
| `field` | `Point :: union { Point(x: i32, y: i32) }`<br>`main :: () => Point.x(Point(40, 2));` | `check` | `1` | `E200 2:15` |
| `derive` | `@derive(Accessors)`<br>`Point :: union { Point(x: i32, y: i32) }`<br>`main :: () => Point.x(Point(40, 2));` | `interpret` | `0` | `40` |
| `dot` | `Point :: union { Point(x: i32, y: i32) }`<br>`main :: () { p := Point(40, 2); p.x }` | `check` | `1` | `E001 2:37` |
| `missing` | `Point :: union { Point(x: i32, y: i32) }`<br>`main :: () { Point(x) := Point(40, 2); x }` | `check` | `1` | `E001 2:23` |
| `swap` | `Pair :: union { Pair(usize, usize) }`<br>`main :: () { p := Pair(1, 9); (Pair.field1(p), Pair.field0(p)) }` | `check` | `1` | `E200 2:32` |
| `accessor` | `@derive(Accessors)`<br>`Pair :: union { Pair(usize, usize) }`<br>`main :: () { p := Pair(1, 9); (Pair.field1(p), Pair.field0(p)) }` | `interpret` | `0` | `(9, 1)` |
| `arity` | `Point :: union { Point(x: i32, y: i32) }`<br>`getX :: match { (Point(x)) => x, }`<br>`main :: () => getX(Point(40, 2));` | `check` | `1` | `E101 2:18` |
| `rebuilt` | `Point :: union { Point(x: i32, y: i32) }`<br>`getX :: match { (Point(x, _)) => x, }`<br>`main :: () => getX(Point(40, 2));` | `interpret` | `0` | `40` |
| `badfield` | `main :: () { pair := (1, true); pair.0 }` | `check` | `1` | `E001 1:38` |

## 表达式、绑定与匹配

| 样例名 | 完整源码 | 观察命令 | 状态码 | 诊断和位置或输出 |
| --- | --- | --- | ---: | --- |
| `ifelse` | `main :: () => if true { 42 } else { 0 };` | `check` | `1` | `E001 1:15` |
| `mut` | `main :: () { n := 1; n := n + 1; n }` | `interpret` | `0` | `2` |
| `shadow` | `main :: () { n := 1; f := fn() { n }; n := n + 1; (f(), n) }` | `interpret` | `0` | `(1, 2)` |
| `default` | `main :: () { xs := [1,2]; xs[0] }` | `check` | `1` | `E001 1:29` |
| `query` | `main :: () => Array.get([1], 1) orelse 0;` | `interpret` | `0` | `0` |
| `lazy` | `main :: () => Some(42) orelse trace(9);` | `interpret` | `0` | `42` |
| `fnPartial` | `inc :: (x) => x + 1;`<br>`main :: () => map(inc, [1,2]);` | `interpret` | `0` | `[2, 3]` |
| `guard` | `neg :: match { (x) if (x < 0) => true, (x) if (x >= 0) => false, }`<br>`main :: () => neg(1);` | `check` | `1` | `E102 1:1` |
| `badCase` | `main :: () => match { (true) => 1, }(true);` | `check` | `1` | `E102 1:15` |
| `switchOrder` | `main :: () => match { (true) => 1, (false) => 0, }(true);` | `interpret` | `0` | `1` |

## 失败传播与诊断

| 样例名 | 完整源码 | 观察命令 | 状态码 | 诊断和位置或输出 |
| --- | --- | --- | ---: | --- |
| `maperror` | `read :: () -> Result(Text, i32) { () => Err("bad") }`<br>`main :: () -> Result(i32, i32) { () => Ok(read()?) }` | `check` | `1` | `E202 2:43` |
| `fixErr` | `read :: () -> Result(Text, i32) { () => Err("bad") }`<br>`main :: () -> Result(i32, i32) { () => Ok(Result.mapError(_ => 7, read())?) }` | `interpret` | `0` | `Err(7)` |
| `option` | `read :: () -> Option(i32) { () => None }`<br>`main :: () -> Result(Text, i32) { () => Ok(read()?) }` | `check` | `1` | `E202 2:44` |
| `missingOption` | `read :: () -> Option(i32) { () => None }`<br>`main :: () -> Result(Text, i32) { () => Ok(Option.toResult("missing", read())?) }` | `interpret` | `0` | `Err("missing")` |
| `nested` | `main :: () => Array.get([1,2],0)?;` | `check` | `1` | `E202 1:26` |
| `pure` | `pub f :: i32 -> i32 { (x) => trace(x) }`<br>`main :: () => f(1);` | `check` | `1` | `E304 1:1` |
| `exposed` | `pub inc :: (x) => x + 1;`<br>`main :: () => inc(1);` | `check` | `1` | `E003 2:1` |
| `unicode` | `天气 :: () => 42;`<br>`main :: () => 天气();` | `check` | `1` | `E001 1:1` |
| `utf` | `main :: () { text := "汉🙂"; 1 + true }` | `check` | `1` | `E202 1:28` |
| `misspell` | `main :: () => Array.szie([1, 2]);` | `check` | `1` | `E200 1:15` |

## 资源、执行方式和退出码

| 样例名 | 完整源码 | 观察命令 | 状态码 | 诊断和位置或输出 |
| --- | --- | --- | ---: | --- |
| `directRead` | `main :: () => Memory.withBuffer(8, b => { _ := Memory.blockWrite8(b, 0, 42); Memory.blockRead8(b, 0) });` | `interpret` | `1` | `E504 2:1` |
| `helper` | `peek :: (b) => Memory.blockRead8(b, 0);`<br>`main :: () => Memory.withBuffer(8, b => peek(b));` | `check` | `1` | `E402 1:34` |
| `borrow` | `main :: () => Memory.withBuffer(8, b => b);` | `check` | `1` | `E402 1:41` |
| `leak` | `main :: () => Memory.withBuffer(8, b => fn() { Memory.blockRead8(b, 0) });` | `check` | `1` | `E402 1:66` |
| `badRaw` | `main :: () => Memory.region(0, 1);` | `check` | `1` | `E401 1:15` |
| `alloc` | `@noalloc`<br>`main :: () => [1, 2];` | `check` | `1` | `E601 2:15` |
| `tail` | `@tailrec`<br>`f :: i32 -> i32 { (0) => 0, (n) => 1 + f(n - 1), }`<br>`main :: () => f(1);` | `check` | `1` | `E603 2:40` |
| `direct` | `main :: () => 17;` | `interpret` | `0` | `17` |
| `proc` | `main :: () => Process.status(17);` | `interpret` | `17` | `∅` |
