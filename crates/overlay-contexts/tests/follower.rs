//! Parity with `test_eelog.FollowerTest`: bootstrap without history, partial lines, game restart,
//! truncation, head+tail bootstrap for big logs, a missing file.

use std::fs::{self, OpenOptions};
use std::io::Write;

use overlay_contexts::eelog::{Context, Era, EventKind, Location};
use overlay_contexts::follower::{Follower, Poll};

const CLIENT: &str = include_str!("fixtures/eelog_client_fissure.log");
const HOST_DOJO: &str = include_str!("fixtures/eelog_host_orbiter_dojo.log");

fn append(path: &std::path::Path, data: &str) {
    let mut f = OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(data.as_bytes()).unwrap();
}

#[test]
fn first_poll_restores_state_without_history() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("EE.log");
    fs::write(&path, CLIENT).unwrap();
    let mut fol = Follower::new(&path);
    let (status, events) = fol.poll();
    assert!(matches!(
        status,
        Poll::Restored {
            head_and_tail: false,
            ..
        }
    ));
    assert!(events.is_empty());
    let st = fol.state();
    assert_eq!(st.context(), Context::Mission);
    assert_eq!(
        st.mission.as_ref().unwrap().node.as_deref(),
        Some("SolNode309")
    );
    assert_eq!(
        (st.squad_count, st.session_players, st.is_host),
        (2, Some(2), Some(false))
    );
    let (status, events) = fol.poll();
    assert_eq!(status, Poll::Tail);
    assert!(events.is_empty());
}

#[test]
fn partial_lines_wait_for_newline() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("EE.log");
    fs::write(&path, CLIENT).unwrap();
    let mut fol = Follower::new(&path);
    fol.poll();
    append(
        &path,
        "2800.000 Script [Info]: ThemedProjectionManager.lua: Populate",
    );
    assert!(fol.poll().1.is_empty());
    append(&path, "InventoryGrid\r\n");
    let kinds: Vec<_> = fol.poll().1.into_iter().map(|e| e.kind).collect();
    assert!(matches!(kinds[0], EventKind::PickerOpen { .. }));
    assert!(matches!(
        kinds[1],
        EventKind::Context {
            to: Context::RelicPicker,
            ..
        }
    ));
    assert_eq!(fol.state().context(), Context::RelicPicker);
}

#[test]
fn log_recreated_on_game_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("EE.log");
    fs::write(&path, CLIENT).unwrap();
    let mut fol = Follower::new(&path);
    fol.poll();
    let new = dir.path().join("EE.log.new");
    fs::write(&new, &HOST_DOJO.as_bytes()[..4000]).unwrap();
    fs::rename(&new, &path).unwrap(); // a new inode, like a fresh game start
    let (status, events) = fol.poll();
    assert_eq!(status, Poll::Reset);
    assert!(
        events
            .iter()
            .any(|e| matches!(e.kind, EventKind::Clock { .. }))
    );
    assert!(fol.state().mission.is_none());
    assert_ne!(fol.state().context(), Context::Mission);
}

#[test]
fn truncation_on_the_same_inode_resets() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("EE.log");
    fs::write(&path, CLIENT).unwrap();
    let mut fol = Follower::new(&path);
    fol.poll();
    fs::write(
        &path,
        "0.044 Sys [Diag]: Current time: Sun Dec  6 21:00:00 2026 [UTC: Sun Dec  6 20:00:00 2026]\r\n",
    )
    .unwrap();
    let (status, events) = fol.poll();
    assert_eq!(status, Poll::Reset);
    assert_eq!(events.len(), 1);
    assert!(matches!(events[0].kind, EventKind::Clock { .. }));
    assert_eq!(fol.state().location, Location::Menu);
}

#[test]
fn head_and_tail_bootstrap_for_big_logs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("EE.log");
    fs::write(&path, CLIENT).unwrap();
    let mut fol = Follower::new(&path).with_limits(30_000, 2_000, 1 << 20);
    let (status, _) = fol.poll();
    assert!(matches!(
        status,
        Poll::Restored {
            head_and_tail: true,
            ..
        }
    ));
    // Location and the MissionInfo block are bridged from the skipped middle.
    assert_eq!(fol.state().context(), Context::Mission);
    let mission = fol.state().mission.as_ref().unwrap();
    assert_eq!(mission.node.as_deref(), Some("SolNode309"));
    assert_eq!(mission.tier, Some(Era::Omnia));
    assert_eq!(fol.position(), CLIENT.len() as u64);
}

#[test]
fn missing_file_is_quiet() {
    let dir = tempfile::tempdir().unwrap();
    let mut fol = Follower::new(dir.path().join("nope.log"));
    let (status, events) = fol.poll();
    assert_eq!(status, Poll::Missing);
    assert!(events.is_empty());
}

/// A 4 MiB log whose middle holds none of the markers: every poll stays within its byte budget,
/// the bootstrap reads each byte of the log at most about once, and the state is still bridged.
#[test]
fn bootstrap_and_backlog_stay_within_the_budget_per_poll() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("EE.log");
    let mut log = String::from(CLIENT);
    let mut t = 3000.0;
    while log.len() < 4 << 20 {
        t += 0.001;
        log.push_str(&format!(
            "{t:.3} Net [Info]: Reusing id=12445, previously had OrokinRocketLauncher, new object: \
             CreditsMediumItem. Packet=27650 (seq=306530)\r\n"
        ));
    }
    fs::write(&path, &log).unwrap();
    let budget = 128 << 10;
    let mut fol = Follower::new(&path).with_limits(512 << 10, 16 << 10, budget);
    let (mut polls, mut total) = (0, 0);
    loop {
        let (status, events) = fol.poll();
        polls += 1;
        total += fol.last_poll_bytes();
        assert!(
            fol.last_poll_bytes() <= budget,
            "poll {polls} read {}",
            fol.last_poll_bytes()
        );
        assert!(events.is_empty(), "the bootstrap is silent");
        match status {
            Poll::Restoring => {}
            Poll::Restored { head_and_tail, .. } => {
                assert!(head_and_tail);
                break;
            }
            other => panic!("{other:?}"),
        }
        assert!(polls < 200);
    }
    assert!(
        total <= log.len() as u64 + (64 << 10),
        "read {total} of {}",
        log.len()
    );
    assert_eq!(fol.state().context(), Context::Mission);
    assert_eq!(
        fol.state().mission.as_ref().unwrap().node.as_deref(),
        Some("SolNode309")
    );
    assert_eq!(fol.position(), log.len() as u64);
    // A backlog of new lines is read one budget per poll too.
    let backlog: String = (0..20_000)
        .map(|i| {
            format!(
                "{:.3} Sys [Info]: noise line {i}\r\n",
                t + 1.0 + f64::from(i) / 1000.0
            )
        })
        .collect();
    append(&path, &backlog);
    let mut caught_up = false;
    for _ in 0..50 {
        fol.poll();
        assert!(fol.last_poll_bytes() <= budget);
        if fol.position() == (log.len() + backlog.len()) as u64 {
            caught_up = true;
            break;
        }
    }
    assert!(caught_up);
}
