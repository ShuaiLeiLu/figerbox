use std::{env, fs, io, path::Path};

// The platform directory and its backup live on the same volume. Keep
// the lock file in place: the OS releases its lock even on process exit.
fn publish(output: &Path, staged: &Path) -> io::Result<()> {
    let output = output.canonicalize()?;
    let staged = staged.canonicalize()?;
    let name = staged.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let parent = staged
        .parent()
        .ok_or_else(|| io::Error::other("missing staging directory"))?;
    if !matches!(
        name,
        "windows-amd64"
            | "windows-arm64"
            | "linux-amd64"
            | "linux-arm64"
            | "darwin-amd64"
            | "darwin-arm64"
    ) || parent.parent() != Some(output.as_path())
        || !parent
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with(".mygo-build-"))
        || !staged.join("installer.json").is_file()
    {
        return Err(io::Error::other(
            "incomplete package or invalid staging directory",
        ));
    }
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(output.join(format!(".{name}.lock")))?;
    lock.lock()?;
    let current = output.join(name);
    let backup = output.join(format!(".{name}.previous"));
    for dir in [&current, &backup] {
        match fs::symlink_metadata(dir) {
            Ok(m) if !m.is_dir() || !dir.join("installer.json").is_file() => {
                return Err(io::Error::other(format!(
                    "unrecognized previous package: {}",
                    dir.display()
                )));
            }
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => (),
        }
    }
    // Recover an interrupted exchange before starting a new one.
    if backup.exists() {
        if current.exists() {
            fs::rename(&backup, parent.join("interrupted-backup"))?;
        } else {
            fs::rename(&backup, &current)?;
        }
    }
    let replacing = current.exists();
    if replacing {
        fs::rename(&current, &backup)?;
    }
    if let Err(error) = fs::rename(&staged, &current) {
        if replacing {
            fs::rename(&backup, &current)?;
        }
        return Err(error);
    }
    if replacing {
        fs::rename(backup, parent.join("retired"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::{tempdir, Builder, TempDir};

    fn candidate(out: &Path, label: &str) -> io::Result<TempDir> {
        let temp = Builder::new().prefix(".mygo-build-").tempdir_in(out)?;
        let dir = temp.path().join("windows-amd64");
        fs::create_dir(&dir)?;
        fs::write(dir.join("installer.json"), label)?;
        fs::write(dir.join("setup.exe"), label)?;
        Ok(temp)
    }

    #[test]
    fn incomplete_candidate_preserves_previous_build() -> io::Result<()> {
        let out = tempdir()?;
        let old = candidate(out.path(), "old")?;
        publish(out.path(), &old.path().join("windows-amd64"))?;
        let new = candidate(out.path(), "new")?;
        let staged = new.path().join("windows-amd64");
        fs::remove_file(staged.join("installer.json"))?;
        assert!(publish(out.path(), &staged).is_err());
        assert_eq!(
            fs::read(out.path().join("windows-amd64/setup.exe"))?,
            b"old"
        );
        Ok(())
    }

    #[test]
    fn concurrent_publications_recover_and_keep_manifest_with_installer() -> io::Result<()> {
        let out = tempdir()?;
        let previous = candidate(out.path(), "previous")?;
        fs::rename(
            previous.path().join("windows-amd64"),
            out.path().join(".windows-amd64.previous"),
        )?;
        std::thread::scope(|scope| {
            let mut jobs = Vec::new();
            for label in ["a", "b", "c"] {
                let root = out.path();
                jobs.push(scope.spawn(move || -> io::Result<()> {
                    let stage = candidate(root, label)?;
                    publish(root, &stage.path().join("windows-amd64"))
                }));
            }
            for job in jobs {
                job.join().unwrap()?;
            }
            Ok::<_, io::Error>(())
        })?;
        let dir = out.path().join("windows-amd64");
        let label = fs::read_to_string(dir.join("installer.json"))?;
        assert!(["a", "b", "c"].contains(&label.as_str()));
        assert_eq!(fs::read_to_string(dir.join("setup.exe"))?, label);
        assert!(!out.path().join(".windows-amd64.previous").exists());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn locked_output_preserves_the_installer_and_can_be_retried() -> io::Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        let out = tempdir()?;
        let first = candidate(out.path(), "old")?;
        publish(out.path(), &first.path().join("windows-amd64"))?;
        let current = out.path().join("windows-amd64");
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(&current)?;
        let next = candidate(out.path(), "new")?;
        let staged = next.path().join("windows-amd64");
        assert!(publish(out.path(), &staged).is_err());
        assert_eq!(fs::read(current.join("installer.json"))?, b"old");
        assert_eq!(fs::read(current.join("setup.exe"))?, b"old");
        drop(held);
        publish(out.path(), &staged)?;
        assert_eq!(fs::read(current.join("setup.exe"))?, b"new");
        Ok(())
    }
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err(io::Error::other(
            "expected output and staged package directories",
        ));
    }
    publish(Path::new(&args[0]), Path::new(&args[1]))
}
