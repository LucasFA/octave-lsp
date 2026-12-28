//! Finds the files that define functions.

use lsp_types::Uri;
use std::path::{Path, PathBuf};

/// Returns the path of a `file:` URI.
pub fn to_path(uri: &Uri) -> Option<PathBuf> {
    let encoded = uri.as_str().strip_prefix("file://")?;
    // Skip the host, which is almost always empty
    let encoded = &encoded[encoded.find('/')?..];

    let mut bytes = Vec::new();
    let mut rest = encoded.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let digits = [rest.next()?, rest.next()?];
            let digits = std::str::from_utf8(&digits).ok()?;
            bytes.push(u8::from_str_radix(digits, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }

    let path = String::from_utf8(bytes).ok()?;
    // In Windows paths look like `/C:/directory`
    let without_slash = &path[1..];
    let has_drive = without_slash.as_bytes().get(1) == Some(&b':');
    Some(PathBuf::from(if cfg!(windows) && has_drive {
        without_slash
    } else {
        &path
    }))
}

pub fn to_uri(path: &Path) -> Option<Uri> {
    let mut uri = String::from("file://");
    let path = path.to_str()?;
    if cfg!(windows) {
        uri.push('/');
    }
    for byte in path.bytes() {
        match byte {
            b'\\' if cfg!(windows) => uri.push('/'),
            _ if byte.is_ascii_alphanumeric() || b"/-._~+@:".contains(&byte) => {
                uri.push(char::from(byte));
            }
            _ => uri.extend(["%".to_string(), format!("{byte:02X}")]),
        }
    }
    uri.parse().ok()
}

/// Returns the directories with the functions that can be called from a file, starting with the
/// ones that take precedence. These are the only ones known without running Octave: its own
/// directory and the private functions in it.
fn visible_directories(caller: &Path) -> Vec<PathBuf> {
    let mut directories = Vec::new();
    for directory in caller.ancestors().skip(1) {
        directories.push(directory.join("private"));
        directories.push(directory.to_path_buf());

        // Private functions and methods can also use what is next to their directory
        let name = directory.file_name().unwrap_or_default().to_string_lossy();
        if name != "private" && !name.starts_with('@') {
            break;
        }
    }
    directories
}

/// Finds the file with a function that is called from another file.
pub fn find_function(caller: &Path, name: &str) -> Option<PathBuf> {
    visible_directories(caller)
        .into_iter()
        .map(|directory| directory.join(format!("{name}.m")))
        .find(|path| path.is_file())
}

/// Returns the names of the functions that can be called from a file, along with scripts.
pub fn visible_functions(caller: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for directory in visible_directories(caller) {
        for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|extension| extension == "m")
                && let Some(name) = path.file_stem().and_then(|name| name.to_str())
            {
                names.push(name.to_string());
            }
        }
    }
    names
}

#[cfg(test)]
pub mod tests {
    use super::{find_function, to_path, to_uri};
    use std::path::{Path, PathBuf};

    /// A directory that is deleted when it goes out of scope.
    pub struct TemporaryDirectory(pub PathBuf);

    impl TemporaryDirectory {
        /// Creates a directory with a name, which must be unique, and files with the given contents.
        pub fn new(name: &str, files: &[(&str, &str)]) -> Self {
            let name = format!("octave-lsp-{}-{name}", std::process::id());
            let directory = std::env::temp_dir().join(name);
            for (file, contents) in files {
                let path = directory.join(file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, contents).unwrap();
            }
            Self(directory)
        }
    }

    impl Drop for TemporaryDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    #[cfg(unix)]
    fn uris() {
        for (path, uri) in [
            ("/a/b.m", "file:///a/b.m"),
            ("/a b/ñ%.m", "file:///a%20b/%C3%B1%25.m"),
            ("/+pkg/@c/f.m", "file:///+pkg/@c/f.m"),
        ] {
            assert_eq!(to_uri(Path::new(path)).unwrap().as_str(), uri);
            assert_eq!(to_path(&uri.parse().unwrap()).unwrap(), Path::new(path));
        }
        assert_eq!(to_path(&"untitled:Untitled-1".parse().unwrap()), None);
    }

    #[test]
    fn functions() {
        let directory = TemporaryDirectory::new(
            "functions",
            &[
                ("a.m", ""),
                ("b.m", ""),
                ("private/c.m", ""),
                ("private/d.m", ""),
                ("@k/m.m", ""),
            ],
        );
        let find = |caller: &str, name: &str| {
            let path = find_function(&directory.0.join(caller), name)?;
            Some(path.strip_prefix(&directory.0).unwrap().to_path_buf())
        };
        assert_eq!(find("a.m", "b"), Some("b.m".into()));
        assert_eq!(find("a.m", "c"), Some("private/c.m".into()));
        assert_eq!(find("private/c.m", "d"), Some("private/d.m".into()));
        assert_eq!(find("private/c.m", "a"), Some("a.m".into()));
        assert_eq!(find("@k/m.m", "a"), Some("a.m".into()));
        assert_eq!(find("a.m", "missing"), None);
    }
}
