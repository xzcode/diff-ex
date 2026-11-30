//! Explicit SFTP connections; read-only comparisons and no-clobber file copies. Host verification precedes authentication.
use crate::files::{cancelled, hash_file, read_text, TextDocument};
use crate::snapshots::{self, Index, SnapshotEntry, SnapshotItem};
use base64::{engine::general_purpose::STANDARD_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use ssh2::{FileStat, FileType, HashType, Session, Sftp};
use std::fs;
use std::io::Read;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshProfile {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub fingerprint: String,
    pub auth: String,
    pub key_path: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSelection {
    pub kind: String,
    pub path: String,
    pub profile: SshProfile,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRequest {
    pub source: RemoteSelection,
    pub secret: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteResult {
    pub left: RemoteSelection,
    pub right: RemoteSelection,
    pub entries: Vec<SnapshotEntry>,
}
fn handshake(profile: &SshProfile) -> Result<(Session, String), String> {
    if profile.host.is_empty()
        || profile.host.contains(['\0', '/', '\\', '@'])
        || profile.host.chars().any(char::is_whitespace)
        || profile.port == 0
    {
        return Err("Enter a valid SSH host and port.".into());
    }
    let addresses = (profile.host.as_str(), profile.port)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?;
    let mut connection = None;
    let mut last = "No address resolved".to_owned();
    for address in addresses {
        match TcpStream::connect_timeout(&address, Duration::from_secs(12)) {
            Ok(stream) => {
                connection = Some(stream);
                break;
            }
            Err(e) => last = e.to_string(),
        }
    }
    let stream = connection.ok_or(last)?;
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(15)))
        .map_err(|e| e.to_string())?;
    let mut session = Session::new().map_err(|e| e.to_string())?;
    session.set_timeout(15000);
    session.set_tcp_stream(stream);
    session.handshake().map_err(|e| e.to_string())?;
    let hash = session
        .host_key_hash(HashType::Sha256)
        .ok_or("Server did not provide a SHA-256 host-key hash.")?;
    let fingerprint = format!("SHA256:{}", STANDARD_NO_PAD.encode(hash));
    Ok((session, fingerprint))
}
/// Probe performs no authentication and sends no password/key. A presented
/// fingerprint must be verified through a trusted channel by the operator.
pub fn probe(profile: &SshProfile) -> Result<String, String> {
    Ok(handshake(profile)?.1)
}
fn connect(profile: &SshProfile, secret: Option<&str>) -> Result<Sftp, String> {
    let (session, actual) = handshake(profile)?;
    let expected = profile.fingerprint.trim().trim_end_matches('=');
    if expected.is_empty() || expected != actual {
        return Err(format!("SSH host key verification failed. Presented fingerprint: {actual}. Verify it through a trusted channel before connecting."));
    }
    if profile.username.trim().is_empty() || profile.username.contains('\0') {
        return Err("Enter an SSH username.".into());
    }
    match profile.auth.as_str() {
        "password" => session.userauth_password(
            &profile.username,
            secret
                .filter(|s| !s.is_empty())
                .ok_or("Enter the SSH password.")?,
        ),
        "key" => {
            if profile.key_path.is_empty() {
                return Err("Choose a private key file.".into());
            }
            session.userauth_pubkey_file(
                &profile.username,
                None,
                Path::new(&profile.key_path),
                secret.filter(|s| !s.is_empty()),
            )
        }
        "agent" => session.userauth_agent(&profile.username),
        _ => return Err("Unsupported SSH authentication method.".into()),
    }
    .map_err(|e| format!("SSH authentication failed: {e}"))?;
    if !session.authenticated() {
        return Err("SSH authentication incomplete.".into());
    }
    session.sftp().map_err(|e| e.to_string())
}
fn remote_root(path: &str) -> Result<String, String> {
    if !path.starts_with('/') || path.contains(['\\', '\0']) {
        return Err("Use an absolute POSIX remote path.".into());
    }
    let p = path.trim_end_matches('/');
    if p.is_empty() {
        return Ok("/".into());
    }
    for part in p[1..].split('/') {
        snapshots::safe_relative(part)?;
    }
    Ok(p.into())
}
fn join(root: &str, relative: &str) -> Result<String, String> {
    snapshots::safe_relative(relative)?;
    Ok(format!("{}/{}", root.trim_end_matches('/'), relative))
}
fn lstat(sftp: &Sftp, path: &str) -> Result<FileStat, String> {
    let stat = sftp
        .lstat(Path::new(path))
        .map_err(|e| format!("{path}: {e}"))?;
    if stat.perm.is_none() {
        return Err(format!("Server did not provide entry type: {path}"));
    }
    Ok(stat)
}
fn checked_remote(sftp: &Sftp, path: &str) -> Result<FileStat, String> {
    let path = remote_root(path)?;
    if path == "/" {
        return lstat(sftp, &path);
    }
    let mut prefix = String::new();
    let mut last = None;
    let parts: Vec<_> = path[1..].split('/').collect();
    for (i, part) in parts.iter().enumerate() {
        prefix.push('/');
        prefix.push_str(part);
        let stat = lstat(sftp, &prefix)?;
        if stat.file_type() == FileType::Symlink {
            return Err(format!("Remote symbolic link is not followed: {prefix}"));
        }
        if i + 1 < parts.len() && !stat.is_dir() {
            return Err(format!("Remote parent is not a directory: {prefix}"));
        }
        last = Some(stat);
    }
    last.ok_or("Invalid remote path".into())
}
fn same_stat(a: &FileStat, b: &FileStat) -> bool {
    a.size.is_some()
        && a.mtime.is_some()
        && a.size == b.size
        && a.mtime == b.mtime
        && a.perm == b.perm
}
fn hash_remote(
    sftp: &Sftp,
    path: &str,
    relative: String,
    stat: FileStat,
    cancel: &AtomicBool,
) -> Result<SnapshotItem, String> {
    if !stat.is_file() {
        return Ok(snapshots::unsupported(
            relative,
            "special",
            "Remote entry is not a regular file.",
        ));
    }
    let mut file = sftp.open(Path::new(path)).map_err(|e| e.to_string())?;
    let before = file.stat().map_err(|e| e.to_string())?;
    if !same_stat(&stat, &before) {
        return Err(format!(
            "Remote file changed or metadata unavailable: {path}"
        ));
    }
    let (size, hash) = snapshots::stream_hash(&mut file, cancel)?;
    let after = file.stat().map_err(|e| e.to_string())?;
    if !same_stat(&stat, &after)
        || !same_stat(&stat, &lstat(sftp, path)?)
        || Some(size) != stat.size
    {
        return Err(format!("Remote file changed while reading: {path}"));
    }
    Ok(snapshots::file(relative, size, hash, None))
}
fn remote_index(sftp: &Sftp, path: &str, cancel: &AtomicBool) -> Result<(bool, Index), String> {
    let root = remote_root(path)?;
    let stat = checked_remote(sftp, &root)?;
    let mut index = Index::new();
    if stat.is_file() {
        snapshots::add(
            &mut index,
            hash_remote(sftp, &root, "payload".into(), stat, cancel)?,
        )?;
        return Ok((false, index));
    }
    if !stat.is_dir() {
        return Err("Select a regular remote file or directory.".into());
    }
    let mut pending = vec![String::new()];
    while let Some(relative) = pending.pop() {
        cancelled(cancel)?;
        let path = if relative.is_empty() {
            root.clone()
        } else {
            join(&root, &relative)?
        };
        if !checked_remote(sftp, &path)?.is_dir() {
            return Err(format!("Remote directory changed: {path}"));
        }
        for (entry, _) in sftp.readdir(Path::new(&path)).map_err(|e| e.to_string())? {
            cancelled(cancel)?;
            let name = entry
                .file_name()
                .and_then(|p| p.to_str())
                .ok_or("Remote entry is not Unicode")?;
            if name == "." || name == ".." {
                continue;
            }
            snapshots::safe_relative(name)?;
            let relative = if relative.is_empty() {
                name.to_owned()
            } else {
                format!("{relative}/{name}")
            };
            let full = join(&root, &relative)?;
            let stat = lstat(sftp, &full)?;
            let item = if stat.is_dir() {
                pending.push(relative.clone());
                snapshots::directory(relative)
            } else if stat.is_file() {
                hash_remote(sftp, &full, relative, stat, cancel)?
            } else {
                snapshots::unsupported(
                    relative,
                    if stat.file_type() == FileType::Symlink {
                        "link"
                    } else {
                        "special"
                    },
                    "Remote links and special entries are not followed.",
                )
            };
            snapshots::add(&mut index, item)?;
        }
    }
    Ok((true, index))
}
fn local_index(path: &str, cancel: &AtomicBool) -> Result<(bool, Index), String> {
    let path = PathBuf::from(path);
    let stat = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
    let mut index = Index::new();
    if stat.file_type().is_symlink() {
        return Err("Local symbolic links are not followed.".into());
    }
    if stat.is_file() {
        let hash = hash_file(&path, cancel)?;
        snapshots::add(
            &mut index,
            snapshots::file("payload".into(), stat.len(), hash, None),
        )?;
        return Ok((false, index));
    }
    if !stat.is_dir() {
        return Err("Select a regular local file or directory.".into());
    }
    let mut pending = vec![String::new()];
    while let Some(relative) = pending.pop() {
        cancelled(cancel)?;
        let dir = if relative.is_empty() {
            path.clone()
        } else {
            snapshots::checked_path(&path, &relative)?
        };
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            cancelled(cancel)?;
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "Non-Unicode file name")?;
            snapshots::safe_relative(&name)?;
            let relative = if relative.is_empty() {
                name
            } else {
                format!("{relative}/{name}")
            };
            let item = snapshots::local_item(&path, &relative, None, cancel)?
                .ok_or("Local file disappeared")?;
            if item.kind == "directory" {
                pending.push(relative.clone())
            }
            snapshots::add(&mut index, item)?;
        }
    }
    Ok((true, index))
}
fn load(request: &RemoteRequest, cancel: &AtomicBool) -> Result<(bool, Index), String> {
    match request.source.kind.as_str() {
        "local" => local_index(&request.source.path, cancel),
        "sftp" => {
            let sftp = connect(&request.source.profile, request.secret.as_deref())?;
            remote_index(&sftp, &request.source.path, cancel)
        }
        _ => Err("Unsupported source type.".into()),
    }
}
pub fn compare(
    left: RemoteRequest,
    right: RemoteRequest,
    cancel: &AtomicBool,
) -> Result<RemoteResult, String> {
    let (l_dir, a) = load(&left, cancel)?;
    let (r_dir, b) = load(&right, cancel)?;
    if l_dir != r_dir {
        return Err("Compare two files or two directories, not a file with a directory.".into());
    }
    Ok(RemoteResult {
        left: left.source,
        right: right.source,
        entries: snapshots::compare(a, b, cancel)?,
    })
}
pub fn read(
    request: RemoteRequest,
    relative: &str,
    expected: &str,
    encoding: Option<&str>,
) -> Result<TextDocument, String> {
    snapshots::safe_relative(relative)?;
    match request.source.kind.as_str() {
        "local" => {
            let path = Path::new(&request.source.path);
            let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
            if meta.is_file() && relative == "payload" {
                let doc = read_text(&request.source.path, encoding)?;
                if doc.fingerprint.as_deref() != Some(expected) {
                    return Err("File content changed after comparison.".into());
                }
                return Ok(TextDocument {
                    path: None,
                    fingerprint: None,
                    ..doc
                });
            }
            snapshots::read_local_snapshot(path, relative, expected, encoding)
        }
        "sftp" => {
            let sftp = connect(&request.source.profile, request.secret.as_deref())?;
            let root = remote_root(&request.source.path)?;
            let root_stat = checked_remote(&sftp, &root)?;
            let path = if root_stat.is_file() && relative == "payload" {
                root
            } else {
                join(&root, relative)?
            };
            let before = checked_remote(&sftp, &path)?;
            if !before.is_file() {
                return Err("Not a regular remote file.".into());
            }
            let mut file = sftp.open(Path::new(&path)).map_err(|e| e.to_string())?;
            if !same_stat(&before, &file.stat().map_err(|e| e.to_string())?) {
                return Err("Remote file changed before reading.".into());
            }
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            if !same_stat(&before, &lstat(&sftp, &path)?) || Some(bytes.len() as u64) != before.size
            {
                return Err("Remote file changed while reading.".into());
            }
            snapshots::checked_text(&bytes, path, expected, encoding)
        }
        _ => Err("Unsupported source type.".into()),
    }
}

// Copy missing regular files between existing directory roots. Existing
// destinations, symlinks, special entries and missing parents are rejected.
pub mod copy {
    use super::*;
    use crate::files::same_metadata;
    use ssh2::{ErrorCode, OpenFlags, OpenType, RenameFlags};
    use std::io::{Seek, SeekFrom, Write};
    use tempfile::NamedTempFile;
    #[derive(Clone, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Preview {
        pub relative: String,
        pub source: String,
        pub destination: String,
        pub size: u64,
        pub fingerprint: String,
        pub source_endpoint: String,
        pub target_endpoint: String,
    }
    pub struct Plan {
        source: RemoteSelection,
        target: RemoteSelection,
        pub preview: Preview,
    }
    fn local_path(root: &str, relative: &str, parent_only: bool) -> Result<PathBuf, String> {
        snapshots::safe_relative(relative)?;
        let root = Path::new(root);
        if !root.is_absolute() {
            return Err("Select an absolute local directory.".into());
        }
        // Check each root component, not just the last component.
        let mut current = PathBuf::new();
        for part in root.components() {
            if matches!(part, std::path::Component::ParentDir) {
                return Err("Parent traversal is not supported.".into());
            }
            current.push(part.as_os_str());
            if matches!(
                part,
                std::path::Component::Prefix(_) | std::path::Component::RootDir
            ) {
                continue;
            }
            let meta = fs::symlink_metadata(&current).map_err(|e| e.to_string())?;
            if !meta.is_dir() || meta.file_type().is_symlink() {
                return Err("Local root must be a non-link directory.".into());
            }
        }
        let parts: Vec<_> = relative.split('/').collect();
        for (index, part) in parts.iter().enumerate() {
            current.push(part);
            if index + 1 == parts.len() && parent_only {
                break;
            }
            let meta = fs::symlink_metadata(&current).map_err(|e| e.to_string())?;
            if meta.file_type().is_symlink()
                || if index + 1 == parts.len() {
                    !meta.is_file()
                } else {
                    !meta.is_dir()
                }
            {
                return Err(
                    "Copy requires regular files and existing non-link parent directories.".into(),
                );
            }
        }
        Ok(current)
    }
    fn remote_path(sftp: &Sftp, root: &str, relative: &str, dest: bool) -> Result<String, String> {
        let root = remote_root(root)?;
        if !checked_remote(sftp, &root)?.is_dir() {
            return Err("Copy requires directory comparison roots.".into());
        }
        let path = join(&root, relative)?;
        let parent = path
            .rsplit_once('/')
            .map(|(a, _)| if a.is_empty() { "/" } else { a })
            .ok_or("Invalid destination parent.")?;
        if !checked_remote(sftp, parent)?.is_dir() {
            return Err("Destination parent must already exist.".into());
        }
        if !dest && !checked_remote(sftp, &path)?.is_file() {
            return Err("Source must be a regular file.".into());
        }
        Ok(path)
    }
    fn absent_local(path: &Path) -> Result<(), String> {
        match fs::symlink_metadata(path) {
            Ok(_) => Err("Destination already exists. No overwrite is permitted.".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
    fn absent_remote(sftp: &Sftp, path: &str) -> Result<(), String> {
        match sftp.lstat(Path::new(path)) {
            Ok(_) => Err("Destination already exists. No overwrite is permitted.".into()),
            Err(e) if e.code() == ErrorCode::SFTP(2) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
    fn source_snapshot(
        selection: &RemoteSelection,
        secret: Option<&str>,
        relative: &str,
        flag: &AtomicBool,
    ) -> Result<(String, u64, String), String> {
        if selection.kind == "local" {
            let path = local_path(&selection.path, relative, false)?;
            let before = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            let hash = hash_file(&path, flag)?;
            if !same_metadata(
                &before,
                &fs::symlink_metadata(&path).map_err(|e| e.to_string())?,
            ) {
                return Err("Source changed during preview.".into());
            }
            Ok((
                path.to_str().ok_or("Non-Unicode source path.")?.into(),
                before.len(),
                hash,
            ))
        } else if selection.kind == "sftp" {
            let sftp = connect(&selection.profile, secret)?;
            let path = remote_path(&sftp, &selection.path, relative, false)?;
            let item = hash_remote(
                &sftp,
                &path,
                relative.into(),
                checked_remote(&sftp, &path)?,
                flag,
            )?;
            Ok((
                path,
                item.size,
                item.fingerprint.ok_or("Source hash unavailable.")?,
            ))
        } else {
            Err("Unsupported copy source.".into())
        }
    }
    fn destination(
        selection: &RemoteSelection,
        secret: Option<&str>,
        relative: &str,
    ) -> Result<String, String> {
        if selection.kind == "local" {
            let path = local_path(&selection.path, relative, true)?;
            absent_local(&path)?;
            Ok(path.to_str().ok_or("Non-Unicode destination path.")?.into())
        } else if selection.kind == "sftp" {
            let sftp = connect(&selection.profile, secret)?;
            let path = remote_path(&sftp, &selection.path, relative, true)?;
            absent_remote(&sftp, &path)?;
            Ok(path)
        } else {
            Err("Unsupported copy destination.".into())
        }
    }
    fn endpoint(s: &RemoteSelection) -> String {
        if s.kind == "local" {
            "Local".into()
        } else {
            format!(
                "{}@{}:{}",
                s.profile.username, s.profile.host, s.profile.port
            )
        }
    }
    pub fn prepare(
        source: RemoteRequest,
        target: RemoteRequest,
        relative: &str,
        expected: &str,
        flag: &AtomicBool,
    ) -> Result<Plan, String> {
        cancelled(flag)?;
        if source.source.kind != "sftp" && target.source.kind != "sftp" {
            return Err("At least one source must be SFTP.".into());
        }
        let (path, size, fingerprint) =
            source_snapshot(&source.source, source.secret.as_deref(), relative, flag)?;
        if fingerprint != expected {
            return Err("Source changed since comparison. Compare again.".into());
        }
        let dest = destination(&target.source, target.secret.as_deref(), relative)?;
        let source_endpoint = endpoint(&source.source);
        let target_endpoint = endpoint(&target.source);
        Ok(Plan {
            source: source.source,
            target: target.source,
            preview: Preview {
                relative: relative.into(),
                source: path,
                destination: dest,
                size,
                fingerprint,
                source_endpoint,
                target_endpoint,
            },
        })
    }
    fn transfer(
        input: &mut impl Read,
        output: &mut impl Write,
        flag: &AtomicBool,
    ) -> Result<(u64, String), String> {
        let mut bytes = vec![0u8; 128 * 1024];
        let mut size = 0u64;
        let mut hash = blake3::Hasher::new();
        loop {
            cancelled(flag)?;
            let n = input.read(&mut bytes).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            size = size.checked_add(n as u64).ok_or("File size overflow.")?;
            hash.update(&bytes[..n]);
            output.write_all(&bytes[..n]).map_err(|e| e.to_string())?;
        }
        output.flush().map_err(|e| e.to_string())?;
        Ok((size, hash.finalize().to_hex().to_string()))
    }
    fn check_bytes(plan: &Plan, size: u64, hash: &str) -> Result<(), String> {
        if size != plan.preview.size || hash != plan.preview.fingerprint {
            return Err("Source or staged content changed. No result was published.".into());
        }
        Ok(())
    }
    fn stage_source(
        plan: &Plan,
        secret: Option<&str>,
        staged: &mut NamedTempFile,
        flag: &AtomicBool,
    ) -> Result<(), String> {
        let relative = &plan.preview.relative;
        if plan.source.kind == "local" {
            let path = local_path(&plan.source.path, relative, false)?;
            if path.to_str() != Some(plan.preview.source.as_str()) {
                return Err("Source path changed.".into());
            }
            let before = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            let mut input = fs::File::open(&path).map_err(|e| e.to_string())?;
            if !same_metadata(&before, &input.metadata().map_err(|e| e.to_string())?) {
                return Err("Source replaced.".into());
            }
            let (size, hash) = transfer(&mut input, staged.as_file_mut(), flag)?;
            if !same_metadata(&before, &input.metadata().map_err(|e| e.to_string())?)
                || !same_metadata(
                    &before,
                    &fs::symlink_metadata(&path).map_err(|e| e.to_string())?,
                )
            {
                return Err("Source changed while copying.".into());
            }
            check_bytes(plan, size, &hash)
        } else {
            let sftp = connect(&plan.source.profile, secret)?;
            let path = remote_path(&sftp, &plan.source.path, relative, false)?;
            if path != plan.preview.source {
                return Err("Source path changed.".into());
            }
            let before = checked_remote(&sftp, &path)?;
            let mut input = sftp.open(Path::new(&path)).map_err(|e| e.to_string())?;
            if !same_stat(&before, &input.stat().map_err(|e| e.to_string())?) {
                return Err("Source replaced.".into());
            }
            let (size, hash) = transfer(&mut input, staged.as_file_mut(), flag)?;
            if !same_stat(&before, &input.stat().map_err(|e| e.to_string())?)
                || !same_stat(&before, &checked_remote(&sftp, &path)?)
            {
                return Err("Source changed while copying.".into());
            }
            check_bytes(plan, size, &hash)
        }
    }
    pub fn execute(
        plan: Plan,
        source_secret: Option<String>,
        target_secret: Option<String>,
        flag: &AtomicBool,
    ) -> Result<Preview, String> {
        cancelled(flag)?;
        // Stage and verify the complete original stream before any destination write.
        let mut staged = NamedTempFile::new().map_err(|e| e.to_string())?;
        stage_source(&plan, source_secret.as_deref(), &mut staged, flag)?;
        staged
            .as_file_mut()
            .seek(SeekFrom::Start(0))
            .map_err(|e| e.to_string())?;
        if plan.target.kind == "local" {
            let path = local_path(&plan.target.path, &plan.preview.relative, true)?;
            if path.to_str() != Some(plan.preview.destination.as_str()) {
                return Err("Destination path changed.".into());
            }
            absent_local(&path)?;
            let mut output = NamedTempFile::new_in(path.parent().ok_or("Invalid parent.")?)
                .map_err(|e| e.to_string())?;
            let (size, hash) = transfer(staged.as_file_mut(), output.as_file_mut(), flag)?;
            check_bytes(&plan, size, &hash)?;
            output.as_file().sync_all().map_err(|e| e.to_string())?;
            cancelled(flag)?;
            if local_path(&plan.target.path, &plan.preview.relative, true)? != path {
                return Err("Destination path changed.".into());
            }
            output
                .persist_noclobber(&path)
                .map_err(|e| e.error.to_string())?;
        } else {
            let sftp = connect(&plan.target.profile, target_secret.as_deref())?;
            let path = remote_path(&sftp, &plan.target.path, &plan.preview.relative, true)?;
            if path != plan.preview.destination {
                return Err("Destination path changed.".into());
            }
            absent_remote(&sftp, &path)?;
            let parent = path.rsplit_once('/').ok_or("Invalid parent.")?.0;
            let temp = format!("{parent}/.diff-ex-{}.part", uuid::Uuid::new_v4());
            let mut output = sftp
                .open_mode(
                    Path::new(&temp),
                    OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUSIVE,
                    0o600,
                    OpenType::File,
                )
                .map_err(|e| e.to_string())?;
            let result: Result<(), String> = (|| {
                let (size, hash) = transfer(staged.as_file_mut(), &mut output, flag)?;
                check_bytes(&plan, size, &hash)?;
                output.close().map_err(|e| e.to_string())?;
                let actual = hash_remote(
                    &sftp,
                    &temp,
                    temp.clone(),
                    checked_remote(&sftp, &temp)?,
                    flag,
                )?;
                check_bytes(
                    &plan,
                    actual.size,
                    actual
                        .fingerprint
                        .as_deref()
                        .ok_or("Staged hash unavailable.")?,
                )?;
                cancelled(flag)?;
                if remote_path(&sftp, &plan.target.path, &plan.preview.relative, true)? != path {
                    return Err("Destination path changed.".into());
                }
                absent_remote(&sftp, &path)?;
                // Do not request overwrite, native or atomic flags. SFTP v3
                // rename without overwrite must fail if destination exists.
                sftp.rename(
                    Path::new(&temp),
                    Path::new(&path),
                    Some(RenameFlags::empty()),
                )
                .map_err(|e| format!("Server refused non-overwriting rename: {e}"))?;
                Ok(())
            })();
            drop(output);
            if result.is_err() {
                let _ = sftp.unlink(Path::new(&temp));
            }
            result?;
        }
        Ok(plan.preview)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn local(path: &Path) -> RemoteRequest {
        RemoteRequest {
            source: RemoteSelection {
                kind: "local".into(),
                path: path.to_str().unwrap().into(),
                profile: SshProfile {
                    name: "".into(),
                    host: "".into(),
                    port: 22,
                    username: "".into(),
                    fingerprint: "".into(),
                    auth: "agent".into(),
                    key_path: "".into(),
                },
            },
            secret: None,
        }
    }
    #[test]
    fn local_file_and_directory_source_semantics() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        fs::write(a.path().join("x"), "old").unwrap();
        fs::write(b.path().join("x"), "new").unwrap();
        fs::write(b.path().join("y"), "extra").unwrap();
        let r = compare(local(a.path()), local(b.path()), &AtomicBool::new(false)).unwrap();
        assert_eq!(r.entries[0].status, "different");
        assert_eq!(r.entries[1].status, "rightOnly");
        let hash = r.entries[0]
            .left
            .as_ref()
            .unwrap()
            .fingerprint
            .as_deref()
            .unwrap();
        assert_eq!(
            read(local(a.path()), "x", hash, None).unwrap().content,
            "old"
        );
        let r = compare(
            local(&a.path().join("x")),
            local(&b.path().join("y")),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(r.entries[0].path, "payload");
        assert_eq!(r.entries[0].status, "different");
        assert!(compare(
            local(a.path()),
            local(&b.path().join("y")),
            &AtomicBool::new(false)
        )
        .is_err());
        assert!(remote_root("/a/../b").is_err());
    }
    // Optional isolated localhost integration (set by a dedicated fixture
    // runner, never using a user's production SSH credentials).
    #[test]
    fn sftp_fixture_if_configured() {
        let Ok(host) = std::env::var("DIFF_EX_SFTP_TEST_HOST") else {
            return;
        };
        let profile = SshProfile {
            name: "fixture".into(),
            host,
            port: std::env::var("DIFF_EX_SFTP_TEST_PORT")
                .unwrap()
                .parse()
                .unwrap(),
            username: std::env::var("DIFF_EX_SFTP_TEST_USER").unwrap(),
            fingerprint: std::env::var("DIFF_EX_SFTP_TEST_PIN").unwrap(),
            auth: "key".into(),
            key_path: std::env::var("DIFF_EX_SFTP_TEST_KEY").unwrap(),
        };
        let path = std::env::var("DIFF_EX_SFTP_TEST_PATH").unwrap();
        let root = Path::new(&path);
        let request = || RemoteRequest {
            source: RemoteSelection {
                kind: "sftp".into(),
                path: path.clone(),
                profile: profile.clone(),
            },
            secret: None,
        };
        let result = compare(local(root), request(), &AtomicBool::new(false)).unwrap();
        assert!(!result.entries.is_empty());
        assert!(result.entries.iter().all(|e| e.status == "same"));
        let entry = result
            .entries
            .iter()
            .find(|e| e.right.as_ref().is_some_and(|i| i.kind == "file"))
            .unwrap();
        assert!(read(
            request(),
            &entry.path,
            entry
                .right
                .as_ref()
                .unwrap()
                .fingerprint
                .as_deref()
                .unwrap(),
            None
        )
        .is_ok());
        // Real two-way missing-file synchronization via the isolated sshd.
        let flag = AtomicBool::new(false);
        let local_dir = tempfile::tempdir_in(root.parent().unwrap()).unwrap();
        fs::write(local_dir.path().join("upload.bin"), [0, 1, 255, 42]).unwrap();
        let digest = hash_file(&local_dir.path().join("upload.bin"), &flag).unwrap();
        let plan = copy::prepare(
            local(local_dir.path()),
            request(),
            "upload.bin",
            &digest,
            &flag,
        )
        .unwrap();
        copy::execute(plan, None, None, &flag).unwrap();
        assert_eq!(fs::read(root.join("upload.bin")).unwrap(), [0, 1, 255, 42]);
        assert!(copy::prepare(
            local(local_dir.path()),
            request(),
            "upload.bin",
            &digest,
            &flag
        )
        .is_err());
        let hash = hash_file(&root.join("other.txt"), &flag).unwrap();
        let plan = copy::prepare(
            request(),
            local(local_dir.path()),
            "other.txt",
            &hash,
            &flag,
        )
        .unwrap();
        copy::execute(plan, None, None, &flag).unwrap();
        assert_eq!(
            fs::read(local_dir.path().join("other.txt")).unwrap(),
            fs::read(root.join("other.txt")).unwrap()
        );
        fs::write(local_dir.path().join("stale.bin"), b"old").unwrap();
        let hash = hash_file(&local_dir.path().join("stale.bin"), &flag).unwrap();
        let plan = copy::prepare(
            local(local_dir.path()),
            request(),
            "stale.bin",
            &hash,
            &flag,
        )
        .unwrap();
        fs::write(local_dir.path().join("stale.bin"), b"new").unwrap();
        assert!(copy::execute(plan, None, None, &flag).is_err());
        assert!(!root.join("stale.bin").exists());
        fs::write(local_dir.path().join("race.bin"), b"original").unwrap();
        let hash = hash_file(&local_dir.path().join("race.bin"), &flag).unwrap();
        let plan =
            copy::prepare(local(local_dir.path()), request(), "race.bin", &hash, &flag).unwrap();
        fs::write(root.join("race.bin"), b"keep").unwrap();
        assert!(copy::execute(plan, None, None, &flag).is_err());
        assert_eq!(fs::read(root.join("race.bin")).unwrap(), b"keep");
        // Two independently authenticated SFTP connections to different roots
        // of the isolated fixture (not a production host).
        let remote_dir = tempfile::tempdir_in(root.parent().unwrap()).unwrap();
        let target = || {
            let mut r = request();
            r.source.path = remote_dir.path().to_str().unwrap().into();
            r
        };
        let hash = hash_file(&root.join("other.txt"), &flag).unwrap();
        let plan = copy::prepare(request(), target(), "other.txt", &hash, &flag).unwrap();
        copy::execute(plan, None, None, &flag).unwrap();
        assert_eq!(
            fs::read(remote_dir.path().join("other.txt")).unwrap(),
            fs::read(root.join("other.txt")).unwrap()
        );
        assert!(!fs::read_dir(root).unwrap().any(|p| p
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".part")));
        let mut bad = request();
        bad.source.profile.fingerprint = "SHA256:invalid".into();
        assert!(load(&bad, &AtomicBool::new(false)).is_err());
    }
}
