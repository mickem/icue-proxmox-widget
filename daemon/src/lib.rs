//! pvestatus: polls Proxmox VE, Backup Server and Datacenter Manager with read-only API tokens
//! and serves one snapshot of the figures to the Xeneon Edge widget on loopback.

pub mod client;
pub mod config;
pub mod install;
pub mod model;
pub mod pbs;
pub mod pdm;
pub mod poller;
pub mod pve;
pub mod server;
pub mod snapshot;

pub mod demo;
pub mod fixtures;

use clap::Args;
use std::{net::SocketAddr, path::PathBuf};

pub use config::DEFAULT_PORT;

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Args)]
pub struct ServeArgs {
    /// TCP port to listen on. The widget manifest allows 47610 only; change both together.
    #[arg(long, default_value_t = DEFAULT_PORT)]
    pub port: u16,

    /// Address to bind. Repeat to listen on several.
    #[arg(long = "bind", default_value = "127.0.0.1")]
    pub binds: Vec<std::net::IpAddr>,

    /// Configuration file. Default: %APPDATA%\pvestatus\config.toml
    #[arg(long)]
    pub config: Option<PathBuf>,

    /// Serve made-up figures instead of polling (for trying the widget without a server).
    #[arg(long)]
    pub demo: bool,
}

impl ServeArgs {
    pub fn config_path(&self) -> std::io::Result<PathBuf> {
        match &self.config {
            Some(p) => Ok(p.clone()),
            None => config::default_config_path(),
        }
    }

    /// Re-creates the command line, for autostart / background start.
    pub fn to_args(&self) -> std::io::Result<Vec<String>> {
        let mut a = vec!["--port".into(), self.port.to_string()];
        for b in &self.binds {
            a.push("--bind".into());
            a.push(b.to_string());
        }
        if self.demo {
            a.push("--demo".into());
        } else {
            a.push("--config".into());
            a.push(self.config_path()?.display().to_string());
        }
        Ok(a)
    }
}

pub fn run_server(args: &ServeArgs) -> std::io::Result<()> {
    let binds: Vec<SocketAddr> = args.binds.iter().map(|ip| SocketAddr::new(*ip, args.port)).collect();
    if args.demo {
        return tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?
            .block_on(async move { server::serve(poller::Hub::demo(), &binds).await });
    }
    let path = args.config_path()?;
    let cfg = config::Config::load(&path).map_err(std::io::Error::other)?;
    if cfg.active().next().is_none() {
        eprintln!("{}: no connection configured; the widget will say so", path.display());
    }
    tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(async move {
        let hub = poller::Hub::new(cfg);
        server::serve(hub, &binds).await
    })
}
