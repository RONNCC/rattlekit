//! Access control for commands and capabilities.
//!
//! Default deny: a command runs only when an allow rule matches its window and
//! no deny rule does. Rules collect from every capability that applies.

use std::collections::HashSet;
use std::path::Path;

use glob::Pattern;
use rattler_config::capability::{Capability, CapabilityEntry, Permission};
use rattler_config::config::Config;

use crate::error::Error;

/// What `core:default` grants: the framework's own host commands.
/// `event:listen`/`event:emit` are bridge-local, so they grant nothing here.
pub const CORE_DEFAULT_COMMANDS: &[&str] = &[];

/// One capability's rules, with its window globs compiled.
#[derive(Debug, Clone)]
struct Rule {
    windows: Vec<Pattern>,
    allow: HashSet<String>,
    deny: HashSet<String>,
}

impl Rule {
    fn new(cap: &Capability) -> Result<Self, Error> {
        let windows = cap
            .windows
            .iter()
            .map(|w| {
                Pattern::new(w).map_err(|e| Error::capability(format!("bad window glob {w:?}: {e}")))
            })
            .collect::<Result<_, _>>()?;
        let mut allow = HashSet::new();
        let mut deny = HashSet::new();
        for permission in &cap.permissions {
            match permission {
                Permission::Allow(cmd) => {
                    allow.insert(cmd.clone());
                }
                Permission::Deny(cmd) => {
                    deny.insert(cmd.clone());
                }
                Permission::CoreDefault => {
                    allow.extend(CORE_DEFAULT_COMMANDS.iter().map(|c| c.to_string()));
                }
            }
        }
        Ok(Self {
            windows,
            allow,
            deny,
        })
    }

    fn matches_window(&self, window: &str) -> bool {
        self.windows.iter().any(|p| p.matches(window))
    }
}

/// A reference's file name: `default` -> `default.json`.
pub fn capability_file(reference: &str) -> String {
    if reference.ends_with(".json") {
        reference.to_string()
    } else {
        format!("{reference}.json")
    }
}

/// The key a reference is embedded under: its file stem, so
/// `default`, `default.json` and `capabilities/default.json` all match `default`.
pub fn capability_key(reference: &str) -> &str {
    let name = reference.rsplit('/').next().unwrap_or(reference);
    name.strip_suffix(".json").unwrap_or(name)
}

/// Resolved allowlist.
#[derive(Debug, Default, Clone)]
pub struct Acl {
    rules: Vec<Rule>,
}

impl Acl {
    /// Build the allowlist from config entries. File references load from
    /// `capabilities_dir`; a missing or unparseable file is an error, never a skip.
    pub fn from_config(config: &Config, capabilities_dir: &Path) -> Result<Self, Error> {
        let mut rules = Vec::new();
        for entry in &config.app.security.capabilities {
            let rule = match entry {
                CapabilityEntry::Inline(cap) => Rule::new(cap)?,
                CapabilityEntry::Reference(name) => {
                    let path = capabilities_dir.join(capability_file(name));
                    let text = std::fs::read_to_string(&path).map_err(|e| {
                        Error::capability(format!("capability {}: {e}", path.display()))
                    })?;
                    let cap: Capability = serde_json::from_str(&text).map_err(|e| {
                        Error::capability(format!("capability {}: {e}", path.display()))
                    })?;
                    Rule::new(&cap)?
                }
            };
            rules.push(rule);
        }
        Ok(Self { rules })
    }

    /// Build the allowlist from embedded capability contents, as
    /// `generate_context!` pairs them `(name, contents)`. A reference missing
    /// from the table is an error naming it.
    pub fn from_embedded(
        embedded: &[(&str, &str)],
        config: &Config,
    ) -> Result<Self, Error> {
        let mut rules = Vec::new();
        for entry in &config.app.security.capabilities {
            let rule = match entry {
                CapabilityEntry::Inline(cap) => Rule::new(cap)?,
                CapabilityEntry::Reference(name) => {
                    let stem = capability_key(name);
                    let text = embedded
                        .iter()
                        .find(|(key, _)| *key == stem)
                        .map(|(_, text)| *text)
                        .ok_or_else(|| {
                            Error::capability(format!(
                                "capability {stem} is not embedded at build time"
                            ))
                        })?;
                    let cap: Capability = serde_json::from_str(text).map_err(|e| {
                        Error::capability(format!("capability {stem}: {e}"))
                    })?;
                    Rule::new(&cap)?
                }
            };
            rules.push(rule);
        }
        Ok(Self { rules })
    }

    /// May `window` run `command`? Deny wins over allow, and no match denies.
    pub fn resolve(&self, window: &str, command: &str) -> bool {
        let mut allowed = false;
        for rule in self.rules.iter().filter(|r| r.matches_window(window)) {
            if rule.deny.contains(command) {
                return false;
            }
            allowed |= rule.allow.contains(command);
        }
        allowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acl(caps: &[Capability]) -> Acl {
        Acl {
            rules: caps.iter().map(|c| Rule::new(c).unwrap()).collect(),
        }
    }

    fn cap(windows: &[&str], permissions: &[Permission]) -> Capability {
        Capability {
            identifier: "test".into(),
            description: String::new(),
            windows: windows.iter().map(|w| w.to_string()).collect(),
            permissions: permissions.to_vec(),
        }
    }

    fn allow(cmd: &str) -> Permission {
        Permission::Allow(cmd.into())
    }

    fn deny(cmd: &str) -> Permission {
        Permission::Deny(cmd.into())
    }

    #[test]
    fn default_deny_for_unknown_command() {
        let a = acl(&[]);
        assert!(!a.resolve("main", "greet"));
    }

    #[test]
    fn allows_only_listed_command() {
        let a = acl(&[cap(&["main"], &[allow("greet")])]);
        assert!(a.resolve("main", "greet"));
        assert!(!a.resolve("main", "other"));
    }

    #[test]
    fn deny_overrides_allow() {
        let a = acl(&[
            cap(&["main"], &[allow("greet")]),
            cap(&["main"], &[deny("greet")]),
        ]);
        assert!(!a.resolve("main", "greet"));
    }

    #[test]
    fn deny_wins_over_glob_allow() {
        let a = acl(&[
            cap(&["*"], &[allow("greet")]),
            cap(&["set*"], &[deny("greet")]),
        ]);
        assert!(!a.resolve("settings", "greet"));
        assert!(a.resolve("main", "greet"));
    }

    #[test]
    fn glob_window_match() {
        let a = acl(&[cap(&["*"], &[allow("greet")])]);
        assert!(a.resolve("settings", "greet"));
        let exact = acl(&[cap(&["main"], &[allow("greet")])]);
        assert!(exact.resolve("main", "greet"));
        assert!(!exact.resolve("settings", "greet"));
    }

    #[test]
    fn core_default_grants_nothing() {
        // listen/emit are bridge-local: there are no host commands to grant.
        let a = acl(&[cap(&["main"], &[Permission::CoreDefault])]);
        assert!(!a.resolve("main", "event:listen"));
        assert!(!a.resolve("main", "event:emit"));
        assert!(!a.resolve("main", "greet"));
    }
}
