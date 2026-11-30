//! Sparse, length-preserving binary edits. Source bytes are never modified.
//! A verified original fingerprint and per-byte preimages guard new-file export.
use crate::assets::{open_verified, verify_asset, AssetRef};
use crate::files::{cancelled, hash_file, same_metadata};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BytePatch {
    pub offset: u64,
    pub before: u8,
    pub after: u8,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedBinary {
    pub path: String,
    pub size: u64,
    pub fingerprint: String,
}

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn fingerprint(asset: &AssetRef, flag: &AtomicBool) -> Result<String, String> {
    verify_asset(asset)?;
    let hash = hash_file(Path::new(&asset.path), flag)?;
    verify_asset(asset)?;
    Ok(hash)
}
fn validate(patches: &[BytePatch], size: u64) -> Result<(), String> {
    let mut previous = None;
    for patch in patches {
        if patch.offset >= size
            || patch.before == patch.after
            || previous.is_some_and(|p| p >= patch.offset)
        {
            return Err(
                "Byte patches must be unique, sorted, changed and within the original file.".into(),
            );
        }
        previous = Some(patch.offset);
    }
    Ok(())
}
/// Do not trust metadata alone. Hash the original stream, compare each patch
/// preimage, revalidate the opened file and source path, then publish a new
/// file atomically without clobbering any existing name, link or alias.
pub fn export(
    asset: &AssetRef,
    expected: &str,
    patches: &[BytePatch],
    destination: &str,
    flag: &AtomicBool,
) -> Result<ExportedBinary, String> {
    cancelled(flag)?;
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("A verified source fingerprint is required.".into());
    }
    validate(patches, asset.size)?;
    let input = Path::new(&asset.path);
    let initial = fs::symlink_metadata(input).map_err(error)?;
    if initial.file_type().is_symlink() || !initial.is_file() {
        return Err("Select a regular non-link input file.".into());
    }
    let mut source = open_verified(asset)?;
    if !same_metadata(&initial, &source.metadata().map_err(error)?) {
        return Err("Source was replaced before reading.".into());
    }
    let requested = Path::new(destination);
    let name = requested.file_name().ok_or("Choose a result file.")?;
    let parent = requested
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let path = fs::canonicalize(parent).map_err(error)?.join(name);
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            return Err(
                "Result already exists. Choose a new filename; no file will be replaced.".into(),
            )
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(error(e)),
    }
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or("Invalid result directory.")?)
            .map_err(error)?;
    let mut original = blake3::Hasher::new();
    let mut output = blake3::Hasher::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut offset = 0u64;
    let mut index = 0usize;
    while offset < asset.size {
        cancelled(flag)?;
        let count = (asset.size - offset).min(buffer.len() as u64) as usize;
        source.read_exact(&mut buffer[..count]).map_err(error)?;
        original.update(&buffer[..count]);
        let end = offset + count as u64;
        while index < patches.len() && patches[index].offset < end {
            let patch = &patches[index];
            let local = (patch.offset - offset) as usize;
            if buffer[local] != patch.before {
                return Err(format!(
                    "Original byte changed at offset 0x{:X}. Reopen the source.",
                    patch.offset
                ));
            }
            buffer[local] = patch.after;
            index += 1;
        }
        output.update(&buffer[..count]);
        temp.write_all(&buffer[..count]).map_err(error)?;
        offset = end;
    }
    let mut extra = [0u8; 1];
    if source.read(&mut extra).map_err(error)? != 0 || index != patches.len() {
        return Err("Source length changed while exporting.".into());
    }
    if original.finalize().to_hex().as_str() != expected {
        return Err("Source fingerprint changed. The result was not created.".into());
    }
    if !same_metadata(&initial, &source.metadata().map_err(error)?)
        || !same_metadata(&initial, &fs::symlink_metadata(input).map_err(error)?)
    {
        return Err("Source was modified or replaced while exporting.".into());
    }
    verify_asset(asset)?;
    temp.as_file().sync_all().map_err(error)?;
    cancelled(flag)?;
    let result_path = path.to_str().ok_or("Non-Unicode result path.")?.to_owned();
    let file: File = temp.persist_noclobber(&path).map_err(|e| {
        format!(
            "Could not create result without replacing an existing file: {}",
            e.error
        )
    })?;
    drop(file);
    Ok(ExportedBinary {
        path: result_path,
        size: asset.size,
        fingerprint: output.finalize().to_hex().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::inspect_asset;
    #[test]
    fn export_sparse_patches_across_chunks_never_changes_source() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("source.bin");
        let b = d.path().join("result.bin");
        let bytes = vec![7; 1024 * 1024 + 10];
        fs::write(&a, &bytes).unwrap();
        let asset = inspect_asset(a.to_str().unwrap()).unwrap();
        let flag = AtomicBool::new(false);
        let hash = fingerprint(&asset, &flag).unwrap();
        let patches = vec![
            BytePatch {
                offset: 0,
                before: 7,
                after: 0,
            },
            BytePatch {
                offset: 1024 * 1024 - 1,
                before: 7,
                after: 9,
            },
            BytePatch {
                offset: 1024 * 1024,
                before: 7,
                after: 2,
            },
        ];
        let result = export(&asset, &hash, &patches, b.to_str().unwrap(), &flag).unwrap();
        let mut wanted = bytes.clone();
        for patch in &patches {
            wanted[patch.offset as usize] = patch.after;
        }
        assert_eq!(fs::read(&b).unwrap(), wanted);
        assert_eq!(fs::read(&a).unwrap(), bytes);
        assert_eq!(
            result.fingerprint,
            blake3::hash(&wanted).to_hex().to_string()
        );
        assert!(export(&asset, &hash, &patches, a.to_str().unwrap(), &flag).is_err());
        assert!(export(&asset, &hash, &patches, b.to_str().unwrap(), &flag).is_err());
        let alias = d.path().join("alias.bin");
        fs::hard_link(&a, &alias).unwrap();
        assert!(export(&asset, &hash, &patches, alias.to_str().unwrap(), &flag).is_err());
    }
    #[test]
    fn rejects_stale_fingerprint_preimage_duplicates_and_cancellation() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("input");
        let b = d.path().join("output");
        fs::write(&a, [1, 2, 3]).unwrap();
        let asset = inspect_asset(a.to_str().unwrap()).unwrap();
        let flag = AtomicBool::new(false);
        let hash = fingerprint(&asset, &flag).unwrap();
        let p = BytePatch {
            offset: 1,
            before: 2,
            after: 4,
        };
        for (h, patches) in [
            ("0".repeat(64), vec![p.clone()]),
            (
                hash.clone(),
                vec![BytePatch {
                    before: 9,
                    ..p.clone()
                }],
            ),
            (hash.clone(), vec![p.clone(), p.clone()]),
            (
                hash.clone(),
                vec![BytePatch {
                    offset: 3,
                    ..p.clone()
                }],
            ),
        ] {
            assert!(export(&asset, &h, &patches, b.to_str().unwrap(), &flag).is_err());
            assert!(!b.exists());
        }
        assert!(export(
            &asset,
            &hash,
            &[p],
            b.to_str().unwrap(),
            &AtomicBool::new(true)
        )
        .is_err());
        assert!(!b.exists());
    }
}
