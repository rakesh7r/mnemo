use crate::intelligence::{Discovery, Health, IntelligenceKind};
use crate::types::{hash, CoreError, Result};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub struct Binary {
    pub path: PathBuf,
    signature: String,
}

impl Binary {
    pub fn resolve(path: &Path) -> Result<Self> {
        if !path.is_absolute() {
            return Err(CoreError::InvalidInput);
        }
        let path = fs::canonicalize(path).map_err(|_| CoreError::NotFound)?;
        let info = fs::metadata(&path).map_err(|_| CoreError::NotFound)?;
        if !info.is_file() || info.mode() & 0o111 == 0 {
            return Err(CoreError::InvalidInput);
        }
        let signature = hash(&format!(
            "{}:{}:{}:{}:{}",
            info.dev(),
            info.ino(),
            info.len(),
            info.mtime(),
            info.mtime_nsec()
        ));
        Ok(Self { path, signature })
    }

    pub fn is_unchanged(&self) -> bool {
        Self::resolve(&self.path).is_ok_and(|current| current.signature == self.signature)
    }
}

pub fn find_binary(kind: IntelligenceKind, override_path: Option<&Path>) -> Result<Binary> {
    if let Some(path) = override_path {
        return Binary::resolve(path);
    }
    let file = match kind {
        IntelligenceKind::Codex => "codex",
        IntelligenceKind::ClaudeCode => "claude",
        IntelligenceKind::Ollama => "ollama",
        _ => return Err(CoreError::ProviderUnavailable),
    };
    for directory in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        if let Ok(binary) = Binary::resolve(&Path::new(directory).join(file)) {
            return Ok(binary);
        }
    }
    Err(CoreError::NotFound)
}

pub fn classify(
    kind: IntelligenceKind,
    binary: Option<&Binary>,
    version: Option<&str>,
    authenticated: bool,
    policy: bool,
) -> Discovery {
    let health = if binary.is_none() {
        Health::Missing
    } else if version.is_none_or(|text| !text.bytes().any(|byte| byte.is_ascii_digit())) {
        Health::UnsupportedVersion
    } else if !policy {
        Health::PolicyBlocked
    } else if !authenticated {
        Health::AuthRequired
    } else {
        Health::Ready
    };
    Discovery {
        kind,
        health,
        version: version.map(str::to_owned),
        binary: binary.map(|binary| binary.path.to_string_lossy().into_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_reports_missing_unsupported_auth_required_and_policy_blocked() {
        let kind = IntelligenceKind::Codex;
        assert!(Binary::resolve(Path::new("relative")).is_err());
        let binary = Binary::resolve(Path::new("/usr/bin/true")).unwrap();
        for (present, version, auth, policy, expected) in [
            (false, None, false, false, Health::Missing),
            (
                true,
                Some("unknown"),
                false,
                false,
                Health::UnsupportedVersion,
            ),
            (true, Some("0.171.0"), true, false, Health::PolicyBlocked),
            (true, Some("0.171.0"), false, true, Health::AuthRequired),
            (true, Some("0.171.0"), true, true, Health::Ready),
        ] {
            assert_eq!(
                classify(kind, present.then_some(&binary), version, auth, policy).health,
                expected
            );
        }
        assert!(binary.is_unchanged());
    }
}
