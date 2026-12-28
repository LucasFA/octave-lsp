//! Reads the documentation of the functions that come with Octave, from the installed version.

use anyhow::{Context, bail};
use std::collections::HashMap;
use std::process::{Command, Stdio};

use crate::hover::markdown;

/// How Octave marks the ways to call a function, which are before its description.
const SIGNATURE: &str = " -- ";
const MAX_WIDTH: usize = 72;

/// The help of the functions, by name.
#[derive(Debug, Default)]
pub struct Manual(HashMap<String, String>);

impl Manual {
    /// Reads the manual of an installed Octave. By default, it's the one in `PATH`.
    pub fn load(command: Option<&str>) -> anyhow::Result<Self> {
        let path = match command {
            Some(command) => cache_path(command),
            None => cache_path("octave-cli").or_else(|_| cache_path("octave")),
        }?;
        let cache = std::fs::read(&path).with_context(|| format!("couldn't read {path}"))?;
        Ok(Self::parse(&cache))
    }

    /// Reads the file where Octave keeps the help of its functions as plain text. It's a cell with
    /// three strings for each function: its name, its help and the first sentence of it.
    fn parse(cache: &[u8]) -> Self {
        let mut strings = Vec::new();
        let mut rest = cache;
        while let Some(end) = rest.iter().position(|&byte| byte == b'\n') {
            let line = &rest[..end];
            rest = &rest[end + 1..];
            if let Some(length) = line.strip_prefix(b"# length: ") {
                let length = std::str::from_utf8(length).ok();
                let length = length.and_then(|length| length.trim().parse().ok());
                let Some((string, after)) = length.and_then(|length| rest.split_at_checked(length))
                else {
                    break;
                };
                strings.push(String::from_utf8_lossy(string).into_owned());
                rest = after;
            }
        }

        let mut functions = HashMap::new();
        let mut strings = strings.into_iter();
        while let (Some(name), Some(help), Some(_)) =
            (strings.next(), strings.next(), strings.next())
        {
            functions.insert(name, help);
        }
        Self(functions)
    }

    /// Returns the ways to call a function.
    pub fn signatures(&self, function: &str) -> Vec<&str> {
        let help = self.0.get(function).map_or("", String::as_str);
        help.lines().filter_map(signature).collect()
    }

    /// Describes a function in Markdown.
    pub fn describe(&self, function: &str) -> Option<String> {
        let mut description = String::new();
        for line in self.0.get(function)?.lines() {
            if signature(line).is_none() {
                // Everything has the same indentation, except for the signatures
                wrap(line.strip_prefix("     ").unwrap_or(line), &mut description);
            }
        }
        let description = description.trim_end().trim_start_matches('\n');
        let description = (!description.is_empty()).then_some(description);
        Some(markdown(&self.signatures(function).join("\n"), description))
    }
}

/// Asks Octave where the help of its functions is.
fn cache_path(octave: &str) -> anyhow::Result<String> {
    let mut command = Command::new(octave);
    command
        .args(["--norc", "--no-history", "--eval"])
        .arg("printf ('%s', doc_cache_file ())")
        .stdin(Stdio::null());
    // Octave runs the functions in the current directory, which may be a project that isn't trusted
    if let Some(directory) = std::env::current_exe()?.parent() {
        command.current_dir(directory);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let output = command
        .output()
        .with_context(|| format!("couldn't run {octave}"))?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        bail!("{octave} failed: {}", error.trim());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn signature(line: &str) -> Option<&str> {
    let signature = line.strip_prefix(SIGNATURE)?;
    Some(signature.strip_prefix(": ").unwrap_or(signature))
}

/// Adds a line to a text, splitting it if it's too long: each paragraph is a single line.
fn wrap(line: &str, text: &mut String) {
    let trimmed = line.trim_start();
    if line.chars().count() <= MAX_WIDTH {
        text.extend([line.trim_end(), "\n"]);
        return;
    }

    let mut indentation = line.len() - trimmed.len();
    text.push_str(&line[..indentation]);
    let mut width = indentation;
    if trimmed.starts_with("• ") {
        indentation += 2;
    }
    for (index, word) in trimmed.split_whitespace().enumerate() {
        let length = word.chars().count();
        if index > 0 && width + 1 + length > MAX_WIDTH {
            text.push('\n');
            text.push_str(&" ".repeat(indentation));
            width = indentation;
        } else if index > 0 {
            text.push(' ');
            width += 1;
        }
        text.push_str(word);
        width += length;
    }
    text.push('\n');
}

#[cfg(test)]
pub mod tests {
    use super::Manual;
    use expect_test::expect;
    use std::fmt::Write;

    /// Returns the contents of a documentation cache, given names and help.
    pub fn cache(functions: &[(&str, &str)]) -> String {
        let mut cache = format!(
            "# created by a test\n# name: cache\n# type: cell\n# rows: 3\n# columns: {}\n",
            functions.len()
        );
        for (name, help) in functions {
            for text in [name, help, &"Summary."] {
                write!(
                    cache,
                    "# name: <cell-element>\n# type: sq_string\n# elements: 1\n# length: {}\n{text}\n\n\n",
                    text.len()
                )
                .unwrap();
            }
            cache += "\n";
        }
        cache
    }

    const MIX: &str = " -- : Y = mix (X)
 -- : [Y, Z] = mix (X, N)
     Mix ‘X’.

     This paragraph is long enough that it doesn't fit in a line, so it has to be split.

        • This item is long enough that it doesn't fit in a line, so it has to be split.

          mix (1)
             ⇒ 1
   ";

    #[test]
    fn signatures() {
        let manual = Manual::parse(cache(&[("other", "Text"), ("mix", MIX)]).as_bytes());
        assert_eq!(
            manual.signatures("mix"),
            ["Y = mix (X)", "[Y, Z] = mix (X, N)"]
        );
        assert!(manual.signatures("other").is_empty());
        assert!(manual.signatures("missing").is_empty());
    }

    #[test]
    fn describe() {
        let manual = Manual::parse(cache(&[("mix", MIX), ("plain", "Text\n")]).as_bytes());
        expect![[r"
            ```octave
            Y = mix (X)
            [Y, Z] = mix (X, N)
            ```
            ```text
            Mix ‘X’.

            This paragraph is long enough that it doesn't fit in a line, so it has
            to be split.

               • This item is long enough that it doesn't fit in a line, so it has
                 to be split.

                 mix (1)
                    ⇒ 1
            ```"]]
        .assert_eq(&manual.describe("mix").unwrap_or_default());
        assert_eq!(
            manual.describe("plain").as_deref(),
            Some("```text\nText\n```")
        );
        assert_eq!(manual.describe("missing"), None);
    }

    #[test]
    fn malformed_caches() {
        let cache = cache(&[("mix", MIX)]);
        for end in 0..cache.len() {
            Manual::parse(&cache.as_bytes()[..end]);
        }
        Manual::parse(b"# length: 99999999999999999999\n");
        Manual::parse(b"# length: 18446744073709551615\nx");
    }

    #[test]
    fn missing_octave() {
        assert!(Manual::load(Some("/missing/octave")).is_err());
    }

    /// Run with `cargo test -p octave-lsp -- --ignored installed_octave`.
    #[test]
    #[ignore = "needs Octave"]
    fn installed_octave() {
        let manual = Manual::load(None).unwrap();
        assert_eq!(manual.signatures("sin"), ["Y = sin (X)"]);
        for name in include_str!("builtins.txt").lines() {
            for line in manual.describe(name).unwrap_or_default().lines() {
                assert!(!line.starts_with(" -- "), "{name}: {line}");
            }
        }
    }
}
