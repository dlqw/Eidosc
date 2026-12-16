//! Delta debugging. Keep only candidates failing at the original stage.
//! Shrink by complete lines first, then by Unicode scalar values so every
//! candidate is valid UTF-8 and diagnostics retain meaningful byte offsets.
pub(super) fn minimize<T: Clone>(mut input: Vec<T>, mut fails: impl FnMut(&[T]) -> bool) -> Vec<T> {
    let mut parts = 2;
    while !input.is_empty() {
        let size = input.len().div_ceil(parts);
        let mut reduced = None;
        for start in (0..input.len()).step_by(size) {
            let end = (start + size).min(input.len());
            let candidate = [&input[..start], &input[end..]].concat();
            if fails(&candidate) {
                reduced = Some(candidate);
                break;
            }
        }
        if let Some(candidate) = reduced {
            input = candidate;
            parts = parts.saturating_sub(1).max(2);
        } else if parts >= input.len() {
            break;
        } else {
            parts = (parts * 2).min(input.len());
        }
    }
    input
}

pub(super) fn source(input: &str, mut fails: impl FnMut(&str) -> bool) -> String {
    let lines = minimize(input.split_inclusive('\n').collect(), |lines| {
        fails(&lines.concat())
    });
    minimize(lines.concat().chars().collect(), |chars| {
        fails(&chars.iter().collect::<String>())
    })
    .into_iter()
    .collect()
}

#[test]
fn preserves_unicode_and_removes_unrelated_fragments() {
    let text = "unused :: () => true;\nmain :: () => λ(42,🍊);\nend :: () => 7;";
    let result = source(text, |s| s.contains('λ') && s.contains('🍊'));
    assert_eq!(result, "λ🍊");
}

pub(super) fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default()
}
