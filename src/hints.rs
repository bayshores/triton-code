//! Plain-language advice for failures the gateway or the engine reports.

/// Advice lines for an error text; empty when the error is not one we recognize.
pub fn failure_hints(text: &str, model: &str, base_url: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    let mut hints = Vec::new();
    if lower.contains("/v1/v1/") {
        hints.push("The address has /v1 twice. Set TRITON_BASE_URL to the host root, with no /v1.".to_string());
    }
    if has(&["401", "authentication", "unauthorized", "invalid api key"]) {
        hints.push(format!("The gateway rejected TRITONAI_API_KEY (model {model}). Check the key, then start again."));
    }
    if has(&["403", "not available for this api key", "access denied", "forbidden"]) {
        hints.push(format!("TRITONAI_API_KEY cannot use model {model}. Switch with /model <name> or --model <name>."));
    }
    if has(&["connection refused", "error sending request", "dns error", "timed out", "failed to connect"]) {
        hints.push(format!("Cannot reach the gateway at {base_url}. Check your network connection."));
    }
    hints
}
