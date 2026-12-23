use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

type Found<'a> = (Event<'a>, Range<usize>);

/// Each round finds about half of a row of amounts: `$5/$10/$15`.
const ROUNDS: usize = 10;

/// The events of a note, except that dollar amounts aren't taken for math.
///
/// Markdown and links around an amount still have to work, so the note is read again with a
/// backslash before each dollar sign that can't start a formula. If that doesn't settle it, the
/// paragraph, heading or table cell is read without math.
pub(crate) fn events<'a>(text: &'a str, parser: Parser<'a>) -> Vec<Found<'a>> {
    let mut events: Vec<_> = parser.into_offset_iter().collect();
    if !text.contains('$') {
        return events;
    }
    let plain = Parser::new_ext(text, crate::options() - Options::ENABLE_MATH);
    let plain: Vec<_> = plain.into_offset_iter().collect();
    let mut amounts = Vec::new();
    for _ in 0..ROUNDS {
        let known = amounts.len();
        amounts.extend(mistakes(&events, &plain, text));
        amounts.retain(|&at| text[at..].starts_with('$'));
        amounts.sort_unstable();
        amounts.dedup();
        if amounts.len() == known {
            break;
        }
        events = read_escaped(text, &amounts);
    }
    // Math is part of a line, so both have the same blocks, with one run of text for each.
    let same_run = |(a, _): &Found, (b, _): &Found| is_inline(a) && is_inline(b);
    debug_assert_eq!(
        events.chunk_by(same_run).count(),
        plain.chunk_by(same_run).count()
    );
    events
        .chunk_by(same_run)
        .zip(plain.chunk_by(same_run))
        .flat_map(|(math, plain)| match mistakes(math, plain, text)[..] {
            [] => math,
            _ => plain,
        })
        .cloned()
        .collect()
}

/// Reads the note with a backslash at each of these places. The ranges are those without them.
fn read_escaped(text: &str, places: &[usize]) -> Vec<Found<'static>> {
    let mut escaped = String::with_capacity(text.len() + places.len());
    let mut backslashes = Vec::with_capacity(places.len());
    let mut done = 0;
    for &at in places {
        escaped.push_str(&text[done..at]);
        backslashes.push(escaped.len());
        escaped.push('\\');
        done = at;
    }
    escaped.push_str(&text[done..]);
    let original = |at: usize| at - backslashes.partition_point(|&b| b < at);
    Parser::new_ext(&escaped, crate::options())
        .into_offset_iter()
        .map(|(event, range)| {
            let range = original(range.start)..original(range.end);
            (event.into_static(), range)
        })
        .collect()
}

/// Where formulas start that can't be meant, compared to the same text read without math:
///
/// - As in Pandoc, a digit can't follow: `$5-$10`, `US$5 and US$6`.
/// - A link or code can't be cut in two: `$5 in [[US$]]`. If one is lost without a formula there,
///   this gives where the link or code starts.
fn mistakes(math: &[Found], plain: &[Found], text: &str) -> Vec<usize> {
    let formulas = || {
        let is_math = |e: &Event| matches!(e, Event::InlineMath(_) | Event::DisplayMath(_));
        math.iter().filter(move |(event, _)| is_math(event))
    };
    let mut found: Vec<_> = formulas()
        .filter(|(event, range)| {
            matches!(event, Event::InlineMath(_))
                && text[range.end..].starts_with(|c: char| c.is_ascii_digit())
        })
        .map(|(_, range)| range.start)
        .collect();

    let whole = |(event, _): &&Found| {
        matches!(
            event,
            Event::Start(Tag::Link { .. } | Tag::Image { .. })
                | Event::Code(_)
                | Event::InlineHtml(_)
        )
    };
    let mut kept = math.iter().filter(whole).peekable();
    let mut formulas = formulas().map(|(_, range)| range).peekable();
    for one in plain.iter().filter(whole) {
        let range = &one.1;
        while kept.next_if(|(_, k)| k.start < range.start).is_some() {}
        while formulas.next_if(|f| f.end <= range.start).is_some() {}
        let formula = formulas.peek().filter(|f| f.start < range.end);
        let inside = formula.is_some_and(|f| f.start <= range.start && range.end <= f.end);
        if !inside && kept.peek() != Some(&one) {
            found.push(formula.map_or(range.start, |f| f.start));
        }
    }
    found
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
