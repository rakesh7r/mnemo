use crate::types::{CaptureSnapshot, CoreError, Provider, Result, Source};
use std::collections::HashSet;

pub const MAX_CAPTURE_BYTES: usize = 8 * 1024 * 1024;

pub fn decode_capture(payload: &[u8]) -> Result<CaptureSnapshot> {
    if payload.len() > MAX_CAPTURE_BYTES {
        return Err(CoreError::InvalidInput);
    }
    let mut snapshot: CaptureSnapshot =
        serde_json::from_slice(payload).map_err(|_| CoreError::InvalidInput)?;
    if snapshot.schema_version != 1
        || !identity(&snapshot.session_key)
        || snapshot
            .source_key
            .as_deref()
            .is_some_and(|key| !identity(key))
        || snapshot
            .title
            .as_ref()
            .is_some_and(|title| title.len() > 4096 || title.contains('\0'))
        || snapshot.observed_at < 0
        || snapshot.messages.is_empty()
        || snapshot.messages.len() > 10_000
        || (snapshot.provider == Provider::Unknown
            && matches!(snapshot.source_kind, Source::Native | Source::Browser))
    {
        return Err(CoreError::InvalidInput);
    }
    if let Some(url) = &snapshot.source_url {
        snapshot.source_url = Some(
            snapshot
                .provider
                .safe_url(url)
                .ok_or(CoreError::InvalidInput)?,
        );
    }
    let mut keys = HashSet::new();
    let mut ordinals = HashSet::new();
    for message in &snapshot.messages {
        if message
            .source_message_key
            .as_deref()
            .is_some_and(|key| !identity(key) || !keys.insert(key))
            || message
                .ordinal
                .is_some_and(|ordinal| !ordinals.insert(ordinal))
            || message.text.trim().is_empty()
            || message.text.contains('\0')
        {
            return Err(CoreError::InvalidInput);
        }
    }
    Ok(snapshot)
}

fn identity(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 512
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::conversations::tests::turn;
    use crate::types::Completeness;

    pub fn snapshot() -> CaptureSnapshot {
        CaptureSnapshot {
            schema_version: 1,
            provider: Provider::Chatgpt,
            source_kind: Source::Browser,
            source_key: Some("fixture-conversation".into()),
            session_key: "fixture-session".into(),
            title: None,
            source_url: Some("https://chatgpt.com/c/fixture-conversation".into()),
            observed_at: 1,
            completeness: Completeness::Full,
            messages: vec![turn("Fixture")],
        }
    }

    #[test]
    fn capture_boundary_rejects_invalid_payloads_and_cleans_urls() {
        assert!(decode_capture(&vec![0; MAX_CAPTURE_BYTES + 1]).is_err());
        assert!(decode_capture(b"{ malformed").is_err());
        let mut event = snapshot();
        for url in [
            "http://chatgpt.com/c/test",
            "https://chatgpt.com.example/c/test",
            "https://chatgpt.com@other.example/c/test",
            "https://chatgpt.com/c/one/two",
            "https://claude.ai/chat/test",
        ] {
            event.source_url = Some(url.into());
            assert!(decode_capture(&serde_json::to_vec(&event).unwrap()).is_err());
        }
        event.source_url = Some("https://chatgpt.com/c/test?value=fixture#fragment".into());
        let parsed = decode_capture(&serde_json::to_vec(&event).unwrap()).unwrap();
        assert_eq!(
            parsed.source_url.as_deref(),
            Some("https://chatgpt.com/c/test")
        );
        event.schema_version = 2;
        assert!(decode_capture(&serde_json::to_vec(&event).unwrap()).is_err());
    }
}
