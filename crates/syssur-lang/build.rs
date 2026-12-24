use flate2::write::GzEncoder;
use flate2::Compression;
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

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

fn fingerprint(path: &Path) -> u64 {
    let Ok(bytes) = fs::read(path) else {
        return 0;
    };
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |mut hash, byte| {
        hash ^= *byte as u64;
        hash.wrapping_mul(0x0000_0100_0000_01b3)
    })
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

    let release_dir = manifest_dir.join("../../SysML-v2-Release");
    let release_revision = Command::new("git")
        .arg("-C")
        .arg(&release_dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .unwrap_or_else(|| "unavailable".to_string());
    let specification_path = release_dir.join("doc/2a-OMG_Systems_Modeling_Language.pdf");
    let specification_fingerprint = fingerprint(&specification_path);
    println!(
        "cargo:rerun-if-changed={}",
        release_dir.join(".git/HEAD").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        release_dir.join(".git/packed-refs").display()
    );
    println!("cargo:rerun-if-changed={}", specification_path.display());
    println!(
        "cargo:rerun-if-changed={}",
        manifest_dir.join("../../Cargo.lock").display()
    );
    fs::write(
        out_dir.join("stdlib_revision.rs"),
        format!(
            "pub(crate) const STDLIB_RELEASE_REVISION: &str = {:?};\n\
             pub(crate) const STDLIB_SPECIFICATION_FINGERPRINT: u64 = {specification_fingerprint};\n",
            release_revision,
        ),
    )
    .expect("write stdlib release revision");
}
