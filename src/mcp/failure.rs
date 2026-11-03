//! Machine-readable recovery information; null completion means the outcome is unknown.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ToolFailure {
    pub code: String,
    pub message: String,
    pub action_completed: Option<bool>,
    /// Whether repeating this same tool call is appropriate, not whether saving can be retried.
    pub retryable: bool,
    pub exchange_id: Option<u64>,
    #[serde(flatten)]
    pub details: serde_json::Map<String, serde_json::Value>,
}
impl ToolFailure {
    pub fn new(
        code: &str,
        message: impl Into<String>,
        completed: Option<bool>,
        retryable: bool,
        exchange_id: Option<u64>,
    ) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            action_completed: completed,
            retryable,
            exchange_id,
            details: Default::default(),
        }
    }
    pub fn encode(self) -> String {
        serde_json::to_string(&self).expect("ToolFailure is serializable")
    }
    pub fn from_error(error: &str, readonly: bool) -> Self {
        serde_json::from_str(error).unwrap_or_else(|_| {
            if let Ok(Value::Object(mut details)) = serde_json::from_str::<Value>(error)
                && details.get("status").and_then(Value::as_str) == Some("needs_input")
            {
                let message = details
                    .remove("message")
                    .and_then(|value| value.as_str().map(str::to_owned))
                    .unwrap_or_else(|| {
                        "Fill the referenced project resource in Recon before sending".into()
                    });
                for key in ["code", "action_completed", "retryable", "exchange_id"] {
                    details.remove(key);
                }
                let mut failure = Self::new("needs_input", message, Some(false), false, None);
                failure.details = details;
                return failure;
            }
            Self::new(
                "operation_failed",
                error,
                readonly.then_some(false),
                false,
                None,
            )
        })
    }
    pub fn value(self) -> Value {
        serde_json::to_value(self).expect("ToolFailure is serializable")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completed_sends_keep_identity_and_never_offer_a_same_call_retry() {
        let encoded = ToolFailure::new(
            "persistence_failed",
            "Request completed; do not resend",
            Some(true),
            false,
            Some(42),
        )
        .encode();
        let value = ToolFailure::from_error(&encoded, false).value();
        assert_eq!(value["exchange_id"], 42);
        assert_eq!(value["action_completed"], true);
        assert_eq!(value["retryable"], false);
        let unknown = ToolFailure::from_error("Channel closed", false).value();
        assert!(unknown["action_completed"].is_null());
        assert_eq!(unknown["retryable"], false);
        let invalid_read = ToolFailure::from_error("Could not restore Findings", true).value();
        assert_eq!(invalid_read["action_completed"], false);
        assert_eq!(
            invalid_read["retryable"], false,
            "an unclassified read failure may require user correction"
        );
    }
}
