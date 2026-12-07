use std::{
    env,
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Deserialize;

const GAME: &str = "steam_app_230410";
const TIMEOUT: Duration = Duration::from_millis(500);
const MAX_REPLY: usize = 8 * 1024 * 1024;

pub(crate) enum Compositor {
    Hyprland(PathBuf),
    Sway(PathBuf),
}

impl Compositor {
    pub fn detect() -> Option<Self> {
        env::var_os("WAYLAND_DISPLAY").filter(|s| !s.is_empty())?;
        if let Some(path) = env::var_os("SWAYSOCK").filter(|s| !s.is_empty()) {
            return Some(Self::Sway(path.into()));
        }
        let runtime = env::var_os("XDG_RUNTIME_DIR")?;
        let instance = env::var_os("HYPRLAND_INSTANCE_SIGNATURE").filter(|s| !s.is_empty())?;
        Some(Self::Hyprland(
            Path::new(&runtime)
                .join("hypr")
                .join(instance)
                .join(".socket.sock"),
        ))
    }

    pub fn focused_output(&self) -> Option<String> {
        match self {
            Self::Hyprland(path) => {
                let active = hypr_request(path, b"j/activewindow").ok()?;
                hypr_output(&active, || hypr_request(path, b"j/monitors").ok())
            }
            Self::Sway(path) => sway_output(&sway_tree(path).ok()?),
        }
    }
}

fn connect(path: &Path) -> io::Result<UnixStream> {
    let socket = UnixStream::connect(path)?;
    socket.set_read_timeout(Some(TIMEOUT))?;
    socket.set_write_timeout(Some(TIMEOUT))?;
    Ok(socket)
}

fn hypr_request(path: &Path, request: &[u8]) -> io::Result<Vec<u8>> {
    let mut socket = connect(path)?;
    socket.write_all(request)?;
    let mut reply = Vec::new();
    socket.take(MAX_REPLY as u64).read_to_end(&mut reply)?;
    Ok(reply)
}

pub(crate) fn hypr_output(
    active: &[u8],
    monitors: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<String> {
    #[derive(Deserialize)]
    struct Window {
        class: String,
        monitor: i64,
    }
    #[derive(Deserialize)]
    struct Monitor {
        id: i64,
        name: String,
    }
    let window: Window = serde_json::from_slice(active).ok()?;
    if window.class != GAME {
        return None;
    }
    let monitors: Vec<Monitor> = serde_json::from_slice(&monitors()?).ok()?;
    monitors
        .into_iter()
        .find(|m| m.id == window.monitor)
        .map(|m| m.name)
}

fn sway_tree(path: &Path) -> io::Result<Vec<u8>> {
    const MAGIC: &[u8; 6] = b"i3-ipc";
    const GET_TREE: u32 = 4;
    let mut socket = connect(path)?;
    let mut header = [0; 14];
    header[..6].copy_from_slice(MAGIC);
    header[10..].copy_from_slice(&GET_TREE.to_le_bytes());
    socket.write_all(&header)?;
    socket.read_exact(&mut header)?;
    let len = u32::from_le_bytes(header[6..10].try_into().unwrap()) as usize;
    if &header[..6] != MAGIC || header[10..] != GET_TREE.to_le_bytes() || len > MAX_REPLY {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid Sway get_tree header",
        ));
    }
    let mut reply = vec![0; len];
    socket.read_exact(&mut reply)?;
    Ok(reply)
}

pub(crate) fn sway_output(reply: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct WindowProperties {
        class: Option<String>,
    }

    #[derive(Deserialize)]
    struct Node {
        #[serde(rename = "type", default)]
        kind: String,
        name: Option<String>,
        #[serde(default)]
        focused: bool,
        app_id: Option<String>,
        window_properties: Option<WindowProperties>,
        #[serde(default)]
        nodes: Vec<Node>,
        #[serde(default)]
        floating_nodes: Vec<Node>,
    }

    impl Node {
        fn focused_output<'a>(&'a self, output: Option<&'a str>) -> Option<&'a str> {
            let output = if self.kind == "output" {
                self.name.as_deref()
            } else {
                output
            };
            let class = self
                .window_properties
                .as_ref()
                .and_then(|props| props.class.as_deref());
            if self.focused && (self.app_id.as_deref() == Some(GAME) || class == Some(GAME)) {
                return output;
            }
            self.nodes
                .iter()
                .chain(&self.floating_nodes)
                .find_map(|n| n.focused_output(output))
        }
    }

    let root: Node = serde_json::from_slice(reply).ok()?;
    root.focused_output(None).map(str::to_owned)
}
