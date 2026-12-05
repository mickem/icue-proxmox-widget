//! Turns what each connection last answered into the one snapshot the widget reads, and
//! decides what needs attention. Pure: no I/O, so it is tested with canned answers.

use crate::config::{Kind, Thresholds};
use crate::model::*;
use crate::{pbs, pdm, pve};

/// Everything known about one connection: its last answers, kept when a poll fails so the
/// widget can still show them (with their age).
#[derive(Debug, Clone)]
pub struct ConnState {
    pub name: String,
    pub kind: Kind,
    pub host: String,
    pub status: ConnStatus,
    pub error: Option<String>,
    pub last_ok_ms: Option<u64>,
    pub last_try_ms: Option<u64>,
    pub pve: Option<pve::Live>,
    pub pve_slow: Option<pve::Slow>,
    pub pbs: Option<pbs::Live>,
    pub pbs_slow: Option<pbs::Slow>,
    pub pdm: Option<pdm::Live>,
}

impl ConnState {
    pub fn new(name: &str, kind: Kind, host: &str) -> Self {
        ConnState {
            name: name.to_string(),
            kind,
            host: host.to_string(),
            status: ConnStatus::Pending,
            error: None,
            last_ok_ms: None,
            last_try_ms: None,
            pve: None,
            pve_slow: None,
            pbs: None,
            pbs_slow: None,
            pdm: None,
        }
    }
}

fn guest_backup_type(kind: &str) -> &'static str {
    if kind == "lxc" { "ct" } else { "vm" }
}

pub fn build(conns: &[ConnState], th: &Thresholds, interval_s: u64, now: u64) -> Snapshot {
    let mut s = Snapshot { version: env!("CARGO_PKG_VERSION"), now_ms: now, interval_s, ..Default::default() };

    for c in conns {
        let mut info = ConnInfo {
            name: c.name.clone(),
            kind: c.kind,
            host: c.host.clone(),
            status: c.status,
            error: c.error.clone(),
            last_ok_ms: c.last_ok_ms,
            last_try_ms: c.last_try_ms,
            version: None,
            cluster: None,
            quorate: true,
            nodes_up: 0,
            nodes_total: 0,
            guests_running: 0,
            guests_total: 0,
            cpu: None,
            mem_used: None,
            mem_total: None,
            warnings: Vec::new(),
        };
        if let Some(l) = &c.pve {
            info.version = l.version.clone();
            info.cluster = l.cluster.name.clone();
            info.quorate = l.cluster.quorate;
            info.warnings.extend(l.warnings.iter().cloned());
            add_node_totals(&mut info, &l.nodes);
            info.guests_total = l.guests.len() as u32;
            info.guests_running = l.guests.iter().filter(|g| g.status == "running").count() as u32;
            s.nodes.extend(l.nodes.iter().cloned());
            s.guests.extend(l.guests.iter().cloned());
            let mut storage = l.storage.clone();
            if let Some(slow) = &c.pve_slow {
                for st in &mut storage {
                    st.full_at_ms = slow
                        .full_at
                        .iter()
                        .find(|((n, node), _)| *n == st.name && *node == st.node)
                        .map(|(_, t)| *t);
                }
                s.backups.extend(slow.backups.iter().cloned());
                info.warnings.extend(slow.warnings.iter().cloned());
            }
            s.storage.extend(storage);
            s.tasks.extend(l.tasks.iter().cloned());
        }
        if let Some(l) = &c.pbs {
            info.version = l.version.clone();
            info.warnings.extend(l.warnings.iter().cloned());
            if let Some(n) = &l.node {
                add_node_totals(&mut info, std::slice::from_ref(n));
                s.nodes.push(n.clone());
            }
            let mut stores = l.stores.clone();
            if let Some(slow) = &c.pbs_slow {
                for st in &mut stores {
                    if let Some((_, j)) = slow.gc.iter().find(|(n, _)| *n == st.name) {
                        st.gc = Some(j.clone());
                    }
                    if let Some((_, j)) = slow.verify.iter().find(|(n, _)| *n == st.name) {
                        st.verify = Some(j.clone());
                    }
                }
                s.backups.extend(slow.groups.iter().cloned());
                info.warnings.extend(slow.warnings.iter().cloned());
            }
            s.storage.extend(stores);
            s.tasks.extend(l.tasks.iter().cloned());
        }
        if let Some(l) = &c.pdm {
            info.version = l.version.clone();
            info.warnings.extend(l.warnings.iter().cloned());
            for r in &l.remotes {
                info.nodes_up += r.nodes_up;
                info.nodes_total += r.nodes_total;
                info.guests_running += r.guests_running;
                info.guests_total += r.guests_total;
            }
            s.remotes.extend(l.remotes.iter().cloned());
        }
        s.connections.push(info);
    }

    // Name backup groups after their guest where the group itself does not say.
    for b in &mut s.backups {
        if b.name.is_none() && (b.kind == "vm" || b.kind == "ct") {
            let find = |same_conn: bool| {
                s.guests.iter().find(|g| {
                    g.vmid.to_string() == b.id && guest_backup_type(&g.kind) == b.kind && (!same_conn || g.conn == b.conn)
                })
            };
            b.name = find(true).or_else(|| find(false)).map(|g| g.name.clone());
        }
    }

    // Guests with no backup anywhere. Only judged for a cluster whose backup lists were read
    // (or when a Backup Server was), so a missing permission does not make everything red.
    let any_pbs_groups = conns.iter().any(|c| c.pbs_slow.is_some());
    for c in conns {
        let judged = c.pve_slow.is_some() || any_pbs_groups;
        let Some(l) = &c.pve else { continue };
        if !judged {
            continue;
        }
        for g in &l.guests {
            let t = guest_backup_type(&g.kind);
            let id = g.vmid.to_string();
            if !s.backups.iter().any(|b| b.kind == t && b.id == id) {
                s.unprotected.push(GuestRef {
                    conn: g.conn.clone(),
                    vmid: g.vmid,
                    name: g.name.clone(),
                    kind: g.kind.clone(),
                    status: g.status.clone(),
                });
            }
        }
    }

    // Orders the widget shows: running guests first, fullest storage first, oldest backup
    // first, newest task first.
    s.guests.sort_by(|a, b| {
        (a.status != "running").cmp(&(b.status != "running")).then(a.conn.cmp(&b.conn)).then(a.vmid.cmp(&b.vmid))
    });
    s.storage.sort_by(|a, b| {
        let pa = a.used_pct().unwrap_or(-1.0);
        let pb = b.used_pct().unwrap_or(-1.0);
        pb.total_cmp(&pa).then(a.name.cmp(&b.name))
    });
    s.backups.sort_by(|a, b| a.last_ms.cmp(&b.last_ms).then(a.id.cmp(&b.id)));
    s.tasks.sort_by_key(|t| std::cmp::Reverse(t.start_ms));
    s.tasks.truncate(100);

    s.attention = attention(&s, th, now);
    s
}

fn add_node_totals(info: &mut ConnInfo, nodes: &[Node]) {
    let up: Vec<&Node> = nodes.iter().filter(|n| n.online).collect();
    info.nodes_total += nodes.len() as u32;
    info.nodes_up += up.len() as u32;
    let cores: f64 = up.iter().filter_map(|n| n.maxcpu.map(f64::from)).sum();
    let busy: f64 = up.iter().filter_map(|n| Some(n.cpu? * f64::from(n.maxcpu?))).sum();
    if cores > 0.0 {
        info.cpu = Some(busy / cores);
    }
    let used: u64 = up.iter().filter_map(|n| n.mem).sum();
    let total: u64 = up.iter().filter_map(|n| n.maxmem).sum();
    if total > 0 {
        info.mem_used = Some(used);
        info.mem_total = Some(total);
    }
}

pub fn fmt_age(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m", s / 60),
        3600..86400 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86400),
    }
}

const PAGE_ORDER: [&str; 6] = ["overview", "nodes", "remotes", "guests", "storage", "backups"];

pub fn attention(s: &Snapshot, th: &Thresholds, now: u64) -> Vec<Attention> {
    let mut out = Vec::new();
    let mut add = |severity, conn: &str, page, text: String| {
        out.push(Attention { severity, conn: conn.to_string(), page, text });
    };
    use Severity::*;

    let failing: Vec<&str> =
        s.connections.iter().filter(|c| c.status == ConnStatus::Error).map(|c| c.name.as_str()).collect();
    for c in &s.connections {
        if c.status == ConnStatus::Error {
            let err = c.error.as_deref().unwrap_or("no answer");
            let text = match c.last_ok_ms {
                Some(t) => format!("{} not answering: {err} (figures {} old)", c.name, fmt_age(now.saturating_sub(t))),
                None => format!("{} not answering: {err}", c.name),
            };
            add(Critical, &c.name, "overview", text);
        }
        if !c.quorate {
            add(Critical, &c.name, "nodes", format!("{}: cluster {} has no quorum", c.name, c.cluster.as_deref().unwrap_or("")));
        }
    }
    for n in &s.nodes {
        // A node of a connection that is not answering is stale, not offline.
        if !n.online && !failing.contains(&n.conn.as_str()) {
            add(Critical, &n.conn, "nodes", format!("Node {} is offline", n.name));
        }
    }
    for r in &s.remotes {
        if !r.reachable {
            let why = r.error.as_deref().map(|e| format!(": {e}")).unwrap_or_default();
            add(Critical, &r.conn, "remotes", format!("Remote {} not answering{why}", r.name));
        } else if r.nodes_up < r.nodes_total {
            add(Warning, &r.conn, "remotes", format!("Remote {}: {} of {} nodes up", r.name, r.nodes_up, r.nodes_total));
        }
    }
    for g in &s.guests {
        let label = if g.name.is_empty() { g.vmid.to_string() } else { format!("{} ({})", g.name, g.vmid) };
        if g.hastate.as_deref() == Some("error") {
            add(Critical, &g.conn, "guests", format!("{label}: HA error"));
        }
        if let Some(l) = &g.lock {
            add(Warning, &g.conn, "guests", format!("{label} is locked ({l})"));
        }
    }
    let offline_nodes: Vec<(&str, &str)> =
        s.nodes.iter().filter(|n| !n.online).map(|n| (n.conn.as_str(), n.name.as_str())).collect();
    for st in &s.storage {
        let label = match &st.node {
            Some(n) => format!("{} on {n}", st.name),
            None => st.name.clone(),
        };
        if let Some(e) = &st.error {
            add(Critical, &st.conn, "storage", format!("{label}: {e}"));
        } else if st.status != "available" {
            let on_offline_node =
                st.node.as_deref().is_some_and(|n| offline_nodes.contains(&(st.conn.as_str(), n)));
            if !on_offline_node && !failing.contains(&st.conn.as_str()) {
                add(Warning, &st.conn, "storage", format!("{label} is {}", st.status));
            }
        }
        if let Some(p) = st.used_pct() {
            if p >= th.storage_crit_pct {
                add(Critical, &st.conn, "storage", format!("{label} is {p:.0}% full"));
            } else if p >= th.storage_warn_pct {
                add(Warning, &st.conn, "storage", format!("{label} is {p:.0}% full"));
            }
        }
        if let Some(t) = st.full_at_ms {
            let days = t.saturating_sub(now) as f64 / 86_400_000.0;
            if days <= th.storage_full_days {
                let sev = if days <= 2.0 { Critical } else { Warning };
                add(sev, &st.conn, "storage", format!("{label} fills up in {}", fmt_age(t.saturating_sub(now))));
            }
        }
        if let Some(gc) = st.gc.as_ref().filter(|j| j.state == "error") {
            let why = gc.message.as_deref().map(|m| format!(": {m}")).unwrap_or_default();
            add(Warning, &st.conn, "storage", format!("Garbage collection on {label} failed{why}"));
        }
        if let Some(v) = st.verify.as_ref().filter(|j| j.state == "error") {
            let why = v.message.as_deref().map(|m| format!(": {m}")).unwrap_or_default();
            add(Warning, &st.conn, "storage", format!("Verify on {label} failed{why}"));
        }
    }
    // Stale backups, judged by a guest's newest backup wherever it is kept (a guest backed up
    // to two places is fine while one of them is fresh). A guest group only counts while the
    // guest still exists (a Backup Server keeps the groups of deleted guests), unless no
    // Proxmox VE is polled to tell. Host groups are judged one by one.
    let have_pve = s.connections.iter().any(|c| c.kind == Kind::Pve);
    let max_age = (th.backup_max_age_days * 86_400_000.0) as u64;
    let is_guest = |b: &BackupGroup| b.kind == "vm" || b.kind == "ct";
    for b in &s.backups {
        let guest_exists = s.guests.iter().any(|g| g.vmid.to_string() == b.id && guest_backup_type(&g.kind) == b.kind);
        if is_guest(b) && have_pve && !guest_exists {
            continue;
        }
        if is_guest(b) {
            let newest = s
                .backups
                .iter()
                .filter(|o| o.kind == b.kind && o.id == b.id)
                .max_by_key(|o| o.last_ms)
                .unwrap_or(b);
            if !std::ptr::eq(newest, b) {
                continue;
            }
        }
        if let Some(t) = b.last_ms
            && now.saturating_sub(t) > max_age
        {
            let who = match &b.name {
                Some(n) => format!("{n} ({}/{})", b.kind, b.id),
                None => format!("{}/{}", b.kind, b.id),
            };
            add(Warning, &b.conn, "backups", format!("Backup of {who} is {} old", fmt_age(now - t)));
        }
    }

    let page_rank = |p: &str| PAGE_ORDER.iter().position(|x| *x == p).unwrap_or(99);
    out.sort_by(|a, b| a.severity.cmp(&b.severity).then(page_rank(a.page).cmp(&page_rank(b.page))).then(a.text.cmp(&b.text)));
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    const NOW: u64 = 1_765_000_000_000;

    fn pve_conn() -> ConnState {
        let (nodes, guests, storage) = pve::parse_resources("lab", &fixtures::data(fixtures::PVE_RESOURCES_ALL));
        let mut c = ConnState::new("lab", Kind::Pve, "pve1");
        c.status = ConnStatus::Ok;
        c.last_ok_ms = Some(NOW);
        c.pve = Some(pve::Live {
            version: Some("9.0.3".into()),
            cluster: pve::parse_cluster_status(&fixtures::data(fixtures::PVE_CLUSTER_STATUS_PVE3_OFFLINE)),
            nodes,
            guests,
            storage,
            tasks: pve::parse_tasks("lab", &fixtures::data(fixtures::PVE_CLUSTER_TASKS)),
            warnings: vec![],
        });
        c
    }

    fn pbs_conn() -> ConnState {
        let mut c = ConnState::new("backup", Kind::Pbs, "pbs1");
        c.status = ConnStatus::Ok;
        let tasks = pbs::parse_tasks("backup", &fixtures::data(fixtures::PBS_TASKS));
        let stores = pbs::parse_datastore_usage("backup", &fixtures::data(fixtures::PBS_DATASTORE_USAGE), NOW);
        c.pbs = Some(pbs::Live {
            version: Some("4.0.1".into()),
            node: Some(pbs::parse_node_status("backup", "pbs1", &fixtures::data(fixtures::PBS_NODE_STATUS))),
            stores,
            tasks,
            warnings: vec![],
        });
        c.pbs_slow = Some(pbs::Slow {
            groups: pbs::parse_groups("backup", "main", &fixtures::data(fixtures::PBS_GROUPS)),
            ..Default::default()
        });
        c
    }

    fn texts(s: &Snapshot) -> Vec<String> {
        s.attention.iter().map(|a| format!("{:?} {} {}", a.severity, a.page, a.text)).collect()
    }

    #[test]
    fn connection_totals() {
        let s = build(&[pve_conn()], &Thresholds::default(), 10, NOW);
        let c = &s.connections[0];
        assert_eq!((c.nodes_up, c.nodes_total), (2, 3));
        assert_eq!((c.guests_running, c.guests_total), (3, 6));
        assert_eq!(c.cluster.as_deref(), Some("prod"));
        // (0.0412*16 + 0.3518*16) / 32
        assert!((c.cpu.unwrap() - 0.1965).abs() < 1e-4);
        assert_eq!(c.mem_total, Some(2 * 68719476736));
        // Running guests first.
        assert!(s.guests[..3].iter().all(|g| g.status == "running"));
        // Fullest storage first.
        assert!(s.storage[0].used_pct().unwrap() >= s.storage[1].used_pct().unwrap());
    }

    #[test]
    fn attention_for_the_prod_cluster() {
        let s = build(&[pve_conn()], &Thresholds::default(), 10, NOW);
        let t = texts(&s);
        assert!(t.contains(&"Critical nodes Node pve3 is offline".to_string()), "{t:#?}");
        assert!(t.contains(&"Critical guests mail (201): HA error".to_string()), "{t:#?}");
        assert!(t.contains(&"Warning guests files (102) is locked (backup)".to_string()), "{t:#?}");
        assert!(t.contains(&"Warning storage local-lvm on pve2 is 92% full".to_string()), "{t:#?}");
        assert!(t.contains(&"Warning storage nfs-backup is 88% full".to_string()), "{t:#?}");
        // Storage of the offline node is not reported on its own.
        assert!(!t.iter().any(|x| x.contains("on pve3")), "{t:#?}");
        // Critical first.
        assert_eq!(s.attention[0].severity, Severity::Critical);
    }

    #[test]
    fn failing_connection_keeps_figures_and_says_how_old() {
        let mut c = pve_conn();
        c.status = ConnStatus::Error;
        c.error = Some("pve1:8006: timed out".into());
        c.last_ok_ms = Some(NOW - 5 * 60_000);
        let s = build(&[c], &Thresholds::default(), 10, NOW);
        assert_eq!(s.guests.len(), 6);
        assert_eq!(s.attention[0].text, "lab not answering: pve1:8006: timed out (figures 5m old)");
        // Its nodes are stale, not offline.
        assert!(!texts(&s).iter().any(|x| x.contains("pve3 is offline")));
    }

    #[test]
    fn no_quorum() {
        let mut c = pve_conn();
        c.pve.as_mut().unwrap().cluster = pve::parse_cluster_status(&fixtures::data(fixtures::PVE_CLUSTER_STATUS_NO_QUORUM));
        let s = build(&[c], &Thresholds::default(), 10, NOW);
        assert!(texts(&s).contains(&"Critical nodes lab: cluster lab has no quorum".to_string()));
    }

    #[test]
    fn backups_across_pve_and_pbs() {
        let s = build(&[pve_conn(), pbs_conn()], &Thresholds::default(), 10, NOW);
        // PBS groups: vm/100 (web01), ct/200 (named after the dns guest), host/desktop.
        let ct = s.backups.iter().find(|b| b.id == "200").unwrap();
        assert_eq!(ct.name.as_deref(), Some("dns"));
        // Oldest first.
        assert_eq!(s.backups[0].id, "200");
        // 101, 102, 201 and 300 have no backup; 100 and 200 do.
        let ids: Vec<u64> = s.unprotected.iter().map(|g| g.vmid).collect();
        assert_eq!(ids, vec![101, 102, 201, 300]);
        let t = texts(&s);
        assert!(t.contains(&"Warning backups Backup of dns (ct/200) is 23d old".to_string()), "{t:#?}");
        assert!(t.contains(&"Warning storage Garbage collection on main failed".to_string()) || t.iter().any(|x| x.contains("Garbage collection on archive failed")), "{t:#?}");
        assert!(t.contains(&"Critical storage usb: datastore is not mounted".to_string()), "{t:#?}");
        // The PBS node counts towards the overview.
        let pbs = s.connections.iter().find(|c| c.name == "backup").unwrap();
        assert_eq!((pbs.nodes_up, pbs.nodes_total), (1, 1));
    }

    #[test]
    fn deleted_guest_backups_are_not_flagged() {
        let mut p = pbs_conn();
        p.pbs_slow.as_mut().unwrap().groups.push(BackupGroup {
            conn: "backup".into(),
            store: "main".into(),
            kind: "vm".into(),
            id: "999".into(),
            name: None,
            last_ms: Some(NOW - 90 * 86_400_000),
            count: 1,
            size: None,
            verified: None,
        });
        let s = build(&[pve_conn(), p.clone()], &Thresholds::default(), 10, NOW);
        assert!(!texts(&s).iter().any(|x| x.contains("vm/999")));
        // With no Proxmox VE to tell, it is flagged.
        let s = build(&[p], &Thresholds::default(), 10, NOW);
        assert!(texts(&s).iter().any(|x| x.contains("vm/999")));
    }

    #[test]
    fn unprotected_needs_backup_data() {
        // Backup lists never read: nothing is called unprotected.
        let s = build(&[pve_conn()], &Thresholds::default(), 10, NOW);
        assert!(s.unprotected.is_empty());
    }

    #[test]
    fn filling_soon() {
        let mut c = pve_conn();
        c.pve_slow = Some(pve::Slow {
            full_at: vec![(("local".into(), Some("pve1".into())), NOW + 36 * 3_600_000)],
            ..Default::default()
        });
        let s = build(&[c], &Thresholds::default(), 10, NOW);
        assert!(texts(&s).contains(&"Critical storage local on pve1 fills up in 1d".to_string()), "{:#?}", texts(&s));
    }

    #[test]
    fn snapshot_has_no_secrets() {
        let s = build(&[pve_conn(), pbs_conn()], &Thresholds::default(), 10, NOW);
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("token"));
        assert!(!json.contains("secret"));
    }
}
