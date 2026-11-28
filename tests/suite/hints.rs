//! Advice for known failures.

use triton_code::hints::failure_hints;

#[test]
fn known_failures_get_advice_and_unknown_ones_get_none() {
    let hints = |text: &str| failure_hints(text, "api-glm-5.3", "https://gateway.test");
    assert_eq!(hints("POST /v1/v1/responses 404"), ["The address has /v1 twice. Set TRITON_BASE_URL to the host root, with no /v1."]);
    assert!(hints("HTTP 401 Unauthorized")[0].starts_with("The gateway rejected TRITONAI_API_KEY (model api-glm-5.3)"));
    assert!(hints("model not available for this API key")[0].contains("cannot use model api-glm-5.3"));
    assert_eq!(hints("error sending request for url"), ["Cannot reach the gateway at https://gateway.test. Check your network connection."]);
    assert!(hints("something else").is_empty());
}
