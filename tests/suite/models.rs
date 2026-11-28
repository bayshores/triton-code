//! Reading the gateway's model list.

use triton_code::models::chat_models;

#[test]
fn only_chat_models_are_listed_and_a_refusal_gives_its_reason() {
    let body = r#"{"data":[{"id":"api-embed","mode":"embedding"},{"id":"api-glm-5.3-flash","mode":"chat"},{"id":"nrp/x","mode":null},{"id":"api-muse","mode":"chat"}]}"#;
    assert_eq!(chat_models(body), Ok(vec!["api-glm-5.3-flash".to_string(), "api-muse".to_string()]));
    assert_eq!(chat_models(r#"{"error":{"message":"Invalid key"}}"#), Err("Invalid key".to_string()));
    assert_eq!(chat_models("<html>"), Err("the gateway's answer was not a model list".to_string()));
}
