//! Made-up figures for `pvestatus serve --demo`: the test fixtures, assembled the way a poll
//! would. The clock is that of the fixtures; the widget follows the snapshot's `now_ms`.

use crate::config::{Kind, Thresholds};
use crate::fixtures::{self, data};
use crate::model::{ConnStatus, Snapshot};
use crate::snapshot::{self, ConnState};
use crate::{pbs, pdm, pve};

const NOW: u64 = 1_765_000_000_000;

pub fn snapshot(_real_now: u64) -> Snapshot {
    let mut lab = ConnState::new("homelab", Kind::Pve, "pve1.lan");
    let (nodes, guests, storage) = pve::parse_resources("homelab", &data(fixtures::PVE_RESOURCES_ALL));
    let mut nodes = nodes;
    for n in nodes.iter_mut().filter(|n| n.online) {
        n.load = Some([0.42, 0.55, 0.61]);
        n.version = Some("9.0.3".into());
    }
    lab.status = ConnStatus::Ok;
    lab.last_ok_ms = Some(NOW - 3_000);
    lab.pve = Some(pve::Live {
        version: Some("9.0.3".into()),
        cluster: pve::parse_cluster_status(&data(fixtures::PVE_CLUSTER_STATUS_PVE3_OFFLINE)),
        nodes,
        guests,
        storage,
        tasks: pve::parse_tasks("homelab", &data(fixtures::PVE_CLUSTER_TASKS)),
        warnings: vec![],
    });
    lab.pve_slow = Some(pve::Slow {
        backups: pve::parse_backup_content("homelab", "nfs-backup", &data(fixtures::PVE_BACKUP_CONTENT)),
        full_at: vec![(("local".into(), Some("pve2".into())), NOW + 9 * 86_400_000)],
        warnings: vec![],
    });

    let mut backup = ConnState::new("backup", Kind::Pbs, "pbs.lan");
    backup.status = ConnStatus::Ok;
    backup.last_ok_ms = Some(NOW - 5_000);
    backup.pbs = Some(pbs::Live {
        version: Some("4.0.14".into()),
        node: Some(pbs::parse_node_status("backup", "pbs1", &data(fixtures::PBS_NODE_STATUS))),
        // The unmounted USB datastore of the fixtures is left out: the demo should look like a
        // homelab with a few things to look at, not a wall of red.
        stores: pbs::parse_datastore_usage("backup", &data(fixtures::PBS_DATASTORE_USAGE), NOW)
            .into_iter()
            .filter(|s| s.error.is_none())
            .collect(),
        tasks: pbs::parse_tasks("backup", &data(fixtures::PBS_TASKS)),
        warnings: vec![],
    });
    backup.pbs_slow = Some(pbs::Slow {
        groups: pbs::parse_groups("backup", "main", &data(fixtures::PBS_GROUPS)),
        ..Default::default()
    });

    let mut dm = ConnState::new("datacenter", Kind::Pdm, "pdm.lan");
    dm.status = ConnStatus::Ok;
    dm.last_ok_ms = Some(NOW - 2_000);
    // Likewise the remote that never answered.
    let listed: Vec<_> =
        pdm::parse_remote_list(&data(fixtures::PDM_REMOTES)).into_iter().filter(|(n, _)| n != "new").collect();
    dm.pdm = Some(pdm::Live {
        version: Some("1.0.1".into()),
        remotes: pdm::parse_resources("datacenter", &data(fixtures::PDM_RESOURCES), &listed),
        warnings: vec![],
    });

    let mut offsite = ConnState::new("offsite", Kind::Pbs, "offsite.example.net");
    offsite.status = ConnStatus::Error;
    offsite.error = Some("offsite.example.net:8007: timed out".into());
    offsite.last_ok_ms = Some(NOW - 42 * 60_000);
    offsite.last_try_ms = Some(NOW - 4_000);

    snapshot::build(&[lab, backup, dm, offsite], &Thresholds::default(), 10, NOW)
}

#[cfg(test)]
mod tests {
    #[test]
    fn demo_builds() {
        let s = super::snapshot(0);
        assert_eq!(s.connections.len(), 4);
        assert!(!s.attention.is_empty());
    }
}
