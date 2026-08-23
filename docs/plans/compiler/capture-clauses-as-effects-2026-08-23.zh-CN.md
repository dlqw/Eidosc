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

## 4. 后续（v2 已落字段路径；ref 与 effect 行设计定稿）

### 4.1 字段路径捕获（已落地 2026-08-23 v2）

`own(p.heavy)` / `own(p.{a, b})` / `own(o.inner.val)`（深路径）/ `move(p.field)`。
脱糖：生成 `let _cap_p_heavy = <clone(ref p.heavy)> / p.field`，并以反射重写器把
闭包体内匹配的成员链（MethodCallExpr 链）改指新绑定。`move(p.field)` 即常规
字段读取 let——RC 载荷字段为保留共享，不引入新语义（实测无 E1001 部分移动）。

### 4.2 `ref(x)` 借用捕获与捕获 effect 行（已落地 2026-08-23 v3）

**为什么不能简单做**：`ref(x)` 的价值在于把闭包传给组合子（map/filter/spawn），
而这意味着闭包值逃逸出创建表达式。健全性要求类型系统知道「这个闭包持有借用」。
分析过三条捷径均不成立：

- 直接调用式闭包（IIFE）：等价于 `f(ref x)`，无增益；
- 闭包体内影子 `let x = ref x`：借用在载荷中存活，但借用检查器不追踪闭包载荷
  内的借用，外层 x 可在闭包仍存活时被移动 → 悬垂；
- 调用期急切解引用 + 语法限制不逃逸：把闭包传给组合子即逃逸，恰是核心用例。

**架构（capture-clauses-as-effects 的完整形态）**：

1. 内建 effect 标签 `borrow`（与 `ffi`/`io` 同级的封闭内建，非用户可声明）。
2. `fn ref(x) ...` 的闭包类型携带 `need borrow`：`TyFun.Effects` 加入 `borrow` 标签；
   捕获按 `Ref[T]` 参数物化（合成闭包函数首位捕获参为 `Ref[T]`，体内经隐式
   解引用读取——需要 MirBuilder 在捕获参绑定处插入 entry 解引用局部）。
3. **感染与授权走既有 effect 代数**：接受 `need borrow` 闭包的函数，其自身推断
   effect 并入 `borrow`（EffectInferer 既有定点传播即可承载）；`EffectAuthorizationChecker`
   在调用点要求 `borrow ⊆ 可用能力`。由此：把 borrow 闭包存入全局/返回/传给
   未声明 borrow 的参数，都会在类型层被拒绝（E3003）——逃逸即不可编译。
4. `main` 等入口不授予 `borrow`（借用不可越过程序边界）。
5. 借用活跃性：捕获处登记 `ActiveBorrow(x)`，以闭包局部的活跃区间为借用区间
   （需要 BorrowChecker 为「闭包载荷持有借用」增加一种 provenance；NLL 式结束
   于闭包最后使用）。

该设计使「捕获即 effect」字面成立：own/move 是纯编译期仿射事实（无标签），
ref 是运行期真实effect（borrow 标签 + OCap 授权 + 类型感染）。实现规模：
EffectTag 注册 + TypeInferer 感染 + 捕获参数化 + BorrowChecker provenance，
估计 2-3 个专注工作日。


### 4.2.1 §4.2 落地记录（2026-08-23 v3）

- **语法**：`fn ref(x) (p) => body`（`ref` 是关键字——与 ref/mref 前缀运算符同源；
  子句循环对关键字与上下文标识符分别判定）。可与 own/move 混用。
- **机制（MIR 捕获参数化，非脱糖）**：借用捕获物化为合成闭包函数的捕获参
  `Ref[T]`（名 `_refcap_x`，符号置空），创建调用实参为重新类型化的捕获位
  （place-as-reference，借用句柄入载荷，Ref 句柄 Copy——不移动原值）；
  函数体首插入 `let x = *_refcap_x` 入口解引用绑定（同符号同名 HirVal 遮蔽，
  读取发生在调用期）。局部 ref 绑定（`r := ref x`）在当前 codegen 损坏，
  故不能走影子-ref 脱糖——参数位 Ref 是完好的通道（`f(ref x)` 一直工作）。
- **类型（borrow 内建 effect）**：`InferLambda` 给 lambda 类型链各级并入
  `{borrow}`（丢弃期望行的行变量——`E = E + borrow` 不可满足；E 在调用方经
  `Bind(E, {标签+borrow})` 实例化，组合子自然感染）。
- **授权（环境能力）**：`EffectAuthorizationChecker` 在函数能力压栈处并入
  borrow（任何函数体内可创建/调用借用闭包）；义务侧经 effect 行感染传播。
- **逃逸拒绝（经行合一）**：`UnifyFun` 合一 effect 行——借用闭包进入封闭行
  位置（返回类型/闭签名参数/模块绑定）即 `{}` vs `{borrow}` 类型错误，
  无法离开创建函数。
- **已知边界（v1 未解）**：闭包载荷借用的活跃性未接入 BorrowChecker——
  借用存活期间移动被捕获值是未定义行为（实测不崩溃但无诊断；既有
  「消费即结束借用」语义与载荷借用冲突，需要新的 provenance 种类）。
  类型层逃逸拒绝已防住主要风险（闭包不越出创建函数 ⇒ 被借用值的存活域
  覆盖闭包的存活域，除了「创建函数内部提前移动」这一种形态）。
- **测试门**（六门全过）：非 Clone 类型借用（83 对拍，own 需 Clone 而 ref 不
  需要）、行多态组合子感染（10）、`Seq.map` 承接借用闭包（70）、封闭行返回
  逃逸拒绝、封闭签名参数逃逸拒绝、own+ref 混用（82）。

### 4.3 与 stdlib 的联动（已随 v3 验证）

`map/filter` 的闭包参已有 `E: effects` 行参——ref 闭包传入即自然要求
`map need borrow` 实例化，组合子无需改动签名（行多态已就位）。

## 5. 当前状态

- [x] 文章研读与 Eidos 问题确认（捕获=移动、E1001、克隆仪式、开放 effect 系统）
- [x] 提案撰写
- [x] 语法解析（上下文关键字 own/move，`fn own(a, b) ...`）
- [x] own 影子克隆脱糖（解析期块重写 + prelude 内部 clone 解析，无需 import）
- [x] 诊断（非 Clone → E2001；未出现名字静默跳过）
- [x] 测试（v1 四门 + v2 字段路径五门全过）
- [x] 字段路径捕获 `own(p.a)` / `own(p.{a, b})` / 深路径 / `move(p.field)`（v2）
- [x] `ref(x)` 借用捕获 + `borrow` 内建 effect 行（v3 落地，含六门测试；见下方落地记录）
- [ ] 闭包载荷借用的 BorrowChecker 活跃性登记（v3 已知边界，见落地记录）
