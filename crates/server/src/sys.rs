//! What differs between Linux and Windows: processes, folders, the browser.
use std::{path::{Path, PathBuf}, process::{Command, Stdio}};

/// The Python of a virtual environment.
pub fn python_of(env: &Path) -> PathBuf { env.join(if cfg!(windows) { "Scripts/python.exe" } else { "bin/python" }) }

/// Full path without the `\\?\` prefix of Windows, which many programs do not take.
pub fn full(p: &Path) -> std::io::Result<PathBuf> {
    let c = p.canonicalize()?;
    let t = c.to_string_lossy();
    Ok(match t.strip_prefix(r"\\?\UNC\") { Some(r) => format!(r"\\{r}").into(), None => match t.strip_prefix(r"\\?\") { Some(r) => r.into(), None => c.clone() } })
}

pub fn home() -> PathBuf { std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map_or_else(|| "/".into(), PathBuf::from) }

/// Where an installed copy keeps the environments: inside its own folder when the
/// user may write there (Windows), else in the home folder (`/opt` on Linux).
pub fn data_dir(root: &Path) -> PathBuf {
    let own = root.join("models");
    if own.is_dir() || (cfg!(windows) && writable(root)) { return own; }
    if cfg!(windows) { std::env::var_os("LOCALAPPDATA").map_or_else(|| home().join("AppData/Local"), PathBuf::from).join("uMLIP-Interactive-data") }
    else { std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".local/share")).join("umlip-interactive") }
}

pub fn open_browser(url: &str) {
    #[cfg(windows)]
    {
        // a window of its own when Edge or Chrome is there, else the default browser
        for (var, exe) in [("ProgramFiles(x86)", "Microsoft/Edge/Application/msedge.exe"), ("ProgramFiles", "Microsoft/Edge/Application/msedge.exe"), ("ProgramFiles", "Google/Chrome/Application/chrome.exe")] {
            let Some(p) = std::env::var_os(var).map(|v| PathBuf::from(v).join(exe)).filter(|p| p.exists()) else { continue };
            if Command::new(p).arg(format!("--app={url}")).spawn().is_ok() { return; }
        }
        let _ = quiet(Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(url)).spawn();
    }
    #[cfg(unix)]
    for cmd in ["wslview", "xdg-open", "open"] {
        if Command::new(cmd).arg(url).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok() { return; }
    }
}

#[cfg(unix)]
mod os {
    use super::*;
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    /// Start time of a running process, so a recycled number is never mistaken for it.
    pub fn birth(pid: u32) -> Option<u64> {
        let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let f: Vec<&str> = s.rsplit_once(") ")?.1.split(' ').collect();
        if f[0] == "Z" { return None; }
        f.get(19)?.parse().ok()
    }
    /// No console window of its own.
    pub fn quiet(c: &mut Command) -> &mut Command { c }
    /// In a group of its own, so that it and what it starts can be ended together.
    pub fn detached(c: &mut Command) -> &mut Command { c.process_group(0) }
    pub fn end(pid: u32, hard: bool) { unsafe { libc::killpg(pid as i32, if hard { libc::SIGKILL } else { libc::SIGTERM }); } }
    pub fn code(s: std::process::ExitStatus) -> Option<i32> { s.code().or(s.signal().map(|x| 128 + x)) }
    pub fn writable(d: &Path) -> bool {
        use std::os::unix::ffi::OsStrExt;
        std::ffi::CString::new(d.as_os_str().as_bytes()).is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::W_OK) } == 0)
    }
}

#[cfg(windows)]
mod os {
    use super::*;
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::{Foundation::{CloseHandle, FILETIME}, System::Threading::{GetExitCodeProcess, GetProcessTimes, OpenProcess, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, PROCESS_QUERY_LIMITED_INFORMATION}};
    const STILL_ACTIVE: u32 = 259;
    pub fn birth(pid: u32) -> Option<u64> {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() { return None; }
            let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
            let (mut made, mut a, mut b, mut c, mut code) = (z, z, z, z, 0u32);
            let ok = GetExitCodeProcess(h, &mut code) != 0 && code == STILL_ACTIVE && GetProcessTimes(h, &mut made, &mut a, &mut b, &mut c) != 0;
            CloseHandle(h);
            ok.then_some((made.dwHighDateTime as u64) << 32 | made.dwLowDateTime as u64)
        }
    }
    pub fn quiet(c: &mut Command) -> &mut Command { c.creation_flags(CREATE_NO_WINDOW) }
    pub fn detached(c: &mut Command) -> &mut Command { c.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP) }
    /// Windows programs without a window cannot be asked to end, only ended.
    pub fn end(pid: u32, _hard: bool) { let _ = quiet(Command::new("taskkill").args(["/T", "/F", "/PID", &pid.to_string()])).stdout(Stdio::null()).stderr(Stdio::null()).status(); }
    pub fn code(s: std::process::ExitStatus) -> Option<i32> { s.code() }
    pub fn writable(d: &Path) -> bool {
        let p = d.join(format!(".umlip-{}", std::process::id()));
        let ok = std::fs::write(&p, "").is_ok();
        let _ = std::fs::remove_file(p);
        ok
    }
}
pub use os::*;
