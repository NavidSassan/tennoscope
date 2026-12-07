//! Tails the live EE.log around [`LogContext`], ported from `eelog.py`'s `EELogFollower`.
//!
//! [`Follower::poll`] returns new events. The first polls rebuild the state from the existing log
//! without replaying its history as live events ([`Poll::Restoring`], then one [`Poll::Restored`]).
//! A new log (a game restart: another file identity, or a shrink below the size seen before)
//! starts over with a fresh state. A partial last line waits for the next poll. Call it about once
//! a second from a worker thread, never the UI thread.
//!
//! Cost: every poll reads at most `budget` bytes (4 MiB by default) and parses for at most `work`
//! (5 ms by default; at least one slice), whatever it is doing: the bootstrap's head, the backward
//! scan for the markers the state depends on, the replay of the tail, or a backlog of new lines.
//! Work goes in slices of at most 64 KiB, so a poll overruns `work` by at most one slice. A big
//! log is never read whole: the head, the last line of each marker kind found by one backward scan
//! of the middle, and at most `replay_max` bytes of tail.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::eelog::{Event, LogContext, RelicNameFn, State};

/// What one poll saw, besides the events.
#[derive(Clone, Debug, PartialEq)]
pub enum Poll {
    /// The log could not be read (it doesn't exist, or the game isn't running).
    Missing,
    /// The state is still being rebuilt from the existing log: it is incomplete.
    Restoring,
    /// The bootstrap finished on this poll: the state was rebuilt from the existing log.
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

/// The lines the state depends on, found in the skipped middle of a big log.
const NEEDLES: [&[u8]; 7] = [
    b"Game successfully connected to:",
    b"with MissionInfo:",
    b"Logged in ",
    b"Cached mission name=",
    b"squadCount=",
    b"OnStateStarted, mission type=",
    b"HandleSquadMessage from ",
];
const BRIDGE_LINE_MAX: u64 = 1 << 16;
const BRIDGE_BLOCK_LINES: usize = 600;
const LINE_START_BACK: u64 = 4096;
const BRIDGE_SLICE: u64 = 4096;
/// The most read and parsed between two checks of the poll's work budget.
const SLICE: u64 = 64 << 10;

#[derive(Clone, Copy, Debug)]
enum Then {
    /// After the head of a big log: scan its middle.
    Bridge,
    /// After the tail: follow live.
    Live,
}

#[derive(Clone, Debug)]
enum Phase {
    /// No bootstrap started for the current file.
    Start,
    /// Replaying `[pos, end)` silently, then `then`.
    Replay {
        pos: u64,
        end: u64,
        skip_partial: bool,
        size: u64,
        then: Then,
    },
    /// Scanning the middle `[lo, cursor)` backward for the markers.
    Bridge {
        lo: u64,
        cursor: u64,
        tail: u64,
        size: u64,
        found: [Option<u64>; NEEDLES.len()],
    },
    /// Feeding the markers' lines, in file order.
    BridgeFeed {
        lo: u64,
        tail: u64,
        size: u64,
        offsets: Vec<u64>,
    },
    Live,
}

pub struct Follower {
    path: PathBuf,
    ctx: LogContext,
    identity: Option<FileIdentity>,
    /// The largest size seen for the current file, in every phase: a smaller one is a rewrite.
    seen_size: u64,
    pos: u64,
    phase: Phase,
    head_and_tail: bool,
    bootstrap_ms: f64,
    replay_max: u64,
    head_bytes: u64,
    budget: u64,
    work: Duration,
    last_poll_bytes: u64,
    relic_names: Option<RelicNameFn>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileIdentity {
    dev: u64,
    ino: u64,
}

/// One poll's limits: bytes left and when parsing must stop.
struct Allowance {
    started: Instant,
    work: Duration,
    /// A slice was done this poll: the next one needs time left.
    worked: bool,
}

impl Allowance {
    fn exhausted(&self) -> bool {
        self.worked && self.started.elapsed() >= self.work
    }
}

impl Follower {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            ctx: LogContext::new(),
            identity: None,
            seen_size: 0,
            pos: 0,
            phase: Phase::Start,
            head_and_tail: false,
            bootstrap_ms: 0.0,
            replay_max: 8 << 20,
            head_bytes: 256 << 10,
            budget: 4 << 20,
            work: Duration::from_millis(5),
            last_poll_bytes: 0,
            relic_names: None,
        }
    }

    /// Smaller limits, for tests of the bootstrap.
    pub fn with_limits(mut self, replay_max: u64, head_bytes: u64, budget: u64) -> Self {
        self.replay_max = replay_max;
        self.head_bytes = head_bytes.min(budget);
        self.budget = budget;
        self
    }

    /// The parse time allowed per poll (at least one slice is always done).
    pub fn with_work(mut self, work: Duration) -> Self {
        self.work = work;
        self
    }

    pub fn path(&self) -> &Path {
        &self.path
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

    /// Bytes the last poll read from the log (at most the budget).
    pub fn last_poll_bytes(&self) -> u64 {
        self.last_poll_bytes
    }

    fn start_over(&mut self) {
        self.pos = 0;
        self.phase = Phase::Start;
        self.bootstrap_ms = 0.0;
        self.ctx = LogContext::new();
        self.ctx.set_relic_names(self.relic_names.clone());
    }

    pub fn poll(&mut self) -> (Poll, Vec<Event>) {
        self.last_poll_bytes = 0;
        let mut allow = Allowance {
            started: Instant::now(),
            work: self.work,
            worked: false,
        };
        let Ok(meta) = fs::metadata(&self.path) else {
            return (Poll::Missing, Vec::new());
        };
        let size = meta.len();
        let identity = identity_of(&meta);
        let mut reset = false;
        match self.identity {
            None => {
                self.identity = Some(identity);
                self.start_over();
            }
            Some(known) if known != identity || size < self.seen_size => {
                self.identity = Some(identity);
                let restoring = !matches!(self.phase, Phase::Live);
                self.start_over();
                if restoring {
                    // A new file during the bootstrap: rebuild it silently instead.
                } else {
                    // A live follower meets a new log: read it from the top as live lines.
                    self.phase = Phase::Live;
                    reset = true;
                }
            }
            Some(_) => {}
        }
        self.seen_size = size;
        if !matches!(self.phase, Phase::Live) {
            return match self.bootstrap_step(size, &mut allow) {
                Ok(status) => (status, Vec::new()),
                Err(_) => (Poll::Missing, Vec::new()),
            };
        }
        let mut events = Vec::new();
        // A read error keeps what was read; the next poll retries from `pos`.
        let _ = self.read_tail(size, &mut allow, &mut events);
        (if reset { Poll::Reset } else { Poll::Tail }, events)
    }

    fn charge(&mut self, bytes: u64) {
        self.last_poll_bytes += bytes;
        debug_assert!(self.last_poll_bytes <= self.budget);
    }

    fn left(&self) -> u64 {
        self.budget.saturating_sub(self.last_poll_bytes)
    }

    fn restored(&mut self, pos: u64, size: u64, allow: &Allowance) -> Poll {
        self.pos = pos;
        self.phase = Phase::Live;
        self.bootstrap_ms += allow.started.elapsed().as_secs_f64() * 1000.0;
        Poll::Restored {
            head_and_tail: self.head_and_tail,
            bytes: size,
            lines: self.ctx.lines(),
            ms: (self.bootstrap_ms * 10.0).round() / 10.0,
        }
    }

    /// One poll's worth of bootstrap: at most `budget` bytes and about `work` of parsing.
    fn bootstrap_step(&mut self, size: u64, allow: &mut Allowance) -> std::io::Result<Poll> {
        let mut file = File::open(&self.path)?;
        loop {
            match self.phase.clone() {
                Phase::Start => {
                    self.head_and_tail = size > self.replay_max;
                    let (end, then) = if self.head_and_tail {
                        (self.head_bytes.min(size), Then::Bridge)
                    } else {
                        (size, Then::Live)
                    };
                    self.phase = Phase::Replay {
                        pos: 0,
                        end,
                        skip_partial: false,
                        size,
                        then,
                    };
                }
                Phase::Replay {
                    pos,
                    end,
                    skip_partial,
                    size: boot_size,
                    then,
                } => {
                    if pos >= end {
                        match then {
                            Then::Live => return Ok(self.restored(pos, boot_size, allow)),
                            Then::Bridge => self.begin_bridge(pos, boot_size),
                        }
                        continue;
                    }
                    if allow.exhausted() || self.left() == 0 {
                        break;
                    }
                    let want = (end - pos).min(self.left()).min(SLICE);
                    let (mut next, read) = self.replay_range(&mut file, pos, want, skip_partial)?;
                    self.charge(read);
                    allow.worked = true;
                    if next == pos {
                        if want == end - pos || read < want {
                            // A partial last line (the file ends there): live reads it once it
                            // ends; a head cut mid-line goes on to the bridge.
                            match then {
                                Then::Live => return Ok(self.restored(pos, boot_size, allow)),
                                Then::Bridge => self.begin_bridge(pos, boot_size),
                            }
                            continue;
                        }
                        if want < SLICE.min(self.budget) {
                            break; // only the budget's rest was read: try it next poll
                        }
                        // No line end in a whole slice: an absurd line, skip it.
                        next = pos + want;
                    }
                    self.phase = Phase::Replay {
                        pos: next,
                        end,
                        skip_partial: false,
                        size: boot_size,
                        then,
                    };
                }
                Phase::Bridge {
                    lo,
                    cursor,
                    tail,
                    size: boot_size,
                    mut found,
                } => {
                    let done = cursor <= lo || found.iter().all(Option::is_some);
                    if done {
                        let mut offsets: Vec<u64> = found.iter().flatten().copied().collect();
                        offsets.sort_unstable_by(|a, b| b.cmp(a)); // popped last-first: file order
                        self.phase = Phase::BridgeFeed {
                            lo,
                            tail,
                            size: boot_size,
                            offsets,
                        };
                        continue;
                    }
                    let overlap = NEEDLES.iter().map(|n| n.len() as u64).max().unwrap_or(0);
                    let left = self.left();
                    if allow.exhausted() || left <= overlap {
                        break;
                    }
                    // The read includes the overlap with the slice scanned before, and is charged
                    // whole.
                    let span = (left - overlap).min(SLICE);
                    let start = lo.max(cursor.saturating_sub(span));
                    let end = (cursor + overlap).min(tail);
                    let buf = read_at(&mut file, start, end - start)?;
                    self.charge(buf.len() as u64);
                    allow.worked = true;
                    for (i, needle) in NEEDLES.iter().enumerate() {
                        if found[i].is_none()
                            && let Some(at) = memchr::memmem::rfind(&buf, needle)
                        {
                            found[i] = Some(start + at as u64);
                        }
                    }
                    self.phase = Phase::Bridge {
                        lo,
                        cursor: start,
                        tail,
                        size: boot_size,
                        found,
                    };
                }
                Phase::BridgeFeed {
                    lo,
                    tail,
                    size: boot_size,
                    mut offsets,
                } => {
                    let Some(&at) = offsets.last() else {
                        self.phase = Phase::Replay {
                            pos: tail,
                            end: boot_size,
                            skip_partial: tail > 0,
                            size: boot_size,
                            then: Then::Live,
                        };
                        continue;
                    };
                    // One marker line reads up to LINE_START_BACK + BRIDGE_LINE_MAX bytes; with
                    // a smaller budget than that, a poll reads what the budget allows.
                    let need = LINE_START_BACK + BRIDGE_LINE_MAX;
                    if allow.exhausted() || (self.left() < need && self.last_poll_bytes > 0) {
                        break;
                    }
                    let cap = self.left();
                    let read = self.feed_bridge_line(&mut file, lo, tail, at, cap)?;
                    self.charge(read);
                    allow.worked = true;
                    offsets.pop();
                    self.phase = Phase::BridgeFeed {
                        lo,
                        tail,
                        size: boot_size,
                        offsets,
                    };
                }
                Phase::Live => unreachable!("bootstrap_step runs only before Live"),
            }
        }
        self.bootstrap_ms += allow.started.elapsed().as_secs_f64() * 1000.0;
        Ok(Poll::Restoring)
    }

    fn begin_bridge(&mut self, head_end: u64, size: u64) {
        self.ctx.gap();
        let tail = head_end.max(size.saturating_sub(self.replay_max));
        self.phase = Phase::Bridge {
            lo: head_end,
            cursor: tail,
            tail,
            size,
            found: [None; NEEDLES.len()],
        };
    }

    /// Feed the complete lines of `[start, start + len)` silently. Returns the offset after the
    /// last one (`start` when there is none) and the bytes read.
    fn replay_range(
        &mut self,
        file: &mut File,
        start: u64,
        len: u64,
        skip_partial: bool,
    ) -> std::io::Result<(u64, u64)> {
        let data = read_at(file, start, len)?;
        let read = data.len() as u64;
        let skip = if skip_partial {
            match data.iter().position(|&b| b == b'\n') {
                Some(nl) => nl + 1,
                None => return Ok((start, read)),
            }
        } else {
            0
        };
        let Some(last) = data.iter().rposition(|&b| b == b'\n') else {
            return Ok((start, read));
        };
        if last < skip {
            return Ok((start + skip as u64, read));
        }
        for raw in data[skip..last].split(|&b| b == b'\n') {
            // Bootstrap events describe history: the state is what counts.
            self.ctx.feed(&String::from_utf8_lossy(raw));
        }
        Ok((start + last as u64 + 1, read))
    }

    /// Feed the line holding the marker at `at` (and a MissionInfo block's continuation lines),
    /// reading at most `cap` bytes. Reads small slices and grows them only as far as the line
    /// (or block) goes, so a marker usually costs a few KiB. Returns the bytes it read.
    fn feed_bridge_line(
        &mut self,
        file: &mut File,
        lo: u64,
        hi: u64,
        at: u64,
        cap: u64,
    ) -> std::io::Result<u64> {
        let mut read = 0;
        // Back to the line start, in growing slices up to LINE_START_BACK.
        let mut start = lo.max(at.saturating_sub(LINE_START_BACK.min(cap)));
        let mut back = BRIDGE_SLICE / 8;
        loop {
            let from = at.saturating_sub(back).max(start);
            if read + (at - from) > cap {
                break;
            }
            let before = read_at(file, from, at - from)?;
            read += before.len() as u64;
            if let Some(nl) = before.iter().rposition(|&b| b == b'\n') {
                start = from + nl as u64 + 1;
                break;
            }
            if from <= start {
                break;
            }
            back *= 4;
        }
        // Forward until the next timestamped line starts (the end of the line or block).
        let limit = BRIDGE_LINE_MAX.min(hi - start);
        let mut data = Vec::new();
        while (data.len() as u64) < limit && read < cap {
            let want = BRIDGE_SLICE.min(limit - data.len() as u64).min(cap - read);
            let more = read_at(file, start + data.len() as u64, want)?;
            read += more.len() as u64;
            if more.is_empty() {
                break;
            }
            data.extend_from_slice(&more);
            if block_ends(&data) {
                break;
            }
        }
        let mut lines = data.split(|&b| b == b'\n');
        if let Some(first) = lines.next() {
            self.ctx.feed(&String::from_utf8_lossy(first));
        }
        for raw in lines.take(BRIDGE_BLOCK_LINES) {
            if raw.first().is_some_and(u8::is_ascii_digit) {
                break;
            }
            self.ctx.feed(&String::from_utf8_lossy(raw));
        }
        self.ctx.gap();
        Ok(read)
    }

    /// New lines at the end of the log, in slices, within the poll's budget and work.
    fn read_tail(
        &mut self,
        size: u64,
        allow: &mut Allowance,
        events: &mut Vec<Event>,
    ) -> std::io::Result<()> {
        if size <= self.pos {
            return Ok(());
        }
        let mut file = File::open(&self.path)?;
        while self.pos < size && self.left() > 0 && !allow.exhausted() {
            let want = (size - self.pos).min(self.left()).min(SLICE);
            let chunk = read_at(&mut file, self.pos, want)?;
            self.charge(chunk.len() as u64);
            allow.worked = true;
            let Some(last) = chunk.iter().rposition(|&b| b == b'\n') else {
                if chunk.len() as u64 >= SLICE.min(self.budget) {
                    self.pos += chunk.len() as u64; // an absurd line: skip it rather than stall
                    continue;
                }
                return Ok(()); // a partial line (or the budget's rest): wait for the next poll
            };
            self.pos += last as u64 + 1;
            for raw in chunk[..last].split(|&b| b == b'\n') {
                events.extend(self.ctx.feed(&String::from_utf8_lossy(raw)));
            }
        }
        Ok(())
    }
}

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

fn read_at(file: &mut File, start: u64, len: u64) -> std::io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::with_capacity(len as usize);
    file.take(len).read_to_end(&mut buf)?;
    Ok(buf)
}

/// Whether `data` holds a complete first line followed by the start of a timestamped line, or
/// more than a block's worth of lines.
fn block_ends(data: &[u8]) -> bool {
    let mut newlines = 0;
    for (i, &b) in data.iter().enumerate() {
        if b == b'\n' {
            newlines += 1;
            if newlines > BRIDGE_BLOCK_LINES {
                return true;
            }
            if data.get(i + 1).is_some_and(u8::is_ascii_digit) {
                return true;
            }
        }
    }
    false
}
