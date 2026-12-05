//! Proxmox Backup Server.
//!
//!   live: GET /version, /nodes/localhost/status, /status/datastore-usage,
//!         /nodes/localhost/tasks
//!   slow: GET /admin/datastore/{store}/groups, /admin/gc, /admin/verify
//!
//! Garbage collection and verification state come from /admin/gc and /admin/verify where the
//! release has them, and otherwise from the newest matching task in the task list.

use crate::client::{ApiResult, Client};
use crate::config::Kind;
use crate::model::*;
use futures_util::future::join_all;
use serde_json::Value;

#[derive(Debug, Default, Clone)]
pub struct Live {
    pub version: Option<String>,
    pub node: Option<Node>,
    pub stores: Vec<Storage>,
    pub tasks: Vec<Task>,
    pub warnings: Vec<String>,
}

pub fn parse_node_status(conn: &str, name: &str, d: &Value) -> Node {
    let mem = d.get("memory");
    let root = d.get("root");
    let load = d.get("loadavg").and_then(Value::as_array).and_then(|a| {
        let v: Vec<f64> = a
            .iter()
            .filter_map(|x| x.as_f64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
            .collect();
        (v.len() == 3).then(|| [v[0], v[1], v[2]])
    });
    Node {
        conn: conn.to_string(),
        name: name.to_string(),
        online: true,
        cpu: f64_of(d, "cpu"),
        maxcpu: d.get("cpuinfo").and_then(|c| u64_of(c, "cpus")).map(|x| x as u32),
        mem: mem.and_then(|m| u64_of(m, "used")),
        maxmem: mem.and_then(|m| u64_of(m, "total")),
        disk: root.and_then(|m| u64_of(m, "used")),
        maxdisk: root.and_then(|m| u64_of(m, "total")),
        uptime: u64_of(d, "uptime"),
        load,
        version: None,
        cpu_model: d.get("cpuinfo").and_then(|c| str_of(c, "model")),
    }
}

/// /status/datastore-usage
pub fn parse_datastore_usage(conn: &str, d: &Value, now_ms: u64) -> Vec<Storage> {
    let mut out: Vec<Storage> = array(d)
        .iter()
        .filter_map(|s| {
            let name = str_of(s, "store")?;
            let error = str_of(s, "error");
            let total = u64_of(s, "total").filter(|t| *t > 0);
            // estimated-full-date is seconds since the epoch; 0 / -1 / past means "no estimate".
            let full_at_ms = f64_of(s, "estimated-full-date")
                .filter(|t| *t > 0.0)
                .map(|t| (t * 1000.0) as u64)
                .filter(|t| *t > now_ms);
            let gc = s.get("gc-status").and_then(|g| {
                // Newer releases embed the last GC run here.
                let state = str_of(g, "last-run-state")?;
                Some(JobState {
                    state: job_state(&state),
                    last_ms: u64_of(g, "last-run-endtime").map(|t| t * 1000),
                    message: (state != "ok").then_some(state),
                    next_ms: u64_of(g, "next-run").map(|t| t * 1000),
                })
            });
            Some(Storage {
                conn: conn.to_string(),
                source: Kind::Pbs,
                name,
                node: None,
                plugin: "datastore".into(),
                content: vec!["backup".into()],
                shared: false,
                status: if error.is_some() { "error".into() } else { "available".into() },
                used: u64_of(s, "used"),
                total,
                full_at_ms,
                gc,
                verify: None,
                error,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn job_state(s: &str) -> String {
    match s {
        "ok" | "OK" => "ok".into(),
        s if s.starts_with("WARNINGS") => "warning".into(),
        _ => "error".into(),
    }
}

/// /nodes/localhost/tasks: newest first.
pub fn parse_tasks(conn: &str, d: &Value) -> Vec<Task> {
    let mut out: Vec<Task> = array(d)
        .iter()
        .filter_map(|t| {
            let start = u64_of(t, "starttime")?;
            let end = u64_of(t, "endtime").filter(|e| *e > 0);
            let status = str_of(t, "status").or_else(|| end.map(|_| "unknown".into()));
            Some(Task {
                conn: conn.to_string(),
                node: str_of(t, "node").unwrap_or_default(),
                kind: str_of(t, "worker_type").unwrap_or_default(),
                id: str_of(t, "worker_id").unwrap_or_default(),
                user: str_of(t, "user").unwrap_or_default(),
                start_ms: start * 1000,
                end_ms: end.map(|e| e * 1000),
                state: task_state(status.as_deref()).into(),
                status,
            })
        })
        .collect();
    out.sort_by_key(|t| std::cmp::Reverse(t.start_ms));
    out.truncate(50);
    out
}

/// /admin/datastore/{store}/groups
pub fn parse_groups(conn: &str, store: &str, d: &Value) -> Vec<BackupGroup> {
    array(d)
        .iter()
        .filter_map(|g| {
            Some(BackupGroup {
                conn: conn.to_string(),
                store: store.to_string(),
                kind: str_of(g, "backup-type")?,
                id: str_of(g, "backup-id")?,
                name: str_of(g, "comment").and_then(|c| c.lines().next().map(|l| l.trim().to_string())).filter(|c| !c.is_empty()),
                last_ms: u64_of(g, "last-backup").map(|t| t * 1000),
                count: u64_of(g, "backup-count").unwrap_or(0) as u32,
                size: None,
                verified: None,
            })
        })
        .collect()
}

/// /admin/gc or /admin/verify: one entry per datastore / job -> (store, state).
/// For several verify jobs on one store, the worst state wins.
pub fn parse_job_list(d: &Value) -> Vec<(String, JobState)> {
    let mut out: Vec<(String, JobState)> = Vec::new();
    for j in array(d) {
        let Some(store) = str_of(j, "store") else { continue };
        let Some(state) = str_of(j, "last-run-state") else { continue };
        let js = JobState {
            state: job_state(&state),
            last_ms: u64_of(j, "last-run-endtime").map(|t| t * 1000),
            message: (job_state(&state) != "ok").then_some(state),
            next_ms: u64_of(j, "next-run").map(|t| t * 1000),
        };
        match out.iter_mut().find(|(s, _)| *s == store) {
            Some((_, prev)) if rank(&prev.state) >= rank(&js.state) => {}
            Some((_, prev)) => *prev = js,
            None => out.push((store, js)),
        }
    }
    out
}

fn rank(state: &str) -> u8 {
    match state {
        "error" => 3,
        "warning" => 2,
        "running" => 1,
        _ => 0,
    }
}

/// The newest task of one of `kinds` for `store` (worker_id is "store" or "store:job..."),
/// as a job state. Used when /admin/gc or /admin/verify is not there.
pub fn job_from_tasks(tasks: &[Task], kinds: &[&str], store: &str) -> Option<JobState> {
    tasks
        .iter()
        .filter(|t| kinds.contains(&t.kind.as_str()))
        .filter(|t| t.id == store || t.id.starts_with(&format!("{store}:")))
        .max_by_key(|t| t.start_ms)
        .map(|t| JobState {
            state: t.state.clone(),
            last_ms: t.end_ms.or(Some(t.start_ms)),
            message: t.status.clone().filter(|s| s != "OK"),
            next_ms: None,
        })
}

pub async fn poll_live(c: &Client, conn: &str) -> ApiResult<Live> {
    let version = c.get("/version").await?;
    let (status, usage, tasks) = futures_util::join!(
        c.get("/nodes/localhost/status"),
        c.get("/status/datastore-usage"),
        c.get("/nodes/localhost/tasks?limit=100")
    );
    let mut warnings = Vec::new();
    let tasks = match tasks {
        Ok(t) => parse_tasks(conn, &t),
        Err(e) => {
            warnings.push(format!("tasks: {e}"));
            Vec::new()
        }
    };
    // The node's own name comes with every task; the host name will do otherwise.
    let name = tasks.iter().map(|t| t.node.clone()).find(|n| !n.is_empty()).unwrap_or_else(|| c.host());
    let node = match status {
        Ok(s) => Some(parse_node_status(conn, &name, &s)),
        Err(e) => {
            warnings.push(format!("node status: {e}"));
            None
        }
    };
    let mut stores = parse_datastore_usage(conn, &usage?, crate::now_ms());
    for s in &mut stores {
        if s.gc.is_none() {
            s.gc = job_from_tasks(&tasks, &["garbage_collection"], &s.name);
        }
        s.verify = job_from_tasks(&tasks, &["verificationjob", "verify"], &s.name);
    }
    Ok(Live { version: str_of(&version, "version"), node, stores, tasks, warnings })
}

#[derive(Debug, Default, Clone)]
pub struct Slow {
    pub groups: Vec<BackupGroup>,
    pub gc: Vec<(String, JobState)>,
    pub verify: Vec<(String, JobState)>,
    pub warnings: Vec<String>,
}

pub async fn poll_slow(c: &Client, conn: &str, live: &Live) -> Slow {
    let mut slow = Slow::default();
    let jobs = live
        .stores
        .iter()
        .filter(|s| s.error.is_none())
        .map(|s| async move { (s.name.clone(), c.get(&format!("/admin/datastore/{}/groups", s.name)).await) });
    let (groups, gc, verify) = futures_util::join!(join_all(jobs), c.get("/admin/gc"), c.get("/admin/verify"));
    for (store, res) in groups {
        match res {
            Ok(d) => slow.groups.extend(parse_groups(conn, &store, &d)),
            Err(e) => slow.warnings.push(format!("groups of {store}: {e}")),
        }
    }
    match gc {
        Ok(d) => slow.gc = parse_job_list(&d),
        Err(e) if e.is_missing() => {}
        Err(e) => slow.warnings.push(format!("garbage collection: {e}")),
    }
    match verify {
        Ok(d) => slow.verify = parse_job_list(&d),
        Err(e) if e.is_missing() => {}
        Err(e) => slow.warnings.push(format!("verify jobs: {e}")),
    }
    slow
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    #[test]
    fn node_status() {
        let n = parse_node_status("pbs", "pbs1", &fixtures::data(fixtures::PBS_NODE_STATUS));
        assert_eq!(n.maxcpu, Some(8));
        assert_eq!(n.mem, Some(4_000_000_000));
        assert_eq!(n.maxdisk, Some(64_000_000_000));
        assert_eq!(n.load, Some([0.1, 0.2, 0.3]));
    }

    #[test]
    fn datastore_usage() {
        let now = 1_765_000_000_000;
        let s = parse_datastore_usage("pbs", &fixtures::data(fixtures::PBS_DATASTORE_USAGE), now);
        assert_eq!(s.len(), 3);
        let main = &s[1];
        assert_eq!(main.name, "main");
        assert_eq!(main.used_pct().map(f64::round), Some(75.0));
        assert_eq!(main.full_at_ms, Some(1_767_000_000_000));
        assert_eq!(main.gc.as_ref().unwrap().state, "ok");
        let archive = &s[0];
        assert_eq!(archive.full_at_ms, None);
        assert_eq!(archive.gc.as_ref().unwrap().state, "error");
        let usb = &s[2];
        assert_eq!(usb.status, "error");
    }

    #[test]
    fn tasks_and_job_fallback() {
        let t = parse_tasks("pbs", &fixtures::data(fixtures::PBS_TASKS));
        assert_eq!(t.len(), 4);
        assert_eq!(t[0].kind, "backup");
        let gc = job_from_tasks(&t, &["garbage_collection"], "main").unwrap();
        assert_eq!(gc.state, "error");
        assert_eq!(gc.message.as_deref(), Some("unable to read chunk"));
        let v = job_from_tasks(&t, &["verificationjob", "verify"], "main").unwrap();
        assert_eq!(v.state, "ok");
        assert!(job_from_tasks(&t, &["garbage_collection"], "mainx").is_none());
    }

    #[test]
    fn groups() {
        let g = parse_groups("pbs", "main", &fixtures::data(fixtures::PBS_GROUPS));
        assert_eq!(g.len(), 3);
        assert_eq!(g[0].kind, "vm");
        assert_eq!(g[0].name.as_deref(), Some("web01"));
        assert_eq!(g[0].count, 14);
        assert_eq!(g[2].kind, "host");
    }

    #[test]
    fn job_lists_keep_the_worst_per_store() {
        let v = parse_job_list(&serde_json::json!([
            {"id":"a","store":"main","last-run-state":"ok","last-run-endtime":100},
            {"id":"b","store":"main","last-run-state":"verification failed","last-run-endtime":90},
            {"id":"c","store":"other","last-run-state":"ok"},
            {"id":"d","store":"never"}
        ]));
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].1.state, "error");
        assert_eq!(v[1].1.state, "ok");
    }
}
