use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::Value;
use thiserror::Error;

/// Marks a file as a duo needs list, so an import can tell it from any other JSON.
pub const FORMAT: &str = "tennoscope-duo-needs";
pub const VERSION: u64 = 1;
pub const MAX_PATH_BYTES: usize = 256;
pub const MAX_PARTS: usize = 8192;
pub const MAX_IMPORT_BYTES: usize = 4 * 1024 * 1024;

/// Messages never repeat the rejected text: an import may hold anything, including a name.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum NeedsError {
    #[error("the needs file is larger than {MAX_IMPORT_BYTES} bytes")]
    TooLarge,
    #[error("the needs file is not valid JSON (line {line}, column {column})")]
    NotJson { line: usize, column: usize },
    #[error("this is not a TennoScope duo needs file")]
    NotADuoFile,
    #[error("the needs file is version {0}; this build reads version {VERSION}")]
    UnsupportedVersion(u64),
    #[error("the needs file has missing, extra or mistyped fields")]
    Malformed,
    #[error("entry {index} is not a game item path")]
    InvalidPath { index: usize },
    #[error("entry {index} repeats an earlier item path")]
    DuplicatePath { index: usize },
    #[error("the needs file lists more than {MAX_PARTS} item paths")]
    TooManyParts,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NeedList(BTreeSet<String>);

impl NeedList {
    /// Builds my own list; repeated paths collapse, since my needs are a set.
    pub fn from_paths<I, S>(paths: I) -> Result<Self, NeedsError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut parts = BTreeSet::new();
        for (index, path) in paths.into_iter().enumerate() {
            let path = path.as_ref();
            if !is_item_path(path) {
                return Err(NeedsError::InvalidPath { index });
            }
            parts.insert(path.to_owned());
            if parts.len() > MAX_PARTS {
                return Err(NeedsError::TooManyParts);
            }
        }
        Ok(Self(parts))
    }

    /// Reads a partner's file. Unlike [`NeedList::from_paths`] it refuses duplicates and any
    /// field it doesn't know: a file written by this format never has either, so one that does
    /// was edited or made by something else.
    pub fn import(text: &str) -> Result<Self, NeedsError> {
        if text.len() > MAX_IMPORT_BYTES {
            return Err(NeedsError::TooLarge);
        }
        let value: Value = serde_json::from_str(text).map_err(|error| NeedsError::NotJson {
            line: error.line(),
            column: error.column(),
        })?;
        let Value::Object(file) = value else {
            return Err(NeedsError::NotADuoFile);
        };
        if file.get("format").and_then(Value::as_str) != Some(FORMAT) {
            return Err(NeedsError::NotADuoFile);
        }
        // The version is read before the other fields: a newer version may add fields.
        match file.get("version").and_then(Value::as_u64) {
            Some(VERSION) => {}
            Some(0) | None => return Err(NeedsError::Malformed),
            Some(newer) => return Err(NeedsError::UnsupportedVersion(newer)),
        }
        if file.len() != 3 {
            return Err(NeedsError::Malformed);
        }
        let Some(Value::Array(entries)) = file.get("parts") else {
            return Err(NeedsError::Malformed);
        };
        if entries.len() > MAX_PARTS {
            return Err(NeedsError::TooManyParts);
        }
        let mut parts = BTreeSet::new();
        for (index, entry) in entries.iter().enumerate() {
            let path = entry.as_str().ok_or(NeedsError::Malformed)?;
            if !is_item_path(path) {
                return Err(NeedsError::InvalidPath { index });
            }
            if !parts.insert(path.to_owned()) {
                return Err(NeedsError::DuplicatePath { index });
            }
        }
        Ok(Self(parts))
    }

    pub fn export(&self) -> String {
        #[derive(Serialize)]
        struct File<'a> {
            format: &'a str,
            version: u64,
            parts: &'a BTreeSet<String>,
        }
        serde_json::to_string(&File {
            format: FORMAT,
            version: VERSION,
            parts: &self.0,
        })
        .expect("a struct of strings always serializes")
    }

    pub fn parts(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }

    pub fn contains(&self, path: &str) -> bool {
        self.0.contains(path)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A game path: `/Lotus/` and one or more non-empty segments of ASCII letters, digits and `_`.
/// Every path in DE's and WFCD's catalogs has that shape; it rules out names, separators that
/// could mean something to a file system or SQL, and control characters.
fn is_item_path(path: &str) -> bool {
    path.len() <= MAX_PATH_BYTES
        && path.strip_prefix("/Lotus/").is_some_and(|rest| {
            rest.split('/').all(|segment| {
                !segment.is_empty()
                    && segment
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            })
        })
}
