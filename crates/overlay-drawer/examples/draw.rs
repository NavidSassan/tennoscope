#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    use std::{env, io, path::PathBuf, thread, time::Duration};

    let mut args = env::args_os().skip(1);
    let mut feed = None;
    let mut always = false;
    let usage = || io::Error::other("usage: draw --feed PATH [--always]");
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--feed") => feed = Some(PathBuf::from(args.next().ok_or_else(usage)?)),
            Some("--always") => always = true,
            _ => return Err(usage()),
        }
    }
    if let Some(drawer) = overlay_drawer::Drawer::start(feed.ok_or_else(usage)?, always)? {
        while !drawer.is_finished() {
            thread::park_timeout(Duration::from_secs(1));
        }
        return Err(io::Error::other(
            "overlay drawer lost its Wayland display or could not start",
        ));
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("the planner overlay drawer needs Linux and Wayland");
}
