use meshutils::SerialMesh3d;
use std::env;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::io::Write;

// please improve this later

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() < 2 {
        eprintln!("Expected an argument.");
        std::process::exit(-1);
    }

    let path = args[1].clone();

    if !Path::new(&path).is_file() {
        eprintln!("{} is not a file.", path);
    }

    let mesh = SerialMesh3d::from_obj_file(&path);

    if let Err(_) = mesh {
        eprintln!("Error loading mesh {}.", path);
    }

    let mesh = mesh.unwrap();

    let serialized = mesh.to_bin_vec();

    let path = Path::new(&path);
    let stem = path.file_stem().unwrap();
    let dir = path.parent().unwrap_or_else(|| Path::new(""));
    let out_path = dir.join(format!("{}.mdl.bin", stem.to_string_lossy()));

    let mut out_file = File::create(out_path).expect("Failed to open output file.");

    out_file.write_all(&serialized).expect("Failed to write file.");
}
