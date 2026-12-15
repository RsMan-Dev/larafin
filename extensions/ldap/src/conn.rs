//! The connection to the directory, plain or TLS, and the LDAP operations of a sign-in.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use rustls_pki_types::{CertificateDer, ServerName, pem::PemObject};

use crate::ber;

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
    let (host, port): (&str, u16) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().map_err(|_| "bad port in the directory address")?),
        None => (authority, if tls { 636 } else { 389 }),
    };
    if host.is_empty() {
        return Err("no host in the directory address".into());
    }
    Ok(Url { tls, host: host.to_owned(), port })
}

impl Conn {
    pub fn open(url: &str, ca_certificate: &str, allow_plaintext: bool) -> Result<Self, String> {
        let url = parse_url(url)?;
        if !url.tls && !allow_plaintext {
            return Err("ldap:// is refused: use ldaps://, or allow plaintext in the settings".into());
        }
        let tcp = TcpStream::connect((url.host.as_str(), url.port)).map_err(|e| format!("cannot reach the directory: {e}"))?;
        tcp.set_read_timeout(Some(TIMEOUT)).map_err(|e| e.to_string())?;
        tcp.set_write_timeout(Some(TIMEOUT)).map_err(|e| e.to_string())?;
        let io: Box<dyn Io> = if url.tls {
            let name = ServerName::try_from(url.host).map_err(|e| e.to_string())?;
            let connection = ClientConnection::new(Arc::new(tls_config(ca_certificate)?), name).map_err(|e| e.to_string())?;
            Box::new(StreamOwned::new(connection, tcp))
        } else {
            Box::new(tcp)
        };
        Ok(Conn { io, last_id: 0 })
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

    /// The DNs of the entries found, at most two: the caller tells one from several.
    pub fn search(&mut self, base: &str, scope: u32, filter: &[u8]) -> Result<Vec<String>, String> {
        let id = self.next_id();
        self.send(&ber::search_request(id, base, scope, filter))?;
        let mut names = Vec::new();
        loop {
            let (tag, op) = self.read(id)?;
            match tag {
                ber::SEARCH_ENTRY => names.push(ber::entry_name(&op)?),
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
    fn plaintext_is_refused_unless_allowed() {
        assert!(Conn::open("ldap://127.0.0.1:1", "", false).is_err());
    }
}
