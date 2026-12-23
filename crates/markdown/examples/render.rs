//! Prints a note as HTML: cargo run --example render < note.md
use mdvault_markdown::{LinkResolver, LinkStyle, RenderOptions, Target, render};

struct Any;
impl LinkResolver for Any {
    fn resolve(&self, path: &str, _: LinkStyle) -> Option<Target> {
        (!path.contains("missing")).then(|| Target {
            path: path.to_owned(),
            removed: path.contains("removed"),
        })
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
