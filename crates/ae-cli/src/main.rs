//! Headless CLI built on the same core as the desktop app.

fn main() {
    println!("ae {}", env!("CARGO_PKG_VERSION"));
}
