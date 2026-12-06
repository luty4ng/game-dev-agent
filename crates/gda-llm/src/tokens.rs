//! Token estimation utilities powered by `tiktoken-rs`.

use std::sync::OnceLock;

use tiktoken_rs::CoreBPE;

static BPE: OnceLock<Option<CoreBPE>> = OnceLock::new();

fn encoder() -> Option<&'static CoreBPE> {
    BPE.get_or_init(|| tiktoken_rs::cl100k_base().ok()).as_ref()
}

/// Estimates the token count of arbitrary text using `cl100k_base`, falling back to a fast heuristic.
#[must_use]
pub fn estimate_tokens(text: &str) -> i64 {
    if text.is_empty() {
        return 0;
    }
    if let Some(bpe) = encoder() {
        return i64::try_from(bpe.encode_ordinary(text).len()).unwrap_or(i64::MAX);
    }
    // Heuristic fallback (~3.5 chars per token for mixed English/Chinese/code)
    let chars = text.chars().count();
    i64::try_from((chars / 3).max(1)).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_tokens_handles_empty_and_code() {
        assert_eq!(estimate_tokens(""), 0);
        let n = estimate_tokens("pub fn update_physics(dt: f32) -> f32 { dt * 9.81 }");
        assert!(n > 5 && n < 40, "unexpected token count {n}");
    }
}
