# Macros and compile-time evaluation

Eidos checks and runs pure macro functions in a separate compile-time environment. Set up the [standalone compiler](compiler.md#run-a-source-file) and try the [syntax example](../../examples/syntax.eidos) from the repository root. Use `expand` to inspect what the compiler generates, then compare interpreted and native execution.

```powershell
& $compiler expand examples/syntax.eidos
& $compiler interpret examples/syntax.eidos
& $compiler run examples/syntax.eidos --standalone
```

Both runs print these two lines.

```console
7
((7, 7), Some(8))
```

## Calling ordinary functions

In the [staged example](../../examples/staged.eidos), one function runs at two different stages.

```powershell
& $compiler expand examples/staged.eidos
& $compiler interpret examples/staged.eidos
& $compiler run examples/staged.eidos --standalone
```

The compiler checks `addOne` and `adjust`, expands `@adjust(scale(20))` into `scale(20) + 1` in `fixed` and checks `scale`. Expanding `@fixed(trace(1))` computes an offset of 41. At runtime the program logs `1` once, then prints `(42, 6)`. The second value comes from `scale(3)`.

A pure helper can run in a macro and in ordinary code. For a closed expression such as `@eval(6 * 7)`, the compiler evaluates the expression and embeds its value directly. Calls that need runtime input or effects cannot run inside `@eval`.

Ordinary helpers may be mutually recursive. If checking macro `m` requires `helper` and checking `helper` requires expansion of `@m`, the [scheduler](../../compiler/src/schedule.eidos) reports `E502`.

## Protocol dispatch at compile time

The [self-hosted evaluator](../../compiler/src/machine.eidos) runs checked intermediate code. Macros, `@eval` and interpreted programs share argument passing and dispatch semantics. The compiler restricts effects and computational cost during expansion.

The [dependency analysis](../../compiler/src/execution.eidos) follows references from prepared macro functions and their helpers to the library bodies needed at this stage. Generic and dynamic calls can choose an implementation during evaluation, so the compiler retains every implementation of a referenced protocol. A pending typed macro can introduce new calls during inference. In that case the compiler includes the complete set of bodies for that stage.

Within a single compilation, later layers share the type and instance environment and reuse verified functions and lifted closures. The [scheduler](../../compiler/src/schedule.eidos) can also pass verified standard library functions to the local macro stage. It rechecks them if library resolution changes, the project overrides arithmetic, or the project declares protocols or instances. The [constant evaluator](../../compiler/src/constants.eidos) lowers the combined dependencies of all `@eval` sites once. The full program check still validates runtime functions outside that set.

Run these commands at the repository root. The [bootstrap test](../../tests/support/macros.eidos) re-expands the standard macros and compares syntax trees, signatures and IR with a fresh compilation.

```powershell
& $compiler check examples/readings.eidos --offline --timings
python -B scripts/bootstrap/test_maintenance.py $compiler -v Maintenance.test_standard_macro_bootstrap Maintenance.test_execution_dependencies
```

The `expand library=` line breaks down `check expand` in nanoseconds. It includes standard macro preparation, project macro preparation and reflection, and expansion of syntax macros and derived declarations. The `bodies` count includes lifted closures. The `inherited` count includes each verified function passed to the local stage once, together with its closures. It is zero when no local stage is needed or the compiler must recheck the library. Sum only the `check` lines for the total. Typed calls during program inference and constant evaluation contribute to `solve`.

### Historical protocol analysis in the Rust compiler

The [protocol tests](../../tests/macros.rs) define `Measure` for integers and booleans. A generic call to `measure(41)` selects the integer implementation. The boolean method can still depend on the macro. The [analyzer](../../src/expand/dependencies/methods.rs) tracks dependencies by method and type, so only a cycle through a required method blocks expansion.

For dynamic dispatch the [receiver analysis](../../src/expand/dependencies/methods/flow.rs) traces `@pack` through local bindings, constructor fields and tuples. It distinguishes individual calls to a generic wrapper.

```text
wrap :: (x) => @pack(Metric, x);
apply :: (f, x) => f(x);
answer :: macro Syntax(Expr) -> Syntax(Expr) {
    (_) => Syntax.integer(apply(first, wrap(40)) + apply(second, wrap(true)))
}
```

The [callback analysis](../../src/expand/dependencies/methods/flow/callbacks.rs) associates the two calls through `apply` with `first` and `second` respectively. It tracks positions in array literals and considers callbacks in maps, filters and folds. After a filter, every surviving element may move. Unknown indices, indirect calls and unbounded recursive shapes can add conservative dependencies.

## Names in reflection

In the [reflection example](../../examples/reflection.eidos) a user constructor named `Constructor` belongs to `Reading`. A macro can still match `Reflection.Constructor`. Derivers retain their own references to reflection types.

```powershell
& $compiler run examples/reflection.eidos --standalone
```

The result is `(Constructor(42), 7, Raw(Expr(5)), Declaration)`. Reflection constructs `Constructor(41)` at compile time. The derived `map` increments its payload at runtime.

## Evaluate an expression once

```text
duplicate :: macro Syntax(Expr) -> Syntax(Expr) {
    (x) if (Syntax.isLiteral(x)) => quote { ($x, $x) },
    (x) => quote { saved := $x; (saved, saved) },
}
```

An expression macro receives unevaluated syntax. For a literal, `duplicate` emits two copies. For a call such as `trace(saved)`, it binds the result once and uses the binding twice.

[Hygienic expansion](../../src/expand/hygiene.rs) keeps the generated `saved` distinct from a caller's variable with the same spelling.

## Local syntax

The [parser](../../src/parse/tokens.rs) balances delimiters and preserves source positions inside `@name{...}`. A macro taking `Syntax(Tokens)` must produce `Syntax(Expr)`.

| Operation | Behavior |
| --- | --- |
| `Syntax.split(input, separator)` | Split at the first outermost separator and return `Some((left, right))` or `None`. |
| `Syntax.isEmpty(input)` | Test whether any tokens remain. |
| `Syntax.parse(input)` | Parse the tokens as an expression. |
| `Syntax.error(input, message)` | Report a diagnostic at the input. |
| `Syntax.isLiteral(x)` and `Syntax.isIdentifier(x)` | Inspect the syntax category. |
| `Syntax.apply(f, x)` | Construct a function application. |
| `Syntax.lambda(name, body)` | Construct a function with the given binding and body. |
| `Syntax.parsePattern(input)` | In 1.6.0, parse the complete token tree as `Syntax(Pattern)` and reject trailing tokens. |
| `Syntax.bindPattern(pattern, body)` | Construct a single-argument lambda whose parameter binds the names of the pattern in its body. |

The example's `@pair` ignores separators inside `@do`. The [sequential binding macro](../../stdlib/syntax.eidos) then constructs `bind` calls from the last line backward. The selected protocol implementation determines whether later computations run.

The [1.6.0 standard macros](../../stdlib/syntax.eidos) accept patterns on the left of both `<-` and `:=`. In `@do`, `<-` binds a successful result. In `@collect` it visits each element. In either macro, `:=` evaluates an ordinary expression once each time execution reaches that clause. The binding is visible in subsequent clauses.

```eidos
main :: () {
    points := Queue.fromArray([(2, 3), (4, 5)]);
    sums := @collect{ (x, y) <- points; total := x + y; if total > 5; total };
    bonus := @do{ pair <- Some((2, 3)); (a, b) := pair; Some(a + b) };
    (sums, bonus)
}
```

This returns `([9], Some(5))`. The [Bind protocol](../../src/prelude.eidos) propagates the callback's effects. A failed step returning `None` or `Err` skips all later clauses, including their effects. Use an explicit `match` for patterns that can fail.

In the [player example](../../examples/pattern_bindings.eidos), a misspelled `p.nmae` highlights `nmae`. Using the integer `p.score` directly as a condition highlights the expression and reports the expected boolean type. Both diagnostics retain the expansion location.

Patterns must match every input. A refutable binding such as `Some(x) <- xs` triggers `E102`. Use `match` to decide what happens on failure. Template bindings scope over their bodies, and spliced arguments keep the caller's bindings.

## Pipelines and comprehensions

Inspect the expansion of the [comprehension example](../../examples/comprehensions.eidos).

```powershell
& $compiler expand examples/comprehensions.eidos
& $compiler run examples/comprehensions.eidos --standalone
```

The first two lines come from `trace`. The last line is the result.

```console
1
2
[(2, 1), (3, 1), (3, 2)]
```

| Form | Evaluation |
| --- | --- |
| `@pipe{ trace(1) \| offset(trace(saved)) }` | Save the first result, evaluate the next function, then pass the saved value to it. Each stage consumes the previous result. |
| `@collect{ x <- xs; y <- range(0, x); if y > 0; (x, y) }` | [`Collections.foldLeft`](../../stdlib/collections.eidos) visits arrays, lists, queues, ordered sets or hash sets. The macro appends matching results to an array. Hash sets have no guaranteed sort order. |
| `@when(len(pairs) > 0, pairs, trace([]))` | Evaluate the condition once and run the selected branch. Here the array is nonempty, so the trace never runs. |

The [native backend](../../src/llvm/update.rs) copies a shared array on append and reuses a unique buffer, growing it when necessary.

`fold` and `filter` run callbacks in index order. Their effects occur when the array argument arrives. A comprehension generates ordinary functions. Within one of those functions, `?` returns from the innermost function. Use `expand` to inspect the boundaries.

## Derive protocol instances

Run the [declaration macro example](../../examples/derive.eidos).

```powershell
& $compiler expand examples/derive.eidos
& $compiler run examples/derive.eidos --standalone
```

The result shows the generated label and mapped packet.

```console
("Packet(Text, i32)", Packet("data", 42))
```

The [reflection interface](../../stdlib/reflection.eidos) supplies the qualified type name, parameter names and kinds, constructors and fields. The macro returns an `Implementation` with the protocol, prerequisites and syntax trees for its methods. The [compiler](../../src/expand/declaration.rs) uses the protocol's kind to select the target and checks the generated methods like handwritten code.

`autoLabel` generates `label` for the complete `Packet(a, b)` type. `Functor` expects a constructor with one parameter left, so the compiler registers `Packet(a)`. Its map transforms only the second field.

In the [function field example](../../examples/derived_functions.eidos), the function in `Query(f, a)` returns `f(a)`. The derived function calls the original and maps its result. Creating `scaled` performs no IO. The program prints `7` before querying indices `1`, `9` and `0`.

In `Visit(a)`, the field `(a -> i32) -> i32` reverses variance twice. Given `g` from `a` to `b` and a consumer `k` of `b`, the deriver passes `x => k(g(x))` to the original field. A field of type `a -> i32` would need the reverse transformation. The deriver reports `E501` there.

| Operation | Result |
| --- | --- |
| `Syntax.reflect(name)` | Inspect a named declaration. |
| `Syntax.variants(site, ty)` | Obtain variant and field information for a type. |
| `Syntax.fresh()` | Allocate a distinct name. |
| `Syntax.call(f, args)` and `Syntax.tuple(args)` | Construct a call or tuple from expressions. |
| `Syntax.cases(arms)` | Construct a match from branches. |
| `Syntax.failField(site, message)` | Report a diagnostic on a field. |

Outside the defining module, an opaque type exposes its name and kind only. Reflection cannot reveal hidden constructors.

## Updating records

Use `with` to update named fields of a single-constructor type. It requires no derivations. The [record update tests](../../tests/fixtures/record_updates.eidos) cover generic fields, chaining and early returns. This example returns `(11, 42, 21, 7, 9)`.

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

The [compiler](../../compiler/src/record_update.eidos) evaluates the original record once, then evaluates each replacement once in source order. An early return from `?` skips later replacements. One constructor call assembles the fields in declaration order. The input and all untouched fields retain their values.

For a reusable pure function, [derive](../../stdlib/derive.eidos) `Updates`. Each function takes the original record followed by the replacement. Unnamed fields get names such as `withField0`. Only the declaring module can update an opaque representation or call its derived update functions.

Empty or duplicate assignments produce `E001`. An unknown field or multiple constructors produce `E101`. The result must retain the input type (`E202`). Access violations produce `E401`. Deriving `Updates` on a type with multiple constructors produces `E501`.

## Accessors and JSON

The [serialization example](../../examples/serialization.eidos) includes a record and a recursive tree. Named fields retain their declaration order. The compiler rejects duplicate names within one constructor.

```eidos
@derive(Accessors, Serialize)
Packet :: union(a) { Packet(label: Text, payload: a) }

main :: () {
    p := Packet("reading", [41, 42]);
    (Packet.label(p), Packet.payload(p), serialize(p))
}
```

[Accessors](../../stdlib/derive.eidos) generates functions for a single-constructor type. Unnamed fields receive names such as `field0` and `field1`. Public records with visible representations expose their accessors. An `opaque union` keeps its accessors private to the module. Multiple constructors produce `E501`.

The serialization deriver generates one branch per constructor and calls `serialize` on each field. The third value above contains this JSON.

```json
{"Packet":{"label":"reading","payload":[41,42]}}
```

| Field | JSON representation |
| --- | --- |
| Record or recursive union | The outer key is the qualified constructor name. The inner object lists fields in order and is empty for a nullary constructor. |
| Integer, float or boolean | A number or boolean. Non-finite floats become `null`. |
| Text | A quoted, escaped string. |
| Array or list | A JSON array in element order. |
| Option or result | `None` becomes `null`. `Some(x)` encodes `x` directly. Results use `Ok` or `Err` as the key. |

Other field types need a `Serialize` instance.

The [decoding example](../../examples/json_decode.eidos) derives both `Serialize` and `Deserialize`. Generated decoders construct fields in declaration order and reject unknown fields. Only value parameters used by included fields need the corresponding protocol bounds.

### Evolving a JSON record

In 1.6.0, `@derive(Json)` requests both instances. An existing derivation named `Json` in scope takes precedence. The [scoreboard example](../../examples/scoreboard.eidos) reads `{"Player":{"name":"Lin"}}` and can immediately write it back as `{"Player":{"display_name":"Lin","score":0}}`.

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

| Attribute | Behavior |
| --- | --- |
| `@jsonName("display_name")` | Read and write the given key. Source code still reads `player.name`. |
| `@jsonAlias("name", "nickname")` | Accept old spellings on input. Supplying multiple names for one field reports `DuplicateKey` at the second key. |
| `@jsonDefault(0)` | Evaluate the default only when the key is missing. A present value, including `null`, must still decode at the declared type. |
| `@jsonSkip` | Omit the field on output and ignore its original key on input. Decoding uses the declared default, or `None` for an optional field. Other skipped fields require a default when deriving `Deserialize`. |

Names and aliases must be unique within a constructor. Skipped fields cannot declare new names or aliases. Macro authors can query [`Syntax.jsonNames`, `Syntax.jsonDefault` and `Syntax.jsonSkip`](../../compiler/src/stage.eidos) with a constructor and a zero-based field index.

## Typed macro arguments

The [standard library](../../stdlib/syntax.eidos) declares `lanesOf` as `Typed(a) -> Typed(i32)`. For a `Simd(f32, 8)` input the [checker](../../src/check/typed.rs) constrains the input and output types and binds the argument to a fresh variable. The macro queries `Syntax.typeOf` and emits `8` with `Syntax.integer`.

Runtime arguments evaluate once in source order, including arguments that the expansion never reads. If an input type depends on the expansion itself, the checker reports `E502`.

## Compile-time restrictions

The [staging environment](../../src/expand/stage.rs) checks macro functions separately. They cannot read arbitrary files or gain privileges by generating `unsafe` blocks. The caller's module rechecks the expansion. Diagnostics include the macro's definition site.

[Dependency analysis](../../src/expand/dependencies/methods/flow/graph.rs) tracks array indices through bindings, typed macros and forwarded arguments. A known index restricts the method dependencies. An unknown index includes every possible target.

The [scheduler](../../src/expand/hygiene/schedule.rs) counts rechecked typed expansions only on the final pass. Retained expansions still count. Cached derives restore generated functions, instances and the associated costs.

Exceeding a budget produces `E503` at the call site.

| Budget | Limit |
| --- | --- |
| Expansion depth | 48 nested calls. Typed macros inherit the current depth. |
| Evaluation | 100,000 steps per invocation and 96 nested evaluations. Calls, IR instructions, range generation, array copying, comparisons and text processing all consume steps. Tail calls reuse frames. Diagnostics report the most expensive call path. |
| Generated syntax | 200,000 nodes per compilation. The [counter](../../src/expand/budget.rs) checks before copying trees. The highest-cost path can differ from the call that reaches the limit. |

Generated names and literal text have a separate budget of 25,600,000 bytes per compilation. Inserting the same syntax more than once counts each copy.

The [constant converter](../../src/eval/constants.rs) limits each `@eval` result to 100,000 values, 100,000 bytes of text and 256 nesting levels. Shared fields count each time they appear in the expanded result.

## Check evaluation order

Both splices below refer to one fresh local binding. The program logs `21` once and returns `42`. The checker verifies the expanded result against the declared output type.

```eidos
twice :: macro Typed(i32) -> Typed(i32) {
    (x) => quote { $x + $x }
}

main :: () => @twice(trace(21));
```

An input whose type depends on the expansion produces `E502`. Declaration macros also accept module-qualified names in `@derive`. [Cross-module tests](../../tests/macros.rs) check that quoted protocol methods resolve in the defining module.
