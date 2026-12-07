#![cfg(target_os = "linux")]
#![forbid(unsafe_code)]

mod ipc;
mod model;
mod render;
mod wayland;

#[cfg(test)]
mod tests;

use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use smithay_client_toolkit::reexports::calloop::channel;

use crate::{ipc::Compositor, model::Frame};

enum Update {
    Frame(Option<Arc<Frame>>),
    Stop,
}

/// An in-process Wayland drawer. Dropping the handle unmaps the drawer and ends its worker.
pub struct Drawer {
    updates: channel::Sender<Update>,
    display: JoinHandle<()>,
}

impl Drawer {
    /// Does nothing on unsupported desktops unless explicitly run in preview mode.
    pub fn start(feed: PathBuf, always: bool) -> std::io::Result<Option<Self>> {
        let compositor = Compositor::detect();
        if compositor.is_none() && !always {
            return Ok(None);
        }
        let (updates, receiver) = channel::channel();
        let frames = updates.clone();
        let display = thread::Builder::new()
            .name("overlay-drawer".into())
            .spawn(move || {
                let (stop_polling, stopping) = mpsc::channel::<()>();
                let result = (|| {
                    thread::Builder::new()
                        .name("overlay-drawer-feed".into())
                        .spawn(move || {
                            let mut last = None;
                            loop {
                                let frame = model::poll(&feed, always, unix_now(), || {
                                    compositor.as_ref()?.focused_output()
                                })
                                .map(Arc::new);
                                if frame != last {
                                    if frames.send(Update::Frame(frame.clone())).is_err() {
                                        break;
                                    }
                                    last = frame;
                                }
                                if stopping.recv_timeout(Duration::from_millis(500))
                                    != Err(mpsc::RecvTimeoutError::Timeout)
                                {
                                    break;
                                }
                            }
                        })?;
                    wayland::run(receiver)
                })();
                drop(stop_polling);
                if let Err(error) = result {
                    log::warn!("planner overlay drawer stopped: {error}");
                }
            })?;
        Ok(Some(Self { updates, display }))
    }

    pub fn is_finished(&self) -> bool {
        self.display.is_finished()
    }
}

impl Drop for Drawer {
    fn drop(&mut self) {
        let _ = self.updates.send(Update::Stop);
    }
}

fn unix_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}
