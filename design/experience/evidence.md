# 自举经验的证据与复测方法

我们以 [1.1.0 的发布源码](https://github.com/dlqw/Eidosc/tree/eidosc-v1.1.0)为准，核对了提交 `4b3a413ba7eca19516a9b4fbcf63e48143f5cf1f` 下的编译器、运行时与标准库。我们另外整理了[早期故障](incidents.md)。早期构建的输出只用于解释改进过程。

## 怎样选择复测的输入

| 我们需要验证的判断 | 可以从哪里开始 | 这项证据有什么限制 |
| --- | --- | --- |
| 某种写法能否工作 | [38 个小程序](samples.md)保留了完整输入、命令、退出状态、诊断位置和输出。 | 短程序可以隔离一种写法。它无法替代跨包可见性、增量编辑和多模块特化的测试。 |
| 现有代码有多少处可能受到影响 | 我们分别统计了[编译器](../../compiler/src)、[原生运行时](../../runtime/native)和[标准库](../../stdlib)的语法树。 | 统计没有使用类型解析结果，不能证明某个调用会成为性能瓶颈。 |
| 最容易感到等待的是哪条命令 | 我们用未修改的源码重复启动了独立编译器。 | 这次计时只反映了一台机器的情况，没有测出增量编辑、峰值内存或耗时分布的长尾。 |
| 程序的行为能否跨平台保持一致 | [原始验收记录](../bootstrap.md#修正后的验收结果)保留了目标、工具版本、两代产物的摘要和结果。 | 原始完整验收发生在升版前。1.1.0 工具包的复测范围见[经验总览](../bootstrap-experience.md#怎样理解这份记录的证据)。 |

我们在 Windows x64 的仓库根目录运行了下面的命令。使用者需要先将 `$sdk` 设为已解包的 Windows 1.1.0 工具包的绝对路径，并且保留 LLVM、LLD 和系统导入库的搜索路径。因为本次需要检查工作区里的源码，所以我们显式指定了源码根目录。原生运行时取自同版本的工具包。

```powershell
$compiler = Join-Path $sdk 'bin/eidosc.exe'
$env:EIDOS_SYSROOT = (Get-Location).Path
$env:EIDOS_RUNTIME_ROOT = $sdk
& $compiler --version
& $compiler check examples/readings.eidos --offline
& $compiler check compiler --locked --offline
```

自举版本会打印 `eidosc 1.1.0 (Eidos bootstrap)`。我们比较错误信息时还使用了同一版本的参考编译器，它会打印 `eidosc 1.1.0`。下面的每个 Python 代码块都可以单独保存到工作区以外的空目录。我们将 `$script` 设为相应文件的绝对路径，再在仓库根目录执行 `python "$script" "$compiler"`。这些脚本使用了 Python 3.11 及以上版本的标准库。

## 怎样统计自举源码

我们递归读取了三个目录里的全部 `.eidos` 文件。每个路径只读一次。这里的行数包括空行和注释。统计没有包含 Rust 参考实现、LLVM 模板、汇编、生成的二进制表、示例或测试。三个目录合计有 267 个文件和 50,503 行。

| 目录 | 文件数 | 行数 | 清单怎样组织了这些文件 |
| --- | ---: | ---: | --- |
| `compiler/src` | 200 | 39,054 | [编译器清单](../../compiler/Eidos.toml)列出了 199 个模块，另外还指定了入口。 |
| `runtime/native` | 38 | 6,385 | [Windows](../../runtime/native/win64/Eidos.toml) 列出了 33 个模块，[Linux x86_64](../../runtime/native/linux-x64/Eidos.toml) 和 [Linux AArch64](../../runtime/native/linux-arm64/Eidos.toml) 各列出了 34 个模块。三者各有三项资源，并且共用 32 个模块文件。 |
| `stdlib` | 29 | 5,064 | 我们直接统计了标准库目录中的源码。预声明和运行时实现位于其他目录。 |

下表每个单元格的左边是出现的总次数，右边是至少出现一次的文件数。例如编译器里的 `skip4` 表示 58 个文件中有 189 个模式直接忽略了至少四个字段。它只衡量了省略位置的数量。它不能说明每个模式都应该被重写。

| 统计项 | 编译器 | 运行时 | 标准库 |
| --- | ---: | ---: | ---: |
| `Function` | 2423 / 200 | 516 / 38 | 714 / 28 |
| `Union` | 241 / 110 | 6 / 6 | 6 / 1 |
| `Opaque` | 3 / 3 | 0 / 0 | 0 / 0 |
| `Variant` | 474 / 110 | 6 / 6 | 13 / 1 |
| `wide` | 46 / 31 | 2 / 2 | 0 / 0 |
| `Field` | 903 / 109 | 24 / 6 | 21 / 1 |
| `named` | 18 / 3 | 0 / 0 | 0 / 0 |
| `Constructor` | 4064 / 189 | 124 / 17 | 838 / 26 |
| `skip4` | 189 / 58 | 0 / 0 | 9 / 4 |
| `Bind` | 23173 / 198 | 3783 / 38 | 4015 / 28 |
| `Let` | 4697 / 195 | 924 / 33 | 397 / 26 |
| `discard` | 272 / 74 | 450 / 30 | 32 / 8 |
| `Try` | 1838 / 162 | 98 / 8 | 106 / 19 |
| `default` | 442 / 141 | 12 / 6 | 40 / 11 |
| `match` | 1804 / 196 | 468 / 31 | 251 / 24 |
| `Guard` | 1195 / 180 | 264 / 29 | 270 / 22 |
| `Lambda` | 2438 / 197 | 469 / 31 | 336 / 25 |
| `TuplePattern` | 1257 / 175 | 98 / 26 | 231 / 21 |
| `MacroCall` | 0 / 0 | 0 / 0 | 2 / 1 |
| `TypedCall` | 0 / 0 | 0 / 0 | 0 / 0 |
| `Unsafe` | 0 / 0 | 130 / 16 | 11 / 1 |
| `Foreign` | 0 / 0 | 94 / 15 | 0 / 0 |
| `@tailrec` | 133 / 68 | 148 / 28 | 89 / 17 |
| `@noalloc` | 0 / 0 | 22 / 8 | 1 / 1 |
| `@export` | 0 / 0 | 64 / 23 | 0 / 0 |
| `@platform` | 0 / 0 | 23 / 6 | 0 / 0 |
| `effect.IO` | 193 / 43 | 383 / 35 | 112 / 6 |
| `effect.FFI` | 0 / 0 | 331 / 27 | 3 / 1 |
| `call.Array.get` | 358 / 129 | 0 / 0 | 58 / 11 |
| `call.Array.size` | 359 / 115 | 0 / 0 | 103 / 11 |
| `call.Array.append` | 325 / 118 | 0 / 0 | 106 / 13 |
| `call.Array.replace` | 8 / 7 | 0 / 0 | 3 / 2 |
| `call.Dict.get` | 213 / 78 | 0 / 0 | 5 / 3 |
| `call.Dict.insert` | 172 / 69 | 0 / 0 | 5 / 3 |
| `call.Result.mapError` | 210 / 72 | 0 / 0 | 6 / 1 |
| `call.Text.concat` | 844 / 151 | 0 / 0 | 16 / 6 |
| `call.Text.slice` | 66 / 39 | 0 / 0 | 17 / 5 |
| `call.Text.bytes` | 58 / 36 | 0 / 0 | 20 / 8 |
| `call.Int.wrapCast` | 79 / 24 | 172 / 32 | 52 / 13 |
| `call.fold` | 393 / 120 | 0 / 0 | 21 / 10 |
| `call.map` | 290 / 102 | 0 / 0 | 5 / 5 |
| `call.show` | 383 / 106 | 0 / 0 | 5 / 3 |

| 统计项 | 我们怎样解释这个数 |
| --- | --- |
| `Function`、`Variant`、`Field` | 我们统计了解析阶段的声明节点。`wide` 表示至少有五个直接子节点的变体，`named` 表示带名字的字段。一个类型可以贡献多个变体。 |
| `Constructor`、`skip4`、`discard` | `Constructor` 统计的是构造器模式。`skip4` 只看当前层的 `_` 绑定。`discard` 只统计左侧直接绑定到 `_` 的 `Let`，其中也包括有意忽略的空结果。 |
| `Try`、`default`、`match` | `Try` 对应 `?`。`default` 对应 `orelse`。`match` 只统计源码起点写着 `match` 的 `Lambda`，所以不能把这两行相加。 |
| `MacroCall`、`TypedCall` 和 `@` 标注 | 我们统计了解析后的调用和标注。派生写法和展开后的节点另有表示，零次不能证明项目没有使用宏的能力。 |
| `effect.IO`、`effect.FFI` | 每次明确写在效果列表中的名字都会计入。推断出的效果没有被计入。 |
| `call.` 开头的各行 | 只有调用的第一个子节点是相应拼写的变量时才计入。因此局部同名函数可能被计入，别名和通过参数传递的间接调用可能被漏掉。 |

我们还单独统计了[四个大型类型](language.md#二具名字段访问器和局部更新)。脚本先按限定名匹配，再在同名模块文件中接受没有限定名的写法。输出的五列依次给出了字段数、模式数、仅有一个位置没有直接写 `_` 的模式数、直接构造调用数和涉及的文件数。这个规则只适用于表中的四个类型。它无法识别别名，也不会统计通过函数值间接构造的情况。

下面的脚本使用了 `parse` 输出里的字节偏移。因为 Unicode 字符可能占用多个字节，所以脚本直接对源文件的字节取位置。它还会检查节点之间有没有未识别的文字。如果将来更改了语法树的输出格式，维护者应先复核解析规则。

```python
from collections import Counter
from pathlib import Path
import re, subprocess, sys
import tomllib

targets = ['Typing.Scope', 'Ir.Body', 'Llvm.Frame', 'Project.Loaded']

node = re.compile(r'\((\w+) (\d+) (\d+) "((?:\\.|[^"\\])*)"|\)')
def count(path):
    src = path.read_bytes()
    output = subprocess.check_output([sys.argv[1], 'parse', path]).decode()
    data = Counter(files=1, lines=len(src.splitlines()))
    stack = []
    pos = 0
    for m in node.finditer(output):
        assert not output[pos:m.start()].strip(), path
        pos = m.end()
        if m[1]:
            stack.append((m[1], int(m[2]), m[4], []))
            continue
        kind, start, value, kids = stack.pop()
        if stack:
            stack[-1][3].append((kind, value))
        data[kind] += 1
        if kind in ('Constructor', 'Call', 'Variant'):
            if kind != 'Call' or kids[0][0] == 'Variable':
                name = kids[0][1] if kind == 'Call' else value
                for key in targets:
                    module, local = key.split('.')
                    if name == key or (name == local and path.stem == module.lower()):
                        data[key, kind] += len(kids) if kind == 'Variant' else 1
                        if kind == 'Constructor' and kids.count(('Bind', '_')) == len(kids) - 1:
                            data[key, 'one'] += 1
        if kind == 'Field' and value:
            data['named'] += 1
        if kind == 'Variant' and len(kids) >= 5:
            data['wide'] += 1
        if kind == 'Constructor' and kids.count(('Bind', '_')) >= 4:
            data['skip4'] += 1
        if kind == 'Let' and kids[0] == ('Bind', '_'):
            data['discard'] += 1
        if kind == 'Lambda' and src.startswith(b'match', start):
            data['match'] += 1
        if kind == 'Infix' and value == 'orelse':
            data['default'] += 1
        if kind == 'Call' and kids[0][0] == 'Variable':
            data['call.' + kids[0][1]] += 1
        if kind == 'Attribute':
            data['@' + value] += 1
        if kind == 'Effects':
            data.update('effect.' + v for k,v in kids if k == 'Name')
    assert not stack and not output[pos:].strip() and data['FileUnit'] == 1
    return data

for folder in ('compiler/src', 'runtime/native', 'stdlib'):
    per_file = [count(p) for p in sorted(Path(folder).rglob('*.eidos'))]
    total = sum(per_file, Counter())
    print(folder)
    keys = 'files lines Function Union Opaque Variant wide Field named Constructor skip4 Bind Let discard Try default match Guard Lambda TuplePattern MacroCall TypedCall Unsafe Foreign @tailrec @noalloc @export @platform effect.IO effect.FFI'
    calls = 'Array.get Array.size Array.append Array.replace Dict.get Dict.insert Result.mapError Text.concat Text.slice Text.bytes Int.wrapCast fold map show'
    for k in keys.split() + ['call.'+k for k in calls.split()]:
        print(k, total[k], sum(c[k] > 0 for c in per_file))
    if folder == 'compiler/src':
        for key in targets:
            affected = sum(bool(c[key, 'Constructor'] or c[key, 'Call']) for c in per_file)
            print(key, total[key, 'Variant'], total[key, 'Constructor'],
                  total[key, 'one'], total[key, 'Call'], affected)
sets = []
for p in ['compiler', 'runtime/native/win64', 'runtime/native/linux-x64', 'runtime/native/linux-arm64']:
    t = tomllib.loads((Path(p)/'Eidos.toml').read_text(encoding='utf-8'))
    print(p, len(t['modules']), len(t.get('resources', {})))
    if p != 'compiler':
        sets.append({(Path(p) / v).resolve() for v in t['modules'].values()})
print("shared runtime modules", len(set.intersection(*sets)))
```

## 怎样复测命令行的响应时间

我在配有 Intel Core i7-12700H 和 16 GB 内存的 Windows 11 IoT 企业版 LTSC 主机上使用了 LLVM 22.1.5。每次测量都从创建子进程前开始，直到它退出并且父进程读完输出。下面的单位都是毫秒。我们没有清空操作系统文件缓存，所以首次运行也可能读到了已缓存的文件。

| 测量批次与输入 | 第一次 | 第二次 | 第三次 | 第四次 | 后三次的中位数 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 第一批的 `--version` | 10.5 | 9.6 | 9.5 | 9.4 | 9.5 |
| 第一批对读数示例执行 `tokens` | 17.0 | 16.7 | 17.4 | 16.5 | 16.7 |
| 第一批对读数示例执行 `check` | 1,831.1 | 1,859.7 | 1,835.2 | 1,829.0 | 1,835.2 |
| 第一批对编译器项目执行 `check` | 10,141.2 | 10,077.8 | 10,197.0 | 9,999.7 | 10,077.8 |
| 第一批对读数示例执行 `build` | 2,058.6 | 1,934.1 | 1,944.4 | 1,933.0 | 1,934.1 |
| 第二批对单行程序执行 `check` | 738.7 | 720.9 | 715.7 | 712.0 | 715.7 |
| 第二批对读数示例执行 `resolve` | 89.3 | 89.3 | 90.1 | 88.4 | 89.3 |
| 第二批对读数示例执行 `infer` | 1,288.3 | 1,283.9 | 1,296.5 | 1,303.0 | 1,296.5 |
| 第二批对读数示例执行 `check` | 1,832.1 | 1,828.5 | 1,831.5 | 1,815.1 | 1,828.5 |

第一批丢弃了标准输出，第二批读取了标准输出。两批都收集了标准错误。第一批的四次构建共用了一个起初不存在的缓存目录，并且写入同一个输出文件。我们把当时分开执行的两批测量合在了下面的脚本中。它会在脚本所在的目录生成示例程序、可执行文件和缓存。每轮对照实验都应使用新的空目录。

```python
import time, subprocess, sys
from pathlib import Path
exe=Path(sys.argv[1]).resolve()
out=Path(__file__).resolve().parent
first = [['--version'], ['tokens','examples/readings.eidos'], ['check','examples/readings.eidos','--offline'], ['check','compiler','--locked','--offline'], ['build','examples/readings.eidos','--offline','--standalone','--cache-dir',str(out/'cache'),'-o',str(out/'readings.exe')]]
tiny = out / 'direct.eidos'
tiny.write_text("main :: () => 17;\n", encoding="utf-8", newline="\n")
second = [['check', str(tiny), '--offline']]
second += [[cmd, 'examples/readings.eidos', '--offline'] for cmd in ['resolve', 'infer', 'check']]
for i_group, args in enumerate(first + second):
    stdout = subprocess.DEVNULL if i_group < len(first) else subprocess.PIPE
    times=[]
    for i in range(4):
        begin=time.perf_counter()
        subprocess.run([exe,*args],stdout=stdout,stderr=subprocess.PIPE,check=True)
        times.append(round((time.perf_counter()-begin)*1000,1))
    print(args[:2],times,flush=True)
```

如果接下来要决定是否引入增量检查，我们会先保存无改动的时间，再分别修改私有函数体、公开签名、宏定义和资源。每次修改都需要与从空目录开始的构建比较诊断、签名和产物。因为本轮样本少，并且没有编辑源文件，所以我们尚未给增量检查设定数值目标。

[返回自举经验总览](../bootstrap-experience.md)
