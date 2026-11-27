use crate::{
    cli_discovery,
    intelligence::{
        Capabilities, Discovery, GenerationRequest, GenerationResponse, Health, IntelligenceKind,
        IntelligenceProvider,
    },
    subprocess,
    types::{CoreError, Result},
};
use serde_json::{json, Value};
use std::{path::PathBuf, sync::atomic::AtomicBool};

pub struct Codex {
    pub binary: Option<PathBuf>,
}

impl IntelligenceProvider for Codex {
    fn discover(&self) -> Discovery {
        let kind = IntelligenceKind::Codex;
        let binary = cli_discovery::find_binary(kind, self.binary.as_deref()).ok();
        let version = binary.as_ref().and_then(subprocess::version);
        cli_discovery::classify(kind, binary.as_ref(), version.as_deref(), false, false)
    }
    fn health_check(&self) -> Health {
        self.discover().health
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            generation: false,
            local: false,
            tool_free: false,
            max_request_bytes: 0,
        }
    }
    fn generate(&self, _: &GenerationRequest, _: &AtomicBool) -> Result<GenerationResponse> {
        Err(CoreError::PolicyBlocked)
    }
}

#[derive(Debug, PartialEq)]
pub struct Catalog {
    pub account: Health,
    pub model_names: Vec<String>,
}

pub fn initialize() -> Value {
    json!({"method":"initialize","id":1,"params":{"clientInfo":{"name":"mnemo","title":"Mnemo","version":env!("CARGO_PKG_VERSION")}}})
}

pub fn catalog_requests(reply: &Value) -> Result<[Value; 3]> {
    if reply["id"].as_u64() != Some(1) || !reply["result"].is_object() {
        return Err(CoreError::Transport);
    }
    Ok([
        json!({"method":"initialized"}),
        json!({"method":"account/read","id":2,"params":{"refreshToken":false}}),
        json!({"method":"model/list","id":3,"params":{"limit":25}}),
    ])
}

pub fn catalog(account: &Value, models: &Value) -> Result<Catalog> {
    if account["id"].as_u64() != Some(2) || models["id"].as_u64() != Some(3) {
        return Err(CoreError::Transport);
    }
    let auth = match account["result"]["account"]["type"].as_str() {
        Some("chatgpt") => Health::Ready,
        Some(_) => Health::PolicyBlocked,
        None if account["result"].is_object() => Health::AuthRequired,
        None => return Err(CoreError::Transport),
    };
    let result = models["result"]["data"]
        .as_array()
        .ok_or(CoreError::Transport)?;
    let model_names = result
        .iter()
        .filter_map(|model| model["model"].as_str())
        .filter(|name| name.len() <= 128)
        .take(25)
        .map(str::to_owned)
        .collect();
    Ok(Catalog {
        account: auth,
        model_names,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_app_server_fixture_negotiates_without_refresh_or_paid_fallback() {
        assert_eq!(initialize()["method"], "initialize");
        let commands = catalog_requests(&json!({"id":1,"result":{"userAgent":"fixture"}})).unwrap();
        assert_eq!(commands[0]["method"], "initialized");
        assert_eq!(commands[1]["params"]["refreshToken"], false);
        let response = json!({"id":3,"result":{"data":[{"model":"fixture"}]}});
        assert_eq!(
            catalog(
                &json!({"id":2,"result":{"account":{"type":"apiKey"}}}),
                &response
            )
            .unwrap()
            .account,
            Health::PolicyBlocked
        );
        assert_eq!(
            catalog(&json!({"id":2,"result":{"account":null}}), &response)
                .unwrap()
                .account,
            Health::AuthRequired
        );
        assert!(!Codex { binary: None }.capabilities().generation);
    }
}
