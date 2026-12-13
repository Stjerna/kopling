//! Lays out a graph read as JSON from stdin, and prints the layout as
//! JSON. How long it took goes to stderr.
//!
//!     cargo run --release -p kopling-layout --example lay_out < graph.json

use std::io::Read;
use std::time::Instant;

fn main() {
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .expect("read stdin");
    let graph: kopling_layout::Graph = serde_json::from_str(&input).expect("a graph as JSON");
    let start = Instant::now();
    let layout = kopling_layout::layout(&graph);
    eprintln!("{:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
    println!("{}", serde_json::to_string(&layout).expect("JSON"));
}
