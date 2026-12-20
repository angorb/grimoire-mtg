//! Markdown for deck descriptions and card notes (DECK-06).
//!
//! Output is safe to put in the page as HTML: raw HTML in the source is shown
//! as text, images become their alt text (nothing is fetched), and only
//! `http`, `https` and `mailto` links survive.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html};

fn allowed_link(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

/// Renders Markdown to sanitized HTML.
pub fn render(source: &str) -> String {
    let options =
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    // Links we drop must also drop their closing tag, so track them.
    let mut dropped_links: Vec<bool> = Vec::new();
    let mut in_image = 0usize;
    let events = Parser::new_ext(source, options).filter_map(|event| match event {
        Event::Html(raw) | Event::InlineHtml(raw) => Some(Event::Text(raw)),
        Event::Start(Tag::Image { .. }) => {
            in_image += 1;
            None
        }
        Event::End(TagEnd::Image) => {
            in_image = in_image.saturating_sub(1);
            None
        }
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            let keep = allowed_link(&dest_url);
            dropped_links.push(!keep);
            keep.then_some(Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }))
        }
        Event::End(TagEnd::Link) => {
            if dropped_links.pop().unwrap_or(false) {
                None
            } else {
                Some(Event::End(TagEnd::Link))
            }
        }
        Event::Text(t) if in_image > 0 => Some(Event::Text(t)),
        other => Some(other),
    });
    let mut out = String::with_capacity(source.len() * 3 / 2);
    html::push_html(&mut out, events);
    out
}

/// Plain text with Markdown markers removed (for hover previews and exports
/// that don't support Markdown).
pub fn to_plain_text(source: &str) -> String {
    let mut out = String::new();
    for event in Parser::new(source) {
        match event {
            Event::Text(t) | Event::Code(t) | Event::Html(t) | Event::InlineHtml(t) => {
                out.push_str(&t);
            }
            Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::Paragraph) => {
                out.push(' ');
            }
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_basic_markdown() {
        assert_eq!(
            render("**Ramp** first"),
            "<p><strong>Ramp</strong> first</p>\n"
        );
        assert!(render("# Plan\n- one\n- two").contains("<li>one</li>"));
    }

    #[test]
    fn raw_html_is_escaped() {
        let html = render("<script>alert(1)</script>\n\nhi <b onclick=x>there</b>");
        assert!(!html.contains("<script"), "{html}");
        assert!(!html.contains("<b "), "{html}");
        assert!(html.contains("&lt;script&gt;"), "{html}");
    }

    #[test]
    fn only_safe_links_survive() {
        let html =
            render("[ok](https://scryfall.com) [bad](javascript:alert(1)) [file](file:///etc)");
        assert!(
            html.contains(r#"<a href="https://scryfall.com">ok</a>"#),
            "{html}"
        );
        assert!(!html.contains("javascript"), "{html}");
        assert!(!html.contains("file:"), "{html}");
        assert!(html.contains("bad"), "link text stays: {html}");
    }

    #[test]
    fn images_become_alt_text() {
        let html = render("![a dragon](https://example.com/x.png)");
        assert!(!html.contains("<img"), "{html}");
        assert!(html.contains("a dragon"), "{html}");
    }

    #[test]
    fn plain_text() {
        assert_eq!(
            to_plain_text("**Best** elf.\nTaps for *G*."),
            "Best elf. Taps for G."
        );
    }
}
