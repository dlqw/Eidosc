# Eidos standard library

Lowercase names stand for types, type constructors or vector widths within a signature. A repeated effect variable carries the effects of a callback through to its caller. To check a runtime function in your SDK, run [`eidosc type`](compiler.md#run-a-source-file) with `--entry` from a project. The compiler defines [`Syntax` operations](../../compiler/src/stage.eidos) separately for macros.

The [prelude](../../src/prelude.eidos) defines `Option(a)` as `None` or `Some(a)`, `Result(e, a)` as `Err(e)` or `Ok(a)`, and `List(a)` as `Nil` or `Cons(a, List(a))`. Use pattern matching to inspect these values. Access queues, maps and sets through their public functions. Redeclaring a reserved module in source or a manifest produces `E401`.

Equality compares queues in removal order, maps by key and value, and sets by membership. Insertion order, tree shape and internal queue storage do not affect `==` or `!=`, even in nested containers. Floating-point `NaN` remains unequal to itself. These comparisons can require temporary storage proportional to the number of elements, so `@noalloc` rejects them.

`show`, `trace`, `print`, `println` and the entry point's result printer display opaque values as `<opaque>`. The defining module can expose a public function that returns the data to display.

## Reading IO signatures

The [language guide](language.md#effects-and-encapsulation) explains effect rows. Each arrow describes one application. An API that accepts a callback may store it, invoke it or do both. Read the outer arrow to see what the call itself can do.

| Member | Operations covered by this release |
| --- | --- |
| `IO.Arguments` | `args` reads the program arguments. |
| `IO.Clock` | `Clock` reads system or monotonic time. |
| `IO.ConsoleRead` | `Console.readBytes` reads standard input. |
| `IO.ConsoleWrite` | `print`, `println`, `trace` and console output write to an output stream. |
| `IO.Entropy` | `Random.fromSystem` and `Random.systemSeed` request a system seed. A fixed seed is pure. |
| `IO.Environment` | `Env` reads environment variables. `Directory.current` reads the working directory. |
| `IO.FileRead` | File reads, directory listings, path queries and metadata queries inspect the file system. |
| `IO.FileWrite` | File and directory changes, publication and exclusive file locks can change the file system. |
| `IO.Hardware` | CPU controls, MMIO and port operations access hardware. |
| `IO.Memory` | Explicit allocation and raw memory operations access memory. |
| `IO.Network` | Socket operations and scoped TCP and UDP callbacks use the network. |
| `IO.Process` | Process queries and child execution interact with the host. Redirecting output to a file also requires `IO.FileWrite`. |
| `IO.Shared` | Atomic operations, mutexes and condition notifications access shared state. |
| `IO.Sleep` | `Thread.sleepMillis` suspends the current thread. |
| `IO.Wait` | Condition waits can block. `Async.waitForChange` also requires `IO.Shared` and `IO.Clock`. |

Scoped byte readers and writers and transferable network services use a shared lock and may sleep while waiting for it. Their public signatures include both effects. `Async.withTask` and `Async.withChannel` keep their broad callback contracts. An opaque cancellation probe can run arbitrary `IO`, so operations that invoke it also keep `IO`.

## Protocols and serialization

The receiver determines which protocol instance handles a call. `map` transforms the contents of a container. `bind` passes a successful result to the next step. The [standard instances](../../src/prelude.eidos) of `serialize` encode non-finite floats and `None` as JSON `null`.

```text
bind :: f(a) -> (a ->{e} f(b)) ->{e} f(b) where Bind(f)
Collections.append :: a -> f(a) -> f(a) where Collections.Appendable(f)
Collections.at :: usize -> f(a) -> Option(a) where Collections.Indexable(f)
Collections.contains :: k -> t -> bool where Collections.Contains((k, t))
Collections.foldLeft :: (s -> a ->{e} s) -> s -> f(a) ->{e} s where Collections.Foldable(f)
Collections.isEmpty :: t -> bool where Collections.Sized(t)
Collections.member :: t -> bool where Collections.Contains(t)
Collections.reverse :: t -> t where Collections.Reversible(t)
Collections.size :: t -> usize where Collections.Sized(t)
map :: (a -> b) -> f(a) -> f(b) where Functor(f)
serialize :: a -> Text where Serialize(a)
mapEffect :: (a ->{e0} b) -> c(a) ->{e0} c(b) where Traverse(c)
```

The [traversal example](../../examples/traverse.eidos) uses `mapEffect` to visit arrays, lists, options and results in order. Its return arrow carries the callback's effects. `Functor.map` requires a pure callback.

## Binary records and validation

[Derive the codecs and rules on a record](records.md), or implement `BinaryCodec` and `Validate` for a custom type. Decoding does not invoke `validate`.

`Binary.decode` reads exactly one value. `Binary.decodeWithLimits(depth, items, bytes)` also sets the maximum nesting depth and total number of collection entries. Defaults are 256 and 16,777,216. `Binary.At(offset, reason)` reports a zero-based byte offset. Read consecutive values with `readBinary` and pass the returned `Binary.Input` to the next read. `Binary.startText` uses the UTF-8 bytes of the supplied text. Pair a successful `enter`, `readTag` or `readCount` with `leave` after reading the contents of that level.

```text
Binary.encode :: a -> Array(u8) where BinaryCodec(a)
Binary.decode :: Array(u8) -> Result(Binary.Error, a) where BinaryCodec(a)
Binary.decodeWithLimits :: usize -> usize -> Array(u8) -> Result(Binary.Error, a) where BinaryCodec(a)
Binary.start :: Array(u8) -> Binary.Input
Binary.startText :: Text -> Binary.Input
Binary.offset :: Binary.Input -> usize
Binary.done :: Binary.Input -> bool
Binary.enter :: Binary.Input -> Result(Binary.Error, Binary.Input)
Binary.leave :: Binary.Input -> Binary.Input
Binary.putIndex :: Array(u8) -> usize -> Array(u8)
Binary.readIndex :: Binary.Input -> Result(Binary.Error, (Binary.Input, usize))
Binary.readTag :: Binary.Input -> Result(Binary.Error, (Binary.Input, usize))
Binary.unknownTag :: Binary.Input -> usize -> Binary.Error
Binary.putText :: Array(u8) -> Text -> Array(u8)
Binary.readText :: Binary.Input -> Result(Binary.Error, (Binary.Input, Text))
Binary.putBytes :: Array(u8) -> Array(u8) -> Array(u8)
Binary.readBytes :: Binary.Input -> Result(Binary.Error, (Binary.Input, Array(u8)))
Binary.readFixed :: Binary.Input -> Result(Binary.Error, (Binary.Input, a)) where ScalarInteger(a)
Binary.readFlag :: Binary.Input -> Result(Binary.Error, (Binary.Input, bool))
Binary.putFlag :: Array(u8) -> bool -> Array(u8)
Binary.readCount :: Binary.Input -> Result(Binary.Error, (Binary.Input, usize))
Binary.readArray :: Binary.Input -> Result(Binary.Error, (Binary.Input, Array(a))) where BinaryCodec(a)
Binary.writeArray :: Array(u8) -> Array(a) -> Array(u8) where BinaryCodec(a)
writeBinary :: Array(u8) -> a -> Array(u8) where BinaryCodec(a)
readBinary :: Binary.Input -> Result(Binary.Error, (Binary.Input, a)) where BinaryCodec(a)
Binary.At :: usize -> Binary.Reason -> Binary.Error
Binary.InvalidTag :: usize -> Binary.Reason
Binary.Truncated :: Binary.Reason
Binary.InvalidInteger :: Binary.Reason
Binary.InvalidText :: Binary.Reason
Binary.TrailingData :: Binary.Reason
Binary.DepthLimit :: Binary.Reason
Binary.ItemLimit :: Binary.Reason
Binary.InvalidValue :: Binary.Reason
```

`validate` returns the first error. `Validation.At` stores a path from the outermost field to the failing value. `Validation.path` formats it as text such as `lines[1].quantity`. Positions start at zero. Pass the inclusive limit before the value to `minimum`, `maximum`, `minLength` and `maxLength`.

```text
validate :: a -> Result(Validation.Error, ()) where Validate(a)
Validation.path :: Validation.Error -> Text
Validation.atField :: Text -> Result(Validation.Error, ()) -> Result(Validation.Error, ())
Validation.atIndex :: usize -> Result(Validation.Error, ()) -> Result(Validation.Error, ())
Validation.minimum :: a -> a -> Result(Validation.Error, ()) where Ordered(a)
Validation.maximum :: a -> a -> Result(Validation.Error, ()) where Ordered(a)
Validation.nonEmpty :: usize -> Result(Validation.Error, ())
Validation.minLength :: usize -> usize -> Result(Validation.Error, ())
Validation.maxLength :: usize -> usize -> Result(Validation.Error, ())
Validation.require :: bool -> Result(Validation.Error, ())
Validation.element :: usize -> a -> Result(Validation.Error, usize) where Validate(a)
Validation.entry :: usize -> a -> b -> Result(Validation.Error, usize) where Validate(a), Validate(b)
Validation.array :: Array(a) -> usize -> Result(Validation.Error, ()) where Validate(a)
Validation.list :: List(a) -> usize -> Result(Validation.Error, ()) where Validate(a)
Validation.At :: List(Validation.Segment) -> Validation.Reason -> Validation.Error
Validation.Field :: Text -> Validation.Segment
Validation.Item :: usize -> Validation.Segment
Validation.Below :: Text -> Validation.Reason
Validation.Above :: Text -> Validation.Reason
Validation.Empty :: Validation.Reason
Validation.TooShort :: usize -> Validation.Reason
Validation.TooLong :: usize -> Validation.Reason
Validation.Rejected :: Validation.Reason
```

## Unicode and JSON

`Json.decode` selects a `Deserialize` instance from the expected result type. Decode errors can identify the path to the value that failed. The [JSON module](../../stdlib/json.eidos) also exposes lower-level operations on JSON values.

`Unicode.validPrefix(bytes)` counts the bytes in the longest valid UTF-8 prefix. A partial character at the end contributes no bytes.

```text
Json.At :: usize -> List(Json.Segment) -> Json.Reason -> Json.Error
Json.Boolean :: Json.Kind
Json.DepthLimit :: Json.Reason
Json.DuplicateKey :: Text -> Json.Reason
Json.Expected :: Text -> Json.Reason
Json.Field :: Text -> Json.Segment
Json.Index :: usize -> Json.Segment
Json.IntegerError :: Int.ParseError -> Json.Reason
Json.InvalidEscape :: Json.Reason
Json.InvalidNumber :: Json.Reason
Json.InvalidUnicode :: Json.Reason
Json.MissingField :: Text -> Json.Reason
Json.Null :: Json.Kind
Json.Number :: Json.Kind
Json.Object :: Json.Kind
Json.OutOfRange :: Json.Reason
Json.Sequence :: Json.Kind
Json.String :: Json.Kind
Json.TrailingInput :: Json.Reason
Json.TypeMismatch :: Text -> Json.Reason
Json.UnknownField :: Text -> Json.Reason
Json.UnknownVariant :: Text -> Json.Reason
Json.asArray :: Json.Value -> Result(Json.Error, Array(Json.Value))
Json.asBool :: Json.Value -> Result(Json.Error, bool)
Json.asDecimalWithLimit :: i32 -> Json.Value -> Result(Json.Error, Decimal.Decimal)
Json.asF32 :: Json.Value -> Result(Json.Error, f32)
Json.asF64 :: Json.Value -> Result(Json.Error, f64)
Json.asNumber :: Json.Value -> Result(Json.Error, Text)
Json.asText :: Json.Value -> Result(Json.Error, Text)
Json.bigInteger :: Json.Value -> Result(Json.Error, BigInt.BigInt)
Json.decode :: Text -> Result(Json.Error, a) where Deserialize(a)
Json.decodeArray :: Json.Value -> Result(Json.Error, Array(a)) where Deserialize(a)
Json.decodeField :: Text -> Json.Value -> Result(Json.Error, a) where Deserialize(a)
Json.decodeMapped :: Text -> List(Text) -> Option(() -> a) -> Json.Value -> Result(Json.Error, a) where Deserialize(a)
Json.decodeRecord :: Json.Value -> List(Text) -> (Json.Value -> Result(Json.Error, a)) -> Result(Json.Error, a)
Json.decodeTagged :: Json.Value -> (Text -> usize -> Json.Value -> Result(Json.Error, a)) -> Result(Json.Error, a)
Json.entries :: Json.Value -> Result(Json.Error, Array((Text, usize, Json.Value)))
Json.field :: Text -> Json.Value -> Result(Json.Error, Json.Value)
Json.integer :: Json.Value -> Result(Json.Error, a) where ScalarInteger(a)
Json.kind :: Json.Value -> Json.Kind
Json.offset :: Json.Error -> usize
Json.parse :: Text -> Result(Json.Error, Json.Value)
Json.parseWithDepth :: usize -> Text -> Result(Json.Error, Json.Value)
Json.path :: Json.Error -> Array(Json.Segment)
Json.position :: Json.Value -> usize
Json.prepend :: Json.Segment -> Json.Error -> Json.Error
Json.reason :: Json.Error -> Json.Reason
Json.render :: Json.Value -> Text
Unicode.EndOfInput :: usize -> Unicode.Error
Unicode.InvalidBoundary :: usize -> Unicode.Error
Unicode.InvalidScalar :: usize -> u32 -> Unicode.Error
Unicode.NFC :: Unicode.Form
Unicode.NFD :: Unicode.Form
Unicode.NFKC :: Unicode.Form
Unicode.NFKD :: Unicode.Form
Unicode.UnpairedSurrogate :: usize -> Unicode.Error
Unicode.appendScalar :: Array(u8) -> u32 -> Option(Array(u8))
Unicode.caseFold :: Text -> Text
Unicode.decodeAt :: Text -> usize -> Result(Unicode.Error, (u32, usize))
Unicode.foldScalars :: (a -> u32 ->{e1} a) -> a -> Text ->{e1} a
Unicode.fromScalar :: u32 -> Result(Unicode.Error, Text)
Unicode.fromScalars :: Array(u32) -> Result(Unicode.Error, Text)
Unicode.fromUtf16 :: Array(u16) -> Result(Unicode.Error, Text)
Unicode.graphemes :: Text -> Array(Text)
Unicode.graphemeCount :: Text -> usize
Unicode.foldGraphemes :: (a -> Text ->{e1} a) -> a -> Text ->{e1} a
Unicode.isScalar :: u32 -> bool
Unicode.validPrefix :: Array(u8) -> usize
Unicode.normalize :: Unicode.Form -> Text -> Text
Unicode.scalars :: Text -> Array(u32)
Unicode.surrogatePair :: u16 -> u16 -> Option(u32)
Unicode.toLower :: Text -> Text
Unicode.toUpper :: Text -> Text
Unicode.toUtf16 :: Text -> Array(u16)
deserialize :: Json.Value -> Result(Json.Error, a) where Deserialize(a)
```

## Options and results

The [Option and Result modules](../../stdlib/option_result.eidos) take the transformation or fallback before the container. Use `map` for a plain return value and `andThen` for a callback that returns another container. `Result.mapError` transforms only failures. If both inputs fail, `zip` and `zipWith` preserve the left error. Eidos evaluates arguments eagerly. Use `unwrapOrElse` or `orElse` to compute a fallback only when needed.

`Option.toResult` supplies an error for `None`. `Result.toOption` discards error information. Both `transpose` operations swap nested option and result types while preserving errors. Within a function, `?` returns early on `None` or `Err`.

```text
Option.andThen :: (a ->{e0} Option(b)) -> Option(a) ->{e0} Option(b)
Option.filter :: (a ->{e0} bool) -> Option(a) ->{e0} Option(a)
Option.flatten :: Option(Option(a)) -> Option(a)
Option.isNone :: Option(a) -> bool
Option.isSome :: Option(a) -> bool
Option.map :: (a ->{e0} b) -> Option(a) ->{e0} Option(b)
Option.orElse :: (() ->{e0} Option(a)) -> Option(a) ->{e0} Option(a)
Option.toResult :: a -> Option(b) -> Result(a, b)
Option.toResultElse :: (() ->{e0} a) -> Option(b) ->{e0} Result(a, b)
Option.transpose :: Option(Result(a, b)) -> Result(a, Option(b))
Option.unwrapOr :: a -> Option(a) -> a
Option.unwrapOrElse :: (() ->{e0} a) -> Option(a) ->{e0} a
Option.zip :: Option(a) -> Option(b) -> Option((a, b))
Option.zipWith :: (a -> b ->{e1} c) -> Option(a) -> Option(b) ->{e1} Option(c)
Result.andThen :: (a ->{e0} Result(b, c)) -> Result(b, a) ->{e0} Result(b, c)
Result.error :: Result(a, b) -> Option(a)
Result.flatten :: Result(a, Result(a, b)) -> Result(a, b)
Result.isErr :: Result(a, b) -> bool
Result.isOk :: Result(a, b) -> bool
Result.map :: (a ->{e0} b) -> Result(c, a) ->{e0} Result(c, b)
Result.mapError :: (a ->{e0} b) -> Result(a, c) ->{e0} Result(b, c)
Result.orElse :: (a ->{e0} Result(b, c)) -> Result(a, c) ->{e0} Result(b, c)
Result.toOption :: Result(a, b) -> Option(b)
Result.transpose :: Result(a, Option(b)) -> Option(Result(a, b))
Result.unwrapOr :: a -> Result(b, a) -> a
Result.unwrapOrElse :: (a ->{e0} b) -> Result(a, b) ->{e0} b
Result.zip :: Result(a, b) -> Result(a, c) -> Result(a, (b, c))
Result.zipWith :: (a -> b ->{e1} c) -> Result(d, a) -> Result(d, b) ->{e1} Result(d, c)
```

## Command line and text

`args` returns arguments in order. `println` adds a newline to the output of `print`. `trace` also returns its input. `show` produces display text and `parseInt` returns `None` on failure. In the [text module](../../stdlib/text.eidos), `slice` uses a half-open byte range, `fromBytes` validates UTF-8, and `jsonString` adds quotes and escapes control characters. Search and split functions take the pattern first.

Use `Text.lineCount(s)`, `Text.splitCount(p, s)` and `Unicode.graphemeCount(s)` for the sizes of `Text.lines(s)`, `Text.split(p, s)` and `Unicode.graphemes(s)`. To process each part in source order, use `Text.foldLines`, `Text.foldSplit` or `Unicode.foldGraphemes`. Each fold calls `step(accumulator, part)` with the same boundaries as the corresponding array operation. A final newline adds no extra line. Adjacent and trailing delimiters count as empty fields.

```eidos
main :: () {
    fields := "tea,,water,";
    lengths := Text.foldSplit(fn(n, field) { n + Text.byteLength(field) }, 0, ",", fields);
    (Text.lineCount("a\r\nb\n"), Text.splitCount(",", fields), lengths)
}
```

This returns `(2, 4, 8)`.

Here the callback only reads the byte length of each field. A native build can pass that length directly, avoiding a text allocation for each field. Look for `byte lengths only` in `--memory-report`. Callbacks that store fields still receive the text.

You can also count lines with `size(Text.lines(s))` or read the first trimmed field with `Text.split("|", " tea | milk ").map(Text.trim)[0]`. The latter returns `Some("tea")`. Native builds can skip the array in both expressions. Check `P301` in the [performance report](compiler.md#locate-costs-in-source-code).

```text
Text.byteLength :: Text -> usize
Text.bytes :: Text -> Array(u8)
Text.concat :: Array(Text) -> Text
Text.contains :: Text -> Text -> bool
Text.endsWith :: Text -> Text -> bool
Text.fromBytes :: Array(u8) -> Option(Text)
Text.isEmpty :: Text -> bool
Text.join :: Text -> Array(Text) -> Text
Text.jsonString :: Text -> Text
Text.lines :: Text -> Array(Text)
Text.lineCount :: Text -> usize
Text.foldLines :: (a -> Text ->{e1} a) -> a -> Text ->{e1} a
Text.replace :: Text -> Text -> Text -> Text
Text.scalarCount :: Text -> usize
Text.slice :: Text -> usize -> usize -> Option(Text)
Text.split :: Text -> Text -> Array(Text)
Text.splitCount :: Text -> Text -> usize
Text.foldSplit :: (a -> Text ->{e1} a) -> a -> Text -> Text ->{e1} a
Text.startsWith :: Text -> Text -> bool
Text.trim :: Text -> Text
args :: () ->{IO.Arguments} Array(Text)
parseInt :: Text -> Option(i32)
print :: a ->{IO.ConsoleWrite} ()
println :: a ->{IO.ConsoleWrite} ()
show :: a -> Text
trace :: a ->{IO.ConsoleWrite} a
```

## Arrays and lists

[Arrays](../../stdlib/array.eidos) and [lists](../../stdlib/list.eidos) search in input order. `foldLeft` and `foldRight` start at opposite ends. `mapReverse` stores results in reverse order. Both `get` and `Array.get` return `None` for an invalid index. `range` excludes the upper bound. `Array.modify` validates the index before calling its callback. `tryFold` and `tryMap` stop at the first error. `partitionPoint` requires all matching elements to form a prefix. `buildArray` confines the effect of `push` to its builder callback.

Use `Array.countBy` for a frequency table or `Array.foldBy` for one accumulator per key. Both return rows in first-seen order and skip the intermediate arrays of group members. For each input element, `foldBy` computes its key once and then calls `step(accumulator, item)` once. Each group starts with the supplied initial value. As with `groupBy`, each NaN forms its own group and signed zeros share a group.

```eidos
main :: () {
    xs := [7, 4, 3, 2, 5];
    byParity := x => x % 2;
    (Array.countBy(byParity, xs), Array.foldBy(byParity, fn(n, x) { n + x }, 0, xs))
}
```

The result is `([(1, 3), (0, 2)], [(1, 15), (0, 6)])`.

Use `Array.reduceBy` when the first item in each group can serve as its initial value. For the same input, `Array.reduceBy(byParity, fn(a, b) { a + b }, xs)` returns `[(1, 15), (0, 6)]`. It computes a key for every item and combines only the second and later items in each group. Empty input returns `[]`.

When a range feeds only `Array.countBy`, `Array.foldBy` or `Array.reduceBy`, native code can skip the range array. For example, `Array.countBy(x => x % 2, range(0, 5))` returns `[(0, 3), (1, 2)]`. The program still stores a result for each distinct key.

`Array.concat(left, right)` appends the second array in order. The native compiler can turn `fold(Array.append, left, right)` into the same bulk operation. Both inputs keep their original values wherever you still use them.

This program doubles the even numbers and returns their sum, `12`. The LLVM backend can combine the filter, integer projection and reduction in one traversal when only the sum is needed. If the program also uses the filtered array later, that array remains available.

```eidos
main :: () {
    xs := [1, 2, 3, 4];
    fold(fn(s, x) { s + x }, 0, map(x => x * 2, filter(x => x % 2 == 0, xs)))
}
```

```text
Array.all :: (a ->{e0} bool) -> Array(a) ->{e0} bool
Array.any :: (a ->{e0} bool) -> Array(a) ->{e0} bool
Array.append :: Array(a) -> a -> Array(a)
Array.concat :: Array(a) -> Array(a) -> Array(a)
Array.binarySearch :: a -> Array(a) -> Option(usize) where Ordered(a)
Array.distinct :: Array(a) -> Result(Dict.KeyError, Array(a)) where Hashable(a), Equatable(a)
Array.drop :: usize -> Array(a) -> Array(a)
Array.dropWhile :: (a ->{e0} bool) -> Array(a) ->{e0} Array(a)
Array.filterMap :: (a ->{e0} Option(b)) -> Array(a) ->{e0} Array(b)
Array.find :: (a ->{e0} bool) -> Array(a) ->{e0} Option(a)
Array.flatMap :: (a ->{e0} Array(b)) -> Array(a) ->{e0} Array(b)
Array.foldLeft :: (a -> b ->{e1} a) -> a -> Array(b) ->{e1} a
Array.foldRight :: (a -> b ->{e1} b) -> b -> Array(a) ->{e1} b
Array.get :: Array(a) -> usize -> Option(a)
Array.groupBy :: (a ->{e0} b) -> Array(a) ->{e0} Array((b, Array(a))) where Ordered(b)
Array.countBy :: (a ->{e0} b) -> Array(a) ->{e0} Array((b, usize)) where Ordered(b)
Array.foldBy :: (a ->{e0} b) -> (c -> a ->{e0} c) -> c -> Array(a) ->{e0} Array((b, c)) where Ordered(b)
Array.reduceBy :: (a ->{e0} b) -> (a -> a ->{e0} a) -> Array(a) ->{e0} Array((b, a)) where Ordered(b)
Array.isEmpty :: Array(a) -> bool
Array.lowerBound :: a -> Array(a) -> usize where Ordered(a)
Array.mapIndexed :: (usize -> a ->{e0} b) -> Array(a) ->{e0} Array(b)
Array.modify :: (a ->{e0} a) -> usize -> Array(a) ->{e0} Option(Array(a))
Array.partition :: (a ->{e0} bool) -> Array(a) ->{e0} (Array(a), Array(a))
Array.partitionPoint :: (a -> bool) -> Array(a) -> usize
Array.replace :: Array(a) -> usize -> a -> Option(Array(a))
Array.reverse :: Array(a) -> Array(a)
Array.scanLeft :: (a -> b ->{e1} a) -> a -> Array(b) ->{e1} Array(a)
Array.scanRight :: (a -> b ->{e1} b) -> b -> Array(a) ->{e1} Array(b)
Array.size :: Array(a) -> usize
Array.slice :: Array(a) -> usize -> usize -> Option(Array(a))
Array.sort :: Array(a) -> Array(a) where Ordered(a)
Array.sortBy :: (a ->{e0} b) -> Array(a) ->{e0} Array(a) where Ordered(b)
Array.span :: (a ->{e0} bool) -> Array(a) ->{e0} (Array(a), Array(a))
Array.take :: usize -> Array(a) -> Array(a)
Array.takeWhile :: (a ->{e0} bool) -> Array(a) ->{e0} Array(a)
Array.tryFold :: (a -> b ->{e1} Result(c, a)) -> a -> Array(b) ->{e1} Result(c, a)
Array.tryFold2 :: ((a, b, c) ->{e0} Result(d, a)) -> a -> Array(b) -> Array(c) ->{e0} Result(d, a)
Array.tryForEach :: (a ->{e0} Result(b, c)) -> Array(a) ->{e0} Result(b, ())
Array.tryMap :: (a ->{e0} Result(b, c)) -> Array(a) ->{e0} Result(b, Array(c))
Array.unzip :: Array((a, b)) -> (Array(a), Array(b))
Array.upperBound :: a -> Array(a) -> usize where Ordered(a)
Array.zip :: Array(a) -> Array(b) -> Array((a, b))
Array.zipWith :: (a -> b ->{e1} c) -> Array(a) -> Array(b) ->{e1} Array(c)
List.all :: (a ->{e0} bool) -> List(a) ->{e0} bool
List.any :: (a ->{e0} bool) -> List(a) ->{e0} bool
List.append :: List(a) -> a -> List(a)
List.drop :: usize -> List(a) -> List(a)
List.dropWhile :: (a ->{e0} bool) -> List(a) ->{e0} List(a)
List.filterMap :: (a ->{e0} Option(b)) -> List(a) ->{e0} List(b)
List.find :: (a ->{e0} bool) -> List(a) ->{e0} Option(a)
List.flatMap :: (a ->{e0} List(b)) -> List(a) ->{e0} List(b)
List.foldLeft :: (a -> b ->{e1} a) -> a -> List(b) ->{e1} a
List.foldRight :: (a -> b ->{e1} b) -> b -> List(a) ->{e1} b
List.fromArray :: Array(a) -> List(a)
List.get :: List(a) -> usize -> Option(a)
List.groupBy :: (a ->{e0} b) -> List(a) ->{e0} List((b, List(a))) where Ordered(b)
List.isEmpty :: List(a) -> bool
List.mapIndexed :: (usize -> a ->{e0} b) -> List(a) ->{e0} List(b)
List.mapReverse :: (a ->{e0} b) -> List(a) ->{e0} List(b)
List.partition :: (a ->{e0} bool) -> List(a) ->{e0} (List(a), List(a))
List.reverse :: List(a) -> List(a)
List.scanLeft :: (a -> b ->{e1} a) -> a -> List(b) ->{e1} List(a)
List.scanRight :: (a -> b ->{e1} b) -> b -> List(a) ->{e1} List(b)
List.size :: List(a) -> usize
List.sort :: List(a) -> List(a) where Ordered(a)
List.sortBy :: (a ->{e0} b) -> List(a) ->{e0} List(a) where Ordered(b)
List.span :: (a ->{e0} bool) -> List(a) ->{e0} (List(a), List(a))
List.take :: usize -> List(a) -> List(a)
List.takeWhile :: (a ->{e0} bool) -> List(a) ->{e0} List(a)
List.toArray :: List(a) -> Array(a)
List.unzip :: List((a, b)) -> (List(a), List(b))
List.zip :: List(a) -> List(b) -> List((a, b))
List.zipWith :: (a -> b ->{e1} c) -> List(a) -> List(b) ->{e1} List(c)
buildArray :: (Builder(a) ->{Build} ()) -> Array(a)
filter :: (a ->{e0} bool) -> Array(a) ->{e0} Array(a)
fold :: (a -> b ->{e1} a) -> a -> Array(b) ->{e1} a
get :: Array(a) -> i32 -> Option(a)
len :: Array(a) -> i32
push :: Builder(a) -> a ->{Build} ()
range :: i32 -> i32 -> Array(i32)
```

## Queues, maps and sets

`tryFold` visits elements in the same order as `foldLeft` and stops at the first `Err`. A queue visits the front first. A `Dict` or `Set` visits keys in ascending order. Do not rely on the traversal order of a hash map or hash set. An empty collection returns `Ok(start)` without calling the step function.

[Queues](../../stdlib/containers.eidos) are first in, first out. `dequeue` returns the front element and the remaining queue, or `None` for an empty queue. Operations cost amortized constant time when each step uses the latest version. An enqueue can copy the backing array if you keep the old queue. A dequeue occasionally copies the remaining elements to reclaim space.

Ordered maps and sets normally use persistent AVL trees. When a bulk-built integer dictionary is only used for point lookups, the LLVM backend can build an index into the key-value pairs. Long collision chains trigger a stable sort followed by binary search. The last value for a repeated key wins. Lookup, insertion and deletion follow a path of at most the tree height. An existing key receives the new value. Sets ignore duplicates. A NaN key has no total order, so fallible operations return `Err(InvalidKey)`. The compiler can warn with `W104` when `Dict.insert`, `Set.insert` or `Dict.update` may encounter a NaN. `entries`, `foldLeft` and set conversion to an array visit keys in ascending order. Queues, ordered maps and sets store their size.

```text
Dict.InvalidKey :: Dict.KeyError
Dict.contains :: Dict.Map(a, b) -> a -> bool where Ordered(a)
Dict.difference :: Dict.Map(a, b) -> Dict.Map(a, c) -> Dict.Map(a, b) where Ordered(a)
Dict.empty :: () -> Dict.Map(a, b)
Dict.entries :: Dict.Map(a, b) -> Array((a, b))
Dict.mapEntries :: (a -> b ->{e1} c) -> Dict.Map(a, b) ->{e1} Array(c)
Dict.filter :: (a -> b ->{e1} bool) -> Dict.Map(a, b) ->{e1} Dict.Map(a, b) where Ordered(a)
Dict.foldLeft :: (a -> b -> c ->{e2} a) -> a -> Dict.Map(b, c) ->{e2} a
Dict.tryFold :: (a -> b -> c ->{e2} Result(d, a)) -> a -> Dict.Map(b, c) ->{e2} Result(d, a)
Dict.fromArray :: Array((a, b)) -> Result(Dict.KeyError, Dict.Map(a, b)) where Ordered(a)
Dict.get :: Dict.Map(a, b) -> a -> Option(b) where Ordered(a)
Dict.insert :: Dict.Map(a, b) -> a -> b -> Dict.Map(a, b) where Ordered(a)
Dict.insertIfAbsent :: Dict.Map(a, b) -> a -> b -> Dict.Map(a, b) where Ordered(a)
Dict.intersection :: Dict.Map(a, b) -> Dict.Map(a, c) -> Dict.Map(a, b) where Ordered(a)
Dict.isEmpty :: Dict.Map(a, b) -> bool
Dict.keys :: Dict.Map(a, b) -> Array(a)
Dict.mapValues :: (a -> b ->{e1} c) -> Dict.Map(a, b) ->{e1} Dict.Map(a, c)
Dict.remove :: Dict.Map(a, b) -> a -> Dict.Map(a, b) where Ordered(a)
Dict.size :: Dict.Map(a, b) -> usize
Dict.tryGet :: Dict.Map(a, b) -> a -> Result(Dict.KeyError, Option(b)) where Ordered(a)
Dict.tryInsert :: Dict.Map(a, b) -> a -> b -> Result(Dict.KeyError, Dict.Map(a, b)) where Ordered(a)
Dict.tryInsertIfAbsent :: Dict.Map(a, b) -> a -> b -> Result(Dict.KeyError, Dict.Map(a, b)) where Ordered(a)
Dict.update :: Dict.Map(a, b) -> a -> (Option(b) ->{e2} Option(b)) ->{e2} Dict.Map(a, b) where Ordered(a)
Dict.updateWith :: Dict.Map(a, b) -> a -> b -> (b ->{e2} b) ->{e2} Dict.Map(a, b) where Ordered(a)
Dict.Map.update :: a -> b -> (b ->{e2} b) -> Dict.Map(a, b) ->{e2} Dict.Map(a, b) where Ordered(a)
Dict.tryUpdate :: Dict.Map(a, b) -> a -> (Option(b) ->{e2} Option(b)) ->{e2} Result(Dict.KeyError, Dict.Map(a, b)) where Ordered(a)
Dict.tryUpdateWith :: Dict.Map(a, b) -> a -> b -> (b ->{e2} Option(b)) ->{e2} Result(Dict.KeyError, Dict.Map(a, b)) where Ordered(a)
Dict.Map.tryUpdate :: a -> b -> (b ->{e2} Option(b)) -> Dict.Map(a, b) ->{e2} Result(Dict.KeyError, Dict.Map(a, b)) where Ordered(a)
Dict.tryRemove :: Dict.Map(a, b) -> a -> Result(Dict.KeyError, Dict.Map(a, b)) where Ordered(a)
Dict.unionWith :: (a -> a ->{e1} a) -> Dict.Map(b, a) -> Dict.Map(b, a) ->{e1} Dict.Map(b, a) where Ordered(b)
Dict.unite :: Dict.Map(a, b) -> Dict.Map(a, b) -> Dict.Map(a, b) where Ordered(a)
Dict.values :: Dict.Map(a, b) -> Array(b)
Queue.dequeue :: Queue.Queue(a) -> Option((a, Queue.Queue(a)))
Queue.empty :: () -> Queue.Queue(a)
Queue.enqueue :: Queue.Queue(a) -> a -> Queue.Queue(a)
Queue.foldLeft :: (a -> b ->{e1} a) -> a -> Queue.Queue(b) ->{e1} a
Queue.tryFold :: (a -> b ->{e1} Result(c, a)) -> a -> Queue.Queue(b) ->{e1} Result(c, a)
Queue.fromArray :: Array(a) -> Queue.Queue(a)
Queue.isEmpty :: Queue.Queue(a) -> bool
Queue.map :: (a ->{e0} b) -> Queue.Queue(a) ->{e0} Queue.Queue(b)
Queue.peek :: Queue.Queue(a) -> Option(a)
Queue.size :: Queue.Queue(a) -> usize
Queue.toArray :: Queue.Queue(a) -> Array(a)
Set.contains :: Set.Set(a) -> a -> bool where Ordered(a)
Set.difference :: Set.Set(a) -> Set.Set(a) -> Set.Set(a) where Ordered(a)
Set.empty :: () -> Set.Set(a)
Set.foldLeft :: (a -> b ->{e1} a) -> a -> Set.Set(b) ->{e1} a
Set.tryFold :: (a -> b ->{e1} Result(c, a)) -> a -> Set.Set(b) ->{e1} Result(c, a)
Set.fromArray :: Array(a) -> Result(Dict.KeyError, Set.Set(a)) where Ordered(a)
Set.insert :: Set.Set(a) -> a -> Set.Set(a) where Ordered(a)
Set.intersection :: Set.Set(a) -> Set.Set(a) -> Set.Set(a) where Ordered(a)
Set.isEmpty :: Set.Set(a) -> bool
Set.isSubset :: Set.Set(a) -> Set.Set(a) -> bool where Ordered(a)
Set.remove :: Set.Set(a) -> a -> Set.Set(a) where Ordered(a)
Set.size :: Set.Set(a) -> usize
Set.symmetricDifference :: Set.Set(a) -> Set.Set(a) -> Set.Set(a) where Ordered(a)
Set.toArray :: Set.Set(a) -> Array(a)
Set.tryContains :: Set.Set(a) -> a -> Result(Dict.KeyError, bool) where Ordered(a)
Set.tryInsert :: Set.Set(a) -> a -> Result(Dict.KeyError, Set.Set(a)) where Ordered(a)
Set.tryRemove :: Set.Set(a) -> a -> Result(Dict.KeyError, Set.Set(a)) where Ordered(a)
Set.unite :: Set.Set(a) -> Set.Set(a) -> Set.Set(a) where Ordered(a)
```

## Hash maps and hash sets

[Hash containers](../../stdlib/hash.eidos) accept a built-in hash function or a custom pure function. Equal keys must have the same hash. A collision alone does not establish equality. Probing checks neighboring slots, so heavy collisions can make lookup linear. Iteration order can change after updates. On the LLVM backend, a small update to a large shared table can copy just the affected pages and their index. The underlying table can keep replaced values alive. Updates to small tables, widespread changes and resizing can still copy the full table. Ordered maps and sets can reuse nodes that no other version needs. Earlier versions keep their original contents.

Use `counts.update(word, 0, n => n + 1)` with either an ordered map or a hash map. The map looks up the key once and supplies the initial value `0` only when the key is absent. The example returns `(Some(1), Some(2))`. The earlier count remains visible in the original map.

```eidos
main :: () {
    before := Dict.insert(Dict.empty(), "tea", 1);
    after := before.update("tea", 0, n => n + 1);
    (Dict.get(before, "tea"), Dict.get(after, "tea"))
}
```

Use `counts.tryUpdate(word, 0, n => Some(n + 1))` when the callback can decline the change. Returning `None` gives you the original map inside `Ok`. An absent key stays absent. Invalid keys skip the callback. The `tryUpdate` method reports `Err(Dict.InvalidKey)` and the `update` method keeps the original map. The function forms are `Dict.updateWith`, `Dict.tryUpdateWith`, `HashMap.updateWith` and `HashMap.tryUpdateWith`.

The three-argument functions `Dict.update`, `HashMap.update` and their `tryUpdate` variants take no initial value. Their callbacks receive an `Option` and **returning `None` removes an existing key**. Use `Dict.insertIfAbsent`, `Dict.tryInsertIfAbsent` or `HashMap.tryInsertIfAbsent` to fill a missing entry without overwriting one.

```text
Hash.bytes :: Array(u8) -> u64
Hash.integer :: a -> u64 where ScalarInteger(a)
HashMap.contains :: HashMap.Map(a, b) -> a -> bool where Equatable(a)
HashMap.difference :: HashMap.Map(a, b) -> HashMap.Map(a, c) -> HashMap.Map(a, b) where Equatable(a)
HashMap.empty :: () -> HashMap.Map(a, b) where Hashable(a)
HashMap.entries :: HashMap.Map(a, b) -> Array((a, b))
HashMap.mapEntries :: (a -> b ->{e1} c) -> HashMap.Map(a, b) ->{e1} Array(c)
HashMap.equal :: HashMap.Map(a, b) -> HashMap.Map(a, b) -> bool where Equatable(a), Equatable(b)
HashMap.filter :: (a -> b ->{e1} bool) -> HashMap.Map(a, b) ->{e1} HashMap.Map(a, b) where Equatable(a)
HashMap.foldLeft :: (a -> b -> c ->{e2} a) -> a -> HashMap.Map(b, c) ->{e2} a
HashMap.tryFold :: (a -> b -> c ->{e2} Result(d, a)) -> a -> HashMap.Map(b, c) ->{e2} Result(d, a)
HashMap.fromArray :: Array((a, b)) -> Result(Dict.KeyError, HashMap.Map(a, b)) where Equatable(a), Hashable(a)
HashMap.get :: HashMap.Map(a, b) -> a -> Option(b) where Equatable(a)
HashMap.intersection :: HashMap.Map(a, b) -> HashMap.Map(a, c) -> HashMap.Map(a, b) where Equatable(a)
HashMap.isEmpty :: HashMap.Map(a, b) -> bool
HashMap.size :: HashMap.Map(a, b) -> usize
HashMap.tryGet :: HashMap.Map(a, b) -> a -> Result(Dict.KeyError, Option(b)) where Equatable(a)
HashMap.tryInsert :: HashMap.Map(a, b) -> a -> b -> Result(Dict.KeyError, HashMap.Map(a, b)) where Equatable(a)
HashMap.tryInsertIfAbsent :: HashMap.Map(a, b) -> a -> b -> Result(Dict.KeyError, HashMap.Map(a, b)) where Equatable(a)
HashMap.update :: HashMap.Map(a, b) -> a -> (Option(b) ->{e2} Option(b)) ->{e2} HashMap.Map(a, b) where Equatable(a)
HashMap.updateWith :: HashMap.Map(a, b) -> a -> b -> (b ->{e2} b) ->{e2} HashMap.Map(a, b) where Equatable(a)
HashMap.Map.update :: a -> b -> (b ->{e2} b) -> HashMap.Map(a, b) ->{e2} HashMap.Map(a, b) where Equatable(a)
HashMap.tryUpdate :: HashMap.Map(a, b) -> a -> (Option(b) ->{e2} Option(b)) ->{e2} Result(Dict.KeyError, HashMap.Map(a, b)) where Equatable(a)
HashMap.tryUpdateWith :: HashMap.Map(a, b) -> a -> b -> (b ->{e2} Option(b)) ->{e2} Result(Dict.KeyError, HashMap.Map(a, b)) where Equatable(a)
HashMap.Map.tryUpdate :: a -> b -> (b ->{e2} Option(b)) -> HashMap.Map(a, b) ->{e2} Result(Dict.KeyError, HashMap.Map(a, b)) where Equatable(a)
HashMap.tryRemove :: HashMap.Map(a, b) -> a -> Result(Dict.KeyError, HashMap.Map(a, b)) where Equatable(a)
HashMap.unite :: HashMap.Map(a, b) -> HashMap.Map(a, b) -> HashMap.Map(a, b) where Equatable(a)
HashMap.withHasher :: (a -> u64) -> HashMap.Map(a, b)
HashSet.contains :: HashSet.Set(a) -> a -> bool where Equatable(a)
HashSet.difference :: HashSet.Set(a) -> HashSet.Set(a) -> HashSet.Set(a) where Equatable(a)
HashSet.empty :: () -> HashSet.Set(a) where Hashable(a)
HashSet.equal :: HashSet.Set(a) -> HashSet.Set(a) -> bool where Equatable(a)
HashSet.foldLeft :: (a -> b ->{e1} a) -> a -> HashSet.Set(b) ->{e1} a
HashSet.tryFold :: (a -> b ->{e1} Result(c, a)) -> a -> HashSet.Set(b) ->{e1} Result(c, a)
HashSet.fromArray :: Array(a) -> Result(Dict.KeyError, HashSet.Set(a)) where Equatable(a), Hashable(a)
HashSet.intersection :: HashSet.Set(a) -> HashSet.Set(a) -> HashSet.Set(a) where Equatable(a)
HashSet.isEmpty :: HashSet.Set(a) -> bool
HashSet.isSubset :: HashSet.Set(a) -> HashSet.Set(a) -> bool where Equatable(a)
HashSet.size :: HashSet.Set(a) -> usize
HashSet.symmetricDifference :: HashSet.Set(a) -> HashSet.Set(a) -> HashSet.Set(a) where Equatable(a)
HashSet.toArray :: HashSet.Set(a) -> Array(a)
HashSet.tryContains :: HashSet.Set(a) -> a -> Result(Dict.KeyError, bool) where Equatable(a)
HashSet.tryInsert :: HashSet.Set(a) -> a -> Result(Dict.KeyError, HashSet.Set(a)) where Equatable(a)
HashSet.tryRemove :: HashSet.Set(a) -> a -> Result(Dict.KeyError, HashSet.Set(a)) where Equatable(a)
HashSet.unite :: HashSet.Set(a) -> HashSet.Set(a) -> HashSet.Set(a) where Equatable(a)
HashSet.withHasher :: (a -> u64) -> HashSet.Set(a)
hash :: a -> u64 where Hashable(a)
```

## Graphs and nodes

`insert` returns the updated graph and a node ID. Keep the ID within versions of the same graph. `connect` adds a directed edge and ignores duplicates and stale IDs. `neighbors` filters deleted targets. `nodes` returns live nodes in slot order. `edges` preserves outgoing edge order per node. `size` counts live slots. `update` and `disconnect` check node generations. `transpose` preserves IDs and reverses live edges. The [graph example](../../examples/graph.eidos) demonstrates deletion and slot reuse.

```text
Graph.connect :: Graph(a) -> NodeId -> NodeId -> Graph(a)
Graph.contains :: Graph(a) -> NodeId -> bool
Graph.disconnect :: Graph(a) -> NodeId -> NodeId -> Graph(a)
Graph.edges :: Graph(a) -> Array((NodeId, NodeId))
Graph.empty :: () -> Graph(a)
Graph.foldLeft :: (a -> NodeId -> b ->{e1} a) -> a -> Graph(b) ->{e1} a
Graph.get :: Graph(a) -> NodeId -> Option(a)
Graph.hasEdge :: Graph(a) -> NodeId -> NodeId -> bool
Graph.insert :: Graph(a) -> a -> (Graph(a), NodeId)
Graph.neighbors :: Graph(a) -> NodeId -> Array(NodeId)
Graph.nodes :: Graph(a) -> Array(NodeId)
Graph.remove :: Graph(a) -> NodeId -> Graph(a)
Graph.size :: Graph(a) -> usize
Graph.transpose :: Graph(a) -> Graph(a)
Graph.update :: Graph(a) -> NodeId -> a -> Graph(a)
```

## Floating-point bit patterns

`Float.bits32` and `Float.bits64` return the IEEE 754 representation of a value. `Float.fromBits32` and `Float.fromBits64` interpret the same bits as a float. Use the matching width to preserve signed zero and NaN payloads when moving data between a float and an integer.

```text
Float.bits32 :: f32 -> u32
Float.bits64 :: f64 -> u64
Float.fromBits32 :: u32 -> f32
Float.fromBits64 :: u64 -> f64
```

## Exact binary floating-point encoding

[FloatFormat](../../stdlib/float_format.eidos) converts signed decimal or hexadecimal input directly to little-endian bytes. For example, `FloatFormat.encode(FloatFormat.extended80(), FloatFormat.NearestEven, "0x1p-16445")` returns `Ok` with a one followed by nine zero bytes. Use `encodeRatio` for a quotient of two signed `BigInt.BigInt` values. A zero denominator produces `Err(DivisionByZero)`. The encoder rounds once, after selecting the destination precision.

```text
FloatFormat.DivisionByZero :: FloatFormat.Error
FloatFormat.Format :: i32 -> i32 -> i32 -> bool -> FloatFormat.Format
FloatFormat.InvalidFormat :: FloatFormat.Error
FloatFormat.InvalidLiteral :: FloatFormat.Error
FloatFormat.NearestAway :: FloatFormat.Rounding
FloatFormat.NearestEven :: FloatFormat.Rounding
FloatFormat.OutOfRange :: FloatFormat.Error
FloatFormat.TowardNegative :: FloatFormat.Rounding
FloatFormat.TowardPositive :: FloatFormat.Rounding
FloatFormat.TowardZero :: FloatFormat.Rounding
FloatFormat.binary128 :: () -> FloatFormat.Format
FloatFormat.binary16 :: () -> FloatFormat.Format
FloatFormat.binary32 :: () -> FloatFormat.Format
FloatFormat.binary64 :: () -> FloatFormat.Format
FloatFormat.extended80 :: () -> FloatFormat.Format
FloatFormat.encode :: FloatFormat.Format -> FloatFormat.Rounding -> Text -> Result(FloatFormat.Error, Array(u8))
FloatFormat.encodeRatio :: FloatFormat.Format -> FloatFormat.Rounding -> BigInt.BigInt -> BigInt.BigInt -> Result(FloatFormat.Error, Array(u8))
```

Use `binary16()`, `binary32()`, `binary64()`, `extended80()` or `binary128()`. The 80-bit encoding includes the explicit integer bit and occupies ten bytes. The caller adds ABI padding. `Format(precision, minExponent, maxExponent, explicitInteger)` accepts 2 to 65536 significant bits including the leading bit and ordered normal exponent bounds from −65535 to 65535. Exponent code zero denotes zero and subnormals. Normal codes start at one. The next code after the last normal denotes infinity. The sign follows the exponent. Unused high bits are zero.

The modes are `NearestEven`, `NearestAway`, `TowardZero`, `TowardPositive` and `TowardNegative`. The nearest modes differ only on ties. Decimal input uses an optional `e` exponent. Hexadecimal input starts with `0x` and accepts a binary `p` exponent. Uppercase letters are accepted. Whitespace, suffixes and nonfinite spellings produce `InvalidLiteral`. Invalid parameters produce `InvalidFormat`. An intermediate exponent outside the implementation's integer range can produce `OutOfRange`.

## Arbitrary-precision integers

[`BigInt.BigInt`](../../stdlib/bigint.eidos) is a signed integer that grows at runtime. Use `BigInt.parse` for decimal text and `BigInt.fromInt` for an exact conversion from a fixed-width value. `BigInt.divRem` truncates the quotient toward zero. The remainder is zero or has the sign of the dividend. A zero divisor returns `Err(BigInt.DivisionByZero)`. See the [arithmetic and serialization example](../../examples/bigint.eidos).

```text
BigInt.DivisionByZero :: BigInt.DivisionError
BigInt.abs :: BigInt.BigInt -> BigInt.BigInt
BigInt.add :: BigInt.BigInt -> BigInt.BigInt -> BigInt.BigInt
BigInt.checkedCast :: BigInt.BigInt -> Option(a) where ScalarInteger(a)
BigInt.compare :: BigInt.BigInt -> BigInt.BigInt -> i32
BigInt.divRem :: BigInt.BigInt -> BigInt.BigInt -> Result(BigInt.DivisionError, (BigInt.BigInt, BigInt.BigInt))
BigInt.divide :: BigInt.BigInt -> BigInt.BigInt -> Result(BigInt.DivisionError, BigInt.BigInt)
BigInt.fromInt :: a -> BigInt.BigInt where ScalarInteger(a)
BigInt.isNegative :: BigInt.BigInt -> bool
BigInt.isZero :: BigInt.BigInt -> bool
BigInt.multiply :: BigInt.BigInt -> BigInt.BigInt -> BigInt.BigInt
BigInt.negate :: BigInt.BigInt -> BigInt.BigInt
BigInt.parse :: Text -> Result(Int.ParseError, BigInt.BigInt)
BigInt.remainder :: BigInt.BigInt -> BigInt.BigInt -> Result(BigInt.DivisionError, BigInt.BigInt)
BigInt.saturatingCast :: BigInt.BigInt -> a where ScalarInteger(a)
BigInt.subtract :: BigInt.BigInt -> BigInt.BigInt -> BigInt.BigInt
BigInt.timesPowerOfTen :: BigInt.BigInt -> usize -> BigInt.BigInt
BigInt.toText :: BigInt.BigInt -> Text
BigInt.wrapCast :: BigInt.BigInt -> a where ScalarInteger(a)
BigInt.zero :: () -> BigInt.BigInt
```

## Arbitrary-precision decimals

[Decimal](../../stdlib/decimal.eidos) stores an integer coefficient and a scale. Addition and subtraction preserve the larger input scale. Multiplication adds the scales. Use `Decimal.divide` or `Decimal.rescale` to specify a scale and `Decimal.roundSignificant` to specify a number of significant digits. See the [rounding rules](arithmetic.md).

```text
Decimal.AwayFromZero :: Decimal.Rounding
Decimal.Ceiling :: Decimal.Rounding
Decimal.DivisionByZero :: Decimal.Error
Decimal.EmptyInput :: Decimal.Error
Decimal.Exact :: Decimal.Rounding
Decimal.Floor :: Decimal.Rounding
Decimal.HalfDown :: Decimal.Rounding
Decimal.HalfEven :: Decimal.Rounding
Decimal.HalfUp :: Decimal.Rounding
Decimal.Inexact :: Decimal.Error
Decimal.InvalidDigit :: usize -> Decimal.Error
Decimal.Overflow :: Decimal.Error
Decimal.ScaleOverflow :: Decimal.Error
Decimal.TowardZero :: Decimal.Rounding
Decimal.ZeroPrecision :: Decimal.Error
Decimal.abs :: Decimal.Decimal -> Decimal.Decimal
Decimal.add :: Decimal.Decimal -> Decimal.Decimal -> Decimal.Decimal
Decimal.coefficient :: Decimal.Decimal -> BigInt.BigInt
Decimal.compare :: Decimal.Decimal -> Decimal.Decimal -> i32
Decimal.divide :: Decimal.Decimal -> Decimal.Decimal -> usize -> Decimal.Rounding -> Result(Decimal.Error, Decimal.Decimal)
Decimal.fromBigInt :: BigInt.BigInt -> Decimal.Decimal
Decimal.fromInt :: a -> Decimal.Decimal where ScalarInteger(a)
Decimal.multiply :: Decimal.Decimal -> Decimal.Decimal -> Result(Decimal.Error, Decimal.Decimal)
Decimal.negate :: Decimal.Decimal -> Decimal.Decimal
Decimal.parse :: Text -> Result(Decimal.Error, Decimal.Decimal)
Decimal.rescale :: Decimal.Decimal -> usize -> Decimal.Rounding -> Result(Decimal.Error, Decimal.Decimal)
Decimal.roundSignificant :: Decimal.Decimal -> usize -> Decimal.Rounding -> Result(Decimal.Error, Decimal.Decimal)
Decimal.scale :: Decimal.Decimal -> usize
Decimal.scaleByPowerOfTen :: Decimal.Decimal -> i32 -> Result(Decimal.Error, Decimal.Decimal)
Decimal.subtract :: Decimal.Decimal -> Decimal.Decimal -> Decimal.Decimal
Decimal.toBigInt :: Decimal.Decimal -> Decimal.Rounding -> Result(Decimal.Error, BigInt.BigInt)
Decimal.toInt :: Decimal.Decimal -> Decimal.Rounding -> Result(Decimal.Error, a) where ScalarInteger(a)
Decimal.toText :: Decimal.Decimal -> Text
```

## Numbers and vectors

The [integer conversion example](../../examples/integer_bytes.eidos) covers parsing, byte order and three narrowing policies. `ScalarInteger(a)` constrains a scalar integer. The result type determines signedness and width. `Int.ParseError` distinguishes empty input, an invalid digit, overflow and a minus sign on an unsigned value. The [arithmetic guide](arithmetic.md) covers error offsets and padding bits.

Checked operations return `None` on overflow. Saturating operations clamp to the target range. `fma` rounds the product and sum once. The [SIMD example](../../examples/simd.eidos) shows splats, lane selection and conversions. `load` returns `None` if too few elements remain.

`Int.toF32` rounds a fixed-width integer directly to the nearest binary32 value. Ties go to the even significand. For example, `16777217` rounds to `16777216.0` and `16777219` rounds to `16777220.0`. Overflow produces signed infinity. `Int.toF32Vector` applies the same rule independently to each lane, preserving the lane count. Neither operation rounds through binary64.

```text
Ord.clamp :: a -> a -> a -> Option(a) where Ordered(a)
Ord.max :: a -> a -> a where Ordered(a)
Ord.min :: a -> a -> a where Ordered(a)
Int.EmptyInput :: Int.ParseError
Int.InvalidDigit :: usize -> Int.ParseError
Int.NegativeUnsigned :: Int.ParseError
Int.Overflow :: usize -> Int.ParseError
Int.bitAnd :: a -> a -> a where ScalarInteger(a)
Int.bitNot :: a -> a where ScalarInteger(a)
Int.bitOr :: a -> a -> a where ScalarInteger(a)
Int.bitXor :: a -> a -> a where ScalarInteger(a)
Int.checkedAbs :: a -> Option(a) where ScalarInteger(a)
Int.checkedCast :: a -> Option(b) where ScalarInteger(a), ScalarInteger(b)
Int.checkedPow :: a -> usize -> Option(a) where ScalarInteger(a)
Int.fromBytesBE :: Array(u8) -> Option(a) where ScalarInteger(a)
Int.fromBytesLE :: Array(u8) -> Option(a) where ScalarInteger(a)
Int.gcd :: a -> a -> Option(a) where ScalarInteger(a)
Int.lcm :: a -> a -> Option(a) where ScalarInteger(a)
Int.maxValue :: () -> a where ScalarInteger(a)
Int.minValue :: () -> a where ScalarInteger(a)
Int.parse :: Text -> Result(Int.ParseError, a) where ScalarInteger(a)
Int.pow :: a -> usize -> a where ScalarInteger(a)
Int.saturatingCast :: a -> b where ScalarInteger(a), ScalarInteger(b)
Int.shiftLeft :: a -> usize -> a where ScalarInteger(a)
Int.shiftRight :: a -> usize -> a where ScalarInteger(a)
Int.sqrt :: a -> Option(a) where ScalarInteger(a)
Int.toBytesBE :: a -> Array(u8) where ScalarInteger(a)
Int.toBytesLE :: a -> Array(u8) where ScalarInteger(a)
Int.toF32 :: a -> f32 where ScalarInteger(a)
Int.toF32Vector :: Simd(a, n) -> Simd(f32, n) where ScalarInteger(a)
Int.width :: a -> usize where ScalarInteger(a)
Int.wrapCast :: a -> b where ScalarInteger(a), ScalarInteger(b)
checkedAdd :: a -> a -> Option(a) where Integer(a)
checkedMul :: a -> a -> Option(a) where Integer(a)
checkedSub :: a -> a -> Option(a) where Integer(a)
fma :: a -> a -> a -> a where Floating(a)
lanes :: Simd(a, b) -> Array(a)
load :: Array(a) -> usize -> Option(Simd(a, b))
saturatingAdd :: a -> a -> a where Integer(a)
saturatingMul :: a -> a -> a where Integer(a)
saturatingSub :: a -> a -> a where Integer(a)
select :: Mask(a) -> Simd(b, a) -> Simd(b, a) -> Simd(b, a)
splat :: a -> Simd(a, b)
```

## Dates, time and time zones

The [calendar example](../../examples/calendar.eidos) converts a Unix timestamp to local time. Offsets from UTC are in seconds. The date and time constructors report invalid components separately.

```text
Calendar.InvalidDate :: Calendar.Error
Calendar.InvalidOffset :: Calendar.Error
Calendar.InvalidTime :: Calendar.Error
Calendar.InvalidTransition :: usize -> Calendar.Error
Calendar.OutOfRange :: Calendar.Error
Calendar.addDays :: Calendar.Date -> i32 -> Result(Calendar.Error, Calendar.Date)
Calendar.date :: i32 -> i32 -> i32 -> Result(Calendar.Error, Calendar.Date)
Calendar.datePart :: Calendar.DateTime -> Calendar.Date
Calendar.dateTime :: Calendar.Date -> i32 -> i32 -> i32 -> i32 -> i32 -> Result(Calendar.Error, Calendar.DateTime)
Calendar.dayOfYear :: Calendar.Date -> i32
Calendar.daysBetween :: Calendar.Date -> Calendar.Date -> i32
Calendar.daysInMonth :: i32 -> i32 -> Result(Calendar.Error, i32)
Calendar.fromUnixMillis :: i64 -> i32 -> Result(Calendar.Error, Calendar.DateTime)
Calendar.isLeapYear :: i32 -> bool
Calendar.parts :: Calendar.Date -> (i32, i32, i32)
Calendar.timeParts :: Calendar.DateTime -> (i32, i32, i32, i32, i32)
Calendar.toUnixMillis :: Calendar.DateTime -> i64
Calendar.weekday :: Calendar.Date -> i32
Clock.monotonicNanos :: () ->{IO.Clock} Option(u64)
Clock.unixMillis :: () ->{IO.Clock} Option(i64)
TimeZone.at :: TimeZone.Zone -> i64 -> Result(Calendar.Error, Calendar.DateTime)
TimeZone.fixed :: i32 -> Result(Calendar.Error, TimeZone.Zone)
TimeZone.fromTransitions :: i32 -> Array((i64, i32)) -> Result(Calendar.Error, TimeZone.Zone)
TimeZone.named :: Text -> Option(TimeZone.Zone)
TimeZone.offsetAt :: TimeZone.Zone -> i64 -> i32
TimeZone.utc :: () -> TimeZone.Zone
TimeZone.version :: () -> Text
```

## Random numbers

The [random module](../../stdlib/random.eidos) passes generator state explicitly. Supply a fixed seed to reproduce a sequence, or request a seed from the host with `Random.fromSystem`.

```text
Random.below :: u64 -> Random.State -> Option((u64, Random.State))
Random.choose :: Array(a) -> Random.State -> Option((a, Random.State))
Random.fromSystem :: () ->{IO.Entropy} Option(Random.State)
Random.nextBool :: Random.State -> (bool, Random.State)
Random.nextU64 :: Random.State -> (u64, Random.State)
Random.seed :: u64 -> Random.State
Random.shuffle :: Array(a) -> Random.State -> (Array(a), Random.State)
Random.systemSeed :: () ->{IO.Entropy} Option(u64)
```

## Environment, directories and processes

Use `Process.runTool(program, args)` when the parent needs its own input and output for a protocol. The child sees end of input. Both its output and its diagnostics go to the parent's standard error. `Process.captureToFile(program, args, path)` also closes input, sends standard output to a new file and leaves diagnostics on standard error. An existing destination causes an error.

An entry can return [`Process.status(code)`](compiler.md#entry-point-types) to select an exit code. The function constructs a value and lets normal cleanup finish. `Process.run` reports the actual outcome of a child process.

`Process.id()` returns the current process ID. `Thread.sleepMillis(ms)` blocks the calling thread for a scheduler-dependent interval. Both require an operating system. The [freestanding LLVM backend](compiler.md) supports them on Windows and Linux without a C runtime.

[System operations](../../stdlib/system.eidos) report invalid input, permissions, path and encoding failures through `System.Error`. `Env.lookup` distinguishes a missing variable, `Ok(None)`, from an empty value, `Ok(Some(""))`.

`Console.readBytes` reads the requested byte count from standard input or returns the bytes received before EOF. Negative counts and read errors return `None`. `Console.writeBytes` and `Console.errorBytes` write binary data to standard output and standard error respectively. Their text counterparts use UTF-8.

```text
Console.readBytes :: i32 ->{IO.ConsoleRead} Option(Array(u8))
Console.writeBytes :: Array(u8) ->{IO.ConsoleWrite} bool
Console.errorBytes :: Array(u8) ->{IO.ConsoleWrite} bool
Console.writeText :: Text ->{IO.ConsoleWrite} bool
Console.errorText :: Text ->{IO.ConsoleWrite} bool
Directory.create :: Text ->{IO.FileWrite} Result(System.Error, ())
Directory.current :: () ->{IO.Environment} Result(System.Error, Text)
Directory.list :: Text ->{IO.FileRead} Result(System.Error, Array(Text))
Directory.removeEmpty :: Text ->{IO.FileWrite} Result(System.Error, ())
Env.get :: Text ->{IO.Environment} Result(System.Error, Text)
Env.lookup :: Text ->{IO.Environment} Result(System.Error, Option(Text))
Process.Exited :: u32 -> Process.Exit
Process.Signaled :: i32 -> Process.Exit
Process.id :: () ->{IO.Process} u32
Process.run :: Text -> Array(Text) ->{IO.Process} Result(System.Error, Process.Exit)
Process.runToFile :: Text -> Array(Text) -> Text ->{IO.FileWrite, IO.Process} Result(System.Error, Process.Exit)
Process.runTool :: Text -> Array(Text) ->{IO.Process} Result(System.Error, Process.Exit)
Process.captureToFile :: Text -> Array(Text) -> Text ->{IO.FileWrite, IO.Process} Result(System.Error, Process.Exit)
Process.status :: u8 -> Process.Status
Thread.sleepMillis :: u32 ->{IO.Sleep} ()
System.AlreadyExists :: System.Error
System.InvalidArgument :: System.Error
System.InvalidEncoding :: System.Error
System.InvalidName :: System.Error
System.InvalidPath :: System.Error
System.NotDirectory :: System.Error
System.NotEmpty :: System.Error
System.NotFound :: System.Error
System.Other :: System.Error
System.PermissionDenied :: System.Error
System.Unavailable :: System.Error
```

## Native memory

[Memory.Address](../../stdlib/memory.eidos) is an opaque base address and remaining byte count. Creating a region or extracting its address requires `unsafe`. The caller must guarantee live, initialized RAM for the lifetime of all copies and prevent conflicting access. The constructor rejects null, empty, and overflowing ranges. Offsets are in bytes and must stay strictly inside the range. Reads return `None` and writes return `false` for out-of-bounds or misaligned accesses. Access requires freestanding LLVM. Use `Mmio` for device registers.

[Native callbacks](compiler.md#native-callbacks-in-applications) carry the signature of an exported function in the opaque type `Memory.FunctionAddress(f)`. Use `Memory.functionValue` inside `unsafe` to extract the machine address. The integer no longer carries the signature. Check the receiving C interface, unregister the callback and wait for in-flight calls to finish before unloading the module.

Use `Memory.withView` in an `unsafe` block to borrow a readable native buffer. The caller keeps it valid until the callback returns. The compiler rejects attempts to return the view, store it or capture it in an escaping closure. Invalid regions skip the callback and return `None`.

In [standalone mode](compiler.md#standalone-programs-on-windows-and-linux), `Memory.withPages` requests virtual memory directly from the OS. `Memory.withBuffer` uses a [general allocator](../../runtime/native/heap.eidos) that pools small blocks in 64 KiB regions. Both take a byte count and lend zeroed storage aligned to at least 16 bytes. Zero size and allocation failures skip the callback and return `None`.

The compiler prevents `Memory.Block` from escaping the callback. The runtime releases the storage when the callback returns. Reads and writes check bounds and natural alignment.

The [native allocator](../../runtime/native/heap.eidos) retains the last available page in each of 10 size classes for reuse. Small allocations can retain up to 640 KiB of empty pages. The allocator can also keep up to 15 larger mappings with a combined requested size of at most 2,573,248 bytes before OS page rounding. `Memory.withBuffer` zeroes reused storage before invoking the callback.

```text
Memory.functionValue :: Memory.FunctionAddress(f) -> usize
Memory.withBuffer :: usize -> (Memory.Block ->{e0} a) ->{IO.Memory, ..e0} Option(a)
Memory.withPages :: usize -> (Memory.Block ->{e0} a) ->{IO.Memory, ..e0} Option(a)
Memory.blockRead8 :: Memory.Block -> usize ->{IO.Memory} Option(u8)
Memory.blockWrite8 :: Memory.Block -> usize -> u8 ->{IO.Memory} bool
Memory.blockRead16 :: Memory.Block -> usize ->{IO.Memory} Option(u16)
Memory.blockWrite16 :: Memory.Block -> usize -> u16 ->{IO.Memory} bool
Memory.blockRead32 :: Memory.Block -> usize ->{IO.Memory} Option(u32)
Memory.blockWrite32 :: Memory.Block -> usize -> u32 ->{IO.Memory} bool
Memory.blockRead64 :: Memory.Block -> usize ->{IO.Memory} Option(u64)
Memory.blockWrite64 :: Memory.Block -> usize -> u64 ->{IO.Memory} bool
Memory.withView :: usize -> usize -> (Memory.View ->{e0} a) ->{e0} Option(a)
Memory.viewRead8 :: Memory.View -> usize ->{IO.Memory} Option(u8)
Memory.viewRead16 :: Memory.View -> usize ->{IO.Memory} Option(u16)
Memory.viewRead32 :: Memory.View -> usize ->{IO.Memory} Option(u32)
Memory.viewRead64 :: Memory.View -> usize ->{IO.Memory} Option(u64)
Memory.offset :: Memory.Address -> usize -> Option(Memory.Address)
Memory.region :: usize -> usize -> Option(Memory.Address)
Memory.size :: Memory.Address -> usize
Memory.value :: Memory.Address -> usize
Memory.read8 :: Memory.Address -> usize ->{IO.Memory} Option(u8)
Memory.read16 :: Memory.Address -> usize ->{IO.Memory} Option(u16)
Memory.read32 :: Memory.Address -> usize ->{IO.Memory} Option(u32)
Memory.read64 :: Memory.Address -> usize ->{IO.Memory} Option(u64)
Memory.write8 :: Memory.Address -> usize -> u8 ->{IO.Memory} bool
Memory.write16 :: Memory.Address -> usize -> u16 ->{IO.Memory} bool
Memory.write32 :: Memory.Address -> usize -> u32 ->{IO.Memory} bool
Memory.write64 :: Memory.Address -> usize -> u64 ->{IO.Memory} bool
```

## Processor and device registers

Hosted programs can use `Cpu.spinHint()` and `Cpu.memoryBarrier()`. The remaining operations require an `unsafe` block and a bare-metal LLVM target. Passing `--freestanding` on a hosted target keeps these restrictions in place. [The board example](compiler.md#bare-metal-programming) isolates the hardware operations inside driver modules.

`Mmio` performs a volatile access at the specified width. The caller must supply a mapped, naturally aligned address and the correct access width and permissions for the device. Volatile access alone provides no atomicity or ordering guarantee. Use the barriers required by the device. `IoPort` requires x86_64. Interrupt control changes the maskable interrupt flag on x86_64 or the IRQ mask on AArch64. Install valid handlers before enabling interrupts.

```text
Cpu.disableInterrupts :: () ->{IO.Hardware} ()
Cpu.enableInterrupts :: () ->{IO.Hardware} ()
Cpu.memoryBarrier :: () ->{IO.Hardware} ()
Cpu.spinHint :: () ->{IO.Hardware} ()
Cpu.waitForInterrupt :: () ->{IO.Hardware} ()
IoPort.read8 :: u16 ->{IO.Hardware} u8
IoPort.read16 :: u16 ->{IO.Hardware} u16
IoPort.read32 :: u16 ->{IO.Hardware} u32
IoPort.write8 :: u16 -> u8 ->{IO.Hardware} ()
IoPort.write16 :: u16 -> u16 ->{IO.Hardware} ()
IoPort.write32 :: u16 -> u32 ->{IO.Hardware} ()
Mmio.read8 :: usize ->{IO.Hardware} u8
Mmio.read16 :: usize ->{IO.Hardware} u16
Mmio.read32 :: usize ->{IO.Hardware} u32
Mmio.read64 :: usize ->{IO.Hardware} u64
Mmio.write8 :: usize -> u8 ->{IO.Hardware} ()
Mmio.write16 :: usize -> u16 ->{IO.Hardware} ()
Mmio.write32 :: usize -> u32 ->{IO.Hardware} ()
Mmio.write64 :: usize -> u64 ->{IO.Hardware} ()
```

## Paths

[Path operations](../../stdlib/path.eidos) interpret text using the specified path rules. The functions are pure and can run at compile time.

```text
Path.DevicePath :: Path.Error
Path.InvalidPath :: Path.Error
Path.InvalidShare :: Path.Error
Path.Posix :: Path.Style
Path.Windows :: Path.Style
Path.extension :: Path.Style -> Text -> Result(Path.Error, Option(Text))
Path.fileName :: Path.Style -> Text -> Result(Path.Error, Option(Text))
Path.isAbsolute :: Path.Style -> Text -> Result(Path.Error, bool)
Path.join :: Path.Style -> Text -> Text -> Result(Path.Error, Text)
Path.normalize :: Path.Style -> Text -> Result(Path.Error, Text)
Path.parent :: Path.Style -> Text -> Result(Path.Error, Option(Text))
Path.separator :: Path.Style -> Text
```

## Files, parallel computation and foreign callbacks

You can pass `File.Reader` or `File.Writer` to a named helper, including one in another module. The compiler checks each direct call and requires all arguments at once. This program reads up to eight bytes and closes the file when `readHeader` returns.

```eidos
readHeader :: (file) => File.tryReadBytes(file, 8);
main :: () => File.tryWithRead("packet.bin", readHeader);
```

Returning a handle, storing it in a container, capturing it in an ordinary closure or a task, or passing it through an indirect call produces `E402`. If you need a transferable read operation, use `File.withByteReader`.

Scoped file handles close when the callback returns. Simple reads and writes report failure as `None` and `false` respectively. The `try` variants return structured errors. `Parallel.join` returns the results of two pure callbacks in argument order. Foreign callbacks use registered handles. `withRegistered` unregisters the handle when the user callback returns.

[File metadata](../../stdlib/file.eidos) comes from one open handle. `metadata` and `modifiedTime` follow symbolic links. `symlinkMetadata` inspects the final link itself, even when its target has disappeared. `File.Metadata` exposes `size` in bytes as `u64`, `modified` as `File.Timestamp` and the Boolean fields `isFile`, `isDirectory` and `isSymlink`. For other file kinds all three can be false. `seconds` is a signed `i64` count since the Unix epoch, rounded down. `nanoseconds` is a `u32` from 0 through 999999999. File system resolution can be coarser. An empty path or embedded NUL returns `System.InvalidPath`. A missing file returns `System.NotFound`.

Use `File.foldLines` to read a UTF-8 file one line at a time. It follows the splitting rules of `Text.lines` and processes the final line even without a terminating newline. An empty file returns the initial value inside `Ok`. This program counts nonempty lines.

```eidos
main :: () {
    File.foldLines("input.txt", fn(n, line) {
        match (line) {
            ("") => n,
            (_) => n + 1,
        }
    }, 0)
}
```

The reader uses 65,536-byte chunks by default. Memory for the unfinished line can grow with the length of that line. `File.tryFoldLines` stops invoking the callback at its first `Err`. `File.tryFoldLinesSized` lets you choose the chunk size in bytes and rejects zero with `Err(File.InvalidCount)`. Malformed UTF-8 produces `Err(File.InvalidUtf8(offset))` at a zero-based byte offset from the start of the file. Effects from callbacks on earlier complete lines remain visible.

```text
Callback.invokeScoped :: Callback.Scoped(a ->{e0} b) -> a ->{FFI, ..e0} Option(b)
Callback.invoke :: Callback(a ->{e0} b) -> a ->{FFI, ..e0} Option(b)
Callback.register :: (a ->{e0} b) ->{FFI} Option(Callback(a ->{e0} b))
Callback.unregister :: Callback(a ->{e0} b) ->{FFI} bool
Callback.withScoped :: (a ->{e0} b) -> (Callback.Scoped(a ->{e0} b) ->{e3} c) ->{FFI, ..e3} Option(c)
Callback.withRegistered :: (a ->{e0} b) -> (Callback(a ->{e0} b) ->{e3} c) ->{FFI, ..e3} Option(c)
File.AlreadyExists :: File.Error
File.CloseFailed :: File.Error
File.InvalidCount :: File.Error
File.InvalidPath :: File.Error
File.InvalidUtf8 :: usize -> File.Error
File.NotFound :: File.Error
File.OpenFailed :: File.Error
File.PermissionDenied :: File.Error
File.ReadFailed :: File.Error
File.WriteFailed :: File.Error
File.Metadata :: u64 -> File.Timestamp -> bool -> bool -> bool -> File.Metadata
File.Timestamp :: i64 -> u32 -> File.Timestamp
File.canonicalPath :: Text ->{IO.FileRead} Result(System.Error, Text)
File.foldBytes :: File.Reader -> i32 -> (a -> Array(u8) ->{e} a) -> a ->{IO.FileRead, ..e} Option(a)
File.foldLines :: Text -> (a -> Text ->{e1} a) -> a ->{IO.FileRead, ..e1} Result(File.Error, a)
File.identity :: Text ->{IO.FileRead} Result(System.Error, Text)
File.metadata :: Text ->{IO.FileRead} Result(System.Error, File.Metadata)
File.modifiedTime :: Text ->{IO.FileRead} Result(System.Error, File.Timestamp)
File.symlinkMetadata :: Text ->{IO.FileRead} Result(System.Error, File.Metadata)
File.prepareEdit :: Text -> Text ->{IO.FileRead, IO.FileWrite} Result(System.Error, ())
File.publish :: Text -> Text ->{IO.FileWrite} Result(System.Error, ())
File.readAllBytes :: Text ->{IO.FileRead} Result(File.Error, Array(u8))
File.readAllText :: Text ->{IO.FileRead} Result(File.Error, Text)
File.readBytes :: File.Reader -> i32 ->{IO.FileRead} Option(Array(u8))
File.readText :: File.Reader ->{IO.FileRead} Option(Text)
File.remove :: Text ->{IO.FileWrite} Result(System.Error, ())
File.replace :: Text -> Text ->{IO.FileWrite} Result(System.Error, ())
File.sync :: Text ->{IO.FileWrite} Result(System.Error, ())
File.tryFoldBytes :: File.Reader -> usize -> (a -> Array(u8) ->{e} Result(File.Error, a)) -> a ->{IO.FileRead, ..e} Result(File.Error, a)
File.tryFoldLines :: Text -> (a -> Text ->{e1} Result(File.Error, a)) -> a ->{IO.FileRead, ..e1} Result(File.Error, a)
File.tryFoldLinesSized :: Text -> usize -> (a -> Text ->{e1} Result(File.Error, a)) -> a ->{IO.FileRead, ..e1} Result(File.Error, a)
File.tryReadBytes :: File.Reader -> usize ->{IO.FileRead} Result(File.Error, Array(u8))
File.tryReadText :: File.Reader ->{IO.FileRead} Result(File.Error, Text)
File.tryWithCreate :: Text -> (File.Writer ->{e} Result(File.Error, a)) ->{IO.FileWrite, ..e} Result(File.Error, a)
File.tryWithRead :: Text -> (File.Reader ->{e} Result(File.Error, a)) ->{IO.FileRead, ..e} Result(File.Error, a)
File.tryWithWrite :: Text -> (File.Writer ->{e} Result(File.Error, a)) ->{IO.FileWrite, ..e} Result(File.Error, a)
File.tryWriteBytes :: File.Writer -> Array(u8) ->{IO.FileWrite} Result(File.Error, ())
File.tryWriteText :: File.Writer -> Text ->{IO.FileWrite} Result(File.Error, ())
File.withByteReader :: Text -> ((Option(usize) ->{IO.FileRead, IO.Shared, IO.Sleep} Result(File.Error, Array(u8))) ->{e0} Result(File.Error, a)) ->{IO.FileRead, IO.Shared, IO.Sleep, ..e0} Result(File.Error, a)
File.withByteWriter :: Text -> bool -> ((Array(u8) ->{IO.FileWrite, IO.Shared, IO.Sleep} Result(File.Error, ())) ->{e0} Result(File.Error, a)) ->{IO.FileWrite, IO.Shared, IO.Sleep, ..e0} Result(File.Error, a)
File.withCreate :: Text -> (File.Writer ->{e} a) ->{IO.FileWrite, ..e} Option(a)
File.withExclusive :: Text -> (() ->{e0} a) ->{IO.FileWrite, ..e0} Result(File.Error, a)
File.withRead :: Text -> (File.Reader ->{e} a) ->{IO.FileRead, ..e} Option(a)
File.withWrite :: Text -> (File.Writer ->{e} a) ->{IO.FileWrite, ..e} Option(a)
File.writeAllBytes :: Text -> Array(u8) ->{IO.FileWrite} Result(File.Error, ())
File.writeAllText :: Text -> Text ->{IO.FileWrite} Result(File.Error, ())
File.writeBytes :: File.Writer -> Array(u8) ->{IO.FileWrite} bool
File.writeText :: File.Writer -> Text ->{IO.FileWrite} bool
Parallel.join :: (() -> a) -> (() -> b) -> (a, b)
```

## Networking

`Net.withTcp` opens a connection. `Net.withListener` opens a listening socket, and `Net.withAccepted` accepts a connection on it. `Net.withUdp` creates a datagram socket. Supply a numeric IPv4 or IPv6 address. Port zero asks the OS to choose a port for a listener or UDP socket. Query it with `Net.port` or `Net.udpPort`.

Connect, receive and send timeouts use milliseconds. `Net.read` returns at most 65,536 bytes at a time and reports `EndOfStream` on an orderly shutdown. `Net.writeAll` continues until it sends every byte or encounters an error. `Net.Failed` reports the reason and the number of bytes already sent. `Net.receiveFrom` returns the source address, port and complete datagram.

Programs that pass operations across stack frames can use `Net.Service`. When the callback ends, the library rejects new requests and waits for any active operation before closing the socket. Retained services return `Net.Failed(Net.CloseFailed, 0)` after closure. The descriptor stays private.

```text
Net.AcceptFailed :: Net.Reason
Net.BindFailed :: Net.Reason
Net.Cancelled :: Net.Reason
Net.ClockFailed :: Net.Reason
Net.CloseFailed :: Net.Reason
Net.ConnectFailed :: Net.Reason
Net.Datagram :: Text -> u16 -> Array(u8) -> Net.Packet
Net.EndOfStream :: Net.Reason
Net.Failed :: Net.Reason -> usize -> Net.Error
Net.InvalidAddress :: Net.Reason
Net.InvalidSize :: Net.Reason
Net.ListenFailed :: Net.Reason
Net.LocalAddressFailed :: Net.Reason
Net.OpenFailed :: Net.Reason
Net.ReadFailed :: Net.Reason
Net.Timeout :: Net.Reason
Net.WaitFailed :: Net.Reason
Net.WriteFailed :: Net.Reason
Net.port :: Net.Listener ->{IO.Network} Result(Net.Error, u16)
Net.read :: Net.Stream -> usize -> u32 ->{IO.Network} Result(Net.Error, Array(u8))
Net.receiveFrom :: Net.Socket -> u32 ->{IO.Network} Result(Net.Error, Net.Packet)
Net.sendTo :: Net.Socket -> Text -> u16 -> Array(u8) -> u32 ->{IO.Network} Result(Net.Error, ())
Net.servicePort :: Net.Service(a) ->{IO.Network, IO.Shared, IO.Sleep} Result(Net.Error, u16)
Net.serviceRead :: Net.Service(Net.Stream) -> usize -> u32 ->{IO.Network, IO.Shared, IO.Sleep} Result(Net.Error, Array(u8))
Net.serviceReadFor :: Net.Service(Net.Stream) -> usize -> Async.Token -> u64 ->{IO} Result(Net.Error, Array(u8))
Net.serviceReceiveFrom :: Net.Service(Net.Socket) -> u32 ->{IO.Network, IO.Shared, IO.Sleep} Result(Net.Error, Net.Packet)
Net.serviceSendTo :: Net.Service(Net.Socket) -> Text -> u16 -> Array(u8) -> u32 ->{IO.Network, IO.Shared, IO.Sleep} Result(Net.Error, ())
Net.serviceWriteAll :: Net.Service(Net.Stream) -> Array(u8) -> u32 ->{IO.Network, IO.Shared, IO.Sleep} Result(Net.Error, ())
Net.serviceWriteAllFor :: Net.Service(Net.Stream) -> Array(u8) -> Async.Token -> u64 ->{IO} Result(Net.Error, ())
Net.udpPort :: Net.Socket ->{IO.Network} Result(Net.Error, u16)
Net.withAccepted :: Net.Listener -> u32 -> (Net.Stream ->{e0} Result(Net.Error, a)) ->{IO.Network, ..e0} Result(Net.Error, a)
Net.withAcceptedService :: Net.Service(Net.Listener) -> u32 -> (Net.Service(Net.Stream) ->{e0} Result(Net.Error, a)) ->{IO.Network, IO.Shared, IO.Sleep, ..e0} Result(Net.Error, a)
Net.withAcceptedServiceFor :: Net.Service(Net.Listener) -> Async.Token -> u64 -> (Net.Service(Net.Stream) ->{IO} Result(Net.Error, a)) ->{IO} Result(Net.Error, a)
Net.withListener :: Text -> u16 -> (Net.Listener ->{e0} Result(Net.Error, a)) ->{IO.Network, ..e0} Result(Net.Error, a)
Net.withListenerService :: Text -> u16 -> (Net.Service(Net.Listener) ->{e0} Result(Net.Error, a)) ->{IO.Network, IO.Shared, IO.Sleep, ..e0} Result(Net.Error, a)
Net.withTcp :: Text -> u16 -> u32 -> (Net.Stream ->{e0} Result(Net.Error, a)) ->{IO.Network, ..e0} Result(Net.Error, a)
Net.withTcpService :: Text -> u16 -> u32 -> (Net.Service(Net.Stream) ->{e0} Result(Net.Error, a)) ->{IO.Network, IO.Shared, IO.Sleep, ..e0} Result(Net.Error, a)
Net.withUdp :: Text -> u16 -> (Net.Socket ->{e0} Result(Net.Error, a)) ->{IO.Network, ..e0} Result(Net.Error, a)
Net.withUdpService :: Text -> u16 -> (Net.Service(Net.Socket) ->{e0} Result(Net.Error, a)) ->{IO.Network, IO.Shared, IO.Sleep, ..e0} Result(Net.Error, a)
Net.writeAll :: Net.Stream -> Array(u8) -> u32 ->{IO.Network} Result(Net.Error, ())
```

Named helpers may borrow `Net.Stream`, `Net.Listener` and `Net.Socket` during a synchronous call. Pass all arguments directly. If a different task needs to perform the operation, use the corresponding `Net.Service` interface.

The [datagram example](../../examples/async_datagram.eidos) shares a port over a channel and sends gzip-compressed, Base64-encoded bytes over UDP. The [TCP example](../../examples/network.eidos) exchanges binary data locally. Socket handles live only for the duration of their callbacks. You can nest callbacks but cannot store sockets in ordinary closures. A callback error takes precedence over `CloseFailed`. These interfaces provide neither DNS resolution nor encryption. MSVC objects request the Winsock import library. Add `-lws2_32` when linking the static library externally with MinGW.

## Tasks and channels

The [synchronization example](../../examples/standalone.eidos) uses an atomic counter. Exchange, compare-exchange and fetch-add return the previous value. `Async.modify` runs a pure function under a mutex. Call `Async.observe` before checking a shared condition. If the condition is still false, use `Async.waitForChange` to wait for a new notification and check the shared state again.

Use `Async.withSlot` when a callback should only be able to update shared state during one operation. Returning from the body clears and closes the slot, including when the body returns `Err`. Call `Async.closeSlot` to close it early. The call returns `true` only if the slot was open.

```eidos
main :: () {
    (first, later) := Async.withSlot(40, slot => {
        increment := fn() { Async.modifySlot(slot, n => (n + 1, n + 1)) };
        (increment(), increment)
    });
    (first, later())
}
```

The example returns `(Ok(41), Err(Closed))`. The saved callback can still run, but `Async.modifySlot` skips the update function once the slot closes. An update already holding the lock finishes before the slot closes. Closing releases the slot's reference to its value. It cannot break cycles between other objects. Use `Async.mutex` for state that must remain writable after the body returns.

`Async.withTask` runs the first callback on a worker thread and the second on the calling thread. Both permit `IO`. Leaving the scope requests cancellation of unfinished work and joins the worker. Cancellation is cooperative. Long computations should poll `Async.cancelled`. The deadline in `Async.runFor` limits how long the caller waits for a result. Worker cleanup can take longer. If thread creation fails, neither callback runs and the caller receives `SpawnFailed`.

With the [1.11.0 development compiler](compiler.md#rebuild-with-eidos), use `Async.withResourceTask(work, release, body)` when a worker returns a resource that needs explicit cleanup. The `body` callback receives the task. Only one call to `Async.takeResource(task, wait)` can claim the result. A successful caller takes responsibility for cleanup. Trying to claim the same completed result again within the scope returns `Closed`. A timeout permits another attempt.

For an unclaimed result, `release` runs once on the calling thread after the worker exits and before the scope returns. This includes an error returned by `body` and a result that arrives after `Async.cancelResource(task)` requests cancellation. Cancellation is cooperative. If starting the task fails, you receive `SpawnFailed` and none of the three callbacks runs.

`Async.withChannel` creates a bounded FIFO channel. Zero capacity returns `InvalidCapacity`. `Async.close` rejects new sends and lets receivers drain pending values. Leaving the scope releases remaining values. The last argument to `Async.await`, `Async.send` and `Async.receive` selects the wait policy. See [tasks and channels](../../examples/async_tasks.eidos).

```text
Async.atomic :: u64 ->{IO.Shared} Async.Atomic
Async.load :: Async.Atomic ->{IO.Shared} u64
Async.fetchAdd :: Async.Atomic -> u64 ->{IO.Shared} u64
Async.exchange :: Async.Atomic -> u64 ->{IO.Shared} u64
Async.compareExchange :: Async.Atomic -> u64 -> u64 ->{IO.Shared} u64
Async.mutex :: a ->{IO.Shared} Async.Mutex(a)
Async.modify :: Async.Mutex(a) -> (a -> (a, b)) ->{IO.Shared} b
Async.withSlot :: a -> (Async.Slot(a) ->{e1} b) ->{IO.Shared, ..e1} b
Async.modifySlot :: Async.Slot(a) -> (a -> (a, b)) ->{IO.Shared} Result(Async.Error, b)
Async.closeSlot :: Async.Slot(a) ->{IO.Shared} bool
Async.condition :: () ->{IO.Shared} Async.Condition
Async.observe :: Async.Condition ->{IO.Shared} u64
Async.notifyAll :: Async.Condition ->{IO.Shared} ()
Async.waitForChange :: Async.Condition -> u64 -> u32 ->{IO.Clock, IO.Shared, IO.Wait} Result(Async.Error, ())
Async.Cancelled :: Async.Error
Async.ClockFailed :: Async.Error
Async.Closed :: Async.Error
Async.ForMillis :: u64 -> Async.Wait
Async.ForTask :: Async.Token -> u64 -> Async.Wait
Async.Forever :: Async.Wait
Async.InvalidCapacity :: Async.Error
Async.NoWait :: Async.Wait
Async.SpawnFailed :: Async.Error
Async.Timeout :: Async.Error
Async.UntilCancelled :: Async.Token -> Async.Wait
Async.WouldBlock :: Async.Error
Async.await :: Async.Task(a) -> Async.Wait ->{IO} Result(Async.Error, a)
Async.cancel :: Async.Task(a) ->{IO.Shared} bool
Async.cancelled :: Async.Token ->{IO} bool
Async.close :: Async.Channel(a) ->{IO.Shared} bool
Async.receive :: Async.Channel(a) -> Async.Wait ->{IO} Result(Async.Error, a)
Async.runFor :: u64 -> (Async.Token ->{IO} a) ->{IO} Result(Async.Error, a)
Async.send :: Async.Channel(a) -> a -> Async.Wait ->{IO} Result(Async.Error, ())
Async.withChannel :: usize -> (Async.Channel(a) ->{IO} b) ->{IO} Result(Async.Error, b)
Async.withTask :: (Async.Token ->{IO} a) -> (Async.Task(a) ->{IO} b) ->{IO} Result(Async.Error, b)
Async.withResourceTask :: (Async.Token ->{IO} a) -> (a ->{IO} ()) -> (Async.ResourceTask(a) ->{IO} b) ->{IO} Result(Async.Error, b)
Async.takeResource :: Async.ResourceTask(a) -> Async.Wait ->{IO} Result(Async.Error, a)
Async.cancelResource :: Async.ResourceTask(a) ->{IO.Shared} bool
```

## Locales and plural rules

`Locale.named` looks up [Unicode CLDR 49](https://github.com/unicode-org/cldr-json/tree/49.0.0) data. Lookup ignores ASCII case and treats underscores as hyphens. The 657 locale IDs and their default-script and region aliases cover 1,758 names. `Locale.name` returns the table ID, so `en-US` resolves to `en`. Unknown names return `None`. Lookup ignores the host locale.

`Locale.integer`, `Locale.bigInt` and `Locale.decimal` localize grouping, digits, minus signs and decimal separators. Decimal output preserves scale. Round first with `Decimal.rescale` if needed. `Locale.shortDate` uses the local Gregorian short date format, which can omit the century. Use full years for data interchange.

`Locale.cardinal` and `Locale.ordinal` select [Unicode plural categories](https://unicode.org/reports/tr35/tr35-79/tr35-numbers.html#Language_Plural_Rules). English cardinal `1` belongs to `One`, but `1.0` belongs to `Other`. See [number, date and ordinal examples](../../examples/locale.eidos).

```text
Locale.Few :: Locale.Category
Locale.Many :: Locale.Category
Locale.One :: Locale.Category
Locale.Other :: Locale.Category
Locale.Two :: Locale.Category
Locale.Zero :: Locale.Category
Locale.bigInt :: Locale.Locale -> BigInt.BigInt -> Text
Locale.cardinal :: Locale.Locale -> Decimal.Decimal -> Locale.Category
Locale.decimal :: Locale.Locale -> Decimal.Decimal -> Text
Locale.integer :: Locale.Locale -> a -> Text where ScalarInteger(a)
Locale.name :: Locale.Locale -> Text
Locale.named :: Text -> Option(Locale.Locale)
Locale.ordinal :: Locale.Locale -> Decimal.Decimal -> Locale.Category
Locale.shortDate :: Locale.Locale -> Calendar.Date -> Text
Locale.version :: () -> Text
```

Locale data comes from [Unicode CLDR 49](https://codeload.github.com/unicode-org/cldr-json/zip/refs/tags/49.0.0).

## Compression

`Compression.compress` supports [DEFLATE](https://www.rfc-editor.org/rfc/rfc1951), [zlib](https://www.rfc-editor.org/rfc/rfc1950) and [gzip](https://www.rfc-editor.org/rfc/rfc1952). The encoder chooses the shorter of fixed Huffman coding and stored blocks. It sets the gzip modification time to zero. The decoder also accepts dynamic Huffman coding. Both operate on complete byte arrays.

The second argument to `Compression.decompress` caps the number of output bytes. The decoder checks structure and total size before allocating output and validating its contents. Concatenated gzip members share a limit but have independent windows and checksums. Raw DEFLATE lacks a checksum. The decoder rejects zlib preset dictionaries and trailing data.

`Compression.At` reports a zero-based input byte offset and a reason. Truncation points to the input length. Checksum failures point to the checksum field. The [compression example](../../examples/compression.eidos) round-trips all three formats.

```text
Compression.At :: usize -> Compression.Reason -> Compression.Error
Compression.ChecksumMismatch :: Compression.Reason
Compression.Deflate :: Compression.Format
Compression.Gzip :: Compression.Format
Compression.InvalidBlock :: Compression.Reason
Compression.InvalidDistance :: Compression.Reason
Compression.InvalidHeader :: Compression.Reason
Compression.InvalidTree :: Compression.Reason
Compression.OutputLimit :: Compression.Reason
Compression.TrailingInput :: Compression.Reason
Compression.Truncated :: Compression.Reason
Compression.UnsupportedDictionary :: Compression.Reason
Compression.Zlib :: Compression.Format
Compression.compress :: Compression.Format -> Array(u8) -> Result(Compression.Error, Array(u8))
Compression.decompress :: Compression.Format -> usize -> Array(u8) -> Result(Compression.Error, Array(u8))
```

## Encodings

The [encoding example](../../examples/encoding.eidos) covers binary data, URI components and UTF-16 byte order. The [module](../../stdlib/encoding.eidos) produces uppercase Base16, padded Base32 and Base64, and unpadded Base64Url according to [RFC 4648](https://www.rfc-editor.org/rfc/rfc4648). Decoding accepts lowercase hexadecimal digits and rejects invalid characters, lengths, padding and nonzero unused bits.

`Encoding.percentEncode` preserves [RFC 3986 unreserved characters](https://www.rfc-editor.org/rfc/rfc3986#section-2.3). `Encoding.percentDecode` treats a plus sign as a literal byte. UTF-16 conversion uses the requested byte order and preserves any byte order mark. Error offsets count bytes from zero.

`Encoding.appendLE(out, n)` and `Encoding.appendBE(out, n)` append the integer in little-endian or big-endian order. The type of `n` determines the number of bytes. Keep the result for the next write. If the original array is still in use, it retains its previous contents.

Use `Encoding.readLE(bytes, offset)` or `Encoding.readBE(bytes, offset)` to decode an integer at a zero-based byte offset. The result type determines how many bytes to read. Extra bytes outside that span are allowed.

```eidos
main :: () {
    bytes: Array(u8) = [99, 1, 2, 3, 4];
    little: Option(u32) = Encoding.readLE(bytes, 1);
    big: Option(u32) = Encoding.readBE(bytes, 1);
    missing: Option(u32) = Encoding.readLE(bytes, 2);
    (little, big, missing, Array.slice(bytes, 1, 3))
}
```

The result is `(Some(67305985), Some(16909060), None, Some([1, 2]))`. At offset two only three bytes remain. The readers return `None` on a short input or nonzero padding bits. `Array.slice(xs, first, end)` returns the elements from `first` up to but excluding `end`. It returns `Some([])` for a valid empty span and `None` for reversed or out-of-bounds indices.

```text
Encoding.At :: usize -> Encoding.Reason -> Encoding.Error
Encoding.Base16 :: Encoding.Alphabet
Encoding.Base32 :: Encoding.Alphabet
Encoding.Base64 :: Encoding.Alphabet
Encoding.Base64Url :: Encoding.Alphabet
Encoding.InvalidCharacter :: Encoding.Reason
Encoding.InvalidLength :: Encoding.Reason
Encoding.InvalidPadding :: Encoding.Reason
Encoding.InvalidSurrogate :: Encoding.Reason
Encoding.NonZeroPadBits :: Encoding.Reason
Encoding.decode :: Encoding.Alphabet -> Text -> Result(Encoding.Error, Array(u8))
Encoding.encode :: Encoding.Alphabet -> Array(u8) -> Text
Encoding.fromUtf16BE :: Array(u8) -> Result(Encoding.Error, Text)
Encoding.fromUtf16LE :: Array(u8) -> Result(Encoding.Error, Text)
Encoding.percentDecode :: Text -> Result(Encoding.Error, Array(u8))
Encoding.percentEncode :: Array(u8) -> Text
Encoding.readBE :: Array(u8) -> usize -> Option(a) where ScalarInteger(a)
Encoding.readLE :: Array(u8) -> usize -> Option(a) where ScalarInteger(a)
Encoding.appendLE :: Array(u8) -> a -> Array(u8) where ScalarInteger(a)
Encoding.appendBE :: Array(u8) -> a -> Array(u8) where ScalarInteger(a)
Encoding.utf16BE :: Text -> Array(u8)
Encoding.utf16LE :: Text -> Array(u8)
```

## Regular expressions

`Regex.find` selects the leftmost match, breaking ties by length. Results use half-open UTF-8 byte ranges. `Regex.matches` requires the entire input to match. `Regex.isMatch` accepts a match anywhere. After an empty match `Regex.findAll` advances one Unicode scalar and includes a trailing empty match. See the [regex example](../../examples/regex.eidos).

The [pattern compiler](../../stdlib/regex.eidos) supports grouping, alternatives, dot, character classes and their negations, ranges, anchors, word boundaries and repetition. `*`, `+`, `?`, `{n}`, `{n,}` and `{n,m}` apply to the preceding atom or group. Dot excludes U+000A. `\d`, `\w` and `\s` use ASCII classes. Uppercase escapes select their complements. Literals and ranges match Unicode scalars. Groups are noncapturing. Backreferences, lookaround and lazy quantifiers are unsupported. Explicit repeat counts and compiled instructions each have a limit of 65,535. The final instruction counts separately.

`Regex.split` keeps empty fields. `Regex.replaceAll` inserts literal text. `Regex.replaceWith` calls its transformation in input order and preserves its effects. Compilation errors use `Regex.At` with a pattern byte offset and reason.

```text
Regex.At :: usize -> Regex.Reason -> Regex.Error
Regex.EmptyClass :: Regex.Reason
Regex.InvalidBoundary :: Regex.Reason
Regex.InvalidEscape :: Regex.Reason
Regex.InvalidRange :: Regex.Reason
Regex.InvalidRepeat :: Regex.Reason
Regex.MissingOperand :: Regex.Reason
Regex.TooLarge :: Regex.Reason
Regex.UnclosedClass :: Regex.Reason
Regex.UnclosedGroup :: Regex.Reason
Regex.UnexpectedClose :: Regex.Reason
Regex.compile :: Text -> Result(Regex.Error, Regex.Regex)
Regex.find :: Regex.Regex -> Text -> Option((usize, usize))
Regex.findAll :: Regex.Regex -> Text -> Array((usize, usize))
Regex.isMatch :: Regex.Regex -> Text -> bool
Regex.matches :: Regex.Regex -> Text -> bool
Regex.replaceAll :: Regex.Regex -> Text -> Text -> Text
Regex.replaceWith :: Regex.Regex -> (Text ->{e0} Text) -> Text ->{e0} Text
Regex.split :: Regex.Regex -> Text -> Array(Text)
```

## Parser combinators

The [parser module](../../stdlib/parser.eidos) supports optional input, bounded and unbounded repetition, separated lists, delimiters, literals, lookahead and end-of-input checks. `tryOptional` and `trySepBy` accept empty input only after an ordinary mismatch at the current position. A missing element after a separator reports the element's error position. Successful `tryLookAhead` preserves the position. `tryMany1` and `trySepBy1` report `NoProgress` if a repetition consumes nothing. A fixed `tryCount` can safely repeat such a parser.

A parser returns a value and the next index. `satisfy` checks one element and `token` matches an exact value. `pair` runs two parsers in sequence. `choice` retries at the original index after failure. `map` transforms a result and `bind` selects the next parser. `run` validates the position, `many` rejects success without progress and `parseAll` rejects trailing input.

```text
Parser.At :: usize -> Parser.Reason -> Parser.Error
Parser.EndOfInput :: Parser.Reason
Parser.Expected :: Text -> Parser.Reason
Parser.InvalidCursor :: usize -> Parser.Reason
Parser.InvalidPosition :: Parser.Reason
Parser.NoProgress :: Parser.Reason
Parser.TrailingInput :: Parser.Reason
Parser.UnexpectedToken :: Parser.Reason
Parser.bind :: (Array(a) -> usize -> Option((b, usize))) -> (b -> Array(a) -> usize -> Option((c, usize))) -> Array(a) -> usize -> Option((c, usize))
Parser.choice :: (Array(a) -> usize -> Option((b, usize))) -> (Array(a) -> usize -> Option((b, usize))) -> Array(a) -> usize -> Option((b, usize))
Parser.fromOption :: Text -> (Array(a) -> usize -> Option((b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (b, usize))
Parser.label :: Text -> (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (b, usize))
Parser.many :: (Array(a) -> usize -> Option((b, usize))) -> Array(a) -> usize -> Option((Array(b), usize))
Parser.map :: (a -> b) -> (Array(c) -> usize -> Option((a, usize))) -> Array(c) -> usize -> Option((b, usize))
Parser.pair :: (Array(a) -> usize -> Option((b, usize))) -> (Array(a) -> usize -> Option((c, usize))) -> Array(a) -> usize -> Option(((b, c), usize))
Parser.parseAll :: (Array(a) -> usize -> Option((b, usize))) -> Array(a) -> Option(b)
Parser.run :: (Array(a) -> usize -> Option((b, usize))) -> Array(a) -> usize -> Option((b, usize))
Parser.satisfy :: (a -> bool) -> Array(a) -> usize -> Option((a, usize))
Parser.token :: a -> Array(a) -> usize -> Option((a, usize)) where Equatable(a)
Parser.tryBetween :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> (Array(a) -> usize -> Result(Parser.Error, (c, usize))) -> (Array(a) -> usize -> Result(Parser.Error, (d, usize))) -> Array(a) -> usize -> Result(Parser.Error, (c, usize))
Parser.tryBind :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> (b -> Array(a) -> usize -> Result(Parser.Error, (c, usize))) -> Array(a) -> usize -> Result(Parser.Error, (c, usize))
Parser.tryChoice :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (b, usize))
Parser.tryCount :: usize -> (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (Array(b), usize))
Parser.tryEnd :: Array(a) -> usize -> Result(Parser.Error, ((), usize))
Parser.tryLiteral :: Array(a) -> Array(a) -> usize -> Result(Parser.Error, (Array(a), usize)) where Equatable(a)
Parser.tryLookAhead :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (b, usize))
Parser.tryMany :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (Array(b), usize))
Parser.tryMany1 :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (Array(b), usize))
Parser.tryMap :: (a -> b) -> (Array(c) -> usize -> Result(Parser.Error, (a, usize))) -> Array(c) -> usize -> Result(Parser.Error, (b, usize))
Parser.tryOptional :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (Option(b), usize))
Parser.tryPair :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> (Array(a) -> usize -> Result(Parser.Error, (c, usize))) -> Array(a) -> usize -> Result(Parser.Error, ((b, c), usize))
Parser.tryParseAll :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> Result(Parser.Error, b)
Parser.tryRun :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> Array(a) -> usize -> Result(Parser.Error, (b, usize))
Parser.trySatisfy :: (a -> bool) -> Array(a) -> usize -> Result(Parser.Error, (a, usize))
Parser.trySepBy :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> (Array(a) -> usize -> Result(Parser.Error, (c, usize))) -> Array(a) -> usize -> Result(Parser.Error, (Array(b), usize))
Parser.trySepBy1 :: (Array(a) -> usize -> Result(Parser.Error, (b, usize))) -> (Array(a) -> usize -> Result(Parser.Error, (c, usize))) -> Array(a) -> usize -> Result(Parser.Error, (Array(b), usize))
Parser.tryToken :: a -> Array(a) -> usize -> Result(Parser.Error, (a, usize)) where Equatable(a)
```

## Compile-time syntax and reflection

[Macros](macros.md) manipulate syntax trees at compile time. `isLiteral`, `isIdentifier` and `isEmpty` inspect inputs. `split` separates top-level tokens and `parse` converts a token tree to an expression. `fresh` produces a distinct name. Use `integer`, `text`, `tuple`, `lambda`, `apply`, `call` and `cases` to build syntax nodes. `resource` reads a text resource declared in the manifest.

`reflect`, `variants`, `typeOf` and `fieldName` use the [reflection types](../../stdlib/reflection.eidos) to describe declarations, constructors and fields. `atField` associates an expression with a field's source location. `error`, `fail`, `failDeclaration` and `failField` report errors on token trees, expressions, declarations and fields respectively.

Inside a macro, `literalText` and `literalInteger` extract a text or `i32` literal when present. `letIn` introduces a local binding. A type-directed macro can examine constructors with `variantsOf`. A deriver can inspect validation annotations with `fieldRules`. See [macros](macros.md) for examples.

The 1.11.0 development compiler adds `Syntax.matchPattern`. It constructs a function that evaluates the supplied fallback if the pattern fails. See [filtering with `case`](macros.md#skip-elements-that-do-not-match).

```text
Syntax.apply :: Syntax(Expr) -> Syntax(Expr) -> Syntax(Expr)
Syntax.atField :: (Syntax(Expr), i32) -> Syntax(Expr) -> Syntax(Expr)
Syntax.bindPattern :: Syntax(Pattern) -> Syntax(Expr) -> Syntax(Expr)
Syntax.call :: Syntax(Expr) -> List(Syntax(Expr)) -> Syntax(Expr)
Syntax.cases :: List((List(Syntax(Expr)), Syntax(Expr))) -> Syntax(Expr)
Syntax.error :: Syntax(Tokens) -> Text -> Syntax(Expr)
Syntax.fail :: Text -> Syntax(Expr)
Syntax.failDeclaration :: Text -> Implementation(Syntax(Expr))
Syntax.failField :: (Syntax(Expr), i32) -> Text -> Syntax(Expr)
Syntax.fieldName :: (Syntax(Expr), i32) -> Text
Syntax.fieldRules :: (Syntax(Expr), i32) -> List((Text, Option(Syntax(Expr))))
Syntax.fresh :: () -> Syntax(Expr)
Syntax.integer :: i32 -> Syntax(Expr)
Syntax.isEmpty :: Syntax(Tokens) -> bool
Syntax.isIdentifier :: Syntax(Expr) -> bool
Syntax.isLiteral :: Syntax(Expr) -> bool
Syntax.jsonDefault :: (Syntax(Expr), i32) -> Option(Syntax(Expr))
Syntax.jsonNames :: (Syntax(Expr), i32) -> List(Text)
Syntax.jsonSkip :: (Syntax(Expr), i32) -> bool
Syntax.lambda :: Syntax(Expr) -> Syntax(Expr) -> Syntax(Expr)
Syntax.letIn :: (Syntax(Expr), Syntax(Expr)) -> Syntax(Expr) -> Syntax(Expr)
Syntax.literalInteger :: Syntax(Expr) -> Option(i32)
Syntax.literalText :: Syntax(Expr) -> Option(Text)
Syntax.matchPattern :: (Syntax(Pattern), Syntax(Expr)) -> Syntax(Expr) -> Syntax(Expr)
Syntax.parse :: Syntax(Tokens) -> Syntax(Expr)
Syntax.parsePattern :: Syntax(Tokens) -> Syntax(Pattern)
Syntax.reflect :: Syntax(Expr) -> Declaration(Syntax(Expr))
Syntax.resource :: Text -> Text
Syntax.split :: Syntax(Tokens) -> Text -> Option((Syntax(Tokens), Syntax(Tokens)))
Syntax.text :: Text -> Syntax(Expr)
Syntax.textCases :: Syntax(Tokens) -> bool -> Syntax(Expr)
Syntax.textLevels :: Syntax(Tokens) -> bool -> Syntax(Expr)
Syntax.textTable :: Syntax(Expr) -> List((Text, i32)) -> Syntax(Expr)
Syntax.tuple :: List(Syntax(Expr)) -> Syntax(Expr)
Syntax.typeOf :: Syntax(Expr) -> FieldType
Syntax.variants :: (Syntax(Expr), i32) -> FieldType -> List(Variant(Syntax(Expr)))
Syntax.variantsOf :: Syntax(Expr) -> List(Variant(Syntax(Expr)))
```

When writing a macro, use `Syntax.textCases(input, false)` for the body of an `@lookup` table or pass `true` for a state and token as in `@parseTable`. Both generate code that evaluates the selected expression. `Syntax.textLevels(input, true)` accepts the comma-separated keys of `@staticIndex`, while `false` selects the grouped keys of `@precedence`. Both generate one-based codes with zero for a missing key. The standard `@staticIndex` macro converts these codes to zero-based optional indices.

If your macro already has key and code pairs, `Syntax.textTable` builds the lookup directly. Keys must be unique and codes must be positive. The generated expression evaluates the key once and returns zero on a miss. See the [table examples](macros.md).

[Standard syntax macros](../../stdlib/syntax.eidos) include sequential binding with `@do`, pipelines with `@pipe`, short-circuit selection with `@when`, array comprehensions with `@collect` and vector width queries with `@lanesOf`. The [declaration macros](../../stdlib/derive.eidos) derive `Functor`, `Accessors`, `Updates`, `Serialize`, `Deserialize`, `Binary` and `Validate`. You can combine the last two with `Json` in [one annotation](records.md). The compiler also handles constant evaluation with `@eval`, type names with `@typeName` and dynamic protocol packaging with `@pack`.
