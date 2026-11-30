//! The user's keymap file on disk: `<data>/gentle-shell-gpui/keymap.json`.
//! The app owns it and only creates it when the user runs "Open keymap file".
//! Parsing and validation live in `gentle_core::keymap`; the file accepts
//! `//` and `/* */` comments and a comma before a closing bracket (JSONC).

use std::io::Write;
use std::path::{Path, PathBuf};

use gentle_core::keymap::{self, Keymap};

use super::data_dir;

pub fn path() -> Option<PathBuf> {
    data_dir::app().map(|dir| dir.join("keymap.json"))
}

/// The file's keymap. A missing file is the defaults without an error; an
/// unreadable one is the defaults plus one error.
pub fn load() -> Keymap {
    let Some(path) = path() else {
        return Keymap::default();
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => keymap::parse(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Keymap::default(),
        Err(e) => {
            let mut k = Keymap::default();
            k.errors.push(keymap::Issue {
                index: None,
                message: format!("couldn't read {}: {e}", path.display()),
            });
            k
        }
    }
}

/// The file's path, created with `template()` when missing. An existing file
/// is never touched.
pub fn ensure(template: impl FnOnce() -> String) -> Result<PathBuf, String> {
    let path = path().ok_or("no data folder on this system")?;
    create_if_missing(&path, template)?;
    Ok(path)
}

fn create_if_missing(path: &Path, template: impl FnOnce() -> String) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("couldn't create {}: {e}", dir.display()))?;
    }
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => file
            .write_all(template().as_bytes())
            .map_err(|e| format!("couldn't write {}: {e}", path.display()))?,
        // Someone created it while we looked; never overwrite that.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(format!("couldn't create {}: {e}", path.display())),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::create_if_missing;
    use gentle_core::keymap;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("gs-keymap-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("keymap.json")
    }

    #[test]
    fn creates_the_template_but_never_overwrites() {
        let file = scratch("create");
        create_if_missing(&file, || keymap::template(Some("ctrl-a"), &[], &[])).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("// "), "{text}");
        assert!(text.contains("\"leader\": \"ctrl-a\""));
        assert!(text.contains("\"bindings\": []"));

        // An existing file keeps every byte.
        std::fs::write(&file, "mine").unwrap();
        create_if_missing(&file, || unreachable!("the file exists")).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");

        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }
}
