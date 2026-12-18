# 维护者怎样复现 38 个小程序的行为

我把自举过程中反复遇到的写法缩小成了可以独立运行的程序。两批共执行了 39 份输入。因为 `Process.status(17)` 被两批都使用了，所以这里只保留了 38 份不同的源码。各行记录了 Windows x64 上 Eidos 1.1.0 自举编译器的实测行为。部分程序专门触发诊断。文档保留错误位置是为了复查问题，今后修正位置时也应当更新对照结果。

我们先对每一行的源码执行了 `check --offline`。只有通过后，我们才会继续执行 `interpret --offline`。表里给出了最后一次执行的命令和进程状态。诊断后的两个数字按行号和列号排列，均从 1 起算。`∅` 表示没有标准输出。表格单元格内的每次换行都对应一个 LF，文件末尾也有一个 LF。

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

## 参考编译器和自举编译器给出了哪些不同的位置

我们用同一份脚本复测了 1.1.0 的两个编译器。两者对 38 个输入都在同一阶段得到了相同的退出状态。报错的程序得到了相同的首个错误码，但是下列四个程序的首个错误位置不同。两个编译器也可能在同一个位置给出不同的文字，例如 `nested` 显示的类型变量编号就不同。

| 样例名 | 自举编译器的行与列 | 参考编译器的行与列 | 维护者需要判断的事情 |
| --- | --- | --- | --- |
| `arity` | `2:18` | `2:1` | 自举编译器已经指向了缺少参数的 `Point` 模式，参考编译器指向了函数名。模式范围能更直接地说明错误发生在哪里。 |
| `maperror` | `2:43` | `2:49` | 前者指向了 `read`，后者指向了 `?`。开发者需要同时知道产生 `Text` 的表达式和要求 `i32` 错误的外层返回类型。 |
| `option` | `2:44` | `2:50` | 两个位置也分别落在 `read` 和 `?`。这次冲突发生在 `Option` 与 `Result` 之间，需要解释谁会提供缺失时的错误值。 |
| `pure` | `1:1` | `1:5` | 两者分别指向了 `pub` 和 `f`。诊断还需要标记引入 `IO` 的 `trace(x)`。 |

这组对照只能说明差异在哪里。两个实现共同把 `exposed` 的问题标到下一条声明时，比较脚本也会判为相同。因此我们还要根据程序本身判断更有用的位置。

## 怎样在修改前后比较同一批程序

下面的脚本会从本页读取源码，并在临时目录中逐一执行。我们先按[复测说明](evidence.md)设置环境，再把代码保存为 UTF-8 编码的 Python 文件。我们在仓库根目录用 `python "$script" "$compiler"` 运行它。脚本的第一个参数是待测编译器的路径。它会比较命令、状态、首个诊断的位置或去掉首尾空白的输出。脚本不会判断诊断文字是否友好，也不会核对其他警告。涉及消息内容的差异还应当结合[诊断对照](contracts.md#哪些诊断会把开发者带到错误的位置)审查。

```python
from pathlib import Path
import re, subprocess, sys, tempfile

doc = Path("design/experience/samples.md").read_text(encoding="utf-8")
rows = [x[2:-2].split(" | ") for x in doc.splitlines() if x.startswith("| `") and x.count("|") == 6]
assert len(rows) == 38 and len({x[0] for x in rows}) == 38
exe = Path(sys.argv[1]).resolve()
mismatches = 0
with tempfile.TemporaryDirectory() as root:
    for row in rows:
        name, src, command, status, expected = (s[1:-1] for s in row)
        file = Path(root, name + ".eidos")
        file.write_text(src.replace("`<br>`", "\n") + "\n", encoding="utf-8", newline="\n")
        for stage in ["check", "interpret"]:
            p = subprocess.run([exe, stage, file, "--offline"], capture_output=True,
                               encoding="utf-8", timeout=60)
            if p.returncode or stage == command:
                break
        err = re.search(r":(\d+):(\d+) \[(E\d+)\]", p.stderr)
        msg = f"{err[3]} {err[1]}:{err[2]}" if err else (p.stdout.strip() or "∅")
        actual = (stage, str(p.returncode), msg)
        if actual != (command, status, expected):
            mismatches += 1
            print(name, actual, p.stderr)
print(len(rows), "cases,", mismatches, "differences")
sys.exit(bool(mismatches))
```

复测 `directRead` 时，我们还执行了 `run --standalone --offline --no-cache`。原生程序输出了 `Some(Some(42))`。这个结果和表中的 `E504` 出现在不同的执行方式下。至于 `alloc` 和 `tail`，两者都通过了 `infer`，后续的完整检查才分别发现了分配和递归问题。

[返回自举经验总览](../bootstrap-experience.md)
