use super::*;
use crate::index::Library;
use rustix::fs::{self as at, AtFlags, Dir, FileType, Mode, OFlags};
use std::{
    io::{Seek, SeekFrom},
    os::unix::fs::MetadataExt,
};
use unicode_normalization::UnicodeNormalization;

pub fn valid(path: &str) -> bool {
    path.len() <= 4096
        && !path
            .chars()
            .any(|c| c.is_control() || matches!(c, '\\' | ':'))
        && path.split('/').all(|s| {
            !s.is_empty()
                && s.len() <= 255
                && !s.starts_with('.')
                && !s.starts_with("~$")
                && !s.ends_with('.')
                && !matches!(
                    s.to_lowercase().as_str(),
                    "chronometria.txt"
                        | "@eadir"
                        | "#recycle"
                        | "@recycle"
                        | "__macosx"
                        | "desktop.ini"
                        | "thumbs.db"
                        | "$recycle.bin"
                        | "system volume information"
                        | "@snapshot"
                        | "@recyclebin"
                )
        })
}
pub fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub fn stamp(m: &fs::Metadata) -> String {
    format!(
        "{}:{}:{}:{}:{}:{}:{}",
        m.dev(),
        m.ino(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec()
    )
}
pub fn sha(file: &mut File, mut output: Option<&mut File>) -> Result<String> {
    let mut buffer = [0u8; 65536];
    let mut hash = Sha256::new();
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
        if let Some(target) = output.as_mut() {
            target.write_all(&buffer[..count])?;
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub fn child(parent: &File, name: &str, dir: bool) -> Result<File> {
    let mut flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    if dir {
        flags |= OFlags::DIRECTORY
    }
    let file = File::from(at::openat(parent, name, flags, Mode::empty())?);
    let m = file.metadata()?;
    ensure!(
        (dir && m.is_dir()) || (!dir && m.is_file() && m.nlink() == 1),
        "not a regular file or directory"
    );
    Ok(file)
}

pub fn entries(parent: &File, mut visit: impl FnMut(&str, &str, bool) -> Result<()>) -> Result<()> {
    let mut seen = HashSet::new();
    for entry in Dir::read_from(parent)? {
        let entry = entry?;
        let Ok(raw) = entry.file_name().to_str() else {
            continue;
        };
        if !valid(raw) {
            continue;
        }
        let name = raw.nfc().collect::<String>();
        ensure!(seen.insert(name.to_lowercase()), "case or Unicode conflict");
        let st = at::statat(parent, raw, AtFlags::SYMLINK_NOFOLLOW)?;
        let kind = FileType::from_raw_mode(st.st_mode);
        if kind == FileType::Directory {
            visit(&name, raw, true)?;
        } else if kind == FileType::RegularFile && st.st_nlink == 1 {
            visit(&name, raw, false)?;
        }
    }
    Ok(())
}

fn resolve_name(parent: &File, name: &str) -> Result<String> {
    let mut found = None;
    let lower = name.to_lowercase();
    for entry in Dir::read_from(parent)? {
        let entry = entry?;
        let Ok(raw) = entry.file_name().to_str() else {
            continue;
        };
        let normalized = raw.nfc().collect::<String>();
        if normalized.to_lowercase() == lower {
            ensure!(found.is_none() && normalized == name, "ambiguous filename");
            found = Some(raw.to_owned());
        }
    }
    Ok(found.unwrap_or_else(|| name.to_owned()))
}

pub fn project(root: &File, folder: &str) -> Result<File> {
    ensure!(
        valid(folder) && !folder.contains('/') && folder.nfc().eq(folder.chars()),
        "expected a top-level folder"
    );
    child(root, &resolve_name(root, folder)?, true)
}

fn mkdir(parent: &File, name: &str) -> Result<()> {
    match at::mkdirat(parent, name, Mode::from_raw_mode(0o750)) {
        Ok(()) => {
            parent.sync_all()?;
            Ok(())
        }
        Err(rustix::io::Errno::EXIST) => {
            child(parent, name, true)?;
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

// Resolve each component relative to a pinned directory. Never follow a link.
fn location(root: &File, path: &str, create: bool) -> Result<(File, String)> {
    ensure!(valid(path) && path.nfc().eq(path.chars()), "invalid path");
    let mut dir = root.try_clone()?;
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        let raw = resolve_name(&dir, part)?;
        if parts.peek().is_none() {
            return Ok((dir, raw));
        }
        if create {
            mkdir(&dir, &raw)?;
        }
        dir = child(&dir, &raw, true)?;
    }
    anyhow::bail!("empty path")
}

pub fn download(book: &Library, path: &str, expected: &str) -> Result<File> {
    let (dir, name) = location(&book.root, path, false)?;
    let mut file = child(&dir, &name, false)?;
    let m = file.metadata()?;
    ensure!(
        m.len() <= LIMIT
            && sha(&mut file, None)? == expected
            && stamp(&file.metadata()?) == stamp(&m),
        "changed"
    );
    file.seek(SeekFrom::Start(0))?;
    Ok(file)
}

#[derive(Clone)]
pub struct Plan {
    pub folder: Option<String>,
    pub path: String,
    pub hash: String,
    pub size: u64,
    pub time: i64,
    pub previous: Option<String>,
}
impl Plan {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            valid(&self.path) && self.size <= LIMIT && self.previous.as_deref().is_none_or(is_hash),
            "invalid upload"
        );
        ensure!(
            is_hash(&self.hash)
                || (self.hash == "folder" && self.size == 0 && self.previous.is_none()),
            "invalid fingerprint"
        );
        Ok(())
    }
}
pub struct Stage {
    dir: File,
    name: String,
    tmp: String,
    plan: Plan,
    file: File,
    hash: Sha256,
    received: u64,
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = at::unlinkat(&self.dir, self.tmp.as_str(), AtFlags::empty());
    }
}
impl Stage {
    pub fn create(book: &Library, plan: Plan) -> Result<Self> {
        plan.validate()?;
        // Resolve the selected top-level folder without creating it. Only
        // missing descendants of that folder can be created by this upload.
        let create = plan.previous.is_none();
        let (dir, name) = if let Some(folder) = &plan.folder {
            let root = project(&book.root, folder)?;
            let relative = plan
                .path
                .strip_prefix(folder)
                .and_then(|s| s.strip_prefix('/'))
                .context("upload outside selected folder")?;
            location(&root, relative, create)?
        } else {
            location(&book.root, &plan.path, create)?
        };
        let tmp = format!(".chrono-{}", secret(16));
        let file = File::from(at::openat(
            &dir,
            tmp.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        )?);
        Ok(Self {
            dir,
            name,
            tmp,
            file,
            plan,
            received: 0,
            hash: Sha256::new(),
        })
    }
    pub fn push(&mut self, data: &[u8]) -> Result<()> {
        self.received += data.len() as u64;
        ensure!(self.received <= self.plan.size, "body too large");
        self.hash.update(data);
        self.file.write_all(data)?;
        Ok(())
    }
    pub fn commit(self, book: &Library) -> Result<()> {
        let p = &self.plan;
        ensure!(
            self.received == p.size
                && (p.hash == "folder" || format!("{:x}", self.hash.clone().finalize()) == p.hash),
            "incomplete transfer"
        );
        if p.time > 0 {
            self.file
                .set_modified(UNIX_EPOCH + Duration::from_nanos(p.time as u64))?;
        }
        self.file.sync_all()?;
        let _lock = book
            .publish
            .lock()
            .map_err(|_| anyhow::anyhow!("write lock"))?;
        let (dir, name) = location(&book.root, &p.path, false)?;
        let first = self.dir.metadata()?;
        let current = dir.metadata()?;
        ensure!(
            name == self.name && first.dev() == current.dev() && first.ino() == current.ino(),
            "parent changed"
        );
        let tmp = self.tmp.as_str();
        let target = name.as_str();
        let verify_staging = || -> Result<()> {
            let staged = child(&dir, tmp, false)?.metadata()?;
            let open = self.file.metadata()?;
            ensure!(
                staged.dev() == open.dev() && staged.ino() == open.ino() && staged.len() == p.size,
                "staging file changed"
            );
            Ok(())
        };
        if p.hash == "folder" {
            mkdir(&dir, target)?;
        } else if let Some(previous) = &p.previous {
            let mut old = child(&dir, target, false)?;
            let before = old.metadata()?;
            ensure!(before.len() <= LIMIT, "old version too large");
            let backup = book
                .data
                .join("Versions")
                .join(format!("{}-{}", now(), secret(12)))
                .join(&p.path);
            fs::create_dir_all(backup.parent().context("backup path")?)?;
            let mut out = OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&backup)?;
            let check = sha(&mut old, Some(&mut out));
            if check.as_ref().ok() != Some(previous) {
                let _ = fs::remove_file(&backup);
                anyhow::bail!("target changed or backup failed")
            }
            out.sync_all()?;
            File::open(backup.parent().unwrap())?.sync_all()?;
            self.file
                .set_permissions(fs::Permissions::from_mode(before.mode() & 0o777))?;
            self.file.sync_all()?;
            ensure!(
                stamp(&before) == stamp(&child(&dir, target, false)?.metadata()?),
                "target changed during backup"
            );
            verify_staging()?;
            at::renameat(&dir, tmp, &dir, target)?;
        } else {
            verify_staging()?;
            at::renameat_with(&dir, tmp, &dir, target, at::RenameFlags::NOREPLACE)?;
        }
        book.invalidate();
        dir.sync_all()?;
        Ok(())
    }
}
