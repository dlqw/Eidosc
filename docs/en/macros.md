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

From the repository root, run the following command to see how much time the compiler spends preparing and expanding macros.

```powershell
& $compiler check examples/readings.eidos --offline --timings
```

The `expand library=` line breaks down `check expand` in nanoseconds. It includes standard macro preparation, project macro preparation and reflection, and expansion of syntax macros and derived declarations. The `bodies` count includes lifted closures. The `inherited` count includes each verified function passed to the local stage once, together with its closures. It is zero when no local stage is needed or the compiler must recheck the library. Sum only the `check` lines for the total. Typed calls during program inference and constant evaluation contribute to `solve`.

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

[Hygienic expansion](../../compiler/src/expand.eidos) keeps the generated `saved` distinct from a caller's variable with the same spelling.

## Reuse a view after a model change

Use the [1.11.0 development compiler](compiler.md#rebuild-with-eidos) for `@tracked` and `@trackedExplain`. `@tracked(view)` returns a function that produces the view result and a validator for the fields it read. Call the validator with the next model.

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

This returns `("Song", true, false)`. The first render reads only `lyrics` and `title`. Changing the line or playback time leaves the title valid. Switching to lyrics invalidates it. Call `render` again and replace both the result and the validator. Subsequent checks then use the fields read by the lyrics branch.

Use a pure function of one argument or a lambda. In the example, replace `m.title` with `caption(m)` and define `caption :: Player -> Text { (m) => m.title }`. The validator will still return `true` when only the playback time changes.

The compiler can follow fully applied calls to some visible, pure helpers. If recursion, dynamic dispatch or a field without equality prevents dependency tracking, the validator returns `false`. The view can still render again.

### Find out why a view needs to render again

Replace `main` in the example above to inspect which reads invalidated the previous result.

```text
main :: () {
    first := Player(false, "Song", "Line", 3);
    (_, explain) := @trackedExplain(view)(first);
    (explain(first with { seconds = 4 }), explain(first with { title = "New" }))
}
```

The first check returns an empty array, so you can reuse the result. The second reports a change to `title`. Each entry contains the field path, reason, source file and one-based line and column. If the compiler cannot track a dependency, the reason explains why the view must render again and the field path can be empty. Use `@tracked` when you only need a boolean and want to avoid embedding source paths in the report.

## Skip elements that do not match

With the [1.11.0 development compiler](compiler.md#rebuild-with-eidos), use `case` in an `@collect` generator to filter by pattern. In 1.10.0, use `Array.filterMap` with `match`.

```eidos
main :: () {
    tracks := [Some(1), None, Some(3)];
    @collect{ case Some(track) <- tracks; if track > 1; track }
}
```

This returns `[3]`. The `None` element skips the remaining clauses. An ordinary generator requires a pattern that matches every element. Removing `case` here produces `E102`.

## Local syntax

The [parser](../../compiler/src/lexer.eidos) balances delimiters and preserves source positions inside `@name{...}`. A macro taking `Syntax(Tokens)` must produce `Syntax(Expr)`.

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
| `Syntax.matchPattern((pattern, body), fallback)` | In 1.11.0, construct a unary function that evaluates `body` with the pattern bindings on success and `fallback` on failure. |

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

This returns `([9], Some(5))`. The [Bind protocol](../../src/prelude.eidos) propagates the callback's effects. A failed step returning `None` or `Err` skips all later clauses, including their effects. In `@do`, use an explicit `match` for patterns that can fail.

In the [player example](../../examples/pattern_bindings.eidos), a misspelled `p.nmae` highlights `nmae`. Using the integer `p.score` directly as a condition highlights the expression and reports the expected boolean type. Both diagnostics retain the expansion location.

Ordinary bindings must match every input. A refutable binding such as `Some(x) <- xs` triggers `E102`. Use `match` to decide what happens on failure. Template bindings scope over their bodies, and spliced arguments keep the caller's bindings.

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

The [native backend](../../compiler/src/ownership.eidos) copies a shared array on append and reuses a unique buffer, growing it when necessary.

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

The [reflection interface](../../stdlib/reflection.eidos) supplies the qualified type name, parameter names and kinds, constructors and fields. The macro returns an `Implementation` with the protocol, prerequisites and syntax trees for its methods. The [compiler](../../compiler/src/generated.eidos) uses the protocol's kind to select the target and checks the generated methods like handwritten code.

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

Use `with` to update named fields of a single-constructor type. This works without deriving accessors. This example returns `(11, 42, 21, 7, 9)`.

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

### Update a field from its previous value

Use [`@derive(Modifiers)`](../../examples/record_modifiers.eidos) when a replacement depends on the current field. `Item.modifyStock` takes a record and calls its callback once with the stock count. The callback must return the same field type. Its effects are also the effects of the generated function. Other fields retain their values.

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

The result is `(Item("tea", 8), Item("tea", 13))`. The original record still holds the previous count. Unnamed fields get names such as `modifyField0`. Only the defining module can call a modifier on an opaque type. A type with multiple constructors produces `E501`.

To see just the relevant expansion steps, pass a macro name to `expand --macro`. Add `--entry` to restrict the search to one declaration. With `--json`, each step includes source locations. The command exits with status 1 when no expansion matches.

```sh
eidosc expand examples/record_modifiers.eidos --entry Item --macro Modifiers --offline
eidosc type examples/record_modifiers.eidos --entry Item.modifyStock --offline
```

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

## Look up text and parse tokens

Use a table when the keys are known at compile time. The key expression can still come from a file or a user. This example recognizes two spellings of a command, then looks up its code and position.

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

The result is `(10, Some(0), 3, "error")`.

| Macro | Result on a match | Result on a miss |
| --- | --- | --- |
| `@lookup` | The expression after `=>`. Use `\|` to share a branch between keys. | The final `_` branch. |
| `@parseTable` | The action for the state and token together. States in the table are nonnegative integer literals. | The final `_` branch, including unknown states. |
| `@staticIndex` | `Some(i)` with a zero-based `usize` position in the list. | `None`. |
| `@precedence` | A `usize` level starting at 1. Semicolons separate levels from lowest to highest. Alternatives share a level. | Zero. |

Keys must be text literals. A key can occur once per state. The compiler reports duplicates and missing fallbacks in action tables. Matching is exact, including Unicode spelling. A table evaluates the state before the token, evaluates each input once and runs only the selected action. It groups literal keys by byte length and distinguishing bytes at compile time, then checks the entire candidate. No runtime dictionary is constructed.

Table parsing counts each input token toward the evaluation budget. Nested delimiters and separators inside strings stay in the same entry. Generated expressions also count toward the syntax budget. If an exceptionally large table exceeds a limit, `E503` identifies the macro invocation.

## Generate code from a union type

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

This program returns `("Received", 1, 3)`. `@caseName` and `@caseIndex` inspect the active constructor. The index starts at zero and changes if you reorder constructors. `@caseCount` uses `Syntax.variantsOf` to count every constructor of the argument's type at expansion time. The argument itself still evaluates once at runtime.

The macro needs a fully determined union type and access to the constructors. If the payload type is ambiguous, give the argument a type, for example `event: Event(i32) = Idle;`. An opaque type keeps its constructors private outside the defining module.

For a field-based example, [derive JSON, a binary codec and validation together](records.md). A custom deriver can read validation annotations with `Syntax.fieldRules`. Use `Syntax.letIn((pattern, value), body)` to introduce a local binding in generated code. A binding preserves the enclosing context for `?`.

## Inspect reuse after an edit

Run `eidosc check . --cache-stats --explain-cache`, edit one macro argument and run the same command again. When expansion runs, `reusedExpansions` counts reused calls and `executedExpansions` counts calls evaluated in this check. An unchanged project can reuse the entire check before visiting any macro.

The compiler checks the macro input, the types used by typed macros, definitions and metadata read during expansion, and any resources the macro read. For example, a change to a reflected field can invalidate a derive even when the `@derive` line is unchanged. Use `--no-cache` for an independent check.

## Typed macro arguments

The [standard library](../../stdlib/syntax.eidos) declares `lanesOf` as `Typed(a) -> Typed(i32)`. For a `Simd(f32, 8)` input the [checker](../../compiler/src/typed.eidos) constrains the input and output types and binds the argument to a fresh variable. The macro queries `Syntax.typeOf` and emits `8` with `Syntax.integer`.

Runtime arguments evaluate once in source order, including arguments that the expansion never reads. If an input type depends on the expansion itself, the checker reports `E502`.

## Compile-time restrictions

The [staging environment](../../compiler/src/stage.eidos) checks macro functions separately. They cannot read arbitrary files or gain privileges by generating `unsafe` blocks. The caller's module rechecks the expansion. Diagnostics include the macro's definition site.

Dependency analysis tracks array indices through bindings, typed macros and forwarded arguments. A known index restricts the method dependencies. An unknown index includes every possible target.

The [scheduler](../../compiler/src/schedule.eidos) counts rechecked typed expansions only on the final pass. Retained expansions still count. Cached derives restore generated functions, instances and the associated costs.

Exceeding a budget produces `E503` at the call site.

| Budget | Limit |
| --- | --- |
| Expansion depth | 48 nested calls. Typed macros inherit the current depth. |
| Evaluation | 100,000 steps per invocation and 96 nested evaluations. Calls, IR instructions, range generation, array copying, comparisons and text processing all consume steps. Tail calls reuse frames. Diagnostics report the most expensive call path. |
| Generated syntax | 200,000 nodes per compilation. The [counter](../../compiler/src/expand.eidos) checks before copying trees. The highest-cost path can differ from the call that reaches the limit. |

Generated names and literal text have a separate budget of 25,600,000 bytes per compilation. Inserting the same syntax more than once counts each copy.

The [constant converter](../../compiler/src/constants.eidos) limits each `@eval` result to 100,000 values, 100,000 bytes of text and 256 nesting levels. Shared fields count each time they appear in the expanded result.

## Check evaluation order

Both splices below refer to one fresh local binding. The program logs `21` once and returns `42`. The checker verifies the expanded result against the declared output type.

```eidos
twice :: macro Typed(i32) -> Typed(i32) {
    (x) => quote { $x + $x }
}

main :: () => @twice(trace(21));
```

An input whose type depends on the expansion produces `E502`. Declaration macros also accept module-qualified names in `@derive`. Protocol methods inside a quote resolve in the module that defines the macro.
