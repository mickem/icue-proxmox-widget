//! The configuration file: which servers to poll, with which API token, and how often.
//!
//! The file lives in the user's profile (`%APPDATA%\pvestatus\config.toml`) and is the only
//! place a token secret is kept. Nothing in it is ever served to the widget or written to the
//! status file: the snapshot carries names, host names and figures only.

use serde::Deserialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const DEFAULT_PORT: u16 = 47610;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Proxmox VE, a single node or a cluster (pveproxy, port 8006).
    Pve,
    /// Proxmox Backup Server (port 8007).
    Pbs,
    /// Proxmox Datacenter Manager (port 8443).
    Pdm,
}

impl Kind {
    pub fn default_port(self) -> u16 {
        match self {
            Kind::Pve => 8006,
            Kind::Pbs => 8007,
            Kind::Pdm => 8443,
        }
    }

    /// The Authorization header value. PVE joins id and secret with `=`, PBS and PDM with `:`.
    pub fn authorization(self, token_id: &str, secret: &str) -> String {
        match self {
            Kind::Pve => format!("PVEAPIToken={token_id}={secret}"),
            Kind::Pbs => format!("PBSAPIToken={token_id}:{secret}"),
            Kind::Pdm => format!("PDMAPIToken={token_id}:{secret}"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Pve => "Proxmox VE",
            Kind::Pbs => "Backup Server",
            Kind::Pdm => "Datacenter Manager",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Seconds between polls of the live figures (resources, nodes, datastores, tasks).
    #[serde(default = "d_interval")]
    pub interval: u64,
    /// Seconds between polls of the slow figures (backup lists, storage history, GC / verify).
    #[serde(default = "d_slow_interval")]
    pub slow_interval: u64,
    /// Seconds a single API request may take.
    #[serde(default = "d_timeout")]
    pub timeout: u64,
    /// Where the snapshot is also written as JSON. Default: %LOCALAPPDATA%\pvestatus\status.json.
    /// Set to "" to write no file.
    #[serde(default)]
    pub status_file: Option<String>,
    #[serde(default)]
    pub attention: Thresholds,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Thresholds {
    /// Storage used percent that is worth a warning, and a critical mark.
    pub storage_warn_pct: f64,
    pub storage_crit_pct: f64,
    /// Storage that will be full within this many days is "filling soon".
    pub storage_full_days: f64,
    /// A backup group whose newest backup is older than this is flagged.
    pub backup_max_age_days: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self { storage_warn_pct: 85.0, storage_crit_pct: 95.0, storage_full_days: 14.0, backup_max_age_days: 7.0 }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            interval: d_interval(),
            slow_interval: d_slow_interval(),
            timeout: d_timeout(),
            status_file: None,
            attention: Thresholds::default(),
        }
    }
}

fn d_interval() -> u64 {
    10
}
fn d_slow_interval() -> u64 {
    300
}
fn d_timeout() -> u64 {
    10
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    /// Shown on the widget and used to pick one connection per widget.
    pub name: String,
    pub kind: Kind,
    /// One url or several (tried in order until one answers): "https://pve1:8006".
    /// A bare host or host:port is https; the port defaults to the product's.
    pub url: UrlList,
    /// user@realm!tokenname
    pub token_id: String,
    /// The token secret. Prefer token_file.
    #[serde(default)]
    pub token_secret: Option<String>,
    /// A file holding only the secret; read at every poll, wins over token_secret.
    #[serde(default)]
    pub token_file: Option<PathBuf>,
    /// PEM file with the CA that signed the server certificate (e.g. pve-root-ca.pem).
    #[serde(default)]
    pub ca: Option<PathBuf>,
    /// SHA-256 fingerprint of the server certificate, as the Proxmox GUI shows it
    /// ("AB:CD:..."). When set, the certificate is accepted if, and only if, it matches.
    #[serde(default)]
    pub fingerprint: Option<String>,
    /// Accept any certificate. For a lab on a trusted network only.
    #[serde(default)]
    pub insecure: bool,
    /// Skip this connection without deleting it.
    #[serde(default)]
    pub disabled: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum UrlList {
    One(String),
    Many(Vec<String>),
}

impl UrlList {
    pub fn items(&self) -> Vec<String> {
        match self {
            UrlList::One(s) => s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
            UrlList::Many(v) => v.iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub settings: Settings,
    #[serde(default, rename = "connection")]
    pub connections: Vec<Connection>,
}

/// One API endpoint after parsing: always https.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    /// Path prefix for an API behind a path-routing reverse proxy; /api2/json is appended.
    pub base_path: String,
}

impl Endpoint {
    pub fn host_port(&self) -> String {
        let h = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        format!("{h}:{}", self.port)
    }
    pub fn base_url(&self) -> String {
        format!("https://{}{}", self.host_port(), self.base_path)
    }
    pub fn api_url(&self, api_path: &str) -> String {
        format!("{}/api2/json{}", self.base_url(), api_path)
    }
}

/// Parses "https://host:8006[/prefix]" (or a bare "host" / "host:port") into an endpoint.
/// http:// is refused: the token must not cross the network in cleartext.
pub fn parse_url(input: &str, default_port: u16) -> Result<Endpoint, String> {
    let url = input.trim();
    if url.is_empty() {
        return Err("empty url".into());
    }
    let rest = match url.find("://") {
        Some(i) => {
            if !url[..i].eq_ignore_ascii_case("https") {
                return Err(format!("'{url}' is not https: Proxmox APIs are https only, and the token must not be sent in cleartext"));
            }
            &url[i + 3..]
        }
        None => url,
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let mut base_path = path.trim_end_matches('/').to_string();
    if let Some(p) = base_path.strip_suffix("/api2/json") {
        base_path = p.to_string();
    }
    if authority.contains('@') {
        return Err(format!("'{url}' carries user information: put the token in token_id / token_secret"));
    }
    let (host, port) = if let Some(after) = authority.strip_prefix('[') {
        let close = after.find(']').ok_or_else(|| format!("'{url}' has an unterminated IPv6 literal"))?;
        let host = &after[..close];
        let tail = &after[close + 1..];
        let port = match tail.strip_prefix(':') {
            Some(p) => Some(p),
            None if tail.is_empty() => None,
            None => return Err(format!("'{url}' has an invalid port")),
        };
        (host.to_string(), port)
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) if !h.contains(':') => (h.to_string(), Some(p)),
            _ => (authority.to_string(), None),
        }
    };
    if host.is_empty() {
        return Err(format!("'{url}' has no host"));
    }
    let port = match port {
        None => default_port,
        Some(p) => p.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| format!("'{url}' has an invalid port '{p}'"))?,
    };
    Ok(Endpoint { host, port, base_path })
}

/// Normalises a certificate fingerprint to 32 raw bytes: accepts "AB:CD:..", "abcd..", spaces.
pub fn parse_fingerprint(s: &str) -> Result<Vec<u8>, String> {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    let stripped: String = s.chars().filter(|c| !matches!(c, ':' | ' ' | '-')).collect();
    if hex.len() != 64 || stripped.len() != 64 {
        return Err(format!("fingerprint '{s}' is not a SHA-256 fingerprint (64 hex digits)"));
    }
    (0..32).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|e| e.to_string())).collect()
}

impl Connection {
    pub fn endpoints(&self) -> Result<Vec<Endpoint>, String> {
        let items = self.url.items();
        if items.is_empty() {
            return Err("no url".into());
        }
        items.iter().map(|u| parse_url(u, self.kind.default_port())).collect()
    }

    /// The secret, read now (a token file may be rotated while the daemon runs).
    pub fn secret(&self) -> Result<String, String> {
        if let Some(path) = &self.token_file {
            let s = fs::read_to_string(path).map_err(|e| format!("cannot read token_file {}: {e}", path.display()))?;
            let s = s.trim().to_string();
            if s.is_empty() {
                return Err(format!("token_file {} is empty", path.display()));
            }
            return Ok(s);
        }
        match &self.token_secret {
            Some(s) if !s.trim().is_empty() => Ok(s.trim().to_string()),
            _ => Err("no token_secret or token_file".into()),
        }
    }
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        let cfg: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn load(path: &Path) -> Result<Config, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Config::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn validate(&self) -> Result<(), String> {
        let mut names = std::collections::HashSet::new();
        for c in &self.connections {
            if c.name.trim().is_empty() {
                return Err("a connection has an empty name".into());
            }
            if !names.insert(c.name.to_lowercase()) {
                return Err(format!("two connections are named '{}'", c.name));
            }
            if !c.token_id.contains('!') {
                return Err(format!("connection '{}': token_id must look like user@realm!tokenname", c.name));
            }
            c.endpoints().map_err(|e| format!("connection '{}': {e}", c.name))?;
            if let Some(f) = &c.fingerprint {
                parse_fingerprint(f).map_err(|e| format!("connection '{}': {e}", c.name))?;
            }
        }
        if self.settings.interval < 2 {
            return Err("settings.interval must be at least 2 seconds".into());
        }
        Ok(())
    }

    pub fn active(&self) -> impl Iterator<Item = &Connection> {
        self.connections.iter().filter(|c| !c.disabled)
    }

    pub fn status_file(&self) -> Option<PathBuf> {
        match &self.settings.status_file {
            Some(s) if s.is_empty() => None,
            Some(s) => Some(PathBuf::from(s)),
            None => default_status_file().ok(),
        }
    }
}

fn env_dir(var: &str) -> io::Result<PathBuf> {
    std::env::var_os(var).map(PathBuf::from).ok_or_else(|| io::Error::other(format!("{var} is not set")))
}

pub fn default_config_path() -> io::Result<PathBuf> {
    let base = env_dir("APPDATA").or_else(|_| env_dir("HOME").map(|h| h.join(".config")))?;
    Ok(base.join("pvestatus").join("config.toml"))
}

pub fn default_status_file() -> io::Result<PathBuf> {
    let base = env_dir("LOCALAPPDATA").or_else(|_| env_dir("HOME").map(|h| h.join(".cache")))?;
    Ok(base.join("pvestatus").join("status.json"))
}

pub const TEMPLATE: &str = r#"# pvestatus configuration: the Proxmox servers the Xeneon Edge widget shows.
#
# Each [[connection]] is one Proxmox VE server or cluster, Backup Server or Datacenter Manager.
# Use an API token with read-only rights (the PVEAuditor role on / for Proxmox VE; Audit on /
# for Backup Server and Datacenter Manager). The token secret stays in this file, or in a file
# of its own (token_file); it is never served to the widget nor written to the status file.
#
# Certificates: a default Proxmox install uses a self-signed certificate. Either point `ca` at
# the cluster CA (copy /etc/pve/pve-root-ca.pem from a node), or set `fingerprint` to the
# certificate fingerprint the web GUI shows under Node > Certificates (PBS: Dashboard >
# Show Fingerprint). `insecure = true` accepts any certificate: trusted lab networks only.

[settings]
interval = 10          # seconds between polls of the live figures
slow_interval = 300    # seconds between polls of backup lists, storage history, GC and verify
timeout = 10           # seconds per API request
# status_file = ""     # also write the snapshot here; "" for none (default %LOCALAPPDATA%\pvestatus\status.json)

[settings.attention]
storage_warn_pct = 85
storage_crit_pct = 95
storage_full_days = 14
backup_max_age_days = 7

[[connection]]
name = "homelab"
kind = "pve"                                   # pve, pbs or pdm
url = "https://pve1.lan:8006, https://pve2.lan:8006"   # tried in order
token_id = "monitor@pve!edge"
token_secret = "00000000-0000-0000-0000-000000000000"
# token_file = 'C:\Users\me\pve-token.txt'
fingerprint = "AB:CD:..."

# [[connection]]
# name = "backup"
# kind = "pbs"
# url = "https://pbs.lan:8007"
# token_id = "monitor@pbs!edge"
# token_secret = "..."
# fingerprint = "..."

# [[connection]]
# name = "pdm"
# kind = "pdm"
# url = "https://pdm.lan:8443"
# token_id = "monitor@pdm!edge"
# token_secret = "..."
# fingerprint = "..."
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_urls() {
        assert_eq!(parse_url("pve1", 8006).unwrap().base_url(), "https://pve1:8006");
        assert_eq!(parse_url("https://pve1:443/", 8006).unwrap().base_url(), "https://pve1:443");
        assert_eq!(parse_url("https://pbs.lan/proxy/api2/json", 8007).unwrap().api_url("/version"), "https://pbs.lan:8007/proxy/api2/json/version");
        assert_eq!(parse_url("[fd00::1]:8006", 8006).unwrap().host, "fd00::1");
        assert_eq!(parse_url("HTTPS://x:1", 8006).unwrap().port, 1);
        assert!(parse_url("http://pve1:8006", 8006).is_err());
        assert!(parse_url("https://user:pw@pve1", 8006).is_err());
        assert!(parse_url("https://pve1:99999", 8006).is_err());
        assert!(parse_url("https://:8006", 8006).is_err());
    }

    #[test]
    fn parses_fingerprints() {
        let fp = "AB:".repeat(31) + "AB";
        assert_eq!(parse_fingerprint(&fp).unwrap(), vec![0xab; 32]);
        assert!(parse_fingerprint("AB:CD").is_err());
        assert!(parse_fingerprint(&("ZZ:".repeat(31) + "ZZ")).is_err());
    }

    #[test]
    fn authorization_headers_differ_per_product() {
        assert_eq!(Kind::Pve.authorization("a@pve!t", "s"), "PVEAPIToken=a@pve!t=s");
        assert_eq!(Kind::Pbs.authorization("a@pbs!t", "s"), "PBSAPIToken=a@pbs!t:s");
        assert_eq!(Kind::Pdm.authorization("a@pdm!t", "s"), "PDMAPIToken=a@pdm!t:s");
    }

    #[test]
    fn config_roundtrip() {
        let cfg = Config::parse(
            r#"
            [settings]
            interval = 5
            [[connection]]
            name = "lab"
            kind = "pve"
            url = "pve1, pve2:8443"
            token_id = "u@pve!t"
            token_secret = "x"
            [[connection]]
            name = "pbs"
            kind = "pbs"
            url = ["https://pbs"]
            token_id = "u@pbs!t"
            token_secret = "y"
            insecure = true
            "#,
        )
        .unwrap();
        assert_eq!(cfg.settings.interval, 5);
        assert_eq!(cfg.settings.attention.backup_max_age_days, 7.0);
        let eps = cfg.connections[0].endpoints().unwrap();
        assert_eq!(eps[1].port, 8443);
        assert_eq!(cfg.connections[1].endpoints().unwrap()[0].port, 8007);
    }

    #[test]
    fn config_rejects_mistakes() {
        let base = |extra: &str| format!("[[connection]]\nname='a'\nkind='pve'\nurl='h'\ntoken_secret='x'\n{extra}");
        assert!(Config::parse(&base("token_id='nobang'")).unwrap_err().contains("token_id"));
        assert!(Config::parse(&base("token_id='u@pve!t'\nbogus=1")).is_err());
        let dup = base("token_id='u@pve!t'\n") + "[[connection]]\nname='A'\nkind='pbs'\nurl='h'\ntoken_id='u@pbs!t'\ntoken_secret='x'\n";
        assert!(Config::parse(&dup).unwrap_err().contains("two connections"));
    }

    #[test]
    fn template_parses() {
        // The template has a placeholder fingerprint; everything else must be valid.
        let t = TEMPLATE.replace("fingerprint = \"AB:CD:...\"", "");
        let cfg = Config::parse(&t).unwrap();
        assert_eq!(cfg.connections.len(), 1);
    }
}
