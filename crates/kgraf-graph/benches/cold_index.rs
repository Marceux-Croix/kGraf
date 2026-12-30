//! Cold index time against tree size, and the growth exponent between sizes.
//!
//! A cold load indexes a tree into an empty on-disk store. The bench builds a
//! synthetic Rust tree of `n` files (each with a few types and functions, and a
//! function shared by name across the tree so call resolution has cross-file
//! work), indexes it into a fresh store per run, and fits `time = c * n^k` across
//! the sizes. Each size runs several times and the median is used. The load
//! average is printed with every row: compare only runs taken under the same load.
//!
//! Run: `cargo bench -p kgraf-graph --bench cold_index`
//! Sizes: `KGRAF_COLD_SIZES=200,400,800` (default). Runs: `KGRAF_COLD_RUNS` (default 3).

use kgraf_graph::index::Indexer;
use kgraf_graph::store::GraphStore;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

fn write_tree(root: &Path, files: usize) {
    for i in 0..files {
        let dir = root.join(format!("pkg{}", i / 20));
        fs::create_dir_all(&dir).expect("mkdir");
        let mut src = String::new();
        for f in 0..8 {
            src.push_str(&format!(
                "pub struct S{i}x{f} {{ a: u32 }}\nimpl S{i}x{f} {{\n    pub fn run(&self) -> u32 {{ helper{i}x{f}(self.a) + shared() }}\n}}\npub fn helper{i}x{f}(v: u32) -> u32 {{ v + {f} }}\n"
            ));
        }
        src.push_str("pub fn shared() -> u32 { 1 }\n");
        fs::write(dir.join(format!("m{i}.rs")), src).expect("write");
    }
}

fn load() -> String {
    let Some(out) = Command::new("uptime").output().ok() else {
        return "?".into();
    };
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    s.split("load averages:")
        .nth(1)
        .or_else(|| s.split("load average:").nth(1))
        .unwrap_or("?")
        .trim()
        .to_owned()
}

fn env_list(name: &str, default: &[usize]) -> Vec<usize> {
    match std::env::var(name) {
        Ok(v) => v.split(',').filter_map(|s| s.trim().parse().ok()).collect(),
        Err(_) => default.to_vec(),
    }
}

fn main() {
    let sizes = env_list("KGRAF_COLD_SIZES", &[200, 400, 800]);
    let runs = env_list("KGRAF_COLD_RUNS", &[3])[0];
    let mut points: Vec<(f64, f64)> = Vec::new();
    for &n in &sizes {
        let tree = tempfile::tempdir().expect("tree");
        write_tree(tree.path(), n);
        let mut times = Vec::new();
        let mut nodes = 0;
        for _ in 0..runs {
            let db = tempfile::tempdir().expect("db");
            let store = GraphStore::open(&db.path().join("graph.db"), tree.path()).expect("store");
            let start = Instant::now();
            let report = Indexer::new(&store).index().expect("index");
            times.push(start.elapsed().as_secs_f64());
            nodes = report.nodes;
        }
        times.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
        let median = times[times.len() / 2];
        say(format_args!(
            "files {n:>6} nodes {nodes:>8} median {median:>8.3} s  load {}",
            load()
        ));
        points.push((n as f64, median));
    }
    // Least-squares slope of ln(time) on ln(n).
    if points.len() >= 2 {
        let xs: Vec<f64> = points.iter().map(|p| p.0.ln()).collect();
        let ys: Vec<f64> = points.iter().map(|p| p.1.ln()).collect();
        let k = xs.len() as f64;
        let (mx, my) = (xs.iter().sum::<f64>() / k, ys.iter().sum::<f64>() / k);
        let num: f64 = xs.iter().zip(&ys).map(|(x, y)| (x - mx) * (y - my)).sum();
        let den: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
        say(format_args!(
            "growth exponent k = {:.3}  load {}",
            num / den,
            load()
        ));
    }
}

/// One output line; a closed reader (output piped into `head`) ends the
/// bench quietly instead of a panic.
fn say(line: std::fmt::Arguments<'_>) {
    use std::io::Write;
    if writeln!(std::io::stdout(), "{line}").is_err() {
        std::process::exit(0);
    }
}
