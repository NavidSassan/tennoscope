//! Tails the live EE.log around [`LogContext`], ported from `eelog.py`'s `EELogFollower`.
//!
//! [`Follower::poll`] returns new events. The first poll rebuilds the state from the existing log
//! without replaying its history as live events (one [`Poll::Restored`] instead). A new log (a game
//! restart: another file identity, or a shrink) starts over with a fresh state. A partial last line
//! waits for the next poll. Call it about once a second from a worker thread, never the UI thread.
//!
//! Cost: one `metadata` call per poll plus a read of the bytes appended since the last one. A big
//! log is bootstrapped from its head, the last line of each kind the state depends on, and its tail
//! (at most about 8 MiB), never as a whole.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::eelog::{Event, LogContext, RelicNameFn, State};

/// What one poll saw, besides the events.
#[derive(Clone, Debug, PartialEq)]
pub enum Poll {
    /// The log could not be read (it doesn't exist yet, or the game isn't running).
    Missing,
    /// The first poll: the state was rebuilt from the existing log.
    Restored {
        head_and_tail: bool,
        bytes: u64,
        lines: u64,
        ms: f64,
    },
    /// The game started a new log: the state starts over.
    Reset,
    /// New lines (or none) at the end of the same log.
    Tail,
}

pub struct Follower {
    path: PathBuf,
    ctx: LogContext,
    identity: Option<FileIdentity>,
    pos: u64,
    replay_max: u64,
    head_bytes: u64,
    max_read: u64,
    relic_names: Option<RelicNameFn>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileIdentity {
    dev: u64,
    ino: u64,
}

impl Follower {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            ctx: LogContext::new(),
            identity: None,
            pos: 0,
            replay_max: 8 << 20,
            head_bytes: 256 << 10,
            max_read: 4 << 20,
            relic_names: None,
        }
    }

    /// Smaller limits, for tests of the head+tail bootstrap.
    pub fn with_limits(mut self, replay_max: u64, head_bytes: u64) -> Self {
        self.replay_max = replay_max;
        self.head_bytes = head_bytes;
        self
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Point the follower at another log (the game's EE.log path changed): starts over.
    pub fn set_path(&mut self, path: PathBuf) {
        if path != self.path {
            self.path = path;
            self.identity = None;
            self.pos = 0;
            self.ctx = self.fresh_context();
        }
    }

    /// The projection-path -> relic-name resolver, kept across log resets.
    pub fn set_relic_names(&mut self, resolve: Option<RelicNameFn>) {
        self.relic_names = resolve.clone();
        self.ctx.set_relic_names(resolve);
    }

    pub fn state(&self) -> &State {
        self.ctx.state()
    }

    pub fn position(&self) -> u64 {
        self.pos
    }

    fn fresh_context(&self) -> LogContext {
        let mut ctx = LogContext::new();
        ctx.set_relic_names(self.relic_names.clone());
        ctx
    }

    pub fn poll(&mut self) -> (Poll, Vec<Event>) {
        let Ok(meta) = fs::metadata(&self.path) else {
            return (Poll::Missing, Vec::new());
        };
        let size = meta.len();
        let identity = identity_of(&meta);
        let mut events = Vec::new();
        let status;
        if self.identity.is_none() {
            self.identity = Some(identity);
            match self.bootstrap(size) {
                Ok(restored) => status = restored,
                Err(_) => {
                    self.identity = None;
                    return (Poll::Missing, Vec::new());
                }
            }
        } else if self.identity != Some(identity) || size < self.pos {
            self.identity = Some(identity);
            self.pos = 0;
            self.ctx = self.fresh_context();
            status = Poll::Reset;
        } else {
            status = Poll::Tail;
        }
        // A read error mid-tail keeps what was read; the next poll retries from `pos`.
        let _ = self.read_tail(size, &mut events);
        (status, events)
    }

    fn read_tail(&mut self, size: u64, events: &mut Vec<Event>) -> Result<(), ()> {
        while size > self.pos {
            let want = (size - self.pos).min(self.max_read);
            let chunk = read_range(&self.path, self.pos, want).map_err(|_| ())?;
            let Some(last) = chunk.iter().rposition(|&b| b == b'\n') else {
                if chunk.len() as u64 >= self.max_read {
                    // An absurd line: skip it rather than stall.
                    self.pos += chunk.len() as u64;
                    continue;
                }
                break; // a partial line: wait for the rest
            };
            self.pos += last as u64 + 1;
            for raw in chunk[..last].split(|&b| b == b'\n') {
                events.extend(self.ctx.feed(&String::from_utf8_lossy(raw)));
            }
            if (chunk.len() as u64) < self.max_read {
                break;
            }
        }
        Ok(())
    }

    fn bootstrap(&mut self, size: u64) -> std::io::Result<Poll> {
        let started = Instant::now();
        let mut file = File::open(&self.path)?;
        let head_and_tail = size > self.replay_max;
        if head_and_tail {
            let head_end = self.replay(&mut file, 0, self.head_bytes)?;
            self.ctx.gap();
            let tail = head_end.max(size - self.replay_max);
            self.bridge(&mut file, head_end, tail)?;
            self.pos = self.replay(&mut file, tail, size)?;
        } else {
            self.pos = self.replay(&mut file, 0, size)?;
        }
        Ok(Poll::Restored {
            head_and_tail,
            bytes: size,
            lines: self.ctx.lines(),
            ms: (started.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0,
        })
    }

    /// Feed the complete lines of `[start, end)` silently; return the offset after the last one.
    fn replay(&mut self, file: &mut File, start: u64, end: u64) -> std::io::Result<u64> {
        let data = read_at(file, start, end - start)?;
        let skip = if start > 0 {
            // Tail: drop the partial first line.
            match data.iter().position(|&b| b == b'\n') {
                Some(nl) => nl + 1,
                None => return Ok(start),
            }
        } else {
            0
        };
        let Some(last) = data.iter().rposition(|&b| b == b'\n') else {
            return Ok(start + skip as u64);
        };
        if last < skip {
            return Ok(start + skip as u64);
        }
        for raw in data[skip..last].split(|&b| b == b'\n') {
            // Bootstrap events describe history: the state is what counts.
            self.ctx.feed(&String::from_utf8_lossy(raw));
        }
        Ok(start + last as u64 + 1)
    }

    /// Feed, in file order, the last line of each kind the state depends on (location, mission
    /// block and name, squad size, host flag, start) from the skipped middle of a big log.
    fn bridge(&mut self, file: &mut File, lo: u64, hi: u64) -> std::io::Result<()> {
        const NEEDLES: [&[u8]; 7] = [
            b"Game successfully connected to:",
            b"with MissionInfo:",
            b"Logged in ",
            b"Cached mission name=",
            b"squadCount=",
            b"OnStateStarted, mission type=",
            b"HandleSquadMessage from ",
        ];
        let mut found = Vec::new();
        for needle in NEEDLES {
            if let Some(off) = rfind_line(file, needle, lo, hi)? {
                found.push(off);
            }
        }
        found.sort_unstable();
        for off in found {
            let data = read_at(file, off, (1u64 << 16).min(hi - off))?;
            let mut lines = data.split(|&b| b == b'\n');
            if let Some(first) = lines.next() {
                self.ctx.feed(&String::from_utf8_lossy(first));
            }
            // A MissionInfo block's continuation lines, up to its closing brace.
            for raw in lines.take(BRIDGE_BLOCK_LINES) {
                let text = String::from_utf8_lossy(raw);
                if text.starts_with(|c: char| c.is_ascii_digit()) {
                    break;
                }
                self.ctx.feed(&text);
            }
            self.ctx.gap();
        }
        Ok(())
    }
}

const BRIDGE_BLOCK_LINES: usize = 600;

#[cfg(unix)]
fn identity_of(meta: &fs::Metadata) -> FileIdentity {
    use std::os::unix::fs::MetadataExt;
    FileIdentity {
        dev: meta.dev(),
        ino: meta.ino(),
    }
}

#[cfg(not(unix))]
fn identity_of(meta: &fs::Metadata) -> FileIdentity {
    // Without inodes, the creation time stands in: the game writes a new file on every start.
    let created = meta
        .created()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64);
    FileIdentity {
        dev: 0,
        ino: created,
    }
}

fn read_range(path: &Path, start: u64, len: u64) -> std::io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    read_at(&mut file, start, len)
}

fn read_at(file: &mut File, start: u64, len: u64) -> std::io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::with_capacity(len as usize);
    file.take(len).read_to_end(&mut buf)?;
    Ok(buf)
}

/// Offset of the start of the last line in `[lo, hi)` that contains `needle`.
fn rfind_line(file: &mut File, needle: &[u8], lo: u64, hi: u64) -> std::io::Result<Option<u64>> {
    const CHUNK: u64 = 1 << 20;
    let mut end = hi;
    while end > lo {
        let start = lo.max(end.saturating_sub(CHUNK));
        // Overlap by the needle's length so a match across the chunk border is found.
        let buf = read_at(
            file,
            start,
            (end - start + needle.len() as u64).min(hi - start),
        )?;
        if let Some(i) = rfind(&buf, needle)
            && start + (i as u64) < hi
        {
            if let Some(nl) = buf[..i].iter().rposition(|&b| b == b'\n') {
                return Ok(Some(start + nl as u64 + 1));
            }
            if start == 0 {
                return Ok(Some(0));
            }
            // The line began in an earlier chunk.
            let back = start.saturating_sub(4096).max(lo);
            let prev = read_at(file, back, start - back)?;
            return Ok(Some(match prev.iter().rposition(|&b| b == b'\n') {
                Some(nl) => back + nl as u64 + 1,
                None => back,
            }));
        }
        end = start;
    }
    Ok(None)
}

fn rfind(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .rev()
        .find(|&i| &haystack[i..i + needle.len()] == needle)
}
