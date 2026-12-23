//! Markdown parsing, link extraction and HTML rendering.
//!
//! Pure functions: text in, results out. This crate knows nothing about files or vaults.

mod events;
mod parse;
mod render;
mod target;

pub use parse::{Heading, Link, LinkStyle, Parsed, parse};
pub use render::{LinkResolver, RenderOptions, Target, render};
pub use target::{encode_path, is_external};

use pulldown_cmark::Options;

/// The one set of parser options, shared so that indexing, preview and rename agree.
fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_WIKILINKS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_MATH
}
