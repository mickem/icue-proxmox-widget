//! The API client: one per connection. GETs an API path from the first endpoint that answers,
//! unwraps the `{"data": ...}` envelope, and turns failures into messages that never carry
//! the token.

use crate::config::{Connection, Endpoint, Kind, parse_fingerprint};
use rustls::{
    DigitallySignedStruct, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Duration};

pub struct Client {
    kind: Kind,
    conn: Connection,
    endpoints: Vec<Endpoint>,
    http: reqwest::Client,
    /// The endpoint that answered last; tried first next time.
    preferred: std::sync::atomic::AtomicUsize,
}

#[derive(Debug, Clone)]
pub enum ApiError {
    /// No endpoint answered at all.
    Unreachable(String),
    /// The server answered with a non-2xx status.
    Http { status: u16, reason: String, path: String },
    /// The answer was not the JSON we expected.
    Bad(String),
    /// Configuration problem (secret missing, CA file unreadable...).
    Config(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Unreachable(m) => write!(f, "{m}"),
            ApiError::Http { status: 401, .. } => {
                write!(f, "401 authentication failed: check token_id and the token secret")
            }
            ApiError::Http { status: 403, reason, path } => {
                write!(f, "403 permission denied for {path}: {reason} (grant the token the Audit role)")
            }
            ApiError::Http { status, reason, path } => write!(f, "HTTP {status} {reason} for {path}"),
            ApiError::Bad(m) => write!(f, "unexpected answer: {m}"),
            ApiError::Config(m) => write!(f, "{m}"),
        }
    }
}

impl ApiError {
    /// 404 / 501 mean "this server does not have that endpoint" (an older release): callers
    /// fall back or skip that figure instead of failing the connection.
    pub fn is_missing(&self) -> bool {
        matches!(self, ApiError::Http { status: 404 | 501, .. })
    }
    pub fn is_forbidden(&self) -> bool {
        matches!(self, ApiError::Http { status: 403, .. })
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

impl Client {
    pub fn new(conn: &Connection, timeout: Duration) -> Result<Client, String> {
        let endpoints = conn.endpoints()?;
        let tls = tls_config(conn)?;
        let http = reqwest::Client::builder()
            .use_preconfigured_tls(tls)
            .timeout(timeout)
            .connect_timeout(timeout.min(Duration::from_secs(5)))
            .user_agent(concat!("pvestatus/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Client {
            kind: conn.kind,
            conn: conn.clone(),
            endpoints,
            http,
            preferred: Default::default(),
        })
    }

    /// The host the widget shows: the endpoint that answered last.
    pub fn host(&self) -> String {
        let i = self.preferred.load(std::sync::atomic::Ordering::Relaxed);
        self.endpoints.get(i).map(|e| e.host.clone()).unwrap_or_default()
    }

    /// GET an API path (below /api2/json, with its query string) and return `data`.
    pub async fn get(&self, path: &str) -> ApiResult<Value> {
        let secret = self.conn.secret().map_err(ApiError::Config)?;
        let auth = self.kind.authorization(&self.conn.token_id, &secret);
        let n = self.endpoints.len();
        let start = self.preferred.load(std::sync::atomic::Ordering::Relaxed);
        let mut failures = Vec::new();
        for k in 0..n {
            let i = (start + k) % n;
            let ep = &self.endpoints[i];
            let res = self
                .http
                .get(ep.api_url(path))
                .header(reqwest::header::AUTHORIZATION, &auth)
                .send()
                .await;
            let resp = match res {
                Ok(r) => r,
                Err(e) => {
                    failures.push(format!("{}: {}", ep.host_port(), describe_transport(&e)));
                    continue;
                }
            };
            self.preferred.store(i, std::sync::atomic::Ordering::Relaxed);
            let status = resp.status();
            if !status.is_success() {
                // pveproxy / proxmox-backup-proxy put the reason in the status line.
                let reason = status.canonical_reason().unwrap_or("").to_string();
                let body = resp.text().await.unwrap_or_default();
                let reason = extract_reason(&body).unwrap_or(reason);
                return Err(ApiError::Http { status: status.as_u16(), reason, path: path.to_string() });
            }
            let body = resp.bytes().await.map_err(|e| ApiError::Bad(format!("{path}: {e}")))?;
            let v: Value = serde_json::from_slice(&body).map_err(|e| ApiError::Bad(format!("{path}: {e}")))?;
            return Ok(match v {
                Value::Object(mut o) => o.remove("data").unwrap_or(Value::Null),
                other => other,
            });
        }
        Err(ApiError::Unreachable(failures.join("; ")))
    }
}

fn extract_reason(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let m = v.get("message").and_then(Value::as_str)?;
    Some(m.trim().to_string())
}

fn describe_transport(e: &reqwest::Error) -> String {
    use std::error::Error;
    let mut msg = if e.is_timeout() {
        "timed out".to_string()
    } else if e.is_connect() {
        "cannot connect".to_string()
    } else {
        "request failed".to_string()
    };
    // The innermost cause says most ("certificate not trusted", "connection refused").
    let mut src = e.source();
    let mut last = None;
    while let Some(s) = src {
        last = Some(s.to_string());
        src = s.source();
    }
    if let Some(l) = last {
        msg.push_str(": ");
        msg.push_str(&l);
    }
    // reqwest errors can carry the url; it holds no secret (the token is a header), but keep
    // messages short for the screen.
    msg
}

// ring keeps the build free of a C toolchain beyond what ring itself needs; the
// post-quantum key exchange it lacks is irrelevant on a LAN to a Proxmox host.
#[allow(deprecated)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn tls_config(conn: &Connection) -> Result<rustls::ClientConfig, String> {
    let builder = rustls::ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?;
    let cfg = if conn.insecure {
        builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedVerifier { fingerprint: None, provider: provider() }))
            .with_no_client_auth()
    } else if let Some(fp) = &conn.fingerprint {
        let fp = parse_fingerprint(fp)?;
        builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedVerifier { fingerprint: Some(fp), provider: provider() }))
            .with_no_client_auth()
    } else {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        if let Some(ca) = &conn.ca {
            let pem = std::fs::read(ca).map_err(|e| format!("cannot read ca {}: {e}", ca.display()))?;
            let mut added = 0;
            for cert in rustls_pemfile::certs(&mut pem.as_slice()) {
                let cert = cert.map_err(|e| format!("ca {}: {e}", ca.display()))?;
                roots.add(cert).map_err(|e| format!("ca {}: {e}", ca.display()))?;
                added += 1;
            }
            if added == 0 {
                return Err(format!("ca {} holds no PEM certificate", ca.display()));
            }
        }
        builder.with_root_certificates(roots).with_no_client_auth()
    };
    Ok(cfg)
}

/// Accepts the server certificate when its SHA-256 matches the pinned fingerprint (or, with no
/// fingerprint, any certificate: `insecure = true`). The handshake signature is still checked,
/// so the server must hold the certificate's private key.
#[derive(Debug)]
struct PinnedVerifier {
    fingerprint: Option<Vec<u8>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        match &self.fingerprint {
            None => Ok(ServerCertVerified::assertion()),
            Some(fp) => {
                let got = Sha256::digest(end_entity.as_ref());
                if got.as_slice() == fp.as_slice() {
                    Ok(ServerCertVerified::assertion())
                } else {
                    Err(rustls::Error::General(format!(
                        "certificate fingerprint {} does not match the configured fingerprint",
                        fingerprint_string(got.as_slice())
                    )))
                }
            }
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

pub fn fingerprint_string(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}
