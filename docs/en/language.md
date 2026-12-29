# Functions, types and modules

## Concise code and runtime costs

In the [inventory parser](../../examples/inventory/movement/parse.eidos), `[id, item, quantity]` matches exactly three fields. You decide which quantities are valid and what to return for a malformed row. The compiler handles length checks and extraction. The [report](../../examples/inventory/src/report.eidos) uses `Dict.mapEntries(Balance, stock)` to construct balances in key order.

Eidos aims for zero-cost abstractions. Unused features should add no runtime work. A feature you use should cost as little as a direct implementation with the same guarantees. For example, reading a field through a locally inferred type needs no runtime search for a matching record type.

A [record declaration](records.md) can specify its binary representation and validation rules. The compiler generates methods for its actual field types. Calling `Binary.encode(item)` writes the fields in declaration order without looking up their names at runtime. Calling `validate(item)` separately lets the program choose where it needs validation. [Text lookup tables](macros.md#look-up-text-and-parse-tokens) also move work to compilation. The generated lookup evaluates the key once.

You can sum an array by matching its elements.

```eidos
@tailrec
total :: i32 -> Array(i32) -> i32 {
    (acc, []) => acc,
    (acc, [x, ..xs]) => total(acc + x, xs),
}

main :: () => total(0, [2, 4, 6]);
```

This program returns `12`. The only use of `xs` is as the second argument of the next recursive call. The compiler advances an index into the original array, avoiding a copy of the remaining elements at each step. Returning `xs` or using it more than once can require a new array.

Likewise, `@collect{ x <- range(0, n); if x % 2 == 0; x }` iterates over the integers directly. It still builds the result array of even numbers. If you only need a total, pass the result of a comprehension to `fold`.

```eidos
total :: Array(i32) -> i32 {
    (xs) => {
        scores := @collect{ x <- xs; if x > 0; x * 2 };
        fold(fn(sum, score) { sum + score }, 0, scores)
    },
}

main :: () => total([3, -1, 4]);
```

This program returns `14`. Only the fold uses `scores`, and computing each score has no observable effects. The compiler can filter, double and sum in one pass. Add [`--performance-report`](compiler.md#locate-costs-in-source-code) to a native build to see `P301` at the fold. The input array still needs storage.

Returning `scores` as well would require keeping the array. For callbacks that print or can fail, the compiler combines traversals only when it can preserve evaluation order and error behavior.

You can put the fold in a helper. This example returns `10`.

```eidos
sum :: Array(i32) -> i32 { (xs) => fold(fn(n, x) { n + x }, 0, xs) }
main :: () => sum(range(1, 5));
```

The native compiler can see that `sum` reads the input once and add the integers from 1 through 4 directly. If the caller also uses the array, the compiler keeps it.

A fold can assemble a path in input order.

```eidos
main :: () => fold(fn(s, x) { Text.concat([s, "/", x]) }, "root", ["a", "b"]);
```

The result is `"root/a/b"`. The callback uses `s` only as the prefix, so the compiler collects the fragments and joins them once at the end. Fragment expressions still run in input order. Reading the length of `s` inside the callback would require intermediate strings.

When the LLVM backend can identify the callback, `Array.tryFold` and `Array.foldRight` can pass both arguments directly. This avoids constructing a temporary function for the second argument on each iteration. `Array.tryFold` still stops at the first error. The callback itself and storage for the result can still require memory.

## Function signatures and bodies

### Reading the arrows

`->` associates to the right, so `a -> b -> c` means `a -> (b -> c)`. The comma in `(a, b)` pairs two values. In `Result(a, b)` it separates type arguments. The compiler never implicitly packs or unpacks a tuple to match an expected type.

| Signature | Arguments | Call |
| --- | --- | --- |
| `a -> b -> c` | Two successive arguments, allowing partial application | `f(x, y)` or `f(x)(y)` |
| `(a, b) -> c` | One pair | `f((x, y))` |
| `a -> (b, c)` | One input and a pair as output | `(p, q) := f(x);` |
| `(a -> b) -> a -> b` | A function followed by its input | `apply(g, x)` |
| `(a -> b, a) -> b` | A single pair containing a function and its input | `apply((g, x))` |
| `() -> a` | Unit | `f()` |

`(a)` and `a` denote the same type. Tuples have at least two fields. `()` denotes the unit type or its sole value, depending on context. In a signature, `->` forms a function type. In a branch, `=>` introduces the implementation.

### Pattern matching

`zipWith` takes a function and two lists. It stops as soon as either list ends. Each branch binds its own arguments, so the public signature needs only their types.

```text
pub List :: union(a) {
    Nil,
    Cons(a, List(a)),
}

pub zipWith :: (a -> b -> c) -> List(a) -> List(b) -> List(c) {
    (_, Nil, _)                   => Nil,
    (_, Cons(_, _), Nil)          => Nil,
    (f, Cons(x, xs), Cons(y, ys)) => Cons(f(x, y), zipWith(f, xs, ys)),
}

smaller :: match {
    (x, y) if (x < y) => x,
    (_, y)            => y,
}

firstOr :: match {
    (fallback, Nil) => fallback,
    (_, Cons(x, _)) => x,
}
```

`::` binds the name on the left. An explicit signature can be followed directly by a block of branches. For a private function, `match` lets the compiler infer the signature. The first row determines how many arguments the body consumes. Any remaining arrows constrain its result.

With the [1.11.0 development compiler](compiler.md#rebuild-with-eidos), use `2..` in a positional pattern to discard exactly two slots, just like `_, _`. The count is mandatory because a curried function can return a function.

```text
keep :: (2.., value, 3..) => value;

later :: i32 -> bool -> Text -> Text {
    (2..) => fn(text) { text },
}

main :: () {
    read := later(1, true);
    (keep(1, 2, "song", 3, 4, 5), read("title"))
}
```

This returns `("song", "title")`. The first function takes six arguments and returns the third. The second takes two and returns a function. Callers still supply and evaluate each argument in order.

Use a positive decimal count in parameter lists, match arms, constructors, tuples or array patterns. To bound expansion, a counted discard cannot extend past position 1,024 of its list. A single `_` still ignores one position. Array tails such as `[first, ..tail]` and named patterns such as `Line { text, .. }` keep their existing meaning.

Once all arguments are available, the program tries branches in source order and patterns from left to right. An optional guard runs only after all patterns in its row match. It must return `bool` and have no effects. The first successful row wins. Bind each name once per row. Use a guard such as `if (x == y)` for equality.

A function that only binds arguments can place the parameter names directly after `::`. These three forms share the same core rule.

```text
first :: (x, y) => x;

firstBlock :: (x, y) { x }

firstExplicit :: match {
    (x, y) => x,
}
```

A single-argument lambda can use `x => x + 1`. Use `fn(x, y) { x + y }` for several parameters or `match { (x) => x + 1 }` for branches. The last expression determines a block's result. A branch can itself return a block.

| Expression | Interpretation |
| --- | --- |
| `match { (x, y) => x }` | Two arguments. |
| `match { ((x, y)) => x }` | One pair. |
| `match { (Nil) => 0, (Cons(x, xs), n) => n }` | `E101` for the extra argument in the second row. |
| `match { (Cons(x, _)) => x }` | `E102` with the missing case `Nil`. |
| `match { (x) if (x == x) => x }` | `E102` with witness `_`. Guards do not establish coverage. |
| `match { (_) => 0, (Nil) => 1 }` | `W103` for the unreachable second row. |

The coverage checker specializes a pattern matrix by constructor, adding columns for fields. It reconstructs missing inputs from uncovered rows. Integers and strings need a catch-all pattern for complete coverage. Guarded rows do not exclude later branches. Code generation can share constructor tests while preserving guard order.

### Matching a value immediately

Starting in 1.3.1, the subjects can precede the branches. This function reports whether the first flag is off. An empty array returns `false`.

```eidos
firstDisabled :: Array(bool) -> bool {
    (flags) => match (flags[0]) {
        (Some(flag)) => !flag,
        (None) => false,
    },
}

main :: () => (firstDisabled([false]), firstDisabled([]));
```

The result is `(true, false)`. Indexing returns `Option(bool)` here, so the `Some` branch can negate the extracted flag. Alternatively, use `flags[0] orelse true` to supply a default. Prefix `!` takes a `bool` and evaluates its operand once. The meaning of `!=` is unchanged.

`xs[i]` evaluates `xs` first and `i` second, once each. It uses `Collections.at(i, xs)` from the [`Collections.Indexable` protocol](../../stdlib/collections.eidos), even when a local function is named `at`. The index must have type `usize`. Arrays and lists return `None` for out-of-range indices. `Dict.Map` and `HashMap.Map` with `usize` keys return `None` for missing keys.

`match (x, y) { … }` evaluates its subjects once from left to right and applies the same anonymous function as `match { … }(x, y)`. Each branch must match exactly two arguments here, or the compiler reports `E101`. Write `match ((x, y)) { … }` for one pair and `match () { … }` for unit. A standalone `match { … }` remains a function value that can be partially applied or passed to `map`.

Both spellings keep the same return boundary. In `match (read()?) { … }`, the `?` in the subject returns a failure from the enclosing function. A `?` in a branch returns only from the anonymous function. To propagate its failure further, write `match (x) { … }?`.

### Passing a matching function to `map`

Put the subject first when you want to read the value before the branches. To reuse the branches, bind `match { … }` to a name and pass the resulting function to `map`.

```eidos
main :: () {
    value := Some(7);
    first := match (value) { (Some(n)) => n, (None) => 0, };
    last := match { (Some(n)) => n, (None) => 0, }(value);
    unwrap := match { (Some(n)) => n, (None) => 0, };
    (first, last, [value, None].map(unwrap))
}
```

The result is `(7, 7, [7, 0])`. Both `first` and `last` already hold the integer `7`. The binding `unwrap` has no argument yet, so `map` can apply it to each element.

With a two-argument rule, `step := match { (x, y) => x + y, }(10);` is a partial application. It returns a function waiting for the second argument. The subject-first form requires the full branch arity, so `match (10) { (x, y) => x + y, }` produces `E101`.

### Block results and semicolons

A block evaluates statements in source order. An expression statement `expr;` requires an inferred result of `()`. The semicolon supplies no type information. A final expression without a semicolon gives the block its value. An empty block or one ending in a statement or binding returns `()`.

```eidos
record :: (Text ->{e} ()) -> Text ->{e} () {
    (log, event) => log(event),
}

main :: () {
    record(println, "one");
    _ := trace(7);
    42
}
```

This prints `"one"` and `7`, then returns `42`. Use `_ := expr;` to explicitly discard any result. Both `42;` and the partial application `record(println);` produce `E306`. For `save()?;`, the enclosing function must support propagation and the success value must have type `()`. A semicolon alone never propagates errors. The semicolons in `x := 42;` and `answer :: () => 42;` still terminate a binding and a declaration respectively.

## Function application

`f(x, y)` and `f(x)(y)` both apply `x` and then `y`. A bare `f` refers to the function itself. `f()` supplies unit. Whitespace alone cannot express application.

```text
add :: i32 -> i32 -> i32 {
    (x, y) => x + y,
}

makeAdder :: i32 -> i32 -> i32 {
    (x) => y => x + y,
}

twice :: (f, x) => f(f(x));

answer :: () {
    inc := add(1);
    twice(inc, 40)
}
```

`inc := add(1);` creates an immutable binding. The remaining parameter gives `inc` the type `i32 -> i32`. Calling `answer()` yields `42`.

| Expression | Meaning |
| --- | --- |
| `add(1, 2)` | Supply both arguments together. |
| `add(1)(2)` | Apply one first, then two. |
| `first((x, y), z)` | Pass a pair and a second argument. |
| `f((x, y))` | Pass one pair. |
| `f()` | Pass unit, equivalent to `f(())`. |

`add` and `makeAdder` share a type, but the first body matches two arguments and the second only one. The signature alone cannot determine when a body runs.

| Available information | Application rule | Code generation |
| --- | --- | --- |
| A body needs `n` arguments and receives fewer. | Save the supplied values and return a function. | Capture the supplied arguments. |
| The caller supplies exactly `n` arguments. | Match the arguments and run the body. | A known target can use a direct call. |
| The caller supplies extra arguments. | Evaluate the current body and apply the remaining arguments to its result. | Preserve each intermediate application. |
| Only the type is known. | Each application consumes one arrow. | Use the function value's entry point. |

`trace` records its input and returns it. The following functions make evaluation order observable.

```text
pairSum :: i32 -> i32 ->{IO} i32 {
    (x, y) => trace(x + y),
}

stage :: i32 ->{IO} i32 -> i32 {
    (x) => add(trace(x)),
}
```

| Expression | Trace order | Result |
| --- | --- | --- |
| `{ p := pairSum(trace(2)); 0 }` | `2` | `0` |
| `{ p := pairSum(trace(2)); (p(3), p(4)) }` | `2, 5, 6` | `(5, 6)` |
| `pairSum(trace(2), trace(3))` | `2, 3, 5` | `5` |
| `stage(trace(2), trace(3))` | `2, 2, 3` | `5` |
| `stage(trace(2))(trace(3))` | `2, 2, 3` | `5` |
| `add(1, 2, 3)` | Rejected before execution | `E201` |

Eidos evaluates the callee first, then arguments from left to right. Each complete application runs before the next argument is evaluated.

Partial application determines which values a closure captures. Its storage depends on the use of the function and the backend. See the [memory report](compiler.md#closures-and-node-reuse).

### Use fields as callbacks

The examples from here through [relative field updates](#update-fields-relative-to-their-original-values) use the [1.11.0 development compiler](compiler.md#rebuild-with-eidos). With 1.10.0, use explicit parameters, `match` and ordinary field assignments.

Write `.artist.name` for `t => t.artist.name`. All leading dots in a single expression refer to the same input.

```eidos
Artist :: union { Artist(name: Text) }
Track :: union { Track(artist: Artist, available: bool, duration: i32) }

main :: () {
    tracks := [Track(Artist("Ada"), true, 30), Track(Artist("Lin"), false, 60)];
    tracks.filter((.available && .duration > 0)).map(.artist.name)
}
```

The result is `["Ada"]`. Both fields in the filter refer to one track. The callback passed to `map` has its own input. Arithmetic grouping keeps the same receiver, so `(.x * (.x + .y))` takes just one argument. If the receiver type is ambiguous, annotate the callback, for example `name: Track -> Text = .artist.name;`.

Two uses of `.artist.name` on the same track type can share one compiled function. With `--debug`, each callback keeps its own function so you can set separate breakpoints.

### Leave arguments open in a call

Each standalone `_` in the argument list introduces one parameter, in left-to-right order.

```eidos
divide :: i32 -> i32 -> i32 { (x, y) => x / y }
digits :: (a, b, c) => a * 100 + b * 10 + c;

main :: () {
    half := divide(_, 2);
    middle := digits(_, 5, _);
    (half(18), middle(2)(7))
}
```

The result is `(9, 257)`. The expression `digits(_, 5, _)` means `fn(a, c) { digits(a, 5, c) }`. Nested calls bind their own placeholders. If a function named `_` is already in scope, the reference keeps its original meaning.

The callee, method receiver and fixed arguments are evaluated once per invocation, after all placeholders have been filled. For example, `divide(_, trace(2))` prints `2` each time you call the resulting function. To compute the value once, bind `n := trace(2);` first and use `divide(_, n)`.

### Test a pattern

The `is` operator evaluates its left operand once and returns a Boolean. Its right operand can include constructors, alternatives and counted discards.

```eidos
State :: union { Ready, Loading(i32, Text), Retry }

main :: () {
    state := Loading(1, "cover");
    (state is (Loading(2..) | Retry), state is Ready)
}
```

The result is `(true, false)`. The precedence of `is` is the same as `==`. Patterns in a test cannot introduce bindings. To use the value inside `Some(x)`, use `match`.

### Keep the matched value

Add `as name` after a pattern. For example, `Receiving(key, pipe, 2..) as flow` binds the first two fields to `key` and `pipe` and the entire value to `flow`. The alias does not add another function parameter.

```eidos
Flow :: union { Empty, Receiving(key: i32, pipe: Text, declared: i64, written: i64) }

advance :: Flow -> i64 -> Flow {
    (Receiving(4..) as flow, bytes) => flow with { written += bytes },
    (flow, _) => flow
}

main :: () {
    old := Receiving(7, "audio", 100, 20);
    (advance(old, 5), old, advance(Empty, 5))
}
```

The result is `(Receiving(7, "audio", 100, 25), Receiving(7, "audio", 100, 20), Empty)`. The first branch has established the constructor, so it can read `flow.written` or use `with` to update it. The original value remains available.

A guard such as `(f) if (f is Receiving(4..) && f.written < f.declared)` makes the fields available on the right of `&&` and in the branch body. This applies to a local variable. Calling the same function twice could yield different values.

Alternatives separated by `|` must bind the same names at the same types. To access fields through an alias, each alternative must establish the same constructor for that alias.

### Update fields relative to their original values

Use `+=`, `-=`, `*=` or `/=` inside `with` to compute a new record from the original one.

```eidos
Player :: union { Player(position: i32, volume: i32) }
Model :: union { Model(player: Player) }

main :: () {
    m := Model(Player(20, 80));
    next := m with { player.position += 5, player.volume /= 2 };
    (m.player.position, next.player.position, next.player.volume)
}
```

The result is `(20, 25, 40)`. The base is evaluated once. Right-hand sides run in source order, and each operation reads the original field. Repeated and overlapping paths such as `player` and `player.position` are errors.

### Argument order in `map`

The [`Functor.map` signature](../../src/prelude.eidos) is `(a -> b) -> f(a) -> f(b)`. Partial application fixes the leftmost argument first. That makes `map(f)` a reusable transformation. In a chain, the receiver appears first in the source and still supplies the last parameter.

| What to reuse | Expression | Effect |
| --- | --- | --- |
| One transformation | `shift := map(add(10));` | Apply `shift` to different arrays. |
| One array | `onXs := f => xs.map(f);` | Apply different transformations to the original `xs`. |
| The previous result | `xs.map(add(10)).map(n => n * 2)` | Double each element of the array returned by the first call. |

```eidos
add :: i32 -> i32 -> i32 { (n, x) => n + x }
main :: () {
    xs := [1, 2];
    shift := map(add(10));
    onXs := f => xs.map(f);
    (shift(xs), shift([3, 4]), xs.map(add(10)), onXs(add(1)), onXs(n => n * 2))
}
```

The result is `([11, 12], [13, 14], [11, 12], [2, 3], [2, 4])`. The calls `map(add(10), xs)`, `map(add(10))(xs)` and `xs.map(add(10))` use the same protocol implementation.

Reversing the signature would let `map(xs)` capture the array, but existing calls to `map(add(10))` would lose their meaning. Accepting both orders would require a rule for deciding which parameter a single argument supplies. Eidos keeps one signature. Passing an array as the first argument in `map(xs, add(10))` produces `E202`.

#### Evaluation order

Each expression runs once, in source order. Suppose `makeStep()` prints `"rule"` before returning a function and `readValues()` prints `"data"` before returning an array.

| Call | First output | Second output |
| --- | --- | --- |
| `map(makeStep(), readValues())` | `"rule"` | `"data"` |
| `readValues().map(makeStep())` | `"data"` | `"rule"` |

To rewrite the chain as a plain call while preserving the log, bind `xs := readValues();` first, then call `map(makeStep(), xs)`.

#### Giving a field access enough type information

The explicit callback signature below also works in Eidos 1.5.0.

```eidos
Point :: union { Point(score: i32) }

readScore :: Point -> i32 { (p) => p.score }

main :: () {
    points := [Point(2), Point(3)];
    (map(readScore, points), points.map(readScore))
}
```

Both calls return `[2, 3]`.

With the [type checker in Eidos 1.6.0](../../compiler/src/infer.eidos), you can also write `map(p => p.score, points)` or `points.map(p => p.score)`. When checking a callback that reads or updates a field, the checker can use the parameter type supplied by the callee and the other arguments of the same call. Runtime evaluation order stays the same.

The checker can also use a later call within the same definition. Both arrays in this result are `[2, 7]`.

```eidos
Player :: union { Player(score: i32) }

main :: () {
    read := p => p.score;
    scores := map(p => p.score);
    players := [Player(2), Player(7)];
    (players.map(read), scores(players))
}
```

In 1.7.0 a private function can also get its receiver type from callers in the same module. This example returns [2, 7].

```eidos
Player :: union { Player(score: i32) }
read :: (p) => p.score;
main :: () => map(read, [Player(2), Player(7)]);
```

All uses must agree on the record type. The checker reports `E101` when it lacks evidence, for example if nothing calls the reader. A field name alone cannot select a type. Public functions still need a signature, and ordinary visibility rules apply to every field.

Eidos 1.6.0 also uses the actual argument when checking an immediately applied lambda or match. Both `(p => p.score)(Point(2))` and `match (Point(2)) { (p) => p.score }` return `2`. The comprehension `@collect{ p <- points; p.score }` returns `[2, 3]`.

### Named construction and parameter patterns

The [player example](../../examples/pattern_bindings.eidos) constructs a value by name and updates one field from a local variable.

```eidos
Player :: union { Player(name: Text, score: i32) }

main :: () {
    player := Player { score = 2, name = "Lin" };
    score := 7;
    players := [player, player with { score }];
    map(fn(Player { score, .. }) { score }, players)
}
```

The result is `[2, 7]`. Named construction requires a constructor with names for every field. Supply each field exactly once. Initializers run once in source order before the constructor takes their values in declaration order. An early return through `?` skips subsequent initializers. In construction and updates, `score` is shorthand for `score = score`.

An `fn` parameter can destructure a tuple or a single-constructor value. For example, `fn((a, b)) { a + b }` takes one pair. Each pattern must match every possible argument. Use `match` to handle alternatives such as `Some` and `None`. The same rule applies to [macro bindings](macros.md#local-syntax).

### Match arrays and update nested records

In the [inventory parser](../../examples/inventory/movement/parse.eidos), `[id, item, quantity]` matches exactly three elements. Use `[]` for an empty array, `[first, ..]` for any nonempty array and `[first, ..rest]` to bind its suffix. A rest pattern can appear only once, at the end. Use `match` when the pattern can fail. A plain binding must accept every possible input.

The [scoreboard](../../examples/scoreboard.eidos) uses `team with { lead.score = 7 }` to return a new team. The original value remains available. The compiler can reuse storage for eligible nodes even when a helper function rebuilds the node. If the caller keeps the old value, the update preserves it. The base and each right-hand side run once, in source order. Siblings can share a prefix. Replacing both `lead` and `lead.score` in one update is an error. An early return via `?` skips all subsequent expressions.

## Higher kinds and protocols

A kind describes the arguments a type expression still accepts. `i32` has kind `Type`. `List` needs an element type, so it has kind `Type -> Type`.

```text
Result :: union(err, a) { Err(err), Ok(a) }

pub Functor :: protocol(f: Type -> Type) {
    map: (a -> b) -> f(a) -> f(b);
}

impl Functor(Result(err)) {
    map :: match {
        (_, Err(reason)) => Err(reason),
        (g, Ok(x))       => Ok(g(x)),
    }
}

pub liftTwice :: (a -> a) -> f(a) -> f(a) where Functor(f) {
    (g, xs) => xs.map(g).map(g),
}
```

A variable such as `f` can stand for a type constructor. `map` can change the element type, while `liftTwice` retains it. `map(add(1), Ok(41))` has type `Result(err, i32)`. Add an annotation if the error type must be concrete. `Functor(i32)` fails with `E301` because `i32` already denotes a complete type.

| Question | Rule |
| --- | --- |
| How are kinds inferred? | Fresh kind variables unify according to use. Effect rows and vector widths have distinct kinds. |
| How does the compiler infer `f`? | Expand transparent aliases and unify application trees. Matching `f(a)` against `Result(Error, i32)` gives `f = Result(Error)` and `a = i32`. Use a nominal wrapper to change the argument order. |
| Which local types generalize? | Values and expressions with a proven empty effect row can generalize variables outside the environment and numeric constraints. Recursive groups generalize together. |
| How do polymorphic parameters work? | Outer quantification is inferred. Explicit `forall` marks a polymorphic argument. Fresh rigid variables cannot escape. Type variables instantiate with monotypes. |
| Which implementation applies? | Prefer local constraint evidence, then a unique global instance. Only the owner of the protocol or outer nominal type can define it. Overlap yields `E302`. Recursive prerequisites must decrease structurally. |
| What if the evidence is ambiguous? | Generalize constraints determined by argument or result types. Other ambiguities produce `E303`. Import order never breaks ties. |

`both` uses one polymorphic function on an integer and a boolean.

```text
both :: (forall a. a -> a) -> (i32, bool) {
    (id) => (id(42), id(true)),
}
```

`map` should preserve identity and composition. The checker cannot prove these laws for arbitrary implementations. Fusion requires a verified standard operation or an independent proof of equivalence.

The [prelude](../../src/prelude.eidos) provides `Traverse.mapEffect` for effectful callbacks. It visits elements in container order and preserves the callback's effects in its result arrow. `Functor.map` requires a pure callback. Optimizations must preserve the order and number of observable calls.

[Hash containers](api.md#hash-maps-and-hash-sets) use `Hashable` or an explicit pure hash function. Equal keys must hash equally. A collision still requires an equality check. Fallible updates reject non-reflexive keys with `Dict.InvalidKey`. The compiler warns with `W104` when `Dict.insert`, `Set.insert` or `Dict.update` might receive NaN. Use `tryUpdate` to handle an invalid key explicitly.

## Effects and encapsulation

The effect row on an arrow specifies the operations that application may perform. `a -> b` is pure. `a ->{IO} b` permits input and output. `a ->{IO, ..e} b` also permits effects in `e`. The notation `->{e}` represents a whole row variable.

### Restricting IO

Starting in 1.4.0, a function can permit individual operations from the [15 IO members](api.md#reading-io-signatures). The following program prints one message when the callback runs.

```eidos
audit :: Text ->{IO.ConsoleWrite} () { (s) => println(s) }

ready :: (Text ->{e} a) -> Text -> () ->{e} a {
    (send, value) => fn() { send(value) },
}

main :: () ->{IO.ConsoleWrite} () {
    () => {
        click := ready(audit, "saved");
        click();
    },
}
```

`ready(audit, "saved")` creates a closure without performing IO. Calling `click()` invokes `audit`, which calls `println`. Both the returned closure and `main` carry `IO.ConsoleWrite`. Change the bound on `main` to `IO.FileRead` and the [checker](../../compiler/src/effect_trace.eidos) reports `E304` at `click()`.

| Row or label | Rule |
| --- | --- |
| `IO` and `IO.Clock` | `IO` covers all members and reserves room for unclassified operations. Listing every known member still excludes an operation declared with broad `IO`. |
| `Clock`, `Network`, `Build` and `FFI` | Single names stay independent. `Network` and `IO.Network` are distinct. Only effect rows recognize the special `IO.` prefix. |
| `{IO.Clock, IO, ..e}` | Duplicate and covered labels disappear. The printed row is `{IO, ..e}` because the tail can still contain unrelated labels. |
| `{IO.FileRead, ..a, ..b}` | Fixed labels precede open tails. When later arguments can decide which tail must contain a label, partial application preserves that constraint. `{e}` and `{..e}` both denote a single row variable. |

A callback can perform fewer effects than its upper bound permits. Comparing functions reverses the direction for their inputs. A callback supplied to a function selected by a branch must satisfy every possible branch. An already bound `Box(Text ->{IO.ConsoleWrite} ())` retains its exact type. If the receiving API needs `Box(Text ->{IO} ())`, give the function a broad signature before wrapping it.

A function promising to propagate exactly `e` cannot also print a log message for every `e`. Declare the additional effect on its result arrow as `->{IO.ConsoleWrite, ..e}`. Guards and `@eval` still require pure expressions. `unsafe` preserves the effects of its body.

### Reusing callbacks and encapsulating types

```text
pub applyTwice :: (a ->{e} a) -> a ->{e} a {
    (f, x) => f(f(x)),
}

Port :: module {
    pub Port :: opaque union { Port(u16) }

    pub create :: u16 -> Option(Port) {
        (0) => None,
        (n) => Some(Port(n)),
    }

    pub value :: Port -> u16 {
        (Port(n)) => n,
    }
}
```

`applyTwice(f)` only captures `f`. The second application incurs its effects. The checker combines effects from the callee, arguments and consumed arrows, taking the union across branches. Duplicate labels collapse. Open rows retain inclusion constraints until instantiation. An implementation can use fewer effects than its signature permits. A body matching several parameters puts its own effects on the final consumed arrow.

The design draws on [Koka's row-polymorphic effects](https://www.microsoft.com/en-us/research/publication/koka-programming-with-row-polymorphic-effect-types/). Eidos uses sets of labels and represents recoverable failure with `Result`. An empty effect row rules out external operations and observable shared writes. It does not prove termination, absence of allocation or suitability for parallel execution.

Module names are private by default. Public functions require signatures. `pub Port :: opaque union` exposes the type name and kind only. Clients can call `Port.create(0)` and receive `None`. Constructing, matching or reflecting on its hidden representation produces `E401`. Opaque values display as `<opaque>` in nested fields, constant evaluation and traces. Types and value constructors have separate name resolution.

`dyn Display` packages a value with its protocol dictionary. A dynamically callable method takes the receiver first. Its other arguments and result cannot expose the hidden type, and the method cannot retain unresolved type parameters. Ordinary protocol calls use static evidence.

Scoped [file operations](api.md#files-parallel-computation-and-foreign-callbacks) combine `IO.FileRead` or `IO.FileWrite` with the callback's effects. Synchronous folds can borrow an outer handle. Escaping a handle through a return value, container or closure produces `E402`. A callback's early return through `?` still closes the file. Close failures cannot replace an earlier callback error.

[Path normalization](../../stdlib/path.eidos), [calendar arithmetic](../../stdlib/calendar.eidos) and [seeded random sequences](../../stdlib/random.eidos) are pure. Environment, directory, process, clock and system seed operations use the corresponding IO members and cannot run during constant evaluation.

### Building an array conditionally

Use `match` inside a `buildArray` callback when a value determines whether to append another element. Here the last channel carries opacity.

```eidos
channels :: bool -> Array(Text) {
    (alpha) => buildArray(out => {
        _ := push(out, "R");
        _ := push(out, "G");
        _ := push(out, "B");
        match (alpha) {
            (true) => push(out, "A"),
            (false) => (),
        }
    }),
}

main :: () => (channels(false), channels(true));
```

This returns `(["R", "G", "B"], ["R", "G", "B", "A"])`. Since both paths push the first three channels, the native compiler can reserve three slots on the first push. The array grows if the program needs a fourth slot. Look for `P307` in the [performance report](compiler.md#locate-costs-in-source-code) to see the initial reservation.

Use the builder directly in the callback. A branch can call `push` on the builder, but storing the handle in a variable or capturing it in a function for later use produces `E402`.

### Scoped buffers

A helper can read a borrowed buffer if the compiler can identify a fully applied synchronous call and verify all branches and their callees. The callback that obtained the handle may write to it. A borrowing helper cannot mutate it or pass it to another thread.

```eidos
peek :: (b) => Memory.blockRead8(b, 0);
main :: () => Memory.withBuffer(8, b => {
    _ := Memory.blockWrite8(b, 0, 42);
    peek(b)
});
```

This [example](../../tests/fixtures/scoped_reads.eidos) returns `Some(Some(42))`. Allocation failure yields an outer `None`. An out-of-bounds read yields an inner `None`.

### Type aliases, interpolation and alternative patterns

The following example combines all three features. You can run it with the [standalone SDK](compiler.md).

```eidos
Response :: alias(a) Result(Text, a);
Sample :: union { Measured(i32), Estimated(i32), Absent }

describe :: Sample -> Response(Text) {
    (Measured(n) | Estimated(n)) if (n >= 0) => Ok(f"reading {{{n}}}"),
    (Absent) => Err("no reading"),
    (_) => Err("negative"),
}

main :: () => describe(Estimated(7));
```

The result is `Ok("reading {7}")`. An alias gives a type another spelling without creating a constructor, runtime wrapper or separate protocol instance. All arguments are required. Names resolve where the alias is declared. The compiler checks kinds, visibility and cycles before using the expanded type.

Alternatives share a single argument position and must bind the same names with compatible types. The first match supplies the bindings. A failing guard moves on to the next branch. Local bindings do not accept alternatives.

The `f` prefix must touch the opening quote. Double either brace to insert it literally. Each embedded expression runs once, left to right. Text passes through unchanged and other values use built-in `show`. The enclosing function remains the return target for `?`. Ordinary strings retain literal braces.

### Reading and matching named fields

Direct reads evaluate the receiver once. The compiler must know its type, which must have a single accessible constructor with an explicitly named field. Generic fields use the receiver's type arguments. Opaque representations stay private.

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

This returns `(50, 150, 5)`. The pattern binds `score` to `total` and `hull` to a variable of the same name. A final `..` skips the remaining fields, including unnamed ones. Without `..`, list all fields. The original record retains its score.

Branch patterns such as `Pilot { hull = hp, shield = 0, .. }` test and bind fields by name. They can also select a variant of a multi-constructor type. Local destructuring requires every nested pattern to succeed. Use a branch for literals and refutable constructor choices.

`p.f(x)` keeps the existing chained call rules. Use `(p.f)(x)` to read a function-valued field and call it. The [combined example](../../tests/fixtures/named_fields.eidos) exercises both forms.

## Surface syntax

Source files use UTF-8. Newlines count as whitespace and `//` begins a line comment. In the grammar, `lower` and `upper` denote identifiers that start with lowercase and uppercase letters. `path` permits a qualified name. Keywords are reserved. After a receiver, `.name` reads a field and `.name(args)` makes a chained call. Uppercase paths resolve to modules or constructors. Tokens such as `::`, `:=`, `=>` and `->` take precedence over their parts.

```ebnf
import      = "use" upper { "." upper } "." ( item | "{" item { "," item } [ "," ] "}" ) ";" ;
item        = lower [ "as" lower ] | upper [ "as" upper ] ;
function    = [ "pub" ] lower "::" ( typed | ordinary | matching ) ;
typed       = signature arms ;
ordinary    = formals ( block | "=>" expr ";" ) ;
formals     = "(" [ name { "," name } [ "," ] ] ")" ;
name        = lower | "_" ;
matching    = "match" arms ;
arms        = "{" arm { "," arm } [ "," ] "}" ;
arm         = "(" [ pattern { "," pattern } [ "," ] ] ")" [ "if" "(" expr ")" ] "=>" expr ;
pattern     = simple { "|" simple } ;
simple      = "_" | lower | literal | named | ctor [ "(" pattern { "," pattern } [ "," ] ")" ]
            | "(" ")" | "(" pattern "," pattern { "," pattern } ")" ;
named       = ctor "{" entry { "," entry } [ "," ".." ] [ "," ] "}" ;
entry       = lower [ "=" pattern ] ;
ctor        = upper { "." upper } ;
path        = lower | ctor [ "." lower ] ;
block       = "{" { statement } [ expr ] "}" ;
statement   = binding | expr ";" ;
binding     = binder ( ":=" | ":" type "=" ) expr ";" ;
binder      = name | named | "(" binder "," binder { "," binder } ")" ;
expr        = lower "=>" expr | fallback ;
fallback    = infix [ "orelse" fallback ] ;
infix       = prefix { operator prefix } ;
prefix      = ( "!" | "-" ) prefix | postfix ;
postfix     = atom { args | "[" expr [ "," ] "]" | "." lower [ args ] | "?" | "with" "{" edit { "," edit } [ "," ] "}" } ;
edit        = lower "=" expr ;
args        = "(" [ expr { "," expr } [ "," ] ] ")" ;
interpolated = 'f"' { textPart | "{{" | "}}" | "{" expr "}" } '"' ;
atom        = path | literal | interpolated | "fn" formals block | matching | "match" args arms | block
            | "(" ")" | "(" expr { "," expr } ")" | "[" [ expr { "," expr } [ "," ] ] "]"
            | "unsafe" block | "quote" "{" tokens "}" | "@" path ( args | "{" tokens "}" ) ;
```

Calls, indexing, field access, method chains and postfix `?` bind first, from left to right. Prefix `!` and unary minus bind next, before infix operators. For example, `!xs[0]?` means `!(xs[0]?)`. Multiplication binds tighter than addition and subtraction. Arithmetic associates to the left. Comparisons cannot chain. `orelse` binds more loosely and associates to the right. A lambda body extends across the full expression. Constructors follow ordinary application rules in expressions, but patterns must account for every field. Write `Nil` for a nullary constructor.

Whitespace-only application produces `E001`. Leading vertical bars on pattern rows produce `E002`. Put parameters in parentheses and separate branches with commas. An empty parameter or pattern list denotes a single unit argument.

Integer literals take their contextual type or default to `i32`. Out-of-range literals are errors. Numeric operations can retain generalizable constraints. Array elements must have one type. Empty arrays need context.

A type name beginning with `i` or `u` followed by decimal digits denotes an integer width. The valid range is 1 to 65,535 with no leading zeros. `i0`, `u07` and `u65536` are errors. `Int(7)` denotes `i7` and `UInt(24)` denotes `u24`. Binary operations require the same width and sign. See [integer arithmetic](arithmetic.md).

`ScalarInteger(a)` allows generic bit operations and conversions. `Integer(a)` also covers integer vectors. Choose checked, wrapping or saturating conversion explicitly and use the result type to set the target. Foreign calls require ABI-compatible types.

`List(a)` applies a type constructor and `a -> b` denotes a function. Syntax distinguishes type application from value calls. Built-in names such as `i32` and `bool` denote concrete types. Unbound lowercase type names can be quantified.

```ebnf
signature   = [ quantifier ] typeAtom "->" [ row ] type [ constraints ] ;
type        = [ quantifier ] typeAtom [ "->" [ row ] type ] ;
quantifier  = "forall" lower { "," lower } "." ;
typeAtom    = path { "(" typeArg { "," typeArg } ")" } | "dyn" upper
            | "(" ")" | "(" type ")" | "(" type "," type { "," type } ")" ;
typeArg     = type | natural ;
row         = "{" ( lower | upper { "," upper } [ "," ".." lower ] ) "}" ;
constraints = "where" constraint { "," constraint } ;
constraint  = upper "(" type ")" ;
module      = { declaration } ;
declaration = { attribute } ( function | datatype | alias | protocol | instance | namespace | macro | foreign ) ;
attribute   = "@" path [ "(" tokens ")" ] ;
alias       = [ "pub" ] upper "::" "alias" [ "(" lower { "," lower } [ "," ] ")" ] type ";" ;
datatype    = [ "pub" ] upper "::" [ "opaque" ] "union" [ "(" lower { "," lower } ")" ]
              "{" variant { "," variant } [ "," ] "}" ;
variant     = upper [ "(" field { "," field } [ "," ] ")" ] ;
field       = [ lower ":" ] type ;
protocol    = [ "pub" ] upper "::" "protocol" "(" lower ":" kind ")" "{" member { member } "}" ;
kind        = kindAtom [ "->" kind ] ;
kindAtom    = "Type" | "Row" | "Nat" | "(" kind ")" ;
member      = lower ":" signature ";" ;
instance    = "impl" constraint [ constraints ] "{" function { function } "}" ;
namespace   = [ "pub" ] upper "::" "module" "{" module "}" ;
macro       = [ "pub" ] lower "::" "macro" typed ;
foreign     = "extern" string lower ":" signature ";" ;
```

`tokens` means a balanced token tree. In `quote`, `$name` inserts a syntax object. The delimiters on a macro call select ordinary arguments or a token tree. A public signature can refer only to visible types and protocols. Following a parenthesized list, `->` continues a type, `=>` introduces an expression body, and `{` opens an inferred function body. Obsolete `fn` type prefixes and named parameter type lists yield `E003`.

## Typed core

The compiler lowers surface syntax to these typed expressions. `prim` refers to a fixed table of built-in operations, types and effects. Macros cannot extend it.

```text
T ::= variable | nominal | T(T) | T ->{row} T | forall a:k. T | exists a:k. T
e ::= variable | literal | lambda x:T. e | e(e) | let x = e in e
    | letrec { f = lambda x:T. e } in e
    | constructor(fields) | case e of alternatives
    | typeLambda a:k. e | e [T] | pack T e | unpack a x = e in e
    | prim[id](arguments)
```

`letrec` binds functions only. Direct recursion through strict values is invalid. Mutually recursive functions share an environment without strong references to themselves. A multi-argument function lowers to nested unary functions with pattern matching at the innermost level. The compiler retains the original grouping for multi-argument entries.

Protocol constraints become dictionary parameters and dynamic packages become existential types. Module visibility is checked before lowering. [Macros](macros.md) produce ordinary declarations. The core checker independently verifies types, effects, fields and branch coverage.
