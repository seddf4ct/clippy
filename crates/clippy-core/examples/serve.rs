//! `cargo run -p clippy-core --example serve -- <dir> <file>` — print a media URL and serve for 60 s.
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let root = std::path::PathBuf::from(&a[0]).canonicalize().unwrap();
    let srv = clippy_core::media_server::start(move |p| p.starts_with(&root)).unwrap();
    println!("{}", srv.url_for(std::path::Path::new(&a[1])));
    std::thread::sleep(std::time::Duration::from_secs(60));
}
