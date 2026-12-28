//! The view tree a Rattle app renders instead of writing HTML.
//!
//! Rattle owns the state: it builds a [`View`] from it, hands the tree to
//! [`App::render`](super::App::render), and gets back one command per user
//! action. Every string is escaped here, so app data can never become markup.

use std::fmt::Write as _;

use super::markdown;

/// One widget, with its children.
#[derive(Debug, Clone, Default)]
pub struct View {
    tag: &'static str,
    /// Attribute name and unescaped value.
    attrs: Vec<(&'static str, String)>,
    classes: Vec<String>,
    text: Option<String>,
    markdown: Option<String>,
    children: Vec<View>,
    /// The action this widget can send, if any.
    action: Option<String>,
}

/// Elements that take no content and no closing tag.
const VOID: &[&str] = &["input", "hr", "img", "br"];

pub(super) fn escape(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
}

impl View {
    fn element(tag: &'static str, class: &str) -> Self {
        let mut view = Self {
            tag,
            ..Self::default()
        };
        if !class.is_empty() {
            view.classes.push(class.to_owned());
        }
        view
    }

    fn with_text(tag: &'static str, class: &str, text: &str) -> Self {
        let mut view = Self::element(tag, class);
        view.text = Some(text.to_owned());
        view
    }

    fn attr(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.attrs.push((name, value.into()));
        self
    }

    /// Records `action` and the attribute that tells the page when to send it.
    fn on(mut self, attribute: &'static str, action: &str) -> Self {
        if !action.is_empty() {
            self.action = Some(action.to_owned());
            self.attrs.push((attribute, action.to_owned()));
        }
        self
    }

    // Layout.

    /// Children stacked top to bottom.
    pub fn column() -> Self {
        Self::element("div", "rk-column")
    }

    /// Children side by side, wrapping when the window is narrow.
    pub fn row() -> Self {
        Self::element("div", "rk-row")
    }

    /// A column in a bordered panel.
    pub fn card() -> Self {
        Self::element("section", "rk-card")
    }

    /// Children in `columns` equal columns (1 to 12).
    pub fn grid(columns: u32) -> Self {
        Self::element("div", "rk-grid").attr("data-cols", columns.clamp(1, 12).to_string())
    }

    /// A dialog drawn over the page. Add it only while it should be open.
    pub fn modal(title: &str) -> Self {
        let mut view = Self::element("div", "rk-modal");
        view.attrs.push(("role", "dialog".into()));
        view.attrs.push(("aria-modal", "true".into()));
        view.attrs.push(("aria-label", title.to_owned()));
        view.children.push(Self::with_text("h2", "", title));
        view
    }

    /// Flexible empty space that pushes later siblings away.
    pub fn spacer() -> Self {
        Self::element("div", "rk-spacer")
    }

    /// A horizontal rule.
    pub fn divider() -> Self {
        Self::element("hr", "")
    }

    // Text.

    pub fn heading(text: &str) -> Self {
        Self::with_text("h1", "", text)
    }

    pub fn subheading(text: &str) -> Self {
        Self::with_text("h2", "", text)
    }

    pub fn text(text: &str) -> Self {
        Self::with_text("p", "", text)
    }

    /// Secondary text.
    pub fn muted(text: &str) -> Self {
        Self::with_text("p", "rk-muted", text)
    }

    /// A whole number, so Rattle code needs no string formatting to show one.
    pub fn number(value: i64) -> Self {
        Self::with_text("p", "rk-number", &value.to_string())
    }

    /// Secondary text such as "3 left".
    pub fn counted(value: i64, label: &str) -> Self {
        Self::with_text("p", "rk-muted", &format!("{value} {label}"))
    }

    /// Preformatted monospace text.
    pub fn code(text: &str) -> Self {
        Self::with_text("pre", "", text)
    }

    pub fn badge(text: &str) -> Self {
        Self::with_text("span", "rk-badge", text)
    }

    /// An image from the app's assets or a `data:` URL.
    pub fn image(source: &str, alt: &str) -> Self {
        Self::element("img", "")
            .attr("src", source)
            .attr("alt", alt)
    }

    // Controls. Each sends its action as a command.

    pub fn button(label: &str, action: &str) -> Self {
        Self::with_text("button", "", label)
            .attr("type", "button")
            .on("data-click", action)
    }

    /// The main action of a screen.
    pub fn primary_button(label: &str, action: &str) -> Self {
        let mut view = Self::button(label, action);
        view.classes.push("rk-primary".into());
        view
    }

    /// A destructive action.
    pub fn danger_button(label: &str, action: &str) -> Self {
        let mut view = Self::button(label, action);
        view.classes.push("rk-danger".into());
        view
    }

    /// A button in a tab strip; `selected` marks the current one.
    pub fn tab(label: &str, action: &str, selected: bool) -> Self {
        let mut view = Self::button(label, action).attr("role", "tab");
        view.classes.push("rk-tab".into());
        view.attrs.push((
            "aria-selected",
            if selected { "true" } else { "false" }.into(),
        ));
        view
    }

    fn field(kind: &str, name: &str, value: &str) -> Self {
        Self::element("input", "")
            .attr("type", kind)
            .attr("name", name)
            .attr("value", value)
    }

    /// A one-line text field. Enter sends `action`.
    pub fn input(name: &str, value: &str, placeholder: &str, action: &str) -> Self {
        Self::field("text", name, value)
            .attr("placeholder", placeholder)
            .attr(
                "aria-label",
                if placeholder.is_empty() {
                    name
                } else {
                    placeholder
                },
            )
            .on("data-enter", action)
    }

    /// Like [`View::input`], hiding what is typed.
    pub fn password(name: &str, placeholder: &str, action: &str) -> Self {
        Self::field("password", name, "")
            .attr("placeholder", placeholder)
            .attr(
                "aria-label",
                if placeholder.is_empty() {
                    name
                } else {
                    placeholder
                },
            )
            .on("data-enter", action)
    }

    /// A multi-line text field. `action` is sent after the text changes.
    pub fn textarea(name: &str, value: &str, action: &str) -> Self {
        Self::with_text("textarea", "", value)
            .attr("name", name)
            .attr("aria-label", name)
            .on("data-change", action)
    }

    pub fn checkbox(name: &str, label: &str, checked: bool, action: &str) -> Self {
        let mut input = Self::element("input", "")
            .attr("type", "checkbox")
            .attr("name", name)
            .on("data-change", action);
        if checked {
            input.attrs.push(("checked", String::new()));
        }
        let mut wrapper = Self::element("label", "rk-check");
        wrapper.children.push(input);
        wrapper.children.push(Self::with_text("span", "", label));
        wrapper
    }

    /// A drop-down list; add choices with [`View::add_option`].
    pub fn select(name: &str, action: &str) -> Self {
        Self::element("select", "")
            .attr("name", name)
            .attr("aria-label", name)
            .on("data-change", action)
    }

    pub fn add_option(select: &mut Self, value: &str, label: &str, selected: bool) {
        let mut option = Self::with_text("option", "", label).attr("value", value);
        if selected {
            option.attrs.push(("selected", String::new()));
        }
        select.children.push(option);
    }

    pub fn slider(name: &str, min: i64, max: i64, value: i64, action: &str) -> Self {
        Self::field("range", name, &value.to_string())
            .attr("min", min.to_string())
            .attr("max", max.to_string())
            .attr("aria-label", name)
            .on("data-change", action)
    }

    pub fn progress(value: u64, max: u64) -> Self {
        Self::element("progress", "")
            .attr("value", value.min(max.max(1)).to_string())
            .attr("max", max.max(1).to_string())
    }

    // Tables.

    pub fn table() -> Self {
        Self::element("table", "")
    }

    pub fn table_row() -> Self {
        Self::element("tr", "")
    }

    pub fn heading_cell(text: &str) -> Self {
        Self::with_text("th", "", text)
    }

    /// A table cell; give it text, or add widgets to it.
    pub fn cell(text: &str) -> Self {
        Self::with_text("td", "", text)
    }

    // Composition.

    /// Appends `child` inside `parent`. Widgets that hold no content (inputs,
    /// dividers, images) ignore children.
    pub fn add(parent: &mut Self, child: Self) {
        parent.children.push(child);
    }

    /// A few kinds of Markdown (paragraphs, headings, lists, fenced code,
    /// `code` and **bold**), safe to use on text from anywhere.
    pub fn markdown(source: &str) -> Self {
        let mut view = Self::element("div", "rk-markdown");
        view.markdown = Some(source.to_owned());
        view
    }

    /// Sends `action` on Enter. In a textarea, Shift+Enter still makes a new
    /// line.
    pub fn on_enter(view: &mut Self, action: &str) {
        if !action.is_empty() {
            view.action = Some(action.to_owned());
            view.attrs.push(("data-enter", action.to_owned()));
        }
    }

    /// Sets the hint an empty field shows.
    pub fn placeholder(view: &mut Self, text: &str) {
        view.attrs.push(("placeholder", text.to_owned()));
    }

    /// Keeps a scrolling box at its end while content is added, unless the
    /// user scrolled away. A new `mark` takes it to the end regardless.
    pub fn follow(view: &mut Self, mark: &str) {
        view.attrs.push(("data-follow", mark.to_owned()));
    }

    /// Puts the cursor in this field when it appears, and again whenever
    /// `mark` changes.
    pub fn focus(view: &mut Self, mark: &str) {
        view.attrs.push(("data-focus", mark.to_owned()));
    }

    /// Adds a CSS class, for styling with [`App::set_style`](super::App::set_style).
    pub fn class(view: &mut Self, class: &str) {
        view.classes.push(class.to_owned());
    }

    /// Names a widget among its siblings, so it keeps its focus and typed text
    /// when items before it are added or removed.
    pub fn key(view: &mut Self, key: &str) {
        view.attrs.push(("data-key", key.to_owned()));
    }

    /// [`View::key`] for a numbered item.
    pub fn key_number(view: &mut Self, key: i64) {
        Self::key(view, &key.to_string());
    }

    /// [`View::value`] for a numbered item.
    pub fn value_number(view: &mut Self, value: i64) {
        Self::value(view, &value.to_string());
    }

    /// The value sent with this widget's action, read with
    /// [`Command::value`](super::Command::value). Lists use it to say which
    /// item was clicked.
    pub fn value(view: &mut Self, value: &str) {
        view.attrs.push(("data-value", value.to_owned()));
    }

    /// Greys a control out so it cannot send anything.
    pub fn disable(view: &mut Self) {
        view.attrs.push(("disabled", String::new()));
        view.action = None;
    }

    /// The tree as escaped HTML.
    pub(super) fn to_html(&self) -> String {
        let mut out = String::new();
        self.write_html(&mut out);
        out
    }

    /// Every action some widget in the tree can send.
    pub(super) fn actions(&self, into: &mut std::collections::HashSet<String>) {
        if let Some(action) = &self.action {
            into.insert(action.clone());
        }
        for child in &self.children {
            child.actions(into);
        }
    }

    fn write_html(&self, out: &mut String) {
        let tag = if self.tag.is_empty() { "div" } else { self.tag };
        let _ = write!(out, "<{tag}");
        if !self.classes.is_empty() {
            out.push_str(" class=\"");
            escape(out, &self.classes.join(" "));
            out.push('"');
        }
        for (name, value) in &self.attrs {
            let _ = write!(out, " {name}=\"");
            escape(out, value);
            out.push('"');
        }
        out.push('>');
        if VOID.contains(&tag) {
            return;
        }
        if let Some(text) = &self.text {
            escape(out, text);
        }
        if let Some(source) = &self.markdown {
            markdown::render(out, source);
        }
        for child in &self.children {
            child.write_html(out);
        }
        let _ = write!(out, "</{tag}>");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn app_data_is_never_markup() {
        let mut page = View::column();
        View::add(&mut page, View::text("<script>alert(1)</script>"));
        View::add(
            &mut page,
            View::input("n", "\"><img src=x>", "a & b", "save"),
        );
        let html = page.to_html();
        assert!(!html.contains("<script>"), "{html}");
        assert!(!html.contains("<img"), "{html}");
        assert!(html.contains("&lt;script&gt;"), "{html}");
        assert!(html.contains("placeholder=\"a &amp; b\""), "{html}");
    }

    #[test]
    fn collects_only_the_actions_that_can_fire() {
        let mut page = View::row();
        View::add(&mut page, View::button("Add", "add"));
        View::add(&mut page, View::checkbox("done", "Done", true, "toggle"));
        let mut off = View::button("Off", "off");
        View::disable(&mut off);
        View::add(&mut page, off);
        let mut actions = HashSet::new();
        page.actions(&mut actions);
        assert_eq!(
            actions,
            HashSet::from(["add".to_owned(), "toggle".to_owned()])
        );
        assert!(page.to_html().contains("checked=\"\""));
    }
}
