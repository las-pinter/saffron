//! The MCP wire layer: the JSON-RPC envelopes and the protocol revision Saffron
//! speaks. The methods themselves need the server's state, so they live beside it.

use serde_json::{Value, json};

/// The protocol revision this endpoint answers with.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// A request that ends with a JSON-RPC error object instead of a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// The JSON-RPC error code.
    pub code: i64,
    /// The human message.
    pub message: String,
}

impl Fault {
    /// -32602: the params do not fit the method.
    #[must_use]
    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self {
            code: -32602,
            message: message.into(),
        }
    }

    /// -32601: no such method.
    #[must_use]
    pub fn unknown_method(method: &str) -> Self {
        Self {
            code: -32601,
            message: format!("there is no method named {method:?}"),
        }
    }
}

/// A JSON-RPC result envelope.
#[must_use]
pub fn result(id: &Value, result: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// A JSON-RPC error envelope.
#[must_use]
pub fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelopes_carry_the_version_and_the_id() {
        let id = json!(7);
        assert_eq!(
            result(&id, &json!({ "ok": true })),
            json!({ "jsonrpc": "2.0", "id": 7, "result": { "ok": true } })
        );
        assert_eq!(
            error(&id, -32601, "no such method"),
            json!({ "jsonrpc": "2.0", "id": 7, "error": { "code": -32601, "message": "no such method" } })
        );
    }

    #[test]
    fn faults_name_their_code() {
        assert_eq!(Fault::invalid_params("x").code, -32602);
        let unknown = Fault::unknown_method("tools/nope");
        assert_eq!(unknown.code, -32601);
        assert!(unknown.message.contains("tools/nope"));
    }
}
