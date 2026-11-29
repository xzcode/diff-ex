//! Local desktop open requests: paths only, no URLs, command execution or
//! automatic task execution. The caller's working directory is retained.
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenTarget {
    pub path: String,
    pub kind: String,
    pub format: Option<String>,
}
pub fn arguments(args: &[String], cwd: &Path) -> Vec<String> {
    let mut paths = Vec::new();
    let mut literal = false;
    for arg in args {
        if !literal && arg == "--" {
            literal = true;
            continue;
        }
        if !literal && arg == "--compare" {
            continue;
        }
        if !literal && arg.starts_with('-') {
            continue;
        }
        if arg.is_empty() || arg.contains('\0') || arg.contains("://") {
            continue;
        }
        let p = PathBuf::from(arg);
        let absolute = if p.is_absolute() { p } else { cwd.join(p) };
        if let Some(path) = absolute.to_str() {
            paths.push(path.to_owned())
        }
    }
    paths
}
pub fn classify(path: &str) -> Result<OpenTarget, String> {
    let p = Path::new(path);
    let metadata = std::fs::metadata(p).map_err(|e| format!("{path}: {e}"))?;
    if metadata.is_dir() {
        return Ok(OpenTarget {
            path: path.into(),
            kind: "folder".into(),
            format: None,
        });
    }
    if !metadata.is_file() {
        return Err(format!("Not a regular file or folder: {path}"));
    }
    p.file_name()
        .and_then(|n| n.to_str())
        .ok_or("Non-Unicode file name")?;
    let ext = p
        .extension()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let (kind, format) = match ext.as_str() {
        "diffexbatch" => ("batch", None),
        "json" => ("structured", Some("json")),
        "yaml" | "yml" => ("structured", Some("yaml")),
        "xml" => ("structured", Some("xml")),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "avif" => ("image", None),
        "csv" | "tsv" | "tab" | "xls" | "xlsx" | "xlsm" | "xlsb" | "ods" => ("table", None),
        "zip" | "jar" | "apk" | "war" | "7z" | "tar" | "gz" | "tgz" => ("archive", None),
        "pdf" | "doc" | "docx" | "docm" => ("document", None),
        "bin" | "exe" | "dll" | "so" | "dylib" | "dat" | "db" | "sqlite" | "sqlite3" | "class"
        | "wasm" | "ppt" | "pptx" | "mp3" | "mp4" => ("binary", None),
        _ => {
            use std::io::Read;
            let mut file = std::fs::File::open(p).map_err(|e| e.to_string())?;
            let mut sample = vec![0; 4096];
            let n = file.read(&mut sample).map_err(|e| e.to_string())?;
            let sample = &sample[..n];
            let utf16 = sample.starts_with(&[0xff, 0xfe]) || sample.starts_with(&[0xfe, 0xff]);
            // Unknown files with NUL bytes are treated as binary, except
            // BOM-marked UTF-16. Other unknowns are offered to the text reader.
            if !utf16 && sample.contains(&0) {
                ("binary", None)
            } else {
                ("text", None)
            }
        }
    };
    Ok(OpenTarget {
        path: path.into(),
        kind: kind.into(),
        format: format.map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absolute_arguments_keep_spaces_and_literal_dash_names() {
        let d = tempfile::tempdir().unwrap();
        let paths = arguments(
            &[
                "--compare".into(),
                "file with spaces.txt".into(),
                "--".into(),
                "-notes.txt".into(),
            ],
            d.path(),
        );
        assert_eq!(
            paths,
            vec![
                d.path()
                    .join("file with spaces.txt")
                    .to_str()
                    .unwrap()
                    .to_owned(),
                d.path().join("-notes.txt").to_str().unwrap().to_owned()
            ]
        );
        assert!(arguments(
            &["--unknown".into(), "https://example.invalid/file".into()],
            d.path()
        )
        .is_empty());
    }
    #[test]
    fn classify_real_files_and_folders() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(classify(d.path().to_str().unwrap()).unwrap().kind, "folder");
        for (name, bytes, kind, format) in [
            ("data.JSON", &b"{}"[..], "structured", Some("json")),
            ("table.xlsx", &b"fixture"[..], "table", None),
            ("report.pdf", &b"fixture"[..], "document", None),
            ("a.tar.gz", &b"fixture"[..], "archive", None),
            ("job.diffexbatch", &b"{}"[..], "batch", None),
            ("unknown", &b"a\0b"[..], "binary", None),
            ("source.rs", &b"fn main() {}"[..], "text", None),
        ] {
            let p = d.path().join(name);
            std::fs::write(&p, bytes).unwrap();
            let x = classify(p.to_str().unwrap()).unwrap();
            assert_eq!(x.kind, kind);
            assert_eq!(x.format.as_deref(), format);
        }
        assert!(classify(d.path().join("missing").to_str().unwrap()).is_err());
    }
}
