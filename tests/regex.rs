#[path = "support/outputs.rs"]
mod support;
use support::outputs;

#[test]
fn unicode_offsets_and_replacement() {
    for output in outputs(include_str!("../examples/regex.eidos")) {
        assert_eq!(output, r##"Ok(([(4, 9), (11, 16)], "海 #, #"))"##);
    }
}

#[test]
fn alternation_repeats_anchors_and_empty_matches() {
    let source = r#"
        trial :: () {
            a := Regex.compile("a|ab|abc")?;
            b := Regex.compile("^(?:ab|c+){2,3}\\s?[^0-9]$")?;
            c := Regex.compile("((a?)*)*")?;
            d := Regex.compile("[海-阔]+|😄")?;
            e := Regex.compile("(ab){2,}c?")?;
            f := Regex.compile("^\\W+\\d{2}\\D$")?;
            g := Regex.compile("a.*b|d")?;
            Ok((Regex.find(a,"0abcab"),Regex.matches(b,"abccc 海"),Regex.isMatch(b,"abc4"),
                Regex.findAll(c,"aa海"),Regex.split(d,"a海深b😄"),
                Regex.replaceWith(e,x => Text.concat(["<",x,">"]),"abababcabab"),
                Regex.matches(f,"! 00x"),Regex.find(g,"a d b")))
        }
        main :: () => (trial(), @eval(trial()));
    "#;
    let expected = r#"Ok((Some((1, 4)), true, false, [(0, 2), (2, 2), (5, 5)], ["a", "b", ""], "<abababc><abab>", true, Some((0, 5))))"#;
    for output in outputs(source) {
        assert_eq!(output, format!("({expected}, {expected})"));
    }
}

#[test]
fn compiler_diagnostics_are_utf8_byte_offsets() {
    let source = r#"
        bad :: (s) => Result.error(Regex.compile(s));
        main :: () => (bad("海["),bad("😄("),bad("海)"),bad("[z-a]"),bad("[a-\\d]"),
            bad("[]"),bad("\\1"),bad("a{4,2}"),bad("a**"),bad("(ab){50000}"));
    "#;
    for output in outputs(source) {
        assert_eq!(
            output,
            "(Some(At(4, UnclosedClass)), Some(At(4, UnclosedGroup)), Some(At(3, UnexpectedClose)), Some(At(2, InvalidRange)), Some(At(2, InvalidRange)), Some(At(1, EmptyClass)), Some(At(0, InvalidEscape)), Some(At(5, InvalidRepeat)), Some(At(2, MissingOperand)), Some(At(4, TooLarge)))"
        );
    }
}

#[test]
fn all_short_binary_inputs_match_a_substring_oracle() {
    // Independently recognize (a|ba)+b? by deleting its optional final b
    // and requiring each remaining b to be followed by an a.
    fn accepts(s: &str) -> bool {
        let body = s.strip_suffix('b').unwrap_or(s);
        !body.is_empty() && body.ends_with('a') && !body.contains("bb")
    }
    let mut texts = vec![];
    let mut expected = vec![];
    for length in 0..=5 {
        for bits in 0..(1 << length) {
            let text: String = (0..length)
                .map(|i| if bits & (1 << i) == 0 { 'a' } else { 'b' })
                .collect();
            let hit = (0..=length).find_map(|i| {
                (i..=length)
                    .rev()
                    .find(|&j| accepts(&text[i..j]))
                    .map(|j| (i, j))
            });
            expected.push(hit);
            texts.push(text);
        }
    }
    let source = format!(
        r#"
        main :: () {{
            r := Regex.compile("(a|ba)+b?")?;
            texts := {texts:?};
            Ok(texts.map(s => Regex.find(r, s)))
        }}
    "#
    );
    for output in outputs(&source) {
        assert_eq!(output, format!("Ok({expected:?})"));
    }
}
