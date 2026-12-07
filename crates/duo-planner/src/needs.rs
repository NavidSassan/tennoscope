use std::collections::BTreeSet;

use std::fmt;

use serde::Serialize;
use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::Value;
use serde_json::error::Category;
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
    #[error("the needs file is from a newer version; this build reads version {VERSION}")]
    UnsupportedVersion(u64),
    #[error("the needs file has missing, extra or mistyped fields")]
    Malformed,
    #[error("entry {index} is not a game item path")]
    InvalidPath { index: usize },
    #[error("entry {index} is not an item in the catalog")]
    UnknownPath { index: usize },
    #[error("entry {index} repeats an earlier item path")]
    DuplicatePath { index: usize },
    #[error("the needs file lists more than {MAX_PARTS} item paths")]
    TooManyParts,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NeedList(BTreeSet<String>);

impl NeedList {
    /// Builds my own list; repeated paths collapse, since my needs are a set.
    pub fn from_paths<I, S>(paths: I, known: impl Fn(&str) -> bool) -> Result<Self, NeedsError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut parts = BTreeSet::new();
        for (index, path) in paths.into_iter().enumerate() {
            let path = path.as_ref();
            check_path(path, index, &known)?;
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
    pub fn import(text: &str, known: impl Fn(&str) -> bool) -> Result<Self, NeedsError> {
        if text.len() > MAX_IMPORT_BYTES {
            return Err(NeedsError::TooLarge);
        }
        // One bounded decode into an ordered field list: a `Value` map keeps only the last of two
        // equal keys, which would let `"version":2,"version":1` pass as version 1. A data error
        // here can only be a top level that isn't an object; every value inside is a `Value`.
        let Fields(fields) =
            serde_json::from_str(text).map_err(|error| match error.classify() {
                Category::Data => NeedsError::NotADuoFile,
                _ => NeedsError::NotJson {
                    line: error.line(),
                    column: error.column(),
                },
            })?;
        let field = |name: &str| fields.iter().find(|(key, _)| key == name).map(|(_, v)| v);
        if field("format").and_then(Value::as_str) != Some(FORMAT) {
            return Err(NeedsError::NotADuoFile);
        }
        let mut names = BTreeSet::new();
        if !fields.iter().all(|(key, _)| names.insert(key.as_str())) {
            return Err(NeedsError::Malformed);
        }
        // The version is read before the other fields: a newer version may add fields.
        match field("version").and_then(Value::as_u64) {
            Some(VERSION) => {}
            Some(0) | None => return Err(NeedsError::Malformed),
            Some(newer) => return Err(NeedsError::UnsupportedVersion(newer)),
        }
        if fields.len() != 3 {
            return Err(NeedsError::Malformed);
        }
        let Some(Value::Array(entries)) = field("parts") else {
            return Err(NeedsError::Malformed);
        };
        if entries.len() > MAX_PARTS {
            return Err(NeedsError::TooManyParts);
        }
        let mut parts = BTreeSet::new();
        for (index, entry) in entries.iter().enumerate() {
            let path = entry.as_str().ok_or(NeedsError::Malformed)?;
            check_path(path, index, &known)?;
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

/// The shape is checked first, so the catalog lookup only ever sees a plausible path; the lookup
/// then refuses paths that are well formed but no item, such as a handle written as a path.
fn check_path(path: &str, index: usize, known: impl Fn(&str) -> bool) -> Result<(), NeedsError> {
    if !is_item_path(path) {
        return Err(NeedsError::InvalidPath { index });
    }
    if !known(path) {
        return Err(NeedsError::UnknownPath { index });
    }
    Ok(())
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

/// A JSON object's fields in file order, repeats kept.
struct Fields(Vec<(String, Value)>);

impl<'de> Deserialize<'de> for Fields {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FieldsVisitor;

        impl<'de> Visitor<'de> for FieldsVisitor {
            type Value = Fields;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Fields, A::Error> {
                let mut fields = Vec::new();
                while let Some(field) = map.next_entry()? {
                    fields.push(field);
                }
                Ok(Fields(fields))
            }
        }

        deserializer.deserialize_map(FieldsVisitor)
    }
}
