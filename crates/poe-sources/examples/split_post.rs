//! Splits a saved post body (ProseMirror JSON) and prints the sections and parse report as JSON.
//!
//! ```text
//! cargo run -p poe-sources --example split_post -- crates/poe-sources/tests/fixtures/post_683_content.json
//! ```

#![allow(clippy::print_stdout, clippy::print_stderr, reason = "a console tool")]

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: split_post <post-content.json>");
        std::process::exit(2);
    };
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading {path}: {e}"));
    let doc: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("parsing {path}: {e}"));
    let out = poe_sources::patch_sections::split(&doc);
    println!(
        "{}",
        serde_json::to_string_pretty(&out).expect("serializable")
    );
}
