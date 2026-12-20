use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: tds2glb <input.3ds> [output.glb] [options]

Converts an Autodesk 3DS model to binary glTF.

Options:
  --y-up               Rotate the scene so Z-up (3DS) becomes Y-up (glTF convention)
  --textures <dir>     Extra directory where textures are searched
                       (the input file's directory is always searched)
  -h, --help           Show this help";

/// Finds a texture by file name, case-insensitively, in the given directories.
fn find_texture(dirs: &[PathBuf], name: &str) -> Option<Vec<u8>> {
    let wanted = name.rsplit(['/', '\\']).next().unwrap_or(name).to_lowercase();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().to_lowercase() == wanted {
                if let Ok(data) = fs::read(entry.path()) {
                    return Some(data);
                }
            }
        }
    }
    None
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut positional: Vec<String> = Vec::new();
    let mut options = tds2glb::Options::default();
    let mut texture_dirs: Vec<PathBuf> = Vec::new();

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--y-up" => options.export.y_up = true,
            "--textures" => match args.next() {
                Some(dir) => texture_dirs.push(dir.into()),
                None => {
                    eprintln!("--textures needs a directory\n\n{USAGE}");
                    return ExitCode::from(2);
                }
            },
            _ if arg.starts_with('-') => {
                eprintln!("unknown option {arg}\n\n{USAGE}");
                return ExitCode::from(2);
            }
            _ => positional.push(arg),
        }
    }

    let (input, output) = match positional.as_slice() {
        [input] => (PathBuf::from(input), Path::new(input).with_extension("glb")),
        [input, output] => (PathBuf::from(input), PathBuf::from(output)),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };

    let data = match fs::read(&input) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error: cannot read {}: {e}", input.display());
            return ExitCode::FAILURE;
        }
    };

    let input_dir = input.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    texture_dirs.insert(0, input_dir.to_path_buf());

    let result = match tds2glb::convert_3ds_to_glb(&data, &options, |name| find_texture(&texture_dirs, name)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {}: {e}", input.display());
            return ExitCode::FAILURE;
        }
    };
    for w in &result.warnings {
        eprintln!("warning: {w}");
    }
    if let Err(e) = fs::write(&output, &result.glb) {
        eprintln!("error: cannot write {}: {e}", output.display());
        return ExitCode::FAILURE;
    }
    println!("{} -> {} ({} bytes)", input.display(), output.display(), result.glb.len());
    ExitCode::SUCCESS
}
