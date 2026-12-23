use mdvault_markdown::*;
use proptest::prelude::*;

/// (style, path, fragment, the path as written)
fn links(text: &str) -> Vec<(LinkStyle, String, Option<String>, String)> {
    parse(text)
        .links
        .into_iter()
        .map(|l| (l.style, l.path, l.fragment, text[l.path_range].to_owned()))
        .collect()
}

fn one(text: &str) -> (LinkStyle, String, Option<String>, String) {
    let found = links(text);
    assert_eq!(found.len(), 1, "{text:?} gave {found:?}");
    found.into_iter().next().unwrap()
}

fn check(text: &str, style: LinkStyle, path: &str, fragment: Option<&str>, raw: &str) {
    assert_eq!(
        one(text),
        (style, path.into(), fragment.map(Into::into), raw.into()),
        "{text:?}"
    );
}

#[test]
fn wiki_links() {
    use LinkStyle::*;
    check("see [[note]].", Wiki, "note", None, "note");
    check("[[note|a label]]", Wiki, "note", None, "note");
    check(
        "[[note#Some heading]]",
        Wiki,
        "note",
        Some("Some heading"),
        "note",
    );
    check(
        "[[dir/note#h|label]]",
        Wiki,
        "dir/note",
        Some("h"),
        "dir/note",
    );
    check("[[ note ]]", Wiki, "note", None, "note");
    check(
        "![[photo one.png]]",
        WikiEmbed,
        "photo one.png",
        None,
        "photo one.png",
    );
    check(
        "[[report.pdf#page=5]]",
        Wiki,
        "report.pdf",
        Some("page=5"),
        "report.pdf",
    );
    check("[[여행 계획]]", Wiki, "여행 계획", None, "여행 계획");
    check(
        "| a |\n|---|\n| [[note\\|label]] |\n",
        Wiki,
        "note",
        None,
        "note",
    );
}

#[test]
fn markdown_links() {
    use LinkStyle::*;
    check("[t](a.md)", Markdown, "a.md", None, "a.md");
    check(
        "[t](../b/plan.md#day-1)",
        Markdown,
        "../b/plan.md",
        Some("day-1"),
        "../b/plan.md",
    );
    check(
        "[t](my%20file.md)",
        Markdown,
        "my file.md",
        None,
        "my%20file.md",
    );
    check(
        "[t](<my file.md> \"title\")",
        Markdown,
        "my file.md",
        None,
        "my file.md",
    );
    check("[t](a(1).md)", Markdown, "a(1).md", None, "a(1).md");
    check("[t](a.md 'it](x')", Markdown, "a.md", None, "a.md");
    check("[`](`](a.md)", Markdown, "a.md", None, "a.md");
    check("[](a.md)", Markdown, "a.md", None, "a.md");
    check("![alt *x*](p.png)", MarkdownImage, "p.png", None, "p.png");
    check(
        "[t][id]\n\n[id]: <a b.md> 'x'\n",
        Markdown,
        "a b.md",
        None,
        "a b.md",
    );
    check(
        "[t](it&#39;s.md#h)",
        Markdown,
        "it's.md",
        Some("h"),
        "it&#39;s.md",
    );
    check("[t](여행.md)", Markdown, "여행.md", None, "여행.md");
}

#[test]
fn image_inside_link_gives_both() {
    let text = "[![alt](p.png)](a.md)";
    let raw: Vec<_> = links(text).into_iter().map(|l| l.3).collect();
    assert_eq!(raw, ["p.png", "a.md"]);
}

#[test]
fn not_vault_links() {
    for text in [
        "`[[a]]`",
        "```\n[[a]] [t](a.md)\n```",
        "    [[a]]\n",
        "[t](https://x.com/a.md)",
        "[t](mailto:a@b.c)",
        "<https://x.com>",
        "[t](#heading)",
        "\\[[a]\\]",
        "---\nup: \"[[a]]\"\n---\n",
        "- [ ] task",
        "[[]]",
    ] {
        assert_eq!(links(text), [], "{text:?}");
    }
}

#[test]
fn headings_have_unique_slugs() {
    let parsed = parse(
        "# Day 1: Fly!\n\n## Plan\n\n## Plan\n\n## Plan-1\n\n## `code` *x*\n\n## 여행 계획\n",
    );
    let slugs: Vec<_> = parsed.headings.iter().map(|h| h.slug.as_str()).collect();
    assert_eq!(
        slugs,
        [
            "day-1-fly",
            "plan",
            "plan-1",
            "plan-1-1",
            "code-x",
            "여행-계획"
        ]
    );
    assert_eq!(parsed.headings[0].text, "Day 1: Fly!");
    assert_eq!(parsed.headings[1].level, 2);
}

struct Known(&'static [&'static str]);
impl LinkResolver for Known {
    fn resolve(&self, path: &str, _: LinkStyle) -> Option<Target> {
        self.0
            .iter()
            .find(|k| **k == path || k.strip_suffix(".md") == Some(path))
            .map(|k| Target {
                path: k.to_string(),
                removed: k.starts_with("old/"),
            })
    }
}

fn html(text: &str) -> String {
    render(
        text,
        &Known(&["a.md", "p q.png", "r.pdf", "old/b.md"]),
        &RenderOptions {
            image_base: "vault://localhost/1/",
        },
    )
}

fn has(text: &str, expected: &str) {
    let html = html(text);
    assert!(
        html.contains(expected),
        "{text:?}\n  wanted {expected}\n  got    {html}"
    );
}

#[test]
fn renders_links() {
    has(
        "[[a#Day 1|go]]",
        r##"<a class="internal" href="#" data-path="a.md" data-at="Day 1" data-kind="wiki">go</a>"##,
    );
    has(
        "[go](a.md)",
        r##"data-path="a.md" data-kind="markdown">go</a>"##,
    );
    has(
        "[[missing]]",
        r##"<a class="unresolved" href="#" data-path="missing" data-kind="wiki">missing</a>"##,
    );
    has(
        "[[old/b]]",
        r##"<a class="removed" href="#" data-path="old/b.md" data-kind="wiki">old/b</a>"##,
    );
    has(
        "[x](#day-1)",
        r##"<a class="internal" href="#" data-at="day-1">x</a>"##,
    );
    has("[x](https://e.com)", r#"<a href="https://e.com">x</a>"#);
    has(
        "| a |\n|--:|\n| [[a\\|go]] |\n",
        r#"data-path="a.md" data-kind="wiki">go</a>"#,
    );
}

#[test]
fn renders_images() {
    has(
        "![[p q.png]]",
        r#"<img src="vault://localhost/1/p%20q.png""#,
    );
    has(
        "![x](p%20q.png)",
        r#"<img src="vault://localhost/1/p%20q.png" alt="x">"#,
    );
    has("![x](https://e.com/i.png)", r#"class="blocked-image""#);
    has("![[r.pdf]]", r#"data-path="r.pdf""#);
    assert!(!html("![x](https://e.com/i.png)").contains("<img"));
}

#[test]
fn renders_blocks() {
    has("# One\n\ntext\n", r#"<h1 id="md-one">One</h1>"#);
    has("a\n\nb\n", "<div data-line=\"3\">\n<p>b</p>");
    has("- a\n- b\n", r#"<li data-line="2">b"#);
    has("- [x] done\n", "checked");
    has("|a|\n|--:|\n|1|\n", r#"style="text-align: right""#);
    has("```rust\nlet x;\n```\n", r#"<code class="language-rust">"#);
    has(
        "<details>\n\ninside\n\n</details>\n",
        "<details>\n<div data-line=\"3\">",
    );
    has("~~x~~", "<del>x</del>");
    has("x[^1]\n\n[^1]: note\n", r#"id="md-1""#);
    assert!(!html("---\nsecret: 1\n---\n\nbody\n").contains("secret"));
}

fn inline(tex: &str) -> String {
    format!("<span class=\"math math-inline\">{tex}</span>")
}

fn display(tex: &str) -> String {
    format!("<span class=\"math math-display\">{tex}</span>")
}

#[test]
fn renders_formulas_as_their_source() {
    has("$E = mc^2$.", &format!("<p>{}.</p>", inline("E = mc^2")));
    has("$a_b*c*d_e<f$", &inline("a_b*c*d_e&lt;f"));
    has("**$x$**, ($2x$), $5x$", &inline("2x"));
    has("$$a$$", &display("a"));
    has("$$\na\\\\\n  &= b\n$$\n", &display("\na\\\\\n  &amp;= b\n"));
    has("> $$\n> a\n> $$\n", &display("\na\n"));
    has("- $$\n  a\n  $$\n", &display("\na\n"));
    has("| a |\n|--|\n| $\\|x\\|$ |\n", &inline("|x|"));
    has("x[^1]\n\n[^1]: $n$\n", &inline("n"));
    has(
        "[$x$](a.md)",
        &format!("kind=\"markdown\">{}</a>", inline("x")),
    );
    has("![a $x$](p%20q.png)", r#"alt="a $x$""#);
    has("$<script>$", &inline("&lt;script&gt;"));
    has("$a [0,1] b [i](j)$", &inline("a [0,1] b [i](j)"));
}

#[test]
fn amounts_are_not_formulas() {
    for text in [
        "$5 to $10",
        "$5-$10",
        "$5–$10",
        "$5/$10/$15/$20",
        "($5)$6",
        "US$5 and US$6",
        "**$5**-**$10**",
        "$5 or ($6)",
        "$1,000.50, $2 and $3-$4",
        "costs $5",
        "$",
        "$ x $",
        r"\$x\$",
        r"\$5 and 6\$",
        r"$5 and 6\$",
        "`$x$`",
        "$5 for `a$b`",
        "`a$b` or 5$",
        "```\n$x$\n```",
        "    $$x$$",
        "| $5 | $6 |\n|--|--|\n| $7-$8 | 9$ |",
        "# $5-$10",
        "- $5-$10\n- $6",
    ] {
        assert!(!html(text).contains("math"), "{text:?} gave {}", html(text));
    }
    // What isn't math is ordinary Markdown.
    has(
        "$5 **b** [[a]]-$10",
        "<strong>b</strong> <a class=\"internal\"",
    );
    has("$5 **b** [[a]]-$10", ">a</a>-$10</p>");
    // The rest of that paragraph or cell has no math either, but others do.
    has("$5-$10, $x$", "<p>$5-$10, $x$</p>");
    has("$5-$10\n\n$x$", &inline("x"));
    has("$5-$10 | $x$\n--|--\n", &inline("x"));
    has("- $5-$10\n  - $x$\n", &inline("x"));
}

#[test]
fn links_near_dollars_are_kept() {
    use LinkStyle::*;
    check("$5 [[note]] $10", Wiki, "note", None, "note");
    check("$5-[[note]]-$10", Wiki, "note", None, "note");
    check("$x$ [[note]] $y$", Wiki, "note", None, "note");
    check("$5 [t](<n $6.md>)", Markdown, "n $6.md", None, "n $6.md");
    assert_eq!(links("[[a$b]] [[c$d]]").len(), 2);
    assert_eq!(links("[$a](b.md) [c$](d.md)").len(), 2);
    assert_eq!(links("`[[a]]` $[[b]]$"), []);
    assert_eq!(links("$5 in [[US$]]").len(), 1);
    check(
        "$5-$6 가 $7-$8 [t](a$1.md)",
        Markdown,
        "a$1.md",
        None,
        "a$1.md",
    );
    assert_eq!(links("[[note#E $x$]]")[0].2.as_deref(), Some("E $x$"));
    for text in ["$5 [[a]]-$10", "[[a$b]] [[c$d]]", "$x$ [[a]]"] {
        assert_eq!(
            links(text).len(),
            html(text).matches("<a ").count(),
            "{text:?}"
        );
    }
}

#[test]
fn headings_with_formulas() {
    let parsed = parse("# Energy $E = mc^2$\n\n## $5-$10\n\n## $$x$$\n");
    let found: Vec<_> = parsed
        .headings
        .iter()
        .map(|h| (h.text.as_str(), h.slug.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            ("Energy $E = mc^2$", "energy-e--mc2"),
            ("$5-$10", "5-10"),
            ("$$x$$", "x")
        ]
    );
    has("# $x$\n", &format!("<h1 id=\"md-x\">{}</h1>", inline("x")));
}

#[test]
fn hostile_html_is_removed() {
    for text in [
        "<script>alert(1)</script>",
        "<img src=x onerror=alert(1)>",
        "<img src=\"https://evil.com/track.gif\">",
        "<iframe src=\"https://evil.com\"></iframe>",
        "[x](javascript:alert(1))",
        "<a href=\"javascript:alert(1)\">x</a>",
        "<svg onload=alert(1)>",
        "<style>body{display:none}</style>",
        "<p style=\"position:fixed\">x</p>",
        "<form action=\"https://evil.com\"><input type=password></form>",
        "![\"><script>alert(1)</script>](p%20q.png)",
        "[[a\"onmouseover=\"alert(1)]]",
    ] {
        let html = html(text).to_lowercase();
        for bad in [
            "<script",
            "onerror=",
            "evil.com",
            "<iframe",
            "href=\"javascript",
            "onload=",
            "<style",
            "position",
            "password",
            "data-path=\"a\"",
        ] {
            assert!(!html.contains(bad), "{text:?} let {bad} through: {html}");
        }
    }
}

#[test]
fn unencodable_wiki_paths_are_refused() {
    assert_eq!(encode_path(LinkStyle::Wiki, false, "a#b"), None);
    assert_eq!(
        encode_path(LinkStyle::Wiki, false, "a b").as_deref(),
        Some("a b")
    );
}

proptest! {
    /// Never panics, and every range is exactly a slice of the source.
    #[test]
    fn any_text_is_safe(text in "[\\[\\]()<>!|#`\\\\a가 \n:.&;%$$$5*{}-]{0,60}") {
        for link in parse(&text).links {
            prop_assert!(text.get(link.path_range).is_some());
        }
        html(&text);
    }

    /// All text is still there, once, and so is every link that isn't part of a formula.
    #[test]
    fn math_loses_nothing(text in "([$][0-9x]|[$xz `*가\n-]|\n\n|\n[-#>|] |\\[\\[|\\]\\]|\\](n[.]md)|\\\\){0,40}") {
        // The same without math: a percent sign is punctuation too, but nothing special here.
        let plain = text.replace('$', "%");
        let words = |html: &str| html.split('<').filter_map(|s| Some(s.split_once('>')?.1.to_owned())).collect::<String>();
        let shown = html(&text);
        let (with, without) = (words(&shown), words(&html(&plain)));
        // None of these are in any tag. A link may show another text than its path.
        for letter in ['x', 'z', '가'] {
            prop_assert!(shown.matches(letter).count() >= without.matches(letter).count(), "{}", shown);
        }
        let formulas: String = shown.split("<span class=\"math ").skip(1).filter_map(|s| s.split("</span>").next()).collect();
        if formulas.is_empty() {
            prop_assert_eq!(with.replace('$', "%"), without);
        }
        let links = parse(&text).links;
        for link in parse(&plain).links {
            let kept = links.iter().any(|l| l.path_range == link.path_range);
            // A formula of several lines has lost the marks of the quote around it.
            let bare = |s: &str| s.replace("&gt;", "").replace(['>', ' ', '\n'], "");
            prop_assert!(kept || bare(&formulas).contains(&bare(&text[link.path_range])), "{}", shown);
        }
    }

    /// Writing a path into a link and parsing it again gives the same path.
    #[test]
    fn retargeting_round_trips(path in "[a-zA-Z0-9가-힣][a-zA-Z0-9가-힣 ()%&'?_*~,+=\\[\\]#|!-]{0,20}\\.md") {
        for text in ["x [t](old.md#h) y", "x [t](<old.md#h>) y", "x [[old.md#h|t]] y", "![t](old.md#h)", "[t][i]\n\n[i]: old.md#h\n"] {
            let link = parse(text).links.remove(0);
            let Some(new) = encode_path(link.style, link.bracketed, &path) else { continue };
            let mut edited = text.to_owned();
            edited.replace_range(link.path_range.clone(), &new);
            let again = parse(&edited).links;
            prop_assert_eq!(again.len(), 1, "{}", edited);
            prop_assert_eq!(&again[0].path, &path);
            prop_assert_eq!(again[0].fragment.as_deref(), Some("h"));
        }
    }
}
