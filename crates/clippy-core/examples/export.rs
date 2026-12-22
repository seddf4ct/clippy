//! `cargo run -p clippy-core --example export -- <in.mp4> <start> <end> [x,y,w,h]`
use clippy_core::trim::{export, CropRect, ExportRequest};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    anyhow::ensure!(a.len() >= 3, "usage: export <in> <start> <end> [x,y,w,h]");
    let crop = a.get(3).map(|c| {
        let v: Vec<u32> = c.split(',').map(|n| n.parse().unwrap()).collect();
        CropRect { x: v[0], y: v[1], w: v[2], h: v[3] }
    });
    let req = ExportRequest { input: a[0].clone().into(), output: None, start: a[1].parse()?, end: a[2].parse()?, crop, volumes: None };
    let t = std::time::Instant::now();
    let plan = export(&req, |_| {})?;
    println!("{} {:?} -> {} in {:.2}s", plan.mode, plan.encoder, plan.output.display(), t.elapsed().as_secs_f64());
    Ok(())
}
