//! Canned API answers for the unit tests and `serve --demo`, in the shape the servers return them, envelope
//! included. The Proxmox VE ones are those of CheckProxmox (nscp/modules/CheckProxmox/
//! pve_payloads.hpp); names and figures are made up.

use serde_json::Value;

/// The `data` of an answer, as Client::get returns it.
pub fn data(s: &str) -> Value {
    let v: Value = serde_json::from_str(s).expect("fixture is JSON");
    v.get("data").cloned().unwrap_or(v)
}

pub const PVE_CLUSTER_STATUS_PVE3_OFFLINE: &str = r#"{"data":[
  {"id":"cluster","name":"prod","nodes":3,"quorate":1,"type":"cluster","version":7},
  {"id":"node/pve1","ip":"10.0.0.11","level":"","local":1,"name":"pve1","nodeid":1,"online":1,"type":"node"},
  {"id":"node/pve2","ip":"10.0.0.12","level":"","local":0,"name":"pve2","nodeid":2,"online":1,"type":"node"},
  {"id":"node/pve3","ip":"10.0.0.13","level":"","local":0,"name":"pve3","nodeid":3,"online":0,"type":"node"}
]}"#;

pub const PVE_CLUSTER_STATUS_NO_QUORUM: &str = r#"{"data":[
  {"id":"cluster","name":"lab","nodes":2,"quorate":0,"type":"cluster","version":3},
  {"id":"node/pve-a","ip":"192.168.10.21","level":"","local":1,"name":"pve-a","nodeid":1,"online":1,"type":"node"},
  {"id":"node/pve-b","ip":"192.168.10.22","level":"","local":0,"name":"pve-b","nodeid":2,"online":0,"type":"node"}
]}"#;

pub const PVE_CLUSTER_STATUS_STANDALONE: &str = r#"{"data":[
  {"id":"node/pve","ip":"192.168.1.10","level":"","local":1,"name":"pve","nodeid":0,"online":1,"type":"node"}
]}"#;

/// /cluster/resources without a type filter: the vm, node and storage answers of
/// CheckProxmox's fixtures in one list.
pub const PVE_RESOURCES_ALL: &str = r#"{"data":[
  {"cpu":0.2512,"disk":0,"diskread":5368709120,"diskwrite":2147483648,"hastate":"started","id":"qemu/100","maxcpu":4,"maxdisk":34359738368,
   "maxmem":8589934592,"mem":4294967296,"name":"web01","netin":123456789,"netout":987654321,"node":"pve1","pool":"production","status":"running",
   "tags":"prod;web","template":0,"type":"qemu","uptime":86400,"vmid":100},
  {"cpu":0,"disk":0,"diskread":0,"diskwrite":0,"id":"qemu/101","maxcpu":8,"maxdisk":107374182400,"maxmem":17179869184,"mem":0,"name":"db01",
   "netin":0,"netout":0,"node":"pve1","status":"stopped","template":0,"type":"qemu","uptime":0,"vmid":101},
  {"cpu":0.0312,"disk":0,"diskread":1024,"diskwrite":2048,"id":"qemu/102","lock":"backup","maxcpu":2,"maxdisk":53687091200,"maxmem":4294967296,
   "mem":1073741824,"name":"files","netin":10,"netout":20,"node":"pve1","status":"running","template":0,"type":"qemu","uptime":300,"vmid":102},
  {"cpu":0,"disk":0,"diskread":0,"diskwrite":0,"id":"qemu/9000","maxcpu":2,"maxdisk":10737418240,"maxmem":2147483648,"mem":0,
   "name":"debian-13-tmpl","netin":0,"netout":0,"node":"pve1","status":"stopped","template":1,"type":"qemu","uptime":0,"vmid":9000},
  {"cpu":0.0021,"disk":1073741824,"diskread":0,"diskwrite":0,"id":"lxc/200","maxcpu":2,"maxdisk":8589934592,"maxmem":2147483648,"mem":104857600,
   "name":"dns","netin":0,"netout":0,"node":"pve2","status":"running","template":0,"type":"lxc","uptime":3600,"vmid":200},
  {"cpu":0,"disk":0,"diskread":0,"diskwrite":0,"hastate":"error","id":"lxc/201","maxcpu":1,"maxdisk":8589934592,"maxmem":1073741824,"mem":0,
   "name":"mail","netin":0,"netout":0,"node":"pve2","status":"stopped","template":0,"type":"lxc","uptime":0,"vmid":201},
  {"id":"qemu/300","name":"legacy","node":"pve3","status":"unknown","type":"qemu","vmid":300},
  {"cgroup-mode":2,"cpu":0.0412,"disk":12000000000,"id":"node/pve1","level":"","maxcpu":16,"maxdisk":100000000000,"maxmem":68719476736,
   "mem":21474836480,"node":"pve1","status":"online","type":"node","uptime":1209600},
  {"cgroup-mode":2,"cpu":0.3518,"disk":30000000000,"id":"node/pve2","level":"","maxcpu":16,"maxdisk":100000000000,"maxmem":68719476736,
   "mem":63350767616,"node":"pve2","status":"online","type":"node","uptime":86400},
  {"id":"node/pve3","maxcpu":8,"node":"pve3","status":"offline","type":"node"},
  {"content":"images,rootdir","disk":4000000000000,"id":"storage/pve1/ceph-vm","maxdisk":10000000000000,"node":"pve1","plugintype":"rbd",
   "shared":1,"status":"available","storage":"ceph-vm","type":"storage"},
  {"content":"iso,vztmpl,backup","disk":20000000000,"id":"storage/pve1/local","maxdisk":100000000000,"node":"pve1","plugintype":"dir",
   "shared":0,"status":"available","storage":"local","type":"storage"},
  {"content":"images,rootdir","disk":300000000000,"id":"storage/pve1/local-lvm","maxdisk":1000000000000,"node":"pve1","plugintype":"lvmthin",
   "shared":0,"status":"available","storage":"local-lvm","type":"storage"},
  {"content":"backup","disk":7000000000000,"id":"storage/pve1/nfs-backup","maxdisk":8000000000000,"node":"pve1","plugintype":"nfs",
   "shared":1,"status":"available","storage":"nfs-backup","type":"storage"},
  {"content":"images,rootdir","disk":4000000000000,"id":"storage/pve2/ceph-vm","maxdisk":10000000000000,"node":"pve2","plugintype":"rbd",
   "shared":1,"status":"available","storage":"ceph-vm","type":"storage"},
  {"content":"iso,vztmpl,backup","disk":85000000000,"id":"storage/pve2/local","maxdisk":100000000000,"node":"pve2","plugintype":"dir",
   "shared":0,"status":"available","storage":"local","type":"storage"},
  {"content":"images,rootdir","disk":920000000000,"id":"storage/pve2/local-lvm","maxdisk":1000000000000,"node":"pve2","plugintype":"lvmthin",
   "shared":0,"status":"available","storage":"local-lvm","type":"storage"},
  {"content":"backup","disk":7000000000000,"id":"storage/pve2/nfs-backup","maxdisk":8000000000000,"node":"pve2","plugintype":"nfs",
   "shared":1,"status":"available","storage":"nfs-backup","type":"storage"},
  {"content":"images,rootdir","id":"storage/pve3/ceph-vm","node":"pve3","plugintype":"rbd","shared":1,"status":"unknown","storage":"ceph-vm",
   "type":"storage"},
  {"content":"iso,vztmpl,backup","id":"storage/pve3/local","node":"pve3","plugintype":"dir","shared":0,"status":"unknown","storage":"local",
   "type":"storage"},
  {"content":"images,rootdir","id":"storage/pve3/local-lvm","node":"pve3","plugintype":"lvmthin","shared":0,"status":"unknown",
   "storage":"local-lvm","type":"storage"},
  {"content":"backup","id":"storage/pve3/nfs-backup","node":"pve3","plugintype":"nfs","shared":1,"status":"unknown","storage":"nfs-backup",
   "type":"storage"},
  {"id":"pool/production","pool":"production","type":"pool"}
]}"#;

pub const PVE_CLUSTER_TASKS: &str = r#"{"data":[
  {"endtime":1764990100,"id":"100","node":"pve1","saved":"1","starttime":1764990000,"status":"OK","type":"vzdump",
   "upid":"UPID:pve1:00001234:0000ABCD:69333C70:vzdump:100:root@pam:","user":"root@pam"},
  {"endtime":1764993700,"id":"201","node":"pve2","saved":"1","starttime":1764993600,"status":"startup for container '201' failed","type":"vzstart",
   "upid":"UPID:pve2:00001235:0000ABCE:69334A80:vzstart:201:root@pam:","user":"root@pam"},
  {"id":"","node":"pve1","starttime":1764997200,"type":"aptupdate","upid":"UPID:pve1:00001236:0000ABCF:69335890:aptupdate::root@pam:","user":"root@pam"}
]}"#;

pub const PVE_BACKUP_CONTENT: &str = r#"{"data":[
  {"content":"backup","ctime":1764800000,"format":"pbs-vm","notes":"web01","size":34359738368,"subtype":"qemu",
   "volid":"nfs-backup:backup/vzdump-qemu-100-2025_12_03-22_13_20.vma.zst","vmid":100},
  {"content":"backup","ctime":1764900000,"format":"pbs-vm","notes":"web01\nnightly","size":34359738368,"subtype":"qemu",
   "verification":{"state":"ok","upid":"UPID:x"},"volid":"nfs-backup:backup/vzdump-qemu-100-2025_12_05-02_00_00.vma.zst","vmid":100},
  {"content":"backup","ctime":1764000000,"format":"tar.zst","size":1073741824,
   "volid":"nfs-backup:backup/vzdump-lxc-200-2025_11_24-16_00_00.tar.zst","vmid":200}
]}"#;

pub const PBS_NODE_STATUS: &str = r#"{"data":{
  "cpu":0.031,"wait":0.001,"uptime":864000,"loadavg":[0.1,0.2,0.3],
  "memory":{"total":16000000000,"used":4000000000,"free":12000000000},
  "root":{"total":64000000000,"used":16000000000,"avail":48000000000},
  "swap":{"total":0,"used":0,"free":0},
  "cpuinfo":{"model":"Intel(R) N100","cpus":8,"sockets":1},
  "kversion":"Linux 6.14.8-2-pve","info":{"fingerprint":"AB:CD"}
}}"#;

pub const PBS_DATASTORE_USAGE: &str = r#"{"data":[
  {"store":"main","total":4000000000000,"used":3000000000000,"avail":1000000000000,"history-start":1764000000,"history-delta":86400,
   "history":[0.7,0.71,null,0.73],"estimated-full-date":1767000000,
   "gc-status":{"last-run-state":"ok","last-run-endtime":1764990000,"next-run":1765076400}},
  {"store":"archive","total":8000000000000,"used":1000000000000,"avail":7000000000000,"estimated-full-date":0,
   "gc-status":{"last-run-state":"TASK ERROR: unable to read chunk","last-run-endtime":1764990000}},
  {"store":"usb","error":"datastore is not mounted"}
]}"#;

pub const PBS_TASKS: &str = r#"{"data":[
  {"upid":"UPID:pbs1:1:2:3:garbage_collection:main:root@pam:","node":"pbs1","starttime":1764980000,"endtime":1764980500,
   "worker_type":"garbage_collection","worker_id":"main","user":"root@pam","status":"unable to read chunk"},
  {"upid":"UPID:pbs1:1:2:4:verificationjob:main:v-1:root@pam:","node":"pbs1","starttime":1764970000,"endtime":1764975000,
   "worker_type":"verificationjob","worker_id":"main:v-1234","user":"root@pam","status":"OK"},
  {"upid":"UPID:pbs1:1:2:5:backup:main:vm/100:edge@pbs!x:","node":"pbs1","starttime":1764990000,
   "worker_type":"backup","worker_id":"main:vm/100","user":"edge@pbs!x"},
  {"upid":"UPID:pbs1:1:2:6:prune:main:edge@pbs:","node":"pbs1","starttime":1764960000,"endtime":1764960100,
   "worker_type":"prune","worker_id":"main","user":"root@pam","status":"WARNINGS: 1"}
]}"#;

pub const PBS_GROUPS: &str = r#"{"data":[
  {"backup-type":"vm","backup-id":"100","last-backup":1764900000,"backup-count":14,"owner":"root@pam","comment":"web01","files":["index.json.blob"]},
  {"backup-type":"ct","backup-id":"200","last-backup":1763000000,"backup-count":3,"owner":"root@pam"},
  {"backup-type":"host","backup-id":"desktop","last-backup":1764950000,"backup-count":30,"owner":"me@pbs"}
]}"#;

pub const PDM_REMOTES: &str = r#"{"data":[
  {"id":"home","type":"pve","nodes":[{"hostname":"pve1.lan"}],"authid":"pdm@pve!pdm"},
  {"id":"office","type":"pve","nodes":[{"hostname":"10.1.0.5"}],"authid":"pdm@pve!pdm"},
  {"id":"backup","type":"pbs","nodes":[{"hostname":"pbs.lan"}],"authid":"pdm@pbs!pdm"},
  {"id":"new","type":"pve","nodes":[{"hostname":"pve9.lan"}],"authid":"pdm@pve!pdm"}
]}"#;

pub const PDM_RESOURCES: &str = r#"{"data":[
  {"remote":"home","error":null,"resources":[
    {"type":"node","id":"remote/home/node/pve1","node":"pve1","status":"online","cpu":0.1,"maxcpu":8},
    {"type":"node","id":"remote/home/node/pve2","node":"pve2","status":"offline"},
    {"type":"qemu","id":"remote/home/guest/100","vmid":100,"status":"running","template":false},
    {"type":"lxc","id":"remote/home/guest/200","vmid":200,"status":"stopped","template":false},
    {"type":"qemu","id":"remote/home/guest/9000","vmid":9000,"status":"stopped","template":true},
    {"type":"storage","id":"remote/home/storage/pve1/local","status":"available"}
  ]},
  {"remote":"office","error":"connection timed out","resources":[]},
  {"remote":"backup","resources":[
    {"type":"pbs-node","id":"remote/backup/node/localhost","name":"pbs"},
    {"type":"pbs-datastore","id":"remote/backup/datastore/main","name":"main"}
  ]}
]}"#;
