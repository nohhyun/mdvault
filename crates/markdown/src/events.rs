use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

type Found<'a> = (Event<'a>, Range<usize>);

/// The events of a note, except that dollar amounts aren't taken for math.
///
/// Markdown and links around an amount still have to work. So a paragraph, heading or table cell
/// with a formula that can't be meant is read without math.
pub(crate) fn events<'a>(text: &'a str, parser: Parser<'a>) -> Vec<Found<'a>> {
    let math: Vec<_> = parser.into_offset_iter().collect();
    if !text.contains('$') {
        return math;
    }
    let plain = Parser::new_ext(text, crate::options() - Options::ENABLE_MATH);
    combine(math, plain.into_offset_iter().collect(), text)
}

fn combine<'a>(math: Vec<Found<'a>>, plain: Vec<Found<'a>>, text: &str) -> Vec<Found<'a>> {
    // Math is part of a line, so both have the same blocks, with one run of text for each.
    let same_run = |(a, _): &Found, (b, _): &Found| is_inline(a) && is_inline(b);
    if math.chunk_by(same_run).count() != plain.chunk_by(same_run).count() {
        // Never seen. But nothing may be lost, so better no math than a wrong match.
        return plain;
    }
    math.chunk_by(same_run)
        .zip(plain.chunk_by(same_run))
        .flat_map(|(math, plain)| {
            if has_mistake(math, plain, text) {
                plain
            } else {
                math
            }
        })
        .cloned()
        .collect()
}

/// Whether there is a formula that can't be meant, compared to the same text read without math:
///
/// - As in Pandoc, a digit can't follow: `$5-$10`, `US$5 and US$6`.
/// - A link or code can't be cut in two: `$5 in [[US$]]`.
fn has_mistake(math: &[Found], plain: &[Found], text: &str) -> bool {
    let amount = |(event, range): &Found| {
        matches!(event, Event::InlineMath(_))
            && text[range.end..].starts_with(|c: char| c.is_ascii_digit())
    };
    let whole = |(event, _): &&Found| {
        matches!(
            event,
            Event::Start(Tag::Link { .. } | Tag::Image { .. })
                | Event::Code(_)
                | Event::InlineHtml(_)
        )
    };
    let is_math = |e: &Event| matches!(e, Event::InlineMath(_) | Event::DisplayMath(_));
    let mut formulas = math.iter().filter(|(e, _)| is_math(e)).peekable();
    let mut kept = math.iter().filter(whole).peekable();
    math.iter().any(amount)
        || plain.iter().filter(whole).any(|one| {
            let range = &one.1;
            while kept.next_if(|(_, k)| k.start < range.start).is_some() {}
            while formulas.next_if(|(_, f)| f.end <= range.start).is_some() {}
            let inside = formulas
                .peek()
                .is_some_and(|(_, f)| f.start <= range.start && range.end <= f.end);
            !inside && kept.peek() != Some(&one)
        })
}

fn is_inline(event: &Event) -> bool {
    match event {
        Event::Start(tag) => is_inline_tag(tag.to_end()),
        Event::End(tag) => is_inline_tag(*tag),
        Event::Html(_) | Event::Rule => false,
        _ => true,
    }
}

fn is_inline_tag(tag: TagEnd) -> bool {
    matches!(
        tag,
        TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Image
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_lost_if_the_blocks_differ() {
        let read = |text| {
            Parser::new_ext(text, crate::options())
                .into_offset_iter()
                .collect::<Vec<_>>()
        };
        let plain = read("a\n\n[[b]]\n\nc");
        assert_eq!(combine(read("a"), plain.clone(), ""), plain);
    }
}
