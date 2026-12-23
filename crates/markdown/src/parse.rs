use crate::target::{is_external, path_len, percent_decode, scan_destination};
use pulldown_cmark::{Event, HeadingLevel, LinkType, Parser, Tag, TagEnd};
use std::collections::HashMap;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkStyle {
    /// `[[note]]`
    Wiki,
    /// `![[photo.png]]`
    WikiEmbed,
    /// `[text](note.md)`, or a `[id]: note.md` definition
    Markdown,
    /// `![alt](photo.png)`
    MarkdownImage,
}

impl LinkStyle {
    pub fn is_wiki(self) -> bool {
        matches!(self, Self::Wiki | Self::WikiEmbed)
    }
}

/// A link to something in the vault. Web links and same-page links are not included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub style: LinkStyle,
    /// The decoded path, without any `#fragment`.
    pub path: String,
    /// The decoded text after `#`: a heading, or `page=5` for PDFs.
    pub fragment: Option<String>,
    /// Where the path is written in the source. Replace this to retarget the link.
    pub path_range: Range<usize>,
    /// The path is written as `<path>`, so spaces are allowed.
    pub bracketed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    /// Unique within the note, in the style GitHub uses.
    pub slug: String,
    pub offset: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    /// In source order.
    pub links: Vec<Link>,
    pub headings: Vec<Heading>,
}

/// A link whose end hasn't been reached yet.
struct Open {
    link_type: LinkType,
    dest: String,
    image: bool,
    range: Range<usize>,
    content_end: usize,
}

pub fn parse(text: &str) -> Parsed {
    let mut out = Parsed::default();
    let parser = Parser::new_ext(text, crate::options());

    for (_, def) in parser.reference_definitions().iter() {
        let src = &text[def.span.clone()];
        if let Some(from) = definition_colon(src)
            && let Some((range, bracketed)) = scan_destination(src, from)
        {
            let range = def.span.start + range.start..def.span.start + range.end;
            push_markdown(&mut out.links, text, &def.dest, range, bracketed, false);
        }
    }

    let mut open: Vec<Open> = Vec::new();
    let mut heading: Option<(u8, usize, String)> = None;
    let mut slugs = Slugs::default();

    for (event, range) in crate::events::events(text, parser) {
        match &event {
            Event::End(TagEnd::Link | TagEnd::Image) => {
                if let Some(link) = open.pop() {
                    finish(&mut out.links, text, link);
                }
            }
            Event::Start(Tag::Heading { level, .. }) => {
                heading = Some((level_number(*level), range.start, String::new()));
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, offset, text)) = heading.take() {
                    let text = text.trim().to_owned();
                    let slug = slugs.next(&text);
                    out.headings.push(Heading {
                        level,
                        text,
                        slug,
                        offset,
                    });
                }
            }
            Event::Text(t) | Event::Code(t) => {
                if let Some((_, _, text)) = &mut heading {
                    text.push_str(t);
                }
            }
            Event::InlineMath(_) | Event::DisplayMath(_) => {
                if let Some((_, _, title)) = &mut heading {
                    title.push_str(&text[range.clone()]);
                }
            }
            _ => {}
        }
        // The enclosing link's text runs at least to the end of this event.
        if let Some(parent) = open.last_mut() {
            parent.content_end = parent.content_end.max(range.end);
        }
        if let Event::Start(tag @ (Tag::Link { .. } | Tag::Image { .. })) = event {
            let image = matches!(tag, Tag::Image { .. });
            let (Tag::Link {
                link_type,
                dest_url,
                ..
            }
            | Tag::Image {
                link_type,
                dest_url,
                ..
            }) = tag
            else {
                unreachable!()
            };
            open.push(Open {
                link_type,
                dest: dest_url.into_string(),
                image,
                content_end: range.start + if image { 2 } else { 1 },
                range,
            });
        }
    }
    out.links.sort_by_key(|l| l.path_range.start);
    out
}

fn finish(links: &mut Vec<Link>, text: &str, link: Open) {
    match link.link_type {
        LinkType::WikiLink { .. } => push_wiki(links, text, &link),
        LinkType::Inline => {
            let Some(rest) = text.get(link.content_end..link.range.end) else {
                return;
            };
            let Some(at) = rest.find("](") else { return };
            let src = &text[..link.range.end];
            if let Some((range, bracketed)) = scan_destination(src, link.content_end + at + 2) {
                push_markdown(links, text, &link.dest, range, bracketed, link.image);
            }
        }
        // Reference links are covered by their definitions. Autolinks are web links.
        _ => {}
    }
}

fn push_wiki(links: &mut Vec<Link>, text: &str, link: &Open) {
    let src = &text[link.range.clone()];
    let Some(open) = src.find("[[") else { return };
    let inner = &src[open + 2..];
    let end = inner.find(['|', ']']).unwrap_or(inner.len());
    // Inside a table the separator is written `\|`.
    let raw = inner[..end].strip_suffix('\\').unwrap_or(&inner[..end]);
    let split = raw.find('#').unwrap_or(raw.len());
    let path = &raw[..split];
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return;
    }
    let start = link.range.start + open + 2 + (path.len() - path.trim_start().len());
    links.push(Link {
        style: if link.image {
            LinkStyle::WikiEmbed
        } else {
            LinkStyle::Wiki
        },
        path: trimmed.to_owned(),
        fragment: raw.get(split + 1..).map(|f| f.trim().to_owned()),
        path_range: start..start + trimmed.len(),
        bracketed: false,
    });
}

fn push_markdown(
    links: &mut Vec<Link>,
    text: &str,
    dest: &str,
    range: Range<usize>,
    bracketed: bool,
    image: bool,
) {
    let (path, fragment) = split_dest(dest);
    if path.is_empty() || is_external(dest) {
        return;
    }
    let raw_len = path_len(&text[range.clone()]);
    links.push(Link {
        style: if image {
            LinkStyle::MarkdownImage
        } else {
            LinkStyle::Markdown
        },
        path,
        fragment,
        path_range: range.start..range.start + raw_len,
        bracketed,
    });
}

/// Splits a Markdown destination into decoded path and fragment.
pub(crate) fn split_dest(dest: &str) -> (String, Option<String>) {
    match dest.split_once('#') {
        Some((path, fragment)) => (percent_decode(path), Some(percent_decode(fragment))),
        None => (percent_decode(dest), None),
    }
}

/// Position just after the `]:` of a reference definition.
fn definition_colon(src: &str) -> Option<usize> {
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b']' => return (bytes.get(i + 1) == Some(&b':')).then_some(i + 2),
            _ => {}
        }
        i += 1;
    }
    None
}

pub(crate) fn level_number(level: HeadingLevel) -> u8 {
    level as u8
}

/// Hands out heading slugs, adding `-1`, `-2` to repeats.
#[derive(Default)]
struct Slugs(HashMap<String, usize>);

impl Slugs {
    fn next(&mut self, text: &str) -> String {
        let base: String = text
            .to_lowercase()
            .chars()
            .filter_map(|c| match c {
                ' ' | '-' => Some('-'),
                '_' => Some('_'),
                c if c.is_alphanumeric() => Some(c),
                _ => None,
            })
            .collect();
        let mut slug = base.clone();
        while self.0.contains_key(&slug) {
            let n = self
                .0
                .get_mut(&base)
                .expect("a repeated slug has its base recorded");
            *n += 1;
            slug = format!("{base}-{n}");
        }
        self.0.insert(slug.clone(), 0);
        slug
    }
}
