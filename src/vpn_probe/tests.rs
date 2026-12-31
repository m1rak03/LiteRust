use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;
use ureq::rustls::{
    self,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
};

// Public synthetic P-256 scalars 7 (CA), 11 (leaf). The test-only CA is
// scoped to a single agent, never installed or trusted by production.
// An offline proxy emulates the fixed probe origin; no DNS or external access.
const ROOT: &str = "MIIBWDCB/6ADAgECAgEBMAoGCCqGSM49BAMCMCkxJzAlBgNVBAMMHkxpdGVSdXN0IGxvb3BiYWNrIGZpeHR1cmUgb25seTAgFw0yMDAxMDEwMDAwMDBaGA8yMDk5MTIzMTAwMDAwMFowKTEnMCUGA1UEAwweTGl0ZVJ1c3QgbG9vcGJhY2sgZml4dHVyZSBvbmx5MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEjlM7b6C/e0YluzBmfAH7YH75+LioD+9bMAYocDGHsqNz6x294DMYNm0Gn4Om9ZAAU8c2M8sEGyHFXhqGwfQAtKMWMBQwEgYDVR0TAQH/BAgwBgEB/wIBADAKBggqhkjOPQQDAgNIADBFAiEA+mIQQrZ6eXU0pDiqjSz7yfmMwfxINY0Yrb2TPNiTxQkCIASDhWkaQ/qeQctxJf+0FMjRUsY1ZXAVRnn4HSc6R2Nr";
const CERT: &str = "MIIBejCCASGgAwIBAgIBAjAKBggqhkjOPQQDAjApMScwJQYDVQQDDB5MaXRlUnVzdCBsb29wYmFjayBmaXh0dXJlIG9ubHkwIBcNMjAwMTAxMDAwMDAwWhgPMjA5OTEyMzEwMDAwMDBaMCAxHjAcBgNVBAMMFU9mZmxpbmUgdGVzdCBlbmRwb2ludDBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABD7RE7eIO0xZBjg3nbDCHNoWdC7QJVBIv0MzkdN0vCHRkJkgmszEyKIkyEOvpPTGigkNBNpemIna4vju/OgqN0CjQTA/MAwGA1UdEwEB/wQCMAAwGgYDVR0RBBMwEYIPd3d3LmdzdGF0aWMuY29tMBMGA1UdJQQMMAoGCCsGAQUFBwMBMAoGCCqGSM49BAMCA0cAMEQCIGCsfE2+0pAJahSsrm7M50o+7SHYOCmmW8rR9MtdyGs+AiBSmnj77EsGra6djh/4G9kf1ebZWMDrh928PGr1RmSjqw==";
const PUBLIC_FIXTURE_KEY: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAuhRANCAAQ+0RO3iDtMWQY4N52wwhzaFnQu0CVQSL9DM5HTdLwh0ZCZIJrMxMiiJMhDr6T0xooJDQTaXpiJ2uL47vzoKjdA";

fn headers<R: Read>(stream: &mut R) -> String {
    let mut reader = BufReader::new(stream);
    let mut out = String::new();
    while out.len() < 8192 && !out.ends_with("\r\n\r\n") {
        assert!(reader.read_line(&mut out).unwrap() > 0);
    }
    assert!(out.ends_with("\r\n\r\n"));
    out
}

fn proxy(handle: impl FnOnce(TcpStream) + Send + 'static) -> (u16, thread::JoinHandle<()>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let join = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        let (mut socket, peer) = loop {
            match listener.accept() {
                Ok(connection) => break connection,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(e) => panic!("expected loopback probe connection: {e}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        assert!(peer.ip().is_loopback());
        let limit = Some(Duration::from_secs(5));
        socket.set_read_timeout(limit).unwrap();
        socket.set_write_timeout(limit).unwrap();
        let request = headers(&mut socket);
        assert!(request.starts_with("CONNECT www.gstatic.com:443 HTTP/1.1\r\n"));
        assert!(!request.to_ascii_lowercase().contains("authorization:"));
        handle(socket);
    });
    (port, join)
}

fn tls_fixture(reply: Option<String>) -> (u16, thread::JoinHandle<()>) {
    let cert = CertificateDer::from(STANDARD.decode(CERT).unwrap());
    let key = PrivatePkcs8KeyDer::from(STANDARD.decode(PUBLIC_FIXTURE_KEY).unwrap());
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key.into())
        .unwrap();
    proxy(move |mut socket| {
        socket
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .unwrap();
        let mut connection = rustls::ServerConnection::new(Arc::new(config)).unwrap();
        if let Some(reply) = reply {
            let mut tls = rustls::Stream::new(&mut connection, &mut socket);
            let request = headers(&mut tls);
            assert!(matches!(
                request.lines().next(),
                Some(
                    "GET /generate_204 HTTP/1.1"
                        | "GET https://www.gstatic.com/generate_204 HTTP/1.1"
                )
            ));
            assert!(request
                .to_ascii_lowercase()
                .contains("\r\nhost: www.gstatic.com\r\n"));
            tls.write_all(reply.as_bytes()).unwrap();
            tls.flush().unwrap();
        } else {
            // Production trust must reject the fixture before making an HTTPS GET.
            let mut tls = rustls::Stream::new(&mut connection, &mut socket);
            assert!(tls.read(&mut [0u8; 1]).is_err());
        }
    })
}

fn test_agent(port: u16) -> Agent {
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(CertificateDer::from(STANDARD.decode(ROOT).unwrap()))
        .unwrap();
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    builder(port, Duration::from_secs(5))
        .unwrap()
        .tls_config(Arc::new(config))
        .build()
}

#[test]
fn only_the_selected_numeric_loopback_proxy_can_be_resolved() {
    let selected = SocketAddr::from((Ipv4Addr::LOCALHOST, 8090));
    assert_eq!(
        resolve_proxy_only(selected, "127.0.0.1:8090").unwrap(),
        [selected]
    );
    for other in [
        "www.gstatic.com:443",
        "127.0.0.1:8091",
        "localhost:8090",
        "[::1]:8090",
    ] {
        assert_eq!(
            resolve_proxy_only(selected, other).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }
    assert_eq!(check(0), Err(LOCAL));
}

#[test]
fn closed_loopback_port_is_a_local_proxy_failure() {
    let selected = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = selected.local_addr().unwrap().port();
    drop(selected);
    assert_eq!(check(port), Err(LOCAL));
}

#[test]
fn failed_connect_is_not_reported_as_an_invalid_key() {
    for status in [407, 502] {
        let (port, join) = proxy(move |mut socket| {
            write!(
                socket,
                "HTTP/1.1 {status} synthetic-private-detail\r\nContent-Length: 0\r\n\r\n"
            )
            .unwrap();
        });
        assert_eq!(check(port), Err(TUNNEL));
        join.join().unwrap();
    }
}

#[test]
fn silent_proxy_times_out_without_direct_fallback() {
    let (port, join) = proxy(|mut socket| {
        // A stalled CONNECT gets no local response. Client must stop waiting.
        assert_eq!(socket.read(&mut [0u8; 1]).unwrap(), 0);
    });
    let agent = builder(port, Duration::from_millis(250)).unwrap().build();
    assert_eq!(measure(agent), Err(TIMED_OUT));
    join.join().unwrap();
}

#[test]
fn production_tls_rejects_untrusted_origin_after_successful_connect() {
    let (port, join) = tls_fixture(None);
    assert_eq!(check(port), Err(TLS));
    join.join().unwrap();
}

#[test]
fn tls_204_succeeds_but_other_statuses_do_not_follow_or_confirm() {
    let canary = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    canary.set_nonblocking(true).unwrap();
    for status in [204, 200, 302, 403, 503] {
        let reply=format!("HTTP/1.1 {status} Fixture\r\nLocation: https://{}/must-not-contact\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",canary.local_addr().unwrap());
        let (port, join) = tls_fixture(Some(reply));
        let result = measure(test_agent(port));
        assert_eq!(
            result.map(|_| ()),
            if status == 204 { Ok(()) } else { Err(HTTP) }
        );
        join.join().unwrap();
    }
    assert_eq!(
        canary.accept().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
}
