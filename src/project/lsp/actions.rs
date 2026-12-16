//! Repair only parser-confirmed punctuation. Never trust client diagnostic text.
use super::*;
use crate::parse::{index::index, parse};

struct Fix {
    start: usize,
    end: usize,
    replacement: String,
    title: String,
    automatic: bool,
}

fn suggest(source: &str, error: &Error, words: &[(usize, String)]) -> Option<Fix> {
    let at = error.at;
    let rest = &source[at..];
    let msg = error.message.as_str();
    let replace = |old: &str, new: &str, title: String, automatic| {
        rest.starts_with(old).then(|| Fix {
            start: at,
            end: at + old.len(),
            replacement: new.into(),
            title,
            automatic,
        })
    };
    if error.code == "E002" && rest.starts_with('|') {
        let new = if source[..at].trim_end().ends_with(['{', ',']) {
            ""
        } else {
            ","
        };
        return replace("|", new, "Use comma-separated branches".into(), false);
    }
    if msg.ends_with("names must start with an uppercase letter") {
        let c = rest.chars().next()?;
        if c.is_ascii_lowercase() {
            return replace(
                &c.to_string(),
                &c.to_ascii_uppercase().to_string(),
                "Capitalize declaration name".into(),
                false,
            );
        }
    }
    if msg.starts_with("unexpected") && rest.starts_with(['}', ']', ')']) {
        return replace(&rest[..1], "", "Remove unexpected delimiter".into(), false);
    }
    let expected = msg
        .strip_prefix("expected '")
        .or_else(|| msg.strip_prefix("missing '"))?
        .split_once('\'')?
        .0;
    for (want, found) in [
        ("::", ":="),
        ("::", ":"),
        ("::", "="),
        ("=>", "->"),
        ("=>", "="),
        (";", ","),
        ("=", ":="),
    ] {
        if expected == want && rest.starts_with(found) {
            return replace(found, want, format!("Replace {found} with {want}"), false);
        }
    }
    if !matches!(
        expected,
        ";" | ")" | "]" | "}" | "," | "=>" | "::" | "=" | ":"
    ) {
        return None;
    }
    // Insert immediately after the preceding token, before trailing comments.
    let (prev, word) = words.get(words.partition_point(|(pos, _)| *pos < at).checked_sub(1)?)?;
    let start = prev + word.len();
    let automatic = expected == ";" || rest.is_empty() && matches!(expected, ")" | "]" | "}");
    Some(Fix {
        start,
        end: start,
        replacement: expected.into(),
        title: format!("Insert missing {expected}"),
        automatic,
    })
}

pub(super) fn provide(
    source: &str,
    uri: &str,
    version: i64,
    params: &Value,
    versioned: bool,
) -> Load<Value> {
    let start = decode::<Position>(&params["range"]["start"])?.offset(source)?;
    let end = decode::<Position>(&params["range"]["end"])?.offset(source)?;
    let only = params["context"]["only"].as_array();
    let allows = |kind: &str| {
        only.is_none_or(|ks| {
            ks.iter()
                .filter_map(Value::as_str)
                .any(|k| kind == k || kind.strip_prefix(k).is_some_and(|s| s.starts_with('.')))
        })
    };
    let mut actions = vec![];
    let mut push = |kind: &str, title: &str, a, b, new: &str, preferred| {
        let edits = json!([{"range":range(source,a,b),"newText":new}]);
        let edit = if versioned {
            json!({"documentChanges":[{"textDocument":{"uri":uri,"version":version},"edits":edits}]})
        } else {
            json!({"changes":{(uri):edits}})
        };
        let action = json!({"kind":kind,"title":title,"edit":edit,"isPreferred":preferred});
        if !actions.contains(&action) {
            actions.push(action);
        }
    };
    let Err(first) = parse(source) else {
        return Ok(json!([]));
    };
    if allows("quickfix") {
        let recovered = index(source, "", 0);
        for err in std::iter::once(&first).chain(&recovered.errors) {
            if err.at < start
                && start - err.at
                    > source[err.at..]
                        .bytes()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                        .count()
            {
                continue;
            }
            let Some(mut fix) = suggest(source, err, &recovered.words) else {
                continue;
            };
            if end < fix.start.min(err.at) {
                continue;
            }
            let mut next = source.to_owned();
            next.replace_range(fix.start..fix.end, &fix.replacement);
            let mut improved =
                parse(&next).is_ok() || index(&next, "", 0).errors.len() < recovered.errors.len();
            // The parser expects the closing delimiter after a list element
            // with no comma. Try a separator only if it repairs the whole file.
            if !improved
                && !source[err.at..].is_empty()
                && matches!(fix.replacement.as_str(), ")" | "]" | "}")
            {
                next.replace_range(fix.start..fix.start + 1, ",");
                improved = parse(&next).is_ok();
                fix.title = "Separate list items with a comma".into();
                fix.replacement = ",".into();
            }
            if improved {
                push(
                    "quickfix",
                    &fix.title,
                    fix.start,
                    fix.end,
                    &fix.replacement,
                    fix.automatic,
                );
            }
        }
    }
    if only.is_some() && allows("source.fixAll.eidos") {
        let mut next = source.to_owned();
        for _ in 0..32 {
            let Err(err) = parse(&next) else { break };
            let Some(fix) =
                suggest(&next, &err, &index(&next, "", 0).words).filter(|f| f.automatic)
            else {
                break;
            };
            next.replace_range(fix.start..fix.end, &fix.replacement);
        }
        if parse(&next).is_ok() {
            push(
                "source.fixAll.eidos",
                "Repair missing Eidos punctuation",
                0,
                source.len(),
                &next,
                true,
            );
        }
    }
    Ok(Value::Array(actions))
}
