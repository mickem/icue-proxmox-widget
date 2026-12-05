//! Proxmox VE: what is asked, and how the answers become snapshot records.
//!
//!   live: GET /version, /cluster/status, /cluster/resources, /cluster/tasks,
//!         /nodes/{node}/status for every node that is up
//!   slow: GET /nodes/{node}/storage/{storage}/content?content=backup for backup storage,
//!         /nodes/{node}/storage/{storage}/rrddata?timeframe=week for the fill estimate
//!
//! The parsers are pure functions over the `data` of each answer, tested against canned
//! payloads in the shape PVE 8/9 returns them (the same ones CheckProxmox uses).

use crate::client::{ApiResult, Client};
use crate::model::*;
use futures_util::future::join_all;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct ClusterStatus {
    pub name: Option<String>,
    pub quorate: bool,
    /// (node, online) for every member.
    pub members: Vec<(String, bool)>,
}

pub fn parse_cluster_status(data: &Value) -> ClusterStatus {
    let mut cs = ClusterStatus { quorate: true, ..Default::default() };
    for e in array(data) {
        match e.get("type").and_then(Value::as_str) {
            Some("cluster") => {
                cs.name = str_of(e, "name");
                cs.quorate = flag_of(e, "quorate");
            }
            Some("node") => {
                if let Some(n) = str_of(e, "name") {
                    cs.members.push((n, flag_of(e, "online")));
                }
            }
            _ => {}
        }
    }
    cs
}

pub fn parse_tags(s: Option<String>) -> Vec<String> {
    s.map(|s| {
        s.split([';', ',', ' '])
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect()
    })
    .unwrap_or_default()
}

/// /cluster/resources (all types) -> nodes, guests (templates left out) and storage rows.
pub fn parse_resources(conn: &str, data: &Value) -> (Vec<Node>, Vec<Guest>, Vec<Storage>) {
    let mut nodes = Vec::new();
    let mut guests = Vec::new();
    let mut entries = Vec::new();
    for r in array(data) {
        match r.get("type").and_then(Value::as_str) {
            Some("node") => {
                let online = r.get("status").and_then(Value::as_str) == Some("online");
                let live = |k: &str| if online { u64_of(r, k) } else { None };
                nodes.push(Node {
                    conn: conn.to_string(),
                    name: str_of(r, "node").unwrap_or_default(),
                    online,
                    cpu: if online { f64_of(r, "cpu") } else { None },
                    maxcpu: u64_of(r, "maxcpu").map(|x| x as u32),
                    mem: live("mem"),
                    maxmem: u64_of(r, "maxmem"),
                    disk: live("disk"),
                    maxdisk: u64_of(r, "maxdisk"),
                    uptime: live("uptime"),
                    load: None,
                    version: None,
                    cpu_model: None,
                });
            }
            Some(kind @ ("qemu" | "lxc")) => {
                if flag_of(r, "template") {
                    continue;
                }
                let status = str_of(r, "status").unwrap_or_else(|| "unknown".into());
                let running = status == "running";
                guests.push(Guest {
                    conn: conn.to_string(),
                    vmid: u64_of(r, "vmid").unwrap_or(0),
                    name: str_of(r, "name").unwrap_or_default(),
                    kind: kind.to_string(),
                    node: str_of(r, "node").unwrap_or_default(),
                    cpu: if running { f64_of(r, "cpu") } else { None },
                    maxcpu: f64_of(r, "maxcpu"),
                    mem: if running { u64_of(r, "mem") } else { None },
                    maxmem: u64_of(r, "maxmem"),
                    uptime: if running { u64_of(r, "uptime") } else { None },
                    tags: parse_tags(str_of(r, "tags")),
                    hastate: str_of(r, "hastate"),
                    lock: str_of(r, "lock"),
                    pool: str_of(r, "pool"),
                    status,
                });
            }
            Some("storage") => entries.push(r),
            _ => {}
        }
    }
    nodes.sort_by(|a, b| a.name.cmp(&b.name));
    guests.sort_by_key(|g| g.vmid);
    (nodes, guests, group_storage(conn, &entries))
}

/// One row per shared storage (the entry of a node that reports it available) and one row
/// per node for node-local storage.
fn group_storage(conn: &str, entries: &[&Value]) -> Vec<Storage> {
    let mut shared: BTreeMap<String, Storage> = BTreeMap::new();
    let mut local = Vec::new();
    for r in entries {
        let name = str_of(r, "storage").unwrap_or_default();
        let status = str_of(r, "status").unwrap_or_else(|| "unknown".into());
        let available = status == "available";
        let row = Storage {
            conn: conn.to_string(),
            source: crate::config::Kind::Pve,
            name: name.clone(),
            node: str_of(r, "node"),
            plugin: str_of(r, "plugintype").unwrap_or_default(),
            content: str_of(r, "content")
                .map(|c| c.split(',').map(str::to_string).collect())
                .unwrap_or_default(),
            shared: flag_of(r, "shared"),
            used: if available { u64_of(r, "disk") } else { None },
            total: if available { u64_of(r, "maxdisk").filter(|t| *t > 0) } else { None },
            status,
            full_at_ms: None,
            gc: None,
            verify: None,
            error: None,
        };
        if row.shared {
            match shared.get(&name) {
                Some(prev) if prev.status == "available" || !available => {}
                _ => {
                    shared.insert(name, row);
                }
            }
        } else {
            local.push(row);
        }
    }
    let mut out: Vec<Storage> = shared
        .into_values()
        .map(|mut s| {
            // The node that happened to report it says nothing about shared storage.
            s.node = None;
            s
        })
        .chain(local)
        .collect();
    out.sort_by(|a, b| (a.name.as_str(), a.node.as_deref()).cmp(&(b.name.as_str(), b.node.as_deref())));
    out
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct NodeDetail {
    pub load: Option<[f64; 3]>,
    pub version: Option<String>,
    pub cpu_model: Option<String>,
}

/// /nodes/{node}/status
pub fn parse_node_status(data: &Value) -> NodeDetail {
    let load = data.get("loadavg").and_then(Value::as_array).and_then(|a| {
        let v: Vec<f64> = a
            .iter()
            .filter_map(|x| match x {
                Value::String(s) => s.parse().ok(),
                Value::Number(n) => n.as_f64(),
                _ => None,
            })
            .collect();
        (v.len() == 3).then(|| [v[0], v[1], v[2]])
    });
    // "pve-manager/9.0.3/9f36c4b1ad5d8f6b" -> "9.0.3"
    let version = str_of(data, "pveversion").map(|s| s.split('/').nth(1).map(str::to_string).unwrap_or(s));
    let cpu_model = data.get("cpuinfo").and_then(|c| str_of(c, "model"));
    NodeDetail { load, version, cpu_model }
}

/// /cluster/tasks: newest first.
pub fn parse_tasks(conn: &str, data: &Value) -> Vec<Task> {
    let mut out: Vec<Task> = array(data)
        .iter()
        .filter_map(|t| {
            let start = u64_of(t, "starttime")?;
            let status = str_of(t, "status");
            let end = u64_of(t, "endtime").filter(|e| *e > 0);
            // A finished task without a status line is reported by some releases as
            // status="" ; read it as unknown rather than running when it has an end time.
            let status = match (status, end) {
                (None, Some(_)) => Some("unknown".to_string()),
                (s, _) => s,
            };
            Some(Task {
                conn: conn.to_string(),
                node: str_of(t, "node").unwrap_or_default(),
                kind: str_of(t, "type").unwrap_or_default(),
                id: str_of(t, "id").unwrap_or_default(),
                user: str_of(t, "user").unwrap_or_default(),
                start_ms: start * 1000,
                end_ms: end.map(|e| e * 1000),
                state: task_state(status.as_deref()).to_string(),
                status,
            })
        })
        .collect();
    out.sort_by_key(|t| std::cmp::Reverse(t.start_ms));
    out.truncate(50);
    out
}

/// /nodes/{node}/storage/{storage}/content?content=backup -> one group per guest.
pub fn parse_backup_content(conn: &str, store: &str, data: &Value) -> Vec<BackupGroup> {
    let mut groups: BTreeMap<(String, String), BackupGroup> = BTreeMap::new();
    for b in array(data) {
        let volid = str_of(b, "volid").unwrap_or_default();
        let kind = match str_of(b, "subtype").as_deref() {
            Some("qemu") => "vm".to_string(),
            Some("lxc") => "ct".to_string(),
            _ => kind_from_volid(&volid).unwrap_or("vm").to_string(),
        };
        let Some(vmid) = u64_of(b, "vmid") else { continue };
        let ctime = u64_of(b, "ctime").map(|t| t * 1000);
        let verified = b.get("verification").and_then(|v| str_of(v, "state"));
        let g = groups.entry((kind.clone(), vmid.to_string())).or_insert_with(|| BackupGroup {
            conn: conn.to_string(),
            store: store.to_string(),
            kind,
            id: vmid.to_string(),
            name: None,
            last_ms: None,
            count: 0,
            size: None,
            verified: None,
        });
        g.count += 1;
        if ctime > g.last_ms {
            g.last_ms = ctime;
            g.size = u64_of(b, "size");
            g.verified = verified;
            // vzdump notes default to the guest name.
            if let Some(n) = str_of(b, "notes") {
                g.name = n.lines().next().map(|l| l.trim().to_string()).filter(|l| !l.is_empty());
            }
        }
    }
    groups.into_values().collect()
}

/// "local:backup/vzdump-lxc-200-2026_01_01-00_00_00.tar.zst" or "pbs:backup/ct/200/2026-..."
fn kind_from_volid(volid: &str) -> Option<&'static str> {
    if volid.contains("vzdump-lxc-") || volid.contains("/ct/") {
        Some("ct")
    } else if volid.contains("vzdump-qemu-") || volid.contains("/vm/") {
        Some("vm")
    } else {
        None
    }
}

/// When storage is expected to be full: a least-squares line through its use over the last
/// week (the rrddata points), projected to the total. None when it is not growing, or the
/// date is more than a year away.
pub fn estimate_full_at(points: &[(f64, f64, f64)], now_s: f64) -> Option<u64> {
    let pts: Vec<_> = points.iter().filter(|p| p.1.is_finite() && p.2.is_finite() && p.2 > 0.0).collect();
    if pts.len() < 6 {
        return None;
    }
    let span = pts.last()?.0 - pts.first()?.0;
    if span < 6.0 * 3600.0 {
        return None;
    }
    let n = pts.len() as f64;
    let mx = pts.iter().map(|p| p.0).sum::<f64>() / n;
    let my = pts.iter().map(|p| p.1).sum::<f64>() / n;
    let sxx: f64 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let sxy: f64 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    if sxx <= 0.0 {
        return None;
    }
    let slope = sxy / sxx; // bytes per second
    if slope <= 0.0 {
        return None;
    }
    let last = pts.last()?;
    let used_now = my + slope * (now_s - mx);
    let remaining = (last.2 - used_now.max(last.1)).max(0.0);
    let secs = remaining / slope;
    (secs < 365.0 * 86400.0).then_some(((now_s + secs) * 1000.0) as u64)
}

pub fn parse_rrd(data: &Value) -> Vec<(f64, f64, f64)> {
    array(data)
        .iter()
        .filter_map(|p| Some((f64_of(p, "time")?, f64_of(p, "used")?, f64_of(p, "total")?)))
        .collect()
}

// ---- polling ----

#[derive(Debug, Default, Clone)]
pub struct Live {
    pub version: Option<String>,
    pub cluster: ClusterStatus,
    pub nodes: Vec<Node>,
    pub guests: Vec<Guest>,
    pub storage: Vec<Storage>,
    pub tasks: Vec<Task>,
    pub warnings: Vec<String>,
}

pub async fn poll_live(c: &Client, conn: &str) -> ApiResult<Live> {
    let version = c.get("/version").await?;
    let (status, resources, tasks) =
        futures_util::join!(c.get("/cluster/status"), c.get("/cluster/resources"), c.get("/cluster/tasks"));
    let mut warnings = Vec::new();
    let cluster = match status {
        Ok(s) => parse_cluster_status(&s),
        Err(e) if e.is_forbidden() => {
            warnings.push(format!("cluster status: {e}"));
            ClusterStatus { quorate: true, ..Default::default() }
        }
        Err(e) => return Err(e),
    };
    let (mut nodes, guests, storage) = parse_resources(conn, &resources?);
    let tasks = match tasks {
        Ok(t) => parse_tasks(conn, &t),
        Err(e) => {
            warnings.push(format!("tasks: {e}"));
            Vec::new()
        }
    };
    let details = join_all(
        nodes
            .iter()
            .filter(|n| n.online)
            .map(|n| async move { (n.name.clone(), c.get(&format!("/nodes/{}/status", n.name)).await) }),
    )
    .await;
    for (name, res) in details {
        if let (Ok(d), Some(n)) = (res, nodes.iter_mut().find(|n| n.name == name)) {
            let d = parse_node_status(&d);
            n.load = d.load;
            n.version = d.version;
            n.cpu_model = d.cpu_model;
        }
    }
    Ok(Live {
        version: str_of(&version, "version"),
        cluster,
        nodes,
        guests,
        storage,
        tasks,
        warnings,
    })
}

#[derive(Debug, Default, Clone)]
pub struct Slow {
    pub backups: Vec<BackupGroup>,
    /// (storage name, node or None for shared) -> full_at_ms
    pub full_at: Vec<((String, Option<String>), u64)>,
    pub warnings: Vec<String>,
}

/// Backup lists and storage history. `skip_pbs` leaves out storages backed by a Backup Server
/// that is polled directly, so its groups are not listed twice.
pub async fn poll_slow(c: &Client, conn: &str, live: &Live, skip_pbs: bool) -> Slow {
    let mut slow = Slow::default();
    // A storage is asked through one node: its own, or for shared storage any node that is up.
    let any_up = live.nodes.iter().find(|n| n.online).map(|n| n.name.clone());
    let via = |s: &Storage| s.node.clone().or_else(|| any_up.clone());
    let usable: Vec<(&Storage, String)> = live
        .storage
        .iter()
        .filter(|s| s.status == "available")
        .filter_map(|s| via(s).map(|n| (s, n)))
        .collect();

    let backup_jobs = usable
        .iter()
        .filter(|(s, _)| s.content.iter().any(|c| c == "backup"))
        .filter(|(s, _)| !(skip_pbs && s.plugin == "pbs"))
        .map(|(s, node)| async move {
            let path = format!("/nodes/{node}/storage/{}/content?content=backup", s.name);
            (s.name.clone(), c.get(&path).await)
        });
    let rrd_jobs = usable.iter().filter(|(s, _)| s.total.is_some()).map(|(s, node)| async move {
        let path = format!("/nodes/{node}/storage/{}/rrddata?timeframe=week&cf=AVERAGE", s.name);
        ((s.name.clone(), s.node.clone()), c.get(&path).await)
    });
    let (backups, rrds) = futures_util::join!(join_all(backup_jobs), join_all(rrd_jobs));

    let now_s = crate::now_ms() as f64 / 1000.0;
    for (store, res) in backups {
        match res {
            Ok(d) => slow.backups.extend(parse_backup_content(conn, &store, &d)),
            Err(e) => slow.warnings.push(format!("backups on {store}: {e}")),
        }
    }
    for (key, res) in rrds {
        if let Ok(d) = res
            && let Some(t) = estimate_full_at(&parse_rrd(&d), now_s)
        {
            slow.full_at.push((key, t));
        }
    }
    slow
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    #[test]
    fn cluster_status_quorum_and_members() {
        let cs = parse_cluster_status(&fixtures::data(fixtures::PVE_CLUSTER_STATUS_PVE3_OFFLINE));
        assert_eq!(cs.name.as_deref(), Some("prod"));
        assert!(cs.quorate);
        assert_eq!(cs.members.iter().filter(|m| m.1).count(), 2);
        let nq = parse_cluster_status(&fixtures::data(fixtures::PVE_CLUSTER_STATUS_NO_QUORUM));
        assert!(!nq.quorate);
        let standalone = parse_cluster_status(&fixtures::data(fixtures::PVE_CLUSTER_STATUS_STANDALONE));
        assert!(standalone.quorate);
        assert_eq!(standalone.name, None);
    }

    #[test]
    fn resources_split_into_nodes_guests_storage() {
        let (nodes, guests, storage) = parse_resources("lab", &fixtures::data(fixtures::PVE_RESOURCES_ALL));
        assert_eq!(nodes.len(), 3);
        let pve3 = nodes.iter().find(|n| n.name == "pve3").unwrap();
        assert!(!pve3.online);
        assert_eq!(pve3.mem, None);
        assert_eq!(nodes[0].maxcpu, Some(16));

        // The template (9000) is left out.
        assert_eq!(guests.len(), 6);
        let web = guests.iter().find(|g| g.vmid == 100).unwrap();
        assert_eq!(web.tags, vec!["prod", "web"]);
        assert_eq!(web.hastate.as_deref(), Some("started"));
        assert_eq!(guests.iter().find(|g| g.vmid == 102).unwrap().lock.as_deref(), Some("backup"));
        assert_eq!(guests.iter().find(|g| g.vmid == 101).unwrap().mem, None);

        // Shared storage once, node-local per node.
        let ceph: Vec<_> = storage.iter().filter(|s| s.name == "ceph-vm").collect();
        assert_eq!(ceph.len(), 1);
        assert_eq!(ceph[0].node, None);
        assert_eq!(ceph[0].used_pct().map(|p| p.round()), Some(40.0));
        let local: Vec<_> = storage.iter().filter(|s| s.name == "local").collect();
        assert_eq!(local.len(), 3);
        let pve3_local = local.iter().find(|s| s.node.as_deref() == Some("pve3")).unwrap();
        assert_eq!(pve3_local.status, "unknown");
        assert_eq!(pve3_local.used, None);
        assert!(storage.iter().find(|s| s.name == "nfs-backup").unwrap().content.contains(&"backup".to_string()));
    }

    #[test]
    fn node_status_details() {
        let d = parse_node_status(&serde_json::json!({
            "loadavg": ["0.52", "0.61", "0.70"],
            "pveversion": "pve-manager/9.0.3/9f36c4b1ad5d8f6b",
            "cpuinfo": {"model": "AMD Ryzen 7 5800X", "cpus": 16}
        }));
        assert_eq!(d.load, Some([0.52, 0.61, 0.70]));
        assert_eq!(d.version.as_deref(), Some("9.0.3"));
        assert_eq!(d.cpu_model.as_deref(), Some("AMD Ryzen 7 5800X"));
        assert_eq!(parse_node_status(&serde_json::json!({})), NodeDetail::default());
    }

    #[test]
    fn tasks_newest_first_with_state() {
        let t = parse_tasks("lab", &fixtures::data(fixtures::PVE_CLUSTER_TASKS));
        assert_eq!(t.len(), 3);
        assert_eq!(t[0].state, "running");
        assert_eq!(t[1].state, "error");
        assert_eq!(t[2].state, "ok");
        assert!(t[0].start_ms > t[1].start_ms);
    }

    #[test]
    fn backup_content_groups_per_guest() {
        let g = parse_backup_content("lab", "nfs-backup", &fixtures::data(fixtures::PVE_BACKUP_CONTENT));
        assert_eq!(g.len(), 2);
        let vm = g.iter().find(|x| x.id == "100").unwrap();
        assert_eq!(vm.kind, "vm");
        assert_eq!(vm.count, 2);
        assert_eq!(vm.last_ms, Some(1_764_900_000_000));
        assert_eq!(vm.name.as_deref(), Some("web01"));
        assert_eq!(vm.verified.as_deref(), Some("ok"));
        let ct = g.iter().find(|x| x.id == "200").unwrap();
        assert_eq!(ct.kind, "ct");
    }

    #[test]
    fn full_estimate_from_growth() {
        let day = 86400.0;
        // 1 TB total, growing 10 GB a day from 500 GB: full in ~50 days from the last point.
        let pts: Vec<_> = (0..=7 * 24).map(|h| {
            let t = h as f64 * 3600.0;
            (t, 500e9 + 10e9 * t / day, 1e12)
        }).collect();
        let now = 7.0 * day;
        let at = estimate_full_at(&pts, now).unwrap() as f64 / 1000.0;
        assert!(((at - now) / day - 43.0).abs() < 0.5, "{}", (at - now) / day);
        // Flat or shrinking: no estimate.
        let flat: Vec<_> = (0..20).map(|h| (h as f64 * 3600.0, 5e11, 1e12)).collect();
        assert_eq!(estimate_full_at(&flat, 20.0 * 3600.0), None);
        // Too little history.
        assert_eq!(estimate_full_at(&pts[..3], now), None);
    }
}
