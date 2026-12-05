//! Proxmox Datacenter Manager.
//!
//!   live: GET /version, /remotes/remote (or /remotes on 1.0), /resources/list
//!
//! /resources/list answers one entry per remote: `{remote, error, resources: [...]}`, each
//! resource tagged with a `type` ("node"/"pve-node", "qemu", "lxc", "pbs-node",
//! "pbs-datastore", "pve-storage", ...). The parser keys on the parts of those names that have
//! stayed put across releases, so a renamed tag degrades a count rather than the connection.

use crate::client::{ApiResult, Client};
use crate::model::*;
use serde_json::Value;

#[derive(Debug, Default, Clone)]
pub struct Live {
    pub version: Option<String>,
    pub remotes: Vec<Remote>,
    pub warnings: Vec<String>,
}

/// /remotes: [{id, type}] -> (name, kind)
pub fn parse_remote_list(d: &Value) -> Vec<(String, Option<String>)> {
    array(d)
        .iter()
        .filter_map(|r| Some((str_of(r, "id").or_else(|| str_of(r, "remote"))?, str_of(r, "type"))))
        .collect()
}

pub fn parse_resources(conn: &str, d: &Value, listed: &[(String, Option<String>)]) -> Vec<Remote> {
    let mut out: Vec<Remote> = Vec::new();
    for entry in array(d) {
        let Some(name) = str_of(entry, "remote") else { continue };
        let error = str_of(entry, "error");
        let mut r = Remote {
            conn: conn.to_string(),
            kind: listed.iter().find(|(n, _)| *n == name).and_then(|(_, k)| k.clone()),
            name,
            reachable: error.is_none(),
            error,
            nodes_up: 0,
            nodes_total: 0,
            guests_running: 0,
            guests_total: 0,
        };
        let mut saw_pbs = false;
        let mut saw_pve = false;
        for res in array(entry.get("resources").unwrap_or(&Value::Null)) {
            let t = res.get("type").or_else(|| res.get("resource-type")).and_then(Value::as_str).unwrap_or("");
            let status = res.get("status").and_then(Value::as_str);
            if t.starts_with("pbs") {
                saw_pbs = true;
            } else if !t.is_empty() {
                saw_pve = true;
            }
            if t.contains("node") {
                r.nodes_total += 1;
                // A PBS node resource has no status: it answered, so it is up.
                if matches!(status, Some("online") | None) {
                    r.nodes_up += 1;
                }
            } else if t == "qemu" || t == "lxc" || t.ends_with("-qemu") || t.ends_with("-lxc") {
                if flag_of(res, "template") {
                    continue;
                }
                r.guests_total += 1;
                if status == Some("running") {
                    r.guests_running += 1;
                }
            }
        }
        if r.kind.is_none() {
            r.kind = if saw_pbs { Some("pbs".into()) } else if saw_pve { Some("pve".into()) } else { None };
        }
        out.push(r);
    }
    // Remotes the list knows about but the resource cache has nothing for yet.
    for (name, kind) in listed {
        if !out.iter().any(|r| r.name == *name) {
            out.push(Remote {
                conn: conn.to_string(),
                name: name.clone(),
                kind: kind.clone(),
                reachable: false,
                error: Some("no data from this remote yet".into()),
                nodes_up: 0,
                nodes_total: 0,
                guests_running: 0,
                guests_total: 0,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub async fn poll_live(c: &Client, conn: &str) -> ApiResult<Live> {
    let version = c.get("/version").await?;
    let mut warnings = Vec::new();
    let listed = match c.get("/remotes/remote").await {
        Ok(d) => parse_remote_list(&d),
        Err(e) if e.is_missing() => match c.get("/remotes").await {
            Ok(d) => parse_remote_list(&d),
            Err(e) => {
                warnings.push(format!("remote list: {e}"));
                Vec::new()
            }
        },
        Err(e) => {
            warnings.push(format!("remote list: {e}"));
            Vec::new()
        }
    };
    let resources = c.get("/resources/list").await?;
    Ok(Live {
        version: str_of(&version, "version"),
        remotes: parse_resources(conn, &resources, &listed),
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    #[test]
    fn remotes_with_counts() {
        let listed = parse_remote_list(&fixtures::data(fixtures::PDM_REMOTES));
        assert_eq!(listed.len(), 4);
        let r = parse_resources("pdm", &fixtures::data(fixtures::PDM_RESOURCES), &listed);
        assert_eq!(r.len(), 4);
        let home = r.iter().find(|x| x.name == "home").unwrap();
        assert!(home.reachable);
        assert_eq!((home.nodes_up, home.nodes_total), (1, 2));
        assert_eq!((home.guests_running, home.guests_total), (1, 2));
        assert_eq!(home.kind.as_deref(), Some("pve"));
        let office = r.iter().find(|x| x.name == "office").unwrap();
        assert!(!office.reachable);
        assert!(office.error.as_deref().unwrap().contains("timed out"));
        let pbs = r.iter().find(|x| x.name == "backup").unwrap();
        assert_eq!(pbs.kind.as_deref(), Some("pbs"));
        assert_eq!((pbs.nodes_up, pbs.nodes_total), (1, 1));
        let new = r.iter().find(|x| x.name == "new").unwrap();
        assert!(!new.reachable);
    }
}
