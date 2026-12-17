//! Runs queries on a document with the three crates:
//! `cargo run -p rfc9535-compare --bin probe -- DOCUMENT QUERY...`

use rfc9535_compare::Engine;

fn main() {
    let mut args = std::env::args().skip(1);
    let doc: serde_json::Value =
        serde_json::from_str(&args.next().expect("a document")).expect("JSON");
    std::panic::set_hook(Box::new(|_| {}));
    for q in args {
        println!("{q}");
        for e in Engine::ALL {
            println!("    {:<22} {:?}", e.name(), e.run(&q, &doc));
        }
    }
}
