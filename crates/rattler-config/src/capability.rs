//! Capability declarations an app requests.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::ConfigError;

/// A capability in `app.security.capabilities`: either a file reference or an inline declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CapabilityEntry {
    /// Path to a capability file, e.g. `"capabilities/default.json"`.
    Reference(String),
    /// Inline capability object.
    Inline(Capability),
}

/// One capability: which windows it covers and what it may call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Capability {
    pub identifier: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub windows: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<Permission>,
}

impl Capability {
    /// Whether `command` may run under this capability. Deny wins over allow.
    pub fn allows(&self, command: &str) -> bool {
        let denied = self
            .permissions
            .iter()
            .any(|p| matches!(p, Permission::Deny(c) if c == command));
        !denied && self.permissions.iter().any(|p| p.allows(command))
    }
}

/// A permission id. Grammar for 0.0.1: `allow-<command>`, `deny-<command>`, `core:default`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Permission {
    Allow(String),
    Deny(String),
    /// The framework's own commands.
    CoreDefault,
}

impl Permission {
    /// Whether this permission alone allows `command`. Deny never allows.
    pub fn allows(&self, command: &str) -> bool {
        match self {
            Self::Allow(c) => c == command,
            Self::Deny(_) => false,
            Self::CoreDefault => is_core_command(command),
        }
    }
}

fn is_core_command(command: &str) -> bool {
    matches!(command, "listen" | "emit") || command.starts_with("core:")
}

impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Allow(c) => write!(f, "allow-{c}"),
            Self::Deny(c) => write!(f, "deny-{c}"),
            Self::CoreDefault => f.write_str("core:default"),
        }
    }
}

impl FromStr for Permission {
    type Err = ConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s == "core:default" {
            return Ok(Self::CoreDefault);
        }
        let parsed = s
            .strip_prefix("allow-")
            .map(|c| Self::Allow(c.to_string()))
            .or_else(|| s.strip_prefix("deny-").map(|c| Self::Deny(c.to_string())))
            .filter(|p| match p {
                Self::Allow(c) | Self::Deny(c) => !c.is_empty(),
                Self::CoreDefault => true,
            });
        parsed.ok_or_else(|| ConfigError::InvalidPermission(s.to_string()))
    }
}

impl TryFrom<String> for Permission {
    type Error = ConfigError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl From<Permission> for String {
    fn from(p: Permission) -> Self {
        p.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_permission_grammar() {
        assert_eq!(
            "allow-greet".parse::<Permission>().unwrap(),
            Permission::Allow("greet".into())
        );
        assert_eq!(
            "deny-note-save".parse::<Permission>().unwrap(),
            Permission::Deny("note-save".into())
        );
        assert_eq!(
            "core:default".parse::<Permission>().unwrap(),
            Permission::CoreDefault
        );
        assert!("allow-".parse::<Permission>().is_err());
        assert!("deny-".parse::<Permission>().is_err());
        assert!("greet".parse::<Permission>().is_err());
        assert_eq!(
            "allow-greet".parse::<Permission>().unwrap().to_string(),
            "allow-greet"
        );
    }

    #[test]
    fn core_default_covers_framework_commands() {
        assert!(Permission::CoreDefault.allows("listen"));
        assert!(Permission::CoreDefault.allows("emit"));
        assert!(!Permission::CoreDefault.allows("greet"));
    }

    #[test]
    fn deny_wins_regardless_of_order() {
        for perms in [
            r#"["allow-greet", "deny-greet"]"#,
            r#"["deny-greet", "allow-greet"]"#,
        ] {
            let cap: Capability = serde_json::from_str(&format!(
                r#"{{"identifier": "default", "permissions": {perms}}}"#
            ))
            .unwrap();
            assert!(!cap.allows("greet"));
            assert!(!cap.allows("other"));
        }
    }

    #[test]
    fn allow_permits_only_its_command() {
        let cap: Capability = serde_json::from_str(
            r#"{"identifier": "default", "windows": ["main"], "permissions": ["allow-greet", "core:default"]}"#,
        )
        .unwrap();
        assert!(cap.allows("greet"));
        assert!(cap.allows("listen"));
        assert!(!cap.allows("note-save"));
    }

    #[test]
    fn entry_is_string_or_inline() {
        let file: CapabilityEntry = serde_json::from_str(r#""capabilities/default.json""#).unwrap();
        assert_eq!(
            file,
            CapabilityEntry::Reference("capabilities/default.json".into())
        );

        let inline: CapabilityEntry = serde_json::from_str(
            r#"{"identifier": "default", "description": "", "windows": ["main"], "permissions": ["allow-greet"]}"#,
        )
        .unwrap();
        assert!(matches!(inline, CapabilityEntry::Inline(_)));
        assert_eq!(
            serde_json::to_string(&inline).unwrap(),
            r#"{"identifier":"default","description":"","windows":["main"],"permissions":["allow-greet"]}"#
        );
    }

    #[test]
    fn capability_rejects_unknown_fields() {
        let err =
            serde_json::from_str::<Capability>(r#"{"identifier": "default", "permisions": []}"#)
                .unwrap_err();
        assert!(err.to_string().contains("unknown field"), "{err}");
    }
}
