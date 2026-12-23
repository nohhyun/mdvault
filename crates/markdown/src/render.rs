use crate::events::events;
use crate::parse::{parse, split_dest};
use crate::target::is_external;
use crate::{Heading, LinkStyle};
use ammonia::Builder;
use pulldown_cmark::{CowStr, Event, LinkType, Parser, Tag, TagEnd, html};
use std::borrow::Cow;
use std::collections::HashSet;

/// Answers where a link leads. Implemented by whoever knows the vault.
pub trait LinkResolver {
    /// What `path` points to, or `None` if nothing matches.
    fn resolve(&self, path: &str, style: LinkStyle) -> Option<Target>;
}

pub struct Target {
    /// From the vault root.
    pub path: String,
    /// It exists, but someone removed it from the vault.
    pub removed: bool,
}

pub struct RenderOptions<'a> {
    /// Prefix for local images, such as `vault://localhost/1/`.
    pub image_base: &'a str,
}

/// Renders a note to sanitized HTML.
///
/// - Vault links become `<a class="internal" data-path data-at>`, with
///   `class="removed"` or `class="unresolved"` instead if that applies.
/// - Top-level blocks and list items carry `data-line` (1-based source line).
/// - Formulas become `<span class="math math-inline">` or `math-display`, holding their source.
/// - Every `id` is prefixed with `md-`, so notes can't clash with the app's own elements.
pub fn render(text: &str, links: &dyn LinkResolver, options: &RenderOptions) -> String {
    let headings = parse(text).headings;
    let mut writer = Writer {
        links,
        options,
        headings: headings.iter(),
        lines: Lines::new(text),
        out: Vec::new(),
        depth: 0,
        open: Vec::new(),
        image: None,
    };
    for (event, range) in events(text, Parser::new_ext(text, crate::options())) {
        writer.event(event, range.start);
    }
    let mut raw = String::with_capacity(text.len() * 3 / 2);
    html::push_html(&mut raw, writer.out.into_iter());
    sanitize(&raw, options.image_base)
}

struct Writer<'a, 'o> {
    links: &'o dyn LinkResolver,
    options: &'o RenderOptions<'o>,
    headings: std::slice::Iter<'o, Heading>,
    lines: Lines,
    out: Vec<Event<'a>>,
    /// How many blocks and spans are open.
    depth: usize,
    /// For each open link: whether we wrote its tag ourselves.
    open: Vec<bool>,
    /// While inside an image: nesting depth and the alt text so far.
    image: Option<Image>,
}

struct Image {
    nested: usize,
    alt: String,
    dest: String,
    style: LinkStyle,
}

impl<'a> Writer<'a, '_> {
    fn html(&mut self, html: String) {
        self.out.push(Event::InlineHtml(CowStr::from(html)));
    }

    fn event(&mut self, event: Event<'a>, offset: usize) {
        if self.image.is_some() {
            return self.image_event(event);
        }
        match event {
            // Raw HTML may open an element that later blocks close, so it isn't wrapped.
            Event::Start(Tag::HtmlBlock) | Event::End(TagEnd::HtmlBlock) => self.out.push(event),
            Event::Start(tag) => {
                if self.depth == 0 {
                    let line = self.lines.at(offset);
                    self.out
                        .push(Event::Html(format!("<div data-line=\"{line}\">").into()));
                }
                self.depth += 1;
                self.start(tag, offset);
            }
            Event::End(tag) => {
                self.end(tag);
                self.depth -= 1;
                if self.depth == 0 {
                    self.out.push(Event::Html("</div>\n".into()));
                }
            }
            other => self.out.push(other),
        }
    }

    fn start(&mut self, tag: Tag<'a>, offset: usize) {
        match tag {
            Tag::Item => {
                let line = self.lines.at(offset);
                self.out
                    .push(Event::Html(format!("<li data-line=\"{line}\">").into()));
            }
            Tag::Heading {
                level,
                classes,
                attrs,
                ..
            } => {
                let id = self.headings.next().map(|h| CowStr::from(h.slug.clone()));
                self.out.push(Event::Start(Tag::Heading {
                    level,
                    id,
                    classes,
                    attrs,
                }));
            }
            Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            } => {
                let wiki = matches!(link_type, LinkType::WikiLink { .. });
                if !wiki && (link_type == LinkType::Email || is_external(&dest_url)) {
                    self.open.push(false);
                    self.out.push(Event::Start(Tag::Link {
                        link_type,
                        dest_url,
                        title,
                        id,
                    }));
                } else {
                    let style = if wiki {
                        LinkStyle::Wiki
                    } else {
                        LinkStyle::Markdown
                    };
                    self.open.push(true);
                    let tag = self.vault_link(&dest_url, style);
                    self.html(tag);
                }
            }
            Tag::Image {
                link_type,
                dest_url,
                ..
            } => {
                let wiki = matches!(link_type, LinkType::WikiLink { .. });
                self.image = Some(Image {
                    nested: 0,
                    alt: String::new(),
                    dest: dest_url.into_string(),
                    style: if wiki {
                        LinkStyle::WikiEmbed
                    } else {
                        LinkStyle::MarkdownImage
                    },
                });
            }
            tag => self.out.push(Event::Start(tag)),
        }
    }

    fn end(&mut self, tag: TagEnd) {
        if tag == TagEnd::Link && self.open.pop() == Some(true) {
            self.html("</a>".into());
        } else {
            self.out.push(Event::End(tag));
        }
    }

    /// Images are written in one go once their alt text is complete.
    fn image_event(&mut self, event: Event<'a>) {
        let image = self.image.as_mut().expect("only called inside an image");
        match event {
            Event::Start(_) => image.nested += 1,
            Event::End(_) if image.nested > 0 => image.nested -= 1,
            Event::End(_) => {
                let image = self.image.take().expect("only called inside an image");
                self.depth -= 1;
                let tag = self.image_tag(&image);
                self.html(tag);
            }
            Event::Text(t) | Event::Code(t) => image.alt.push_str(&t),
            Event::InlineMath(t) | Event::DisplayMath(t) => image.alt.push_str(&format!("${t}$")),
            Event::SoftBreak | Event::HardBreak => image.alt.push(' '),
            _ => {}
        }
    }

    fn image_tag(&self, image: &Image) -> String {
        let alt = escape(&image.alt);
        if !image.style.is_wiki() && is_external(&image.dest) {
            return format!(
                "<a class=\"blocked-image\" href=\"{}\">Web image: {alt}</a>",
                escape(&image.dest)
            );
        }
        let (path, _) = split(&image.dest, image.style);
        match self.links.resolve(&path, image.style) {
            Some(found) if is_image(&found.path) => format!(
                "<img src=\"{}{}\" alt=\"{alt}\">",
                self.options.image_base,
                encode_url(&found.path)
            ),
            // An embedded note or PDF is shown as a link.
            _ => format!("{}{alt}</a>", self.vault_link(&image.dest, image.style)),
        }
    }

    fn vault_link(&self, dest: &str, style: LinkStyle) -> String {
        let (path, fragment) = split(dest, style);
        let at = match &fragment {
            Some(f) => format!(" data-at=\"{}\"", escape(f)),
            None => String::new(),
        };
        if path.is_empty() {
            return format!("<a class=\"internal\" href=\"#\"{at}>");
        }
        let (class, shown) = match self.links.resolve(&path, style) {
            Some(found) if found.removed => ("removed", found.path),
            Some(found) => ("internal", found.path),
            None => ("unresolved", path),
        };
        // Decides where a missing note would be created.
        let kind = if style.is_wiki() { "wiki" } else { "markdown" };
        format!(
            "<a class=\"{class}\" href=\"#\" data-path=\"{}\"{at} data-kind=\"{kind}\">",
            escape(&shown)
        )
    }
}

fn split(dest: &str, style: LinkStyle) -> (String, Option<String>) {
    if !style.is_wiki() {
        return split_dest(dest);
    }
    let dest = dest.strip_suffix('\\').unwrap_or(dest);
    match dest.split_once('#') {
        Some((path, fragment)) => (path.trim().into(), Some(fragment.trim().into())),
        None => (dest.trim().into(), None),
    }
}

fn is_image(path: &str) -> bool {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    matches!(
        ext.as_deref(),
        Some("png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "heic" | "heif" | "avif" | "bmp")
    )
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn encode_url(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn sanitize(raw: &str, image_base: &str) -> String {
    let image_base = image_base.to_owned();
    let mut builder = Builder::default();
    builder
        .add_tags(["input"])
        .add_tag_attributes("input", ["type", "checked", "disabled"])
        .add_tag_attributes("a", ["data-path", "data-at", "data-kind"])
        .add_tag_attributes("div", ["data-line"])
        .add_tag_attributes("li", ["data-line"])
        .add_tag_attributes("th", ["style"])
        .add_tag_attributes("td", ["style"])
        .add_generic_attributes(["id", "class"])
        .id_prefix(Some("md-"))
        .link_rel(None)
        .url_schemes(HashSet::from(["http", "https", "mailto", "vault"]))
        .attribute_filter(move |tag, attribute, value| match (tag, attribute) {
            ("img", "src") => value
                .starts_with(&image_base)
                .then_some(Cow::Borrowed(value)),
            // The only styles kept are the ones table alignment produces.
            (_, "style") => matches!(
                value,
                "text-align: left" | "text-align: center" | "text-align: right"
            )
            .then_some(Cow::Borrowed(value)),
            ("input", "type") => (value == "checkbox").then_some(Cow::Borrowed(value)),
            _ => Some(Cow::Borrowed(value)),
        });
    builder.clean(raw).to_string()
}

/// Turns byte offsets into 1-based line numbers.
struct Lines(Vec<usize>);

impl Lines {
    fn new(text: &str) -> Self {
        Self(
            text.bytes()
                .enumerate()
                .filter(|(_, b)| *b == b'\n')
                .map(|(i, _)| i)
                .collect(),
        )
    }

    fn at(&self, offset: usize) -> usize {
        self.0.partition_point(|&newline| newline < offset) + 1
    }
}
