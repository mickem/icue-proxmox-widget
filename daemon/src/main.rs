use clap::{Parser, Subcommand};
use pvestatus::{DEFAULT_PORT, ServeArgs, config, install, model::Snapshot, poller, run_server, snapshot::fmt_age};
use std::{
    io::{Read, Write},
    net::TcpStream,
    path::PathBuf,
    process::ExitCode,
    time::Duration,
};

/// Shows your Proxmox homelab on a Corsair Xeneon Edge.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Write a configuration template (if there is none) and print its path.
    Init {
        #[arg(long)]
        config: Option<PathBuf>,
    },
    /// Poll every connection once and print what was found (no daemon needed).
    Check {
        #[arg(long)]
        config: Option<PathBuf>,
        /// Print the snapshot as JSON instead.
        #[arg(long)]
        json: bool,
    },
    /// Run the daemon in this console (Ctrl+C to stop).
    Serve(ServeArgs),
    /// Start the windowless daemon (pvestatusd) in the background.
    Start(ServeArgs),
    /// Stop the background daemon.
    Stop,
    /// Print what the running daemon currently shows.
    Status {
        #[arg(long, default_value_t = DEFAULT_PORT)]
        port: u16,
    },
    /// Start the daemon automatically at logon (Windows).
    Autostart {
        #[command(subcommand)]
        action: AutostartCmd,
    },
    /// Autostart + start, in one go (run `init` and fill in the configuration first).
    Setup(ServeArgs),
    /// Remove autostart and stop the daemon. The configuration is kept.
    Teardown,
}

#[derive(Subcommand)]
enum AutostartCmd {
    Install(ServeArgs),
    Uninstall,
}

fn init(path: Option<PathBuf>) -> std::io::Result<()> {
    let path = match path {
        Some(p) => p,
        None => config::default_config_path()?,
    };
    if path.exists() {
        println!("{} already exists; edit it, then run `pvestatus check`", path.display());
    } else {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(&path, config::TEMPLATE)?;
        println!("Wrote {}\nAdd your servers and API tokens to it, then run `pvestatus check`.", path.display());
    }
    Ok(())
}

fn pct(x: Option<f64>) -> String {
    x.map(|v| format!("{:.0}%", v * 100.0)).unwrap_or_else(|| "-".into())
}

fn print_snapshot(s: &Snapshot) {
    for c in &s.connections {
        let what = match &c.cluster {
            Some(n) => format!(" cluster {n}"),
            None => String::new(),
        };
        println!(
            "{} ({}{what}) {} {:?}{}",
            c.name,
            c.kind.label(),
            c.host,
            c.status,
            c.version.as_ref().map(|v| format!(" v{v}")).unwrap_or_default()
        );
        if let Some(e) = &c.error {
            println!("  error: {e}");
        }
        if c.nodes_total > 0 || c.guests_total > 0 {
            let mem = match (c.mem_used, c.mem_total) {
                (Some(u), Some(t)) if t > 0 => format!("{:.0}%", u as f64 * 100.0 / t as f64),
                _ => "-".into(),
            };
            println!(
                "  nodes {}/{} up, guests {}/{} running, cpu {}, ram {mem}",
                c.nodes_up, c.nodes_total, c.guests_running, c.guests_total, pct(c.cpu)
            );
        }
        for w in &c.warnings {
            println!("  note: {w}");
        }
    }
    println!(
        "{} nodes, {} guests, {} storage, {} backup groups ({} guests without), {} tasks, {} remotes",
        s.nodes.len(),
        s.guests.len(),
        s.storage.len(),
        s.backups.len(),
        s.unprotected.len(),
        s.tasks.len(),
        s.remotes.len()
    );
    if s.attention.is_empty() {
        println!("All good");
    } else {
        println!("Attention:");
        for a in &s.attention {
            println!("  {:<8} {}", format!("{:?}", a.severity), a.text);
        }
    }
}

fn check(path: Option<PathBuf>, json: bool) -> std::io::Result<()> {
    let path = match path {
        Some(p) => p,
        None => config::default_config_path()?,
    };
    let mut cfg = config::Config::load(&path).map_err(std::io::Error::other)?;
    // A one-off check must not overwrite what a running daemon publishes.
    cfg.settings.status_file = Some(String::new());
    let s = tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(poller::poll_once(cfg));
    if json {
        println!("{}", serde_json::to_string_pretty(&s).unwrap_or_default());
    } else {
        print_snapshot(&s);
    }
    Ok(())
}

fn status(port: u16) -> std::io::Result<()> {
    let addr = format!("127.0.0.1:{port}");
    let mut sock = TcpStream::connect_timeout(&addr.parse().unwrap(), Duration::from_secs(2))
        .map_err(|e| std::io::Error::new(e.kind(), format!("daemon not reachable on {addr}: {e}")))?;
    sock.set_read_timeout(Some(Duration::from_secs(5)))?;
    write!(sock, "GET /status HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")?;
    let mut resp = String::new();
    sock.read_to_string(&mut resp)?;
    let body = resp.split_once("\r\n\r\n").map(|x| x.1).unwrap_or("");
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|e| std::io::Error::other(format!("bad response: {e}")))?;
    let now = v["now_ms"].as_u64().unwrap_or(0);
    println!("pvestatus {} on {addr}", v["version"].as_str().unwrap_or("?"));
    for c in v["connections"].as_array().into_iter().flatten() {
        let age = c["last_ok_ms"].as_u64().map(|t| format!("{} ago", fmt_age(now.saturating_sub(t)))).unwrap_or("never".into());
        println!(
            "  {:<16} {:<6} {:<8} last answer {age}  {}",
            c["name"].as_str().unwrap_or(""),
            c["kind"].as_str().unwrap_or(""),
            c["status"].as_str().unwrap_or(""),
            c["error"].as_str().unwrap_or("")
        );
    }
    for a in v["attention"].as_array().into_iter().flatten() {
        println!("  ! {:<8} {}", a["severity"].as_str().unwrap_or(""), a["text"].as_str().unwrap_or(""));
    }
    Ok(())
}

fn run(cli: Cli) -> std::io::Result<()> {
    match cli.cmd {
        Cmd::Init { config } => init(config),
        Cmd::Check { config, json } => check(config, json),
        Cmd::Serve(a) => run_server(&a),
        Cmd::Start(a) => install::start_daemon(&a.to_args()?),
        Cmd::Stop => install::stop_daemon(),
        Cmd::Status { port } => status(port),
        Cmd::Autostart { action: AutostartCmd::Install(a) } => install::install_autostart(&a.to_args()?),
        Cmd::Autostart { action: AutostartCmd::Uninstall } => install::uninstall_autostart(),
        Cmd::Setup(a) => {
            let path = a.config_path()?;
            // Fail now, in a console, rather than later in the windowless daemon.
            let cfg = config::Config::load(&path).map_err(|e| {
                std::io::Error::other(format!("{e}\nRun `pvestatus init` and fill in your servers first."))
            })?;
            if cfg.active().next().is_none() {
                return Err(std::io::Error::other(format!("{}: no connection configured", path.display())));
            }
            install::install_autostart(&a.to_args()?)?;
            install::start_daemon(&a.to_args()?)
        }
        Cmd::Teardown => {
            if let Err(e) = install::uninstall_autostart() {
                eprintln!("autostart: {e}");
            }
            install::stop_daemon()
        }
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
