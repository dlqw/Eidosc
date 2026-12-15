#[test]
fn design_examples() {
    for source in [
        include_str!("../README.md"),
        include_str!("../design/language.md"),
        include_str!("../design/metaprogramming.md"),
        include_str!("../design/sugar.md"),
        include_str!("../design/native.md"),
    ] {
        for part in source.split("```text").skip(1) {
            let snippet = part.split("```").next().unwrap().trim();
            if !snippet.starts_with("T ::=") {
                eidosc::parse_only(snippet)
                    .unwrap_or_else(|e| panic!("{}\n{snippet}", e.render("design", snippet)));
            }
        }
    }
}
