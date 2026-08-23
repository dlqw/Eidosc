# Eidos 捕获子句提案：把捕获模式当作作用域修饰语（capture clauses as effects）

状态：v1 已实现（2026-08-23）——`fn own(x) ...` 影子克隆脱糖落地；
`ref(x)` 借用捕获与捕获 effect 行留作后续（见 §4）。

来源：Yoshua Wuyts《Capture Clauses as Effects》（2025）——核心论点：闭包捕获
（move / ref / own）本质上是作用于块、闭包、函数的**作用域修饰语**，即 effect；
与其为每种捕获模式发明专门语法（或退回到克隆前置仪式），不如用统一的
effect 式记法表达捕获意图（`with move(a) + own(b, c) || ...`）。

## 1. Eidos 存在同类问题吗？——存在

文章的动机是 Rust 的克隆前置仪式（`let a = foo.a.clone(); spawn(move || ...)`)。
Eidos 今天有完全同构的现象：

- **捕获即移动**：闭包引用外层局部变量时，捕获经 `PrepareCallArgument(forceCopy:
  false)` 走普通按值实参路径（`Mir/MirBuilder.CallArguments.cs:48-87`）——Copy 类型
  隐式 `MirCopy`，**其余一律 `MirMove`**。捕获后再用原值即 E1001。
- **无捕获控制**：捕获模式完全由类型的 Copy 性决定，用户无法表达「捕获克隆」
  （own）或「捕获借用」（ref）。
- **克隆仪式真实存在**：`std/functions.eidos:38-69`（`and_pred`/`or_pred`/`juxt`/
  `converge`）、`std/predicate.eidos:25-39`（`both`/`either`）都是
  `cloned := TraitInvoke.clone_value(ref value);` 前置克隆喂给第二个按值消费者。
  对闭包捕获非 Copy 值而言，同样的仪式是唯一解法。
- **effect 系统是开放的**：`need E` 子句、用户 effect 声明（`X :: effect;`）、
  `E: effects` 行多态、`EffectInferer` 定点传播、OCap 式调用点检查
  （`EffectAuthorizationChecker`，E3003）。架构上「捕获即修饰语」的观点可以直接
  落座：捕获子句就是闭包这个作用域上的声明式修饰，与 `need` 平级。

## 2. 设计

### 2.1 语法（v1）

捕获子句挂在 `fn` 形 lambda 上（模式 lambda `x => ...` 形态下与调用语法有歧义，v1 不支持）：

```eidos
fn own(a, b) (x) => body        -- 捕获 a、b 的自有克隆；外层继续持有原值
fn move(p) => body              -- 显式声明默认的移动捕获（自文档化）
fn own(a) move(b) (x, y) => body -- 混合模式（对应文章的 + 组合）
```

文法：`fn` 后零或多个 `own(标识符表)` / `move(标识符表)`，随后是现有参数文法。
`own`/`move` 为上下文关键字（仅在该位置按子句解析，不保留）。

### 2.2 语义

- `own(x)`：**影子克隆脱糖**——在闭包外层作用域生成
  `let x := TraitInvoke.clone_value(ref x);` 影子绑定，闭包体按名字捕获影子，
  原值所有权留在调用方。要求 `x: Traits.Clone`（无实例 → 常规 trait 解析诊断）。
  对 Copy 类型合法（退化为现有隐式拷贝，语义统一）。
- `move(x)`：与现状默认行为一致（显式声明，无代码差异）。
- **未列出的自由变量不变**：Copy→拷贝、非 Copy→移动。v1 保持渐进增强，
  不要求穷举。
- 对应文章的 `ref(x)`（借用捕获）**v1 不做**：闭包可逃逸（存储/返回/转 Cfn 回调），
  借用捕获需要闭包值生命周期 ≤ 借用区域的逃逸分析，属借用检查器的深扩展，
  留作后续（见 §4）。

### 2.3 「即 effect」的对应关系

| 文章概念 | Eidos 对应 |
| --- | --- |
| `move(a)` 捕获 effect | 移动捕获（今日默认；显式化） |
| `own(a)`（`&T→T`，ref 的逆） | `Traits.Clone` 语义（Eidos 的 ToOwned） |
| `ref(a)` 借用捕获 | 借用区域 effect（需逃逸分析，v2） |
| `with move(a) + own(b)` 组合 | `own(a) move(b)` 子句序列 |
| effect 推断/传播 | `EffectInferer` 定点（own/move 无新增 effect 标签，纯编译期） |

own/move 不引入新 effect 标签：克隆是纯函数语义，捕获义务完全在编译期由
所有权检查消化。这正是「最优雅模式」的判定依据——**零运行时语义、零类型系统
扩展、零新关键字保留**，只是把既有 Clone trait 与移动语义用声明式修饰语接通。

### 2.4 实现路线（v1，已落地 2026-08-23）

1. 解析：`ParseLambda`（`Parsing/Handwritten/ExprParser.cs`）在 `fn` 后解析捕获子句
   （`own(...)` / `move(...)`，上下文关键字：仅当标识符后紧跟 `(` 时按子句解析；
   因此 `fn(own) => ...` 参数名与 `fn own => ...` 单模式 lambda 不受影响，
   唯一冲突形态是名为 own/move 的构造子模式 lambda `fn own(b) => ...`——
   极罕见，可写 `(own(b)) => ...` 规避）。
2. 脱糖（解析期，纯语法糖）：`fn own(a, b) (x) => body` →
   块表达式 `{ let a = <clone(ref a)>; let b = <clone(ref b)>; fn (x) => body }`。
   - 影子绑定：let 初始化器解析外层 a（Ref 句柄 Copy，仅借用一瞬），闭包体
     按名字捕获影子（载荷自有克隆，创建期物化），外层所有权不动摇——与用户
     手写的克隆前置仪式逐位等价，经全部既有管线（命名/类型/特化/借用检查）。
   - 克隆调用是合成的 prelude 内部路径（`PathExpr.IsPreludeInternalPath`，
     `TraitInvoke.clone_value`），命名器经 prelude 注册表解析并附加
     SyntaxIdentity（与 derive 生成的内部调用同一通道），**无需用户 import**，
     也不向用户开放内部模块访问。
   - 仅对自由出现于闭包体的名字生成克隆（`FreeVariableAnalyzer` 判定，
     正确处理内部遮蔽）；未出现者无副作用。
   - `move(x)` 无代码差异（显式自文档）。
3. 诊断：非 Clone 类型 → 合成调用的常规 trait 约束诊断（E2001，已验证）。
4. 测试：`LlvmPipelineIntegrationTests.CaptureClauses.cs` 四门——own 克隆 +
   外层可用（113 对拍）、默认移动对照（E1001）、own+move 混合 + 未出现名字、
   非 Clone 诊断。

## 3. 为什么这是「最优雅模式」

- **对称**：`own` 是 `ref` 的逆（文章核心洞见），Eidos 里恰是
  `Clone :: Ref[Self] -> Self`——语言已有全部语义件，缺的只是修饰语。
- **零隐式**：不违反「Clone is never a fallback」——own 是显式请求，编译器只做
  用户本可手写的影子克隆，且把它变成一等语法而非散落的仪式。
- **可演进**：子句位置为 `ref(x)`/捕获 effect 行（闭包类型携带 `need own(T)`）
  预留；未来借用捕获只需增加一个子句模式 + 借用检查扩展，不动本设计的任何部分。
- **对 stdlib 立即受益**：`and_pred`/`both` 等可以改写为
  `fn own(value) v => ...` 形态（消除前置克隆变量）。

## 4. 后续（不在 v1）

- `ref(x)` 借用捕获：非逃逸闭包（已有栈提升判定 `MirToLlvmConverter.CallLowering.cs:104`）
  携带借用区域；逃逸闭包诊断拒绝。
- 捕获义务进闭包类型 effect 行（`(A -> B) need own(T)`），让高阶组合子按需传播。
- 字段路径捕获 `own(foo.{a, b})`（文章的批量访问）。

## 5. 当前状态

- [x] 文章研读与 Eidos 问题确认（捕获=移动、E1001、克隆仪式、开放 effect 系统）
- [x] 提案撰写
- [x] 语法解析（上下文关键字 own/move，`fn own(a, b) ...`）
- [x] own 影子克隆脱糖（解析期块重写 + prelude 内部 clone 解析，无需 import）
- [x] 诊断（非 Clone → E2001；未出现名字静默跳过）
- [x] 测试（CaptureClauses 四门全过：own 克隆/默认移动对照/混合/非 Clone）
- [ ] `ref(x)` 借用捕获（需闭包逃逸分析 + 借用检查扩展）
- [ ] 捕获义务进闭包类型 effect 行
- [ ] 字段路径捕获 `own(foo.{a, b})`
