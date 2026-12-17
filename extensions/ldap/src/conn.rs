//! The connection to the directory, plain or TLS, and the LDAP operations of a sign-in.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use rustls_pki_types::{CertificateDer, ServerName, pem::PemObject};

use crate::ber;

/// Entries found: DN and the value of the requested attribute.
pub type Entries = Vec<(String, Option<String>)>;
pub const BASE: u32 = 0;
pub const SUBTREE: u32 = 2;
const TIMEOUT: Duration = Duration::from_secs(8);

trait Io: Read + Write {}
impl<T: Read + Write> Io for T {}

pub struct Conn {
    io: Box<dyn Io>,
    last_id: u32,
}

pub struct Url {
    pub tls: bool,
    pub host: String,
    pub port: u16,
}

/// `ldap://host[:port]` or `ldaps://host[:port]`; the port defaults to 389 or 636.
pub fn parse_url(url: &str) -> Result<Url, String> {
    let (scheme, rest) = url.split_once("://").ok_or("the directory address needs ldap:// or ldaps://")?;
    let tls = match scheme {
        "ldap" => false,
        "ldaps" => true,
        _ => return Err(format!("unknown scheme `{scheme}`")),
    };
    let authority = rest.trim_end_matches('/');
    // an IPv6 address is bracketed: `[::1]:389`
    let (host, port) = match authority.strip_prefix('[') {
        Some(v6) => {
            let (host, after) = v6.split_once(']').ok_or("bad IPv6 address in the directory address")?;
            let port = match after {
                "" => None,
                _ => Some(after.strip_prefix(':').ok_or("bad port in the directory address")?),
            };
            (host, port)
        }
        None => match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        },
    };
    let port: u16 = match port {
        Some(port) => port.parse().map_err(|_| "bad port in the directory address")?,
        None => if tls { 636 } else { 389 },
    };
    if host.is_empty() {
        return Err("no host in the directory address".into());
    }
    Ok(Url { tls, host: host.to_owned(), port })
}

impl Conn {
    /// Connects; `start_tls` upgrades a `ldap://` connection to TLS before any bind (`ldaps://` is TLS already).
    pub fn open(url: &str, ca_certificate: &str, allow_plaintext: bool, start_tls: bool) -> Result<Self, String> {
        let url = parse_url(url)?;
        if !url.tls && !allow_plaintext && !start_tls {
            return Err("ldap:// is refused: use ldaps://, StartTLS, or allow plaintext in the settings".into());
        }
        let mut tcp = TcpStream::connect((url.host.as_str(), url.port)).map_err(|e| format!("cannot reach the directory: {e}"))?;
        tcp.set_read_timeout(Some(TIMEOUT)).map_err(|e| e.to_string())?;
        tcp.set_write_timeout(Some(TIMEOUT)).map_err(|e| e.to_string())?;
        if url.tls {
            return Ok(Conn { io: tls_stream(url.host, ca_certificate, tcp)?, last_id: 0 });
        }
        if !start_tls {
            return Ok(Conn { io: Box::new(tcp), last_id: 0 });
        }
        // the answer is read from the plain stream; a refusal is an error, never a plaintext fallback
        tcp.write_all(&ber::starttls_request(1)).map_err(|e| e.to_string())?;
        let bytes = ber::read_element(&mut tcp)?;
        let (id, tag, op) = ber::parse_message(&bytes)?;
        if id != 1 || tag != ber::EXTENDED_RESPONSE {
            return Err(format!("unexpected answer {tag:#04x} to StartTLS"));
        }
        match ber::result_code(op)? {
            0 => Ok(Conn { io: tls_stream(url.host, ca_certificate, tcp)?, last_id: 1 }),
            code => Err(format!("the directory refused StartTLS, code {code}")),
        }
    }

    /// A simple bind; the result code (0 on success, 49 for invalid credentials).
    pub fn bind(&mut self, dn: &str, password: &str) -> Result<i64, String> {
        let id = self.next_id();
        self.send(&ber::bind_request(id, dn, password))?;
        let (tag, op) = self.read(id)?;
        if tag != ber::BIND_RESPONSE {
            return Err(format!("unexpected answer {tag:#04x} to a bind"));
        }
        ber::result_code(&op)
    }

    /// The entries found, at most two, each as its DN and the value of `attr`: the caller tells one from several.
    pub fn search(&mut self, base: &str, scope: u32, filter: &[u8], attr: &str) -> Result<Entries, String> {
        let id = self.next_id();
        self.send(&ber::search_request(id, base, scope, filter, attr))?;
        let mut names = Vec::new();
        loop {
            let (tag, op) = self.read(id)?;
            match tag {
                ber::SEARCH_ENTRY => names.push(ber::entry(&op)?),
                ber::SEARCH_DONE => match ber::result_code(&op)? {
                    // 4: the size limit was reached, which the caller sees from the count.
                    0 | 4 => return Ok(names),
                    code => return Err(format!("the directory search failed with code {code}")),
                },
                _ => {}
            }
        }
    }

    pub fn unbind(&mut self) {
        let id = self.next_id();
        let _ = self.send(&ber::unbind(id));
    }

    fn next_id(&mut self) -> u32 {
        self.last_id += 1;
        self.last_id
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.io.write_all(bytes).and_then(|_| self.io.flush()).map_err(|e| e.to_string())
    }

    fn read(&mut self, id: u32) -> Result<(u8, Vec<u8>), String> {
        let bytes = ber::read_element(&mut self.io)?;
        let (got, tag, op) = ber::parse_message(&bytes)?;
        if got != i64::from(id) {
            return Err(format!("the directory answered message {got} instead of {id}"));
        }
        Ok((tag, op.to_vec()))
    }
}

static WEBPKI_ROOTS: LazyLock<RootCertStore> = LazyLock::new(|| {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    roots
});

fn tls_stream(host: String, ca_certificate: &str, tcp: TcpStream) -> Result<Box<dyn Io>, String> {
    let name = ServerName::try_from(host).map_err(|e| e.to_string())?;
    let connection = ClientConnection::new(Arc::new(tls_config(ca_certificate)?), name).map_err(|e| e.to_string())?;
    Ok(Box::new(StreamOwned::new(connection, tcp)))
}

fn tls_config(ca_certificate: &str) -> Result<ClientConfig, String> {
    let mut roots = WEBPKI_ROOTS.clone();
    for certificate in CertificateDer::pem_slice_iter(ca_certificate.as_bytes()) {
        roots.add(certificate.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    ClientConfig::builder_with_provider(Arc::new(rustls_rustcrypto::provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())
        .map(|builder| builder.with_root_certificates(roots).with_no_client_auth())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_default_to_the_scheme() {
        assert_eq!(parse_url("ldap://dir").unwrap().port, 389);
        assert_eq!(parse_url("ldaps://dir").unwrap().port, 636);
        let url = parse_url("ldaps://dir.example.com:1636/").unwrap();
        assert_eq!((url.tls, url.host.as_str(), url.port), (true, "dir.example.com", 1636));
        assert!(parse_url("http://dir").is_err());
    }

    #[test]
    fn ipv6_hosts_are_bracketed() {
        let url = parse_url("ldap://[::1]:389").unwrap();
        assert_eq!((url.tls, url.host.as_str(), url.port), (false, "::1", 389));
        let url = parse_url("ldaps://[2001:db8::5]/").unwrap();
        assert_eq!((url.tls, url.host.as_str(), url.port), (true, "2001:db8::5", 636));
        assert!(parse_url("ldap://[::1").is_err());
        assert!(parse_url("ldap://[::1]x389").is_err());
    }

    #[test]
    fn plaintext_is_refused_unless_allowed() {
        assert!(Conn::open("ldap://127.0.0.1:1", "", false, false).is_err());
    }
}
