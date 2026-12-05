//! The snapshot the widget reads: every figure, flattened into lists that each carry the name
//! of the connection they came from. Names, host names and figures only: no token, no secret.

use serde::Serialize;
use serde_json::Value;

use crate::config::Kind;

#[derive(Debug, Clone, Serialize, Default)]
pub struct Snapshot {
    pub version: &'static str,
    pub now_ms: u64,
    pub interval_s: u64,
    pub connections: Vec<ConnInfo>,
    pub nodes: Vec<Node>,
    pub guests: Vec<Guest>,
    pub storage: Vec<Storage>,
    pub backups: Vec<BackupGroup>,
    /// Guests (not templates) with no backup in any backup group seen.
    pub unprotected: Vec<GuestRef>,
    pub tasks: Vec<Task>,
    pub remotes: Vec<Remote>,
    pub attention: Vec<Attention>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ConnStatus {
    /// Not polled yet.
    #[default]
    Pending,
    Ok,
    /// The last poll failed; the figures are those of the last good poll (see last_ok_ms).
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnInfo {
    pub name: String,
    pub kind: Kind,
    pub host: String,
    pub status: ConnStatus,
    pub error: Option<String>,
    pub last_ok_ms: Option<u64>,
    pub last_try_ms: Option<u64>,
    pub version: Option<String>,
    /// Cluster name (PVE), when clustered.
    pub cluster: Option<String>,
    /// False only for a PVE cluster without quorum.
    pub quorate: bool,
    pub nodes_up: u32,
    pub nodes_total: u32,
    pub guests_running: u32,
    pub guests_total: u32,
    /// Aggregate CPU use, 0..1, over the nodes that are up.
    pub cpu: Option<f64>,
    pub mem_used: Option<u64>,
    pub mem_total: Option<u64>,
    /// Problems with one part of the poll that did not fail the connection (e.g. a 403 on
    /// backup lists): shown as a hint, not an outage.
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Node {
    pub conn: String,
    pub name: String,
    pub online: bool,
    pub cpu: Option<f64>,
    pub maxcpu: Option<u32>,
    pub mem: Option<u64>,
    pub maxmem: Option<u64>,
    pub disk: Option<u64>,
    pub maxdisk: Option<u64>,
    pub uptime: Option<u64>,
    pub load: Option<[f64; 3]>,
    pub version: Option<String>,
    pub cpu_model: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Guest {
    pub conn: String,
    pub vmid: u64,
    pub name: String,
    /// "qemu" or "lxc"
    #[serde(rename = "type")]
    pub kind: String,
    pub node: String,
    /// running, stopped, paused, unknown...
    pub status: String,
    pub cpu: Option<f64>,
    pub maxcpu: Option<f64>,
    pub mem: Option<u64>,
    pub maxmem: Option<u64>,
    pub uptime: Option<u64>,
    pub tags: Vec<String>,
    pub hastate: Option<String>,
    pub lock: Option<String>,
    pub pool: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct GuestRef {
    pub conn: String,
    pub vmid: u64,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct JobState {
    /// "ok", "error", "warning" or "running"
    pub state: String,
    pub last_ms: Option<u64>,
    pub message: Option<String>,
    pub next_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Storage {
    pub conn: String,
    /// "pve" storage or "pbs" datastore
    pub source: Kind,
    pub name: String,
    /// The node for node-local storage; None when shared (or a PBS datastore).
    pub node: Option<String>,
    /// dir, lvmthin, zfspool, rbd, nfs, pbs ... ; "datastore" for PBS.
    #[serde(rename = "type")]
    pub plugin: String,
    pub content: Vec<String>,
    pub shared: bool,
    /// available, unknown, error...
    pub status: String,
    pub used: Option<u64>,
    pub total: Option<u64>,
    /// When it is expected to be full, from its recent growth.
    pub full_at_ms: Option<u64>,
    pub gc: Option<JobState>,
    pub verify: Option<JobState>,
    pub error: Option<String>,
}

impl Storage {
    pub fn used_pct(&self) -> Option<f64> {
        match (self.used, self.total) {
            (Some(u), Some(t)) if t > 0 => Some(u as f64 * 100.0 / t as f64),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BackupGroup {
    pub conn: String,
    /// The PVE storage or PBS datastore holding it.
    pub store: String,
    /// "vm", "ct" or "host"
    #[serde(rename = "type")]
    pub kind: String,
    /// The guest's VMID (as text: PBS host groups have names).
    pub id: String,
    /// The guest name, when known (PBS group comment or the matching guest).
    pub name: Option<String>,
    pub last_ms: Option<u64>,
    pub count: u32,
    pub size: Option<u64>,
    /// The newest snapshot's verification state, when reported.
    pub verified: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Task {
    pub conn: String,
    pub node: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    pub user: String,
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    /// None while running; "OK", "WARNINGS: n" or the error text when done.
    pub status: Option<String>,
    /// "running", "ok", "warning" or "error"
    pub state: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Remote {
    pub conn: String,
    pub name: String,
    /// "pve" or "pbs", when known.
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub reachable: bool,
    pub error: Option<String>,
    pub nodes_up: u32,
    pub nodes_total: u32,
    pub guests_running: u32,
    pub guests_total: u32,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Critical,
    Warning,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Attention {
    pub severity: Severity,
    pub conn: String,
    /// The widget page that shows the detail: overview, nodes, guests, storage, backups, remotes.
    pub page: &'static str,
    pub text: String,
}

// ---- lenient JSON accessors: Proxmox sends flags as 0/1 or bools, numbers as ints, floats
// or (now and then) strings. A missing or mistyped field reads as None. ----

pub fn f64_of(v: &Value, key: &str) -> Option<f64> {
    match v.get(key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

pub fn u64_of(v: &Value, key: &str) -> Option<u64> {
    f64_of(v, key).filter(|x| x.is_finite() && *x >= 0.0).map(|x| x as u64)
}

pub fn str_of(v: &Value, key: &str) -> Option<String> {
    match v.get(key)? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub fn flag_of(v: &Value, key: &str) -> bool {
    match v.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0),
        Some(Value::String(s)) => s == "1" || s.eq_ignore_ascii_case("true"),
        _ => false,
    }
}

pub fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

/// "OK" / "WARNINGS: 2" / an error text / None (running) -> ok / warning / error / running.
pub fn task_state(status: Option<&str>) -> &'static str {
    match status {
        None => "running",
        Some("OK") => "ok",
        Some(s) if s.starts_with("WARNINGS") => "warning",
        Some(s) if s.eq_ignore_ascii_case("ok") => "ok",
        Some(_) => "error",
    }
}
