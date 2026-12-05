//! Logon autostart (Windows) and starting / stopping the windowless daemon.

use std::{io, path::PathBuf};

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "pvestatus";

/// The windowless server binary that sits next to this executable.
pub fn daemon_exe() -> io::Result<PathBuf> {
    let me = std::env::current_exe()?;
    let name = if cfg!(windows) { "pvestatusd.exe" } else { "pvestatusd" };
    let p = me.with_file_name(name);
    if !p.exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("{} not found next to pvestatus", p.display())));
    }
    Ok(p)
}

fn reg(args: &[&str]) -> io::Result<()> {
    let out = std::process::Command::new("reg").args(args).output()?;
    if !out.status.success() {
        return Err(io::Error::other(format!(
            "reg {}: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

fn command_line(args: &[String]) -> io::Result<String> {
    let mut cmd = format!("\"{}\"", daemon_exe()?.display());
    for a in args {
        cmd.push(' ');
        if a.contains(' ') {
            cmd.push_str(&format!("\"{a}\""));
        } else {
            cmd.push_str(a);
        }
    }
    Ok(cmd)
}

pub fn install_autostart(serve_args: &[String]) -> io::Result<()> {
    if !cfg!(windows) {
        return Err(io::Error::other("autostart is only implemented for Windows"));
    }
    let cmd = command_line(serve_args)?;
    reg(&["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &cmd, "/f"])?;
    println!("pvestatus will start at logon: {cmd}");
    Ok(())
}

pub fn uninstall_autostart() -> io::Result<()> {
    reg(&["delete", RUN_KEY, "/v", RUN_VALUE, "/f"])?;
    println!("Removed pvestatus from logon autostart");
    Ok(())
}

pub fn start_daemon(serve_args: &[String]) -> io::Result<()> {
    let exe = daemon_exe()?;
    std::process::Command::new(&exe).args(serve_args).spawn()?;
    println!("Started {}", exe.display());
    Ok(())
}

/// Kills every running windowless daemon. There is deliberately no shutdown URL: the server
/// answers any origin, so one could be hit by any web page.
pub fn stop_daemon() -> io::Result<()> {
    let (prog, args, not_found): (&str, &[&str], i32) = if cfg!(windows) {
        ("taskkill", &["/F", "/IM", "pvestatusd.exe"], 128)
    } else {
        ("pkill", &["-x", "pvestatusd"], 1)
    };
    let out = std::process::Command::new(prog).args(args).output()?;
    match out.status.code() {
        Some(0) => println!("Stopped pvestatusd"),
        Some(c) if c == not_found => println!("pvestatusd is not running"),
        _ => return Err(io::Error::other(format!("{prog}: {}", String::from_utf8_lossy(&out.stderr).trim()))),
    }
    Ok(())
}
