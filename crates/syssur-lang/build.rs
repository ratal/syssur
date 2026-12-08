use flate2::write::GzEncoder;
use flate2::Compression;
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

fn collect_library_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_library_files(root, &path, out);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("sysml" | "kerml")
        ) {
            if let Ok(rel) = path.strip_prefix(root) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                out.push(rel_str);
            }
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=stdlib");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let stdlib_dir = manifest_dir.join("stdlib");
    let mut files = Vec::new();
    collect_library_files(&stdlib_dir, &stdlib_dir, &mut files);
    files.sort();

    let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
    encoder
        .write_all(&(files.len() as u32).to_le_bytes())
        .expect("write stdlib count");
    for rel in &files {
        let full = stdlib_dir.join(rel);
        println!("cargo:rerun-if-changed={}", full.display());
        let src = fs::read_to_string(&full).expect("read stdlib source");
        let path_bytes = rel.as_bytes();
        let src_bytes = src.as_bytes();
        encoder
            .write_all(&(path_bytes.len() as u32).to_le_bytes())
            .expect("write stdlib path len");
        encoder.write_all(path_bytes).expect("write stdlib path");
        encoder
            .write_all(&(src_bytes.len() as u32).to_le_bytes())
            .expect("write stdlib src len");
        encoder.write_all(src_bytes).expect("write stdlib src");
    }
    let gz_bytes = encoder.finish().expect("finish stdlib gzip");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    fs::write(out_dir.join("stdlib_bundle.bin.gz"), gz_bytes).expect("write stdlib_bundle.bin.gz");

    let code = "pub(crate) const STDLIB_BUNDLE_GZ: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/stdlib_bundle.bin.gz\"));\n";
    fs::write(out_dir.join("stdlib_sources.rs"), code).expect("write stdlib_sources.rs");
}
