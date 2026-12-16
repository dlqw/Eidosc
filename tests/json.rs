#[path = "support/outputs.rs"]
mod support;
use support::outputs;

#[test]
fn unicode_scalar_and_surrogate_boundaries() {
    let source = r#"
        trial :: () {
            points := Unicode.scalars("a海😀");
            text := Unicode.fromScalars(points)?;
            units := Unicode.toUtf16(text);
            Ok((points, units, Unicode.fromUtf16(units) == Ok(text),
                Unicode.decodeAt(text,4), Unicode.decodeAt(text,5), Unicode.decodeAt(text,8),
                Unicode.fromUtf16([65,55296,65]), Unicode.fromUtf16([57343]),
                Unicode.fromScalars([0,1114112]), Unicode.fromScalar(55296)))
        }
        main :: () => (trial(), @eval(trial()));
    "#;
    let expected = "Ok(([97, 28023, 128512], [97, 28023, 55357, 56832], true, Ok((128512, 8)), Err(InvalidBoundary(5)), Err(EndOfInput(8)), Err(UnpairedSurrogate(1)), Err(UnpairedSurrogate(0)), Err(InvalidScalar(1, 1114112)), Err(InvalidScalar(0, 55296))))";
    for output in outputs(source) {
        assert_eq!(output, format!("({expected}, {expected})"));
    }
}

#[test]
fn unicode_matches_rust_encodings() {
    let mut points = vec![
        0u32, 1, 127, 128, 2047, 2048, 55295, 57344, 65535, 65536, 1114111,
    ];
    let mut seed = 512u32;
    for _ in 0..160 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let scalar = seed % 0x110000;
        if char::from_u32(scalar).is_some() {
            points.push(scalar);
        }
    }
    let text: String = points
        .iter()
        .copied()
        .map(|x| char::from_u32(x).unwrap())
        .collect();
    let utf16: Vec<_> = text.encode_utf16().collect();
    let source = format!(
        r#"
        main :: () {{
            text := Unicode.fromScalars({points:?})?;
            same := Unicode.fromUtf16({utf16:?})?;
            Ok((text == same, Unicode.scalars(text), Unicode.toUtf16(text), Text.bytes(text)))
        }}
    "#
    );
    for output in outputs(&source) {
        assert_eq!(
            output,
            format!("Ok((true, {points:?}, {utf16:?}, {:?}))", text.as_bytes())
        );
    }
}

#[test]
fn lossless_json_values_and_numbers() {
    let source = r#"
        trial :: () {
            value := Json.parse("  {\"海\":[true,null,\"\\ud83d\\uDE00\\n\",-0.10e+8],\"x\":340282366920938463463374607431768211459} ")?;
            n := small(value)?;
            Ok((n == 340282366920938463463374607431768211459, Json.position(value), Json.render(value) == "{\"海\":[true,null,\"😀\\u000a\",-0.10e+8],\"x\":340282366920938463463374607431768211459}"))
        }
        small :: Json.Value -> Result(Json.Error, u257) { (x) => Json.decodeField("x", x) }
        signed :: Text -> Result(Json.Error, i7) { (s) => Json.decode(s) }
        main :: () => (trial(), @eval(trial()),signed("-64"), signed("64"));
    "#;
    for output in outputs(source) {
        assert_eq!(
            output,
            "(Ok((true, 2, true)), Ok((true, 2, true)), Ok(-64), Err(At(1, Nil, IntegerError(Overflow(1)))))"
        );
    }
}

#[test]
fn derived_recursive_generic_round_trip() {
    for output in outputs(include_str!("../examples/json_decode.eidos")) {
        assert_eq!(output, "Ok(true)");
    }
}

#[test]
fn typed_json_numbers_do_not_round_via_double() {
    let source = include_str!("fixtures/json_numbers.eidos");
    let expected = "Ok((true, true, true, true, true, Err(At(0, Nil, OutOfRange)), Err(At(0, Nil, OutOfRange)), Some(At(2, Nil, OutOfRange)), Some(At(2, Nil, OutOfRange))))";
    for output in outputs(source) {
        assert_eq!(output, format!("({expected}, {expected})"));
    }
}

#[test]
fn tagged_values_keep_nested_error_paths() {
    let source = r#"
        @derive(Serialize, Deserialize)
        Row :: union { Row(items: List(Option(Result(Text, u7)))) }
        read :: Text -> Result(Json.Error, Row) { (s) => Json.decode(s) }
        check :: Text -> (usize, Array(Json.Segment), Json.Reason) {
            (s) => match {
                (Err(e)) => (Json.offset(e), Json.path(e), Json.reason(e)),
                (Ok(_)) => (0, [], Json.TrailingInput),
            }(read(s)),
        }
        main :: () {
            input := "{\"Row\":{\"items\":[null,{\"Ok\":127},{\"Err\":\"海\"}]}}";
            row := read(input)?;
            Ok((serialize(row) == input,
                check("{\"Row\":{\"items\":[null,{\"Ok\":128}]}}") == (30, [Json.Field("Row"), Json.Field("items"), Json.Index(1), Json.Field("Ok")], Json.IntegerError(Int.Overflow(2))),
                check("{\"Row\":{}}") == (7,[Json.Field("Row"),Json.Field("items")],Json.MissingField("items")),
                check("{\"Row\":{\"foo\":[]}}") == (8,[Json.Field("Row"),Json.Field("foo")], Json.UnknownField("foo")),
                check("{\"Other\":{}}") == (1,[Json.Field("Other")],Json.UnknownVariant("Other")),
                check("{\"Row\":{},\"Other\":{}}") == (0,[],Json.TypeMismatch("single-key object"))))
        }
    "#;
    for output in outputs(source) {
        assert_eq!(output, "Ok((true, true, true, true, true, true))");
    }
}

#[test]
fn json_rejects_invalid_tokens_with_offsets_and_paths() {
    let source = r#"
        fails :: Text -> bool { (s) => Result.isErr(Json.parse(s)) }
        main :: () {
            bad := ["", "  ", "01", "-", "+2", ".3", "0.", "-01", "5E+", "42e", "Inf", "NaN", "1_0",
                "false true", "nul", "true1", "[1,]", "[,1]", "[1 2]", "{a:3}", "{\"a\":0,}", "{\"a\" 1}",
                "\"\\x00\"", "\"\\u00x1\"", "\"\\ud800\"", "\"\\udfff\"", "\"\\ud800\\ud800\"", "\"\t\"", "\"x"];
            dup := Result.error(Json.parse("{\"海\":[{\"a\":1,\"\\u0061\":2}]}"));
            nested := Result.error(Json.parse("{\"海\":[0,1e+]}"));
            ok := Json.parse("\"\\\"\\\\\\/\\b\\f\\n\\r\\t\\u0000\"")?;
            decoded := Json.asText(ok)?;
            Ok((Array.all(fails, bad),
                dup == Some(Json.At(15,Cons(Json.Field("海"),Cons(Json.Index(0),Cons(Json.Field("a"),Nil))),Json.DuplicateKey("a"))),
                nested == Some(Json.At(13,Cons(Json.Field("海"),Cons(Json.Index(1),Nil)),Json.InvalidNumber)),
                Result.isOk(Json.parseWithDepth(0,"true")),
                Result.error(Json.parseWithDepth(2,"[[{}]]")) == Some(Json.At(2,Cons(Json.Index(0),Cons(Json.Index(0),Nil)),Json.DepthLimit)),
                Text.bytes(decoded) == [34,92,47,8,12,10,13,9,0]))
        }
    "#;
    for output in outputs(source) {
        assert_eq!(output, "Ok((true, true, true, true, true, true))");
    }
}

#[test]
fn json_matches_serde_for_nested_values_and_handles_depth_boundaries() {
    use serde_json::json;
    let values = (0..32)
        .map(|i| {
            let value =
                json!({"a": [i, i*i, -i, null, i%2==0], "海": {"a\\b": format!("{i}\n\"😄")}});
            serde_json::to_string(&value)
                .unwrap()
                .replace("\\n", "\\u000a")
        })
        .collect::<Vec<_>>();
    let deep = format!("{}0{}", "[".repeat(128), "]".repeat(128));
    let raw = values.join("\n");
    let source = format!(
        r#"
        roundTrip :: Text -> bool {{
            (s) => Result.map(Json.render, Json.parse(s)) == Ok(s),
        }}
        main :: () {{
            inputs := Text.lines({raw:?});
            deep := "{deep}";
            (Array.all(roundTrip, inputs), roundTrip(deep),
                Result.isErr(Json.parse(Text.concat(["[",deep,"]"]))))
        }}
    "#
    );
    for output in outputs(&source) {
        assert_eq!(output, "(true, true, true)");
    }
}

#[test]
fn parser_combinators_keep_commit_points_and_validate_cursors() {
    let source = r#"
        items :: (input) => Parser.tryParseAll(Parser.tryBetween(
            Parser.tryToken(0), Parser.trySepBy(Parser.tryLiteral([1,2]),Parser.tryToken(3)), Parser.tryToken(4)
        ),input);
        trial :: () {
            peek := Parser.tryLookAhead(Parser.tryToken(1));
            bad := fn(xs, i) { Ok((0, i + 100)) };
            (items([0,4]), items([0,1,2,3,1,2,4]), items([0,1,2,3,4]), items([0,1,4]),
             Parser.tryOptional(Parser.tryLiteral([1,2]), [1,9], 0), Parser.tryOptional(bad,[0],0),
             Parser.tryCount(2,peek,[1],0), Parser.tryMany1(peek,[1],0),
             Parser.trySepBy1(peek,peek,[1],0), Parser.tryEnd([1],0), Parser.tryEnd([1],1))
        }
        main :: () => (trial(),@eval(trial()));
    "#;
    let expected = "(Ok([]), Ok([[1, 2], [1, 2]]), Err(At(4, UnexpectedToken)), Err(At(2, UnexpectedToken)), Err(At(1, UnexpectedToken)), Err(At(0, InvalidCursor(100))), Ok(([1, 1], 0)), Err(At(0, NoProgress)), Err(At(0, NoProgress)), Err(At(0, TrailingInput)), Ok(((), 1)))";
    for output in outputs(source) {
        assert_eq!(output, format!("({expected}, {expected})"));
    }
}

#[test]
fn unicode_17_mapping_and_segmentation() {
    let expected = "(true, true, true, true, true, true, true, true, true, true)";
    for output in outputs(include_str!("../examples/unicode.eidos")) {
        assert_eq!(output, format!("({expected}, {expected})"));
    }
}
