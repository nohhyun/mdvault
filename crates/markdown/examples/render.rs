//! Prints a note as HTML: cargo run --example render < note.md
use mdvault_markdown::{LinkResolver, LinkStyle, RenderOptions, render};

struct Any;
impl LinkResolver for Any {
    fn resolve(&self, path: &str, _: LinkStyle) -> Option<String> {
        (!path.contains("missing")).then(|| path.to_owned())
    }
}

fn main() {
    let text = std::io::read_to_string(std::io::stdin()).expect("UTF-8 text");
    print!(
        "{}",
        render(
            &text,
            &Any,
            &RenderOptions {
                image_base: "vault://"
            }
        )
    );
}
