//! Embedded project templates.

/// Files of a Rattle app, the default, as (relative path, contents).
pub const RATTLE_TEMPLATES: &[(&str, &str)] = &[
    (".gitignore", include_str!("../templates/rattle/.gitignore")),
    (
        "rattlekit.json",
        include_str!("../templates/rattle/rattlekit.json"),
    ),
    (
        "src/main.rt",
        include_str!("../templates/rattle/src/main.rt"),
    ),
    ("src/ui.rt", include_str!("../templates/rattle/src/ui.rt")),
    (
        "image/Cargo.toml",
        include_str!("../templates/rattle/image/Cargo.toml"),
    ),
    (
        "image/main.rs",
        include_str!("../templates/rattle/image/main.rs"),
    ),
    ("README.md", include_str!("../templates/rattle/README.md")),
];

/// Files written by `rattlekit init --rust`, as (relative path, contents).
pub const TEMPLATES: &[(&str, &str)] = &[
    (".gitignore", include_str!("../templates/app/.gitignore")),
    (
        "rattlekit.json",
        include_str!("../templates/app/rattlekit.json"),
    ),
    (
        "capabilities/default.json",
        include_str!("../templates/app/capabilities/default.json"),
    ),
    (
        "ui/index.html",
        include_str!("../templates/app/ui/index.html"),
    ),
    ("ui/main.js", include_str!("../templates/app/ui/main.js")),
    (
        "ui/rattlekit.css",
        include_str!("../../rattlekit/ui/rattlekit.css"),
    ),
    (
        "host/Cargo.toml",
        include_str!("../templates/app/host/Cargo.toml"),
    ),
    (
        "host/build.rs",
        include_str!("../templates/app/host/build.rs"),
    ),
    (
        "host/src/main.rs",
        include_str!("../templates/app/host/src/main.rs"),
    ),
    ("README.md", include_str!("../templates/app/README.md")),
];

#[cfg(test)]
mod tests {
    /// Examples carry a copy of the API bindings `init` writes.
    #[test]
    fn example_bindings_match_the_template() {
        let template = include_str!("../templates/rattle/src/ui.rt");
        for copy in [
            include_str!("../../../examples/rattle-todo/src/ui.rt"),
            include_str!("../../../examples/rattle-moorfinch/src/ui.rt"),
        ] {
            assert_eq!(
                template, copy,
                "copy templates/rattle/src/ui.rt to the examples"
            );
        }
    }

    /// Every `rust_name` in the bindings is a function `rattlekit::rt` has.
    /// `rattle shims` checks the signatures; this catches a typo without it.
    #[test]
    fn bindings_name_existing_functions() {
        let template = include_str!("../templates/rattle/src/ui.rt");
        let sources = [
            include_str!("../../rattlekit/src/rt/mod.rs"),
            include_str!("../../rattlekit/src/rt/view.rs"),
            include_str!("../../rattlekit/src/rt/data.rs"),
        ]
        .concat();
        for line in template.lines() {
            let Some(rest) = line.trim().strip_prefix("#[rust_name = \"") else {
                continue;
            };
            let (owner, name) = rest.trim_end_matches("\"]").split_once("::").unwrap();
            let body = sources
                .split(&format!("impl {owner} {{"))
                .nth(1)
                .unwrap_or_else(|| panic!("no impl {owner}"));
            assert!(
                body.contains(&format!("pub fn {name}("))
                    || body.contains(&format!("pub fn {name}<")),
                "rattlekit::rt has no {owner}::{name}"
            );
        }
    }
}
