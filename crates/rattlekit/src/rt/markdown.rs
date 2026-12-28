//! The little Markdown a chat reply uses: paragraphs, headings, lists, fenced
//! code, `code` and **bold**. Everything is escaped first, so no input can
//! become markup of its own; links and raw HTML show as the text they are.

use super::view::escape;

#[derive(PartialEq, Clone, Copy)]
enum Block {
    None,
    Paragraph,
    Bullets,
    Numbers,
}

impl Block {
    fn tags(self) -> (&'static str, &'static str) {
        match self {
            Block::None => ("", ""),
            Block::Paragraph => ("<p>", "</p>"),
            Block::Bullets => ("<ul>", "</ul>"),
            Block::Numbers => ("<ol>", "</ol>"),
        }
    }
}

/// Closes what is open and opens `next`, unless it already is.
fn switch(out: &mut String, open: &mut Block, next: Block) -> bool {
    if *open == next {
        return false;
    }
    out.push_str(open.tags().1);
    out.push_str(next.tags().0);
    *open = next;
    true
}

/// Escaped text with `code` and **bold** spans. A marker with no partner stays.
fn inline(out: &mut String, text: &str) {
    let mut rest = text;
    loop {
        let code = span(rest, "`");
        let bold = span(rest, "**");
        let (found, tag, width) = match (code, bold) {
            (Some(c), Some(b)) if b.0 < c.0 => (b, "strong", 2),
            (Some(c), _) => (c, "code", 1),
            (None, Some(b)) => (b, "strong", 2),
            (None, None) => break,
        };
        let (start, end) = found;
        escape(out, &rest[..start]);
        out.push('<');
        out.push_str(tag);
        out.push('>');
        let inside = &rest[start + width..end];
        if tag == "code" {
            escape(out, inside);
        } else {
            inline(out, inside);
        }
        out.push_str("</");
        out.push_str(tag);
        out.push('>');
        rest = &rest[end + width..];
    }
    escape(out, rest);
}

/// Where the first `marker` pair with something between them starts and where
/// its closing marker starts.
fn span(text: &str, marker: &str) -> Option<(usize, usize)> {
    let start = text.find(marker)?;
    let from = start + marker.len();
    let end = from + text[from..].find(marker)?;
    (end > from).then_some((start, end))
}

fn numbered(line: &str) -> Option<&str> {
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 {
        return None;
    }
    line[digits..].strip_prefix(". ")
}

/// Appends `source` as HTML.
pub(super) fn render(out: &mut String, source: &str) {
    let mut open = Block::None;
    let mut fenced = false;
    for line in source.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            if fenced {
                out.push_str("</code></pre>");
            } else {
                switch(out, &mut open, Block::None);
                out.push_str("<pre><code>");
            }
            fenced = !fenced;
            continue;
        }
        if fenced {
            escape(out, line);
            out.push('\n');
            continue;
        }
        if trimmed.is_empty() {
            switch(out, &mut open, Block::None);
            continue;
        }
        let level = trimmed.len() - trimmed.trim_start_matches('#').len();
        if let Some(title) = trimmed[level..].strip_prefix(' ').filter(|_| level > 0) {
            switch(out, &mut open, Block::None);
            out.push_str("<h3>");
            inline(out, title);
            out.push_str("</h3>");
            continue;
        }
        let item = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .map(|text| (Block::Bullets, text))
            .or_else(|| numbered(trimmed).map(|text| (Block::Numbers, text)));
        if let Some((list, text)) = item {
            switch(out, &mut open, list);
            out.push_str("<li>");
            inline(out, text);
            out.push_str("</li>");
            continue;
        }
        if !switch(out, &mut open, Block::Paragraph) {
            out.push_str("<br>");
        }
        inline(out, trimmed);
    }
    // A reply still streaming may stop inside a fence.
    if fenced {
        out.push_str("</code></pre>");
    }
    switch(out, &mut open, Block::None);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html(source: &str) -> String {
        let mut out = String::new();
        render(&mut out, source);
        out
    }

    #[test]
    fn blocks_and_spans() {
        assert_eq!(
            html("# Title\nOne **bold** and `a<b`\nsame paragraph\n\n- x\n- y\n1. z"),
            "<h3>Title</h3><p>One <strong>bold</strong> and <code>a&lt;b</code><br>same paragraph</p>\
             <ul><li>x</li><li>y</li></ul><ol><li>z</li></ol>"
        );
        assert_eq!(
            html("```rust\nlet a = \"<i>\";\n\n**not bold**"),
            "<pre><code>let a = &quot;&lt;i&gt;&quot;;\n\n**not bold**\n</code></pre>"
        );
    }

    #[test]
    fn nothing_becomes_markup() {
        for hostile in [
            "<img src=x onerror=alert(1)>",
            "[x](javascript:alert(1))",
            "**<script>**",
            "`</code><script>`",
            "# <iframe>",
            "- <a href=//evil>",
        ] {
            let out = html(hostile);
            assert!(!out.contains("<img"), "{out}");
            assert!(!out.contains("<script"), "{out}");
            assert!(!out.contains("<iframe"), "{out}");
            assert!(!out.contains("<a "), "{out}");
        }
    }

    #[test]
    fn unpartnered_markers_and_odd_text_survive() {
        assert_eq!(html("2 ** 3 and ` alone"), "<p>2 ** 3 and ` alone</p>");
        assert_eq!(
            html("#hashtag 1.5 é**é**"),
            "<p>#hashtag 1.5 é<strong>é</strong></p>"
        );
        assert_eq!(html("````"), "<pre><code></code></pre>");
    }
}
