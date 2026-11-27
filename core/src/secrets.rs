const MARKER: &str = "[REDACTED]";

pub fn redact(text: &str) -> (String, bool) {
    let mut output = String::with_capacity(text.len());
    let mut offset = 0;
    let mut redacted = false;
    while offset < text.len() {
        let tail = &text[offset..];
        if tail.starts_with("-----BEGIN ")
            && tail
                .lines()
                .next()
                .is_some_and(|line| line.ends_with("PRIVATE KEY-----"))
        {
            let size = tail
                .find("-----END ")
                .and_then(|start| tail[start..].find('\n').map(|length| start + length))
                .unwrap_or(tail.len());
            output.push_str(MARKER);
            offset += size;
            redacted = true;
            continue;
        }
        let prefix = ["sk-ant-", "sk-", "ghp_", "github_pat_", "AKIA", "Bearer "]
            .into_iter()
            .find(|prefix| tail.starts_with(prefix));
        if let Some(prefix) = prefix {
            let length = tail.as_bytes()[prefix.len()..]
                .iter()
                .take_while(|byte| byte.is_ascii_alphanumeric() || b"._-=".contains(byte))
                .count();
            if length >= 16 {
                output.push_str(MARKER);
                offset += prefix.len() + length;
                redacted = true;
                continue;
            }
        }
        let Some(ch) = tail.chars().next() else {
            break;
        };
        output.push(ch);
        offset += ch.len_utf8();
    }
    (output, redacted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        intelligence::IntelligenceKind,
        payload::{
            prepare,
            tests::{candidate, request},
        },
    };

    #[test]
    fn secret_filter_blocks_sensitive_sources_and_redacts_preview_fields() {
        let fake = "sk-ant-this_is_synthetic_data_012345";
        let key = "-----BEGIN PRIVATE KEY-----\nfake\n-----END PRIVATE KEY-----";
        assert_eq!(redact(key), (MARKER.to_owned(), true));
        let mut input = request(IntelligenceKind::Ollama);
        input.question = Some(format!("Look for {fake}"));
        let preview = prepare(
            input,
            vec![
                candidate("chatgpt", "Safe evidence", false),
                candidate("claude", fake, false),
                candidate("gemini", "private fixture", true),
            ],
        )
        .unwrap();
        assert_eq!(preview.preview().redacted_sources, 1);
        assert_eq!(preview.preview().excluded_sources, 1);
        assert!(preview.preview().redacted_question);
        assert!(!preview.preview().exact_json.contains(fake));
        assert!(!preview.preview().exact_json.contains("private fixture"));
    }
}
