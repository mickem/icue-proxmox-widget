//! One polling loop per connection. Each loop keeps its connection's last answers in the
//! shared state, and every change rebuilds the snapshot, wakes the widget's stream and
//! rewrites the status file.

use crate::client::Client;
use crate::config::{Config, Kind};
use crate::model::{ConnStatus, Snapshot};
use crate::snapshot::{self, ConnState};
use crate::{now_ms, pbs, pdm, pve};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::watch;

pub struct Hub {
    conns: Mutex<Vec<ConnState>>,
    cfg: Config,
    snapshot: Mutex<Arc<String>>,
    /// Bumped on every new snapshot; stream clients re-send it.
    pub changes: watch::Sender<u64>,
    status_file: Option<PathBuf>,
}

impl Hub {
    pub fn new(cfg: Config) -> Arc<Hub> {
        let conns = cfg
            .active()
            .map(|c| {
                let host = c.endpoints().ok().and_then(|e| e.first().map(|e| e.host.clone())).unwrap_or_default();
                ConnState::new(&c.name, c.kind, &host)
            })
            .collect();
        let (tx, _) = watch::channel(0);
        let hub = Arc::new(Hub {
            conns: Mutex::new(conns),
            status_file: cfg.status_file(),
            cfg,
            snapshot: Mutex::new(Arc::new(String::new())),
            changes: tx,
        });
        hub.rebuild();
        hub
    }

    /// A hub that never polls: made-up figures for `serve --demo`.
    pub fn demo() -> Arc<Hub> {
        let cfg = Config { settings: Default::default(), connections: Vec::new() };
        let (tx, _) = watch::channel(0);
        let hub = Arc::new(Hub {
            conns: Mutex::new(Vec::new()),
            status_file: None,
            cfg,
            snapshot: Mutex::new(Arc::new(String::new())),
            changes: tx,
        });
        let json = serde_json::to_string(&crate::demo::snapshot(now_ms())).unwrap_or_default();
        *hub.snapshot.lock().unwrap() = Arc::new(json);
        hub
    }

    pub fn snapshot_json(&self) -> Arc<String> {
        self.snapshot.lock().unwrap().clone()
    }

    pub fn build(&self) -> Snapshot {
        let conns = self.conns.lock().unwrap();
        snapshot::build(&conns, &self.cfg.settings.attention, self.cfg.settings.interval, now_ms())
    }

    fn rebuild(&self) {
        let json = serde_json::to_string(&self.build()).unwrap_or_else(|_| "{}".into());
        *self.snapshot.lock().unwrap() = Arc::new(json.clone());
        self.changes.send_modify(|v| *v = v.wrapping_add(1));
        if let Some(path) = &self.status_file
            && let Err(e) = write_atomic(path, json.as_bytes())
        {
            eprintln!("cannot write {}: {e}", path.display());
        }
    }

    fn update(&self, name: &str, f: impl FnOnce(&mut ConnState)) {
        {
            let mut conns = self.conns.lock().unwrap();
            if let Some(c) = conns.iter_mut().find(|c| c.name == name) {
                f(c);
            }
        }
        self.rebuild();
    }

    /// Starts one loop per active connection.
    pub fn spawn_pollers(self: &Arc<Self>) {
        let skip_pbs = self.cfg.active().any(|c| c.kind == Kind::Pbs);
        for conn in self.cfg.active().cloned() {
            let hub = self.clone();
            tokio::spawn(async move { hub.poll_loop(conn, skip_pbs).await });
        }
    }

    async fn poll_loop(self: Arc<Self>, conn: crate::config::Connection, skip_pbs: bool) {
        let settings = &self.cfg.settings;
        let name = conn.name.clone();
        let client = match Client::new(&conn, Duration::from_secs(settings.timeout)) {
            Ok(c) => c,
            Err(e) => {
                self.update(&name, |c| {
                    c.status = ConnStatus::Error;
                    c.error = Some(e);
                    c.last_try_ms = Some(now_ms());
                });
                return;
            }
        };
        let interval = Duration::from_secs(settings.interval);
        let slow_every = Duration::from_secs(settings.slow_interval.max(settings.interval));
        let mut last_slow: Option<tokio::time::Instant> = None;
        let mut tick = tokio::time::interval(interval);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let slow_due = last_slow.is_none_or(|t| t.elapsed() >= slow_every);
            let ok = match conn.kind {
                Kind::Pve => self.poll_pve(&client, &name, slow_due, skip_pbs).await,
                Kind::Pbs => self.poll_pbs(&client, &name, slow_due).await,
                Kind::Pdm => self.poll_pdm(&client, &name).await,
            };
            if ok && slow_due {
                last_slow = Some(tokio::time::Instant::now());
            }
        }
    }

    fn fail(&self, name: &str, host: String, e: impl ToString) -> bool {
        self.update(name, |c| {
            c.status = ConnStatus::Error;
            c.error = Some(e.to_string());
            c.last_try_ms = Some(now_ms());
            if !host.is_empty() {
                c.host = host;
            }
        });
        false
    }

    fn ok(c: &mut ConnState, host: String) {
        let now = now_ms();
        c.status = ConnStatus::Ok;
        c.error = None;
        c.last_ok_ms = Some(now);
        c.last_try_ms = Some(now);
        c.host = host;
    }

    async fn poll_pve(&self, client: &Client, name: &str, slow_due: bool, skip_pbs: bool) -> bool {
        let live = match pve::poll_live(client, name).await {
            Ok(l) => l,
            Err(e) => return self.fail(name, client.host(), e),
        };
        self.update(name, |c| {
            Self::ok(c, client.host());
            c.pve = Some(live.clone());
        });
        if slow_due {
            let slow = pve::poll_slow(client, name, &live, skip_pbs).await;
            self.update(name, |c| c.pve_slow = Some(slow));
        }
        true
    }

    async fn poll_pbs(&self, client: &Client, name: &str, slow_due: bool) -> bool {
        let live = match pbs::poll_live(client, name).await {
            Ok(l) => l,
            Err(e) => return self.fail(name, client.host(), e),
        };
        self.update(name, |c| {
            Self::ok(c, client.host());
            c.pbs = Some(live.clone());
        });
        if slow_due {
            let slow = pbs::poll_slow(client, name, &live).await;
            self.update(name, |c| c.pbs_slow = Some(slow));
        }
        true
    }

    async fn poll_pdm(&self, client: &Client, name: &str) -> bool {
        match pdm::poll_live(client, name).await {
            Ok(l) => {
                self.update(name, |c| {
                    Self::ok(c, client.host());
                    c.pdm = Some(l);
                });
                true
            }
            Err(e) => self.fail(name, client.host(), e),
        }
    }
}

/// Write to a temporary file and rename it over the target, so a reader never sees half a file.
fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// Polls every connection once and returns the snapshot: for `pvestatus check`.
pub async fn poll_once(cfg: Config) -> Snapshot {
    let hub = Hub::new(cfg.clone());
    let skip_pbs = cfg.active().any(|c| c.kind == Kind::Pbs);
    let jobs = cfg.active().cloned().map(|conn| {
        let hub = hub.clone();
        async move {
            let name = conn.name.clone();
            match Client::new(&conn, Duration::from_secs(cfg.settings.timeout)) {
                Err(e) => {
                    hub.fail(&name, String::new(), e);
                }
                Ok(client) => {
                    match conn.kind {
                        Kind::Pve => hub.poll_pve(&client, &name, true, skip_pbs).await,
                        Kind::Pbs => hub.poll_pbs(&client, &name, true).await,
                        Kind::Pdm => hub.poll_pdm(&client, &name).await,
                    };
                }
            }
        }
    });
    futures_util::future::join_all(jobs).await;
    hub.build()
}
