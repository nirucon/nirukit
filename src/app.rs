//! Who is using the kit: the program's name, set once at the start by
//! [`init`]. Its trace and timing switches (`NAME_TRACE`, `NAME_TIMING`),
//! its single-instance request property (`_NAME_OPEN`) and its cache folder
//! (`$XDG_CACHE_HOME/name`) all follow from it.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static NAME: OnceLock<&'static str> = OnceLock::new();

/// Name the program (lower case, such as "nirusettings"). Call it first in
/// `main`; a second call is ignored.
pub fn init(name: &'static str) {
    let _ = NAME.set(name);
}

/// The program's name, "nirukit" before [`init`].
pub fn name() -> &'static str {
    NAME.get().copied().unwrap_or("nirukit")
}

fn upper() -> &'static str {
    static U: OnceLock<String> = OnceLock::new();
    U.get_or_init(|| name().to_ascii_uppercase())
}

/// Whether the environment variable `NAME_<what>` is set.
pub fn env_on(what: &str) -> bool {
    std::env::var_os(format!("{}_{what}", upper())).is_some()
}

/// The property a second start sets on the running window: `_NAME_OPEN`.
pub fn request_prop() -> &'static str {
    static P: OnceLock<String> = OnceLock::new();
    P.get_or_init(|| format!("_{}_OPEN", upper()))
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if Path::new(&v).is_absolute() => PathBuf::from(v),
        _ => {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/tmp".into())).join(fallback)
        }
    }
}

/// `$XDG_CACHE_HOME/name` (`~/.cache/name`).
pub fn cache_dir() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache").join(name())
}

/// Write a file through a temporary name and a rename, keeping the
/// permissions of the file it replaces.
pub fn write_atomic(p: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = p.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let file = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{file}.{}.{}", name(), std::process::id()));
    let res = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        if let Ok(meta) = std::fs::metadata(p) {
            std::fs::set_permissions(&tmp, meta.permissions())?;
        }
        std::fs::rename(&tmp, p)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_program() {
        init("niruthing");
        assert_eq!(name(), "niruthing");
        assert_eq!(request_prop(), "_NIRUTHING_OPEN");
        let d = std::env::temp_dir().join(format!("nirukit-app-{}", std::process::id()));
        let f = d.join("a/b.txt");
        write_atomic(&f, b"one").unwrap();
        write_atomic(&f, b"two").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(d.join("a")).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
