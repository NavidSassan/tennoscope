use std::{fs, path::Path};

use serde::Deserialize;

#[derive(Debug, Deserialize, PartialEq)]
pub(crate) struct Card {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub surface: String,
    #[serde(default)]
    pub title: String,
    pub rows: Vec<Row>,
}

#[derive(Debug, Deserialize, PartialEq)]
pub(crate) struct Row {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub markup: String,
}

#[derive(Deserialize)]
struct Feed {
    version: u32,
    written_at: f64,
    card: Option<Card>,
}

pub(crate) fn read_card(path: &Path, now: f64) -> Option<(Card, f64)> {
    let Feed {
        version,
        written_at,
        card,
    } = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let expires = written_at + 15.0;
    if version != 1 || now > expires {
        return None;
    }
    card.filter(|c| !c.rows.is_empty()).map(|c| (c, expires))
}

#[derive(Debug, PartialEq)]
pub(crate) enum Output {
    First,
    Named(String),
}

#[derive(PartialEq)]
pub(crate) struct Frame {
    pub card: Card,
    pub output: Output,
    pub expires: f64,
}

pub(crate) fn poll(
    path: &Path,
    always: bool,
    now: f64,
    focused_output: impl FnOnce() -> Option<String>,
) -> Option<Frame> {
    let (card, expires) = read_card(path, now)?;
    let output = if always {
        Output::First
    } else {
        Output::Named(focused_output()?)
    };
    Some(Frame {
        card,
        output,
        expires,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    pub top: Option<i32>,
    pub bottom: Option<i32>,
    pub left: Option<i32>,
    pub right: Option<i32>,
    pub max_width: i32,
    pub lines: usize,
}

impl Slot {
    pub fn new(kind: &str, surface: &str, width: i32, height: i32) -> Self {
        // The picker needs its grid and search row clear. The Orbiter's ESC menu needs its
        // squad bar clear, and bottom-centre keeps the card between chat and abilities.
        let slot = match kind {
            "picker" => "right",
            "orbiter" => "bottom",
            _ => surface,
        };
        let px = |ratio: f64| (f64::from(height) * ratio) as i32;
        let (top, bottom, left, right, max_width, lines) = match slot {
            "left" => (Some(px(0.445)), None, Some(px(0.022)), None, px(0.40), 2),
            "right" => (Some(px(0.29)), None, None, Some(px(0.06)), px(0.60), 2),
            "bottom" => (None, Some(px(0.04)), None, None, px(0.55).min(width / 2), 2),
            _ => (
                Some(px(0.075)),
                None,
                None,
                None,
                px(0.85).min(width / 2),
                1,
            ),
        };
        // On portrait outputs even a side slot must not reach across the centre line.
        let max_width = max_width.min((width / 2 - left.or(right).unwrap_or_default()).max(1));
        Self {
            top,
            bottom,
            left,
            right,
            max_width,
            lines,
        }
    }
}
