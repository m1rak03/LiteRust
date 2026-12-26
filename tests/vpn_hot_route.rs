// Local-only fixtures. No VPN credentials or external destinations.
use literust_browser::{
    vpn::{Node, Vault, MAX_NODES},
    vpn_hot::{append_while_active, Backend, Relay},
};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

fn echo(marker: u8) -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut b = [0];
        while stream.read_exact(&mut b).is_ok() {
            if stream.write_all(&[marker]).is_err() {
                break;
            }
        }
    });
    port
}
fn connect(port: u16) -> TcpStream {
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    s
}
fn reply(s: &mut TcpStream, marker: u8) {
    s.write_all(b"X").unwrap();
    let mut b = [0];
    s.read_exact(&mut b).unwrap();
    assert_eq!(b, [marker]);
}
fn closed(s: &mut TcpStream) {
    let _ = s.write_all(b"Y");
    let mut b = [0];
    match s.read(&mut b) {
        Ok(0) => (),
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::ConnectionAborted
                    | std::io::ErrorKind::BrokenPipe
            ) => {}
        x => panic!("expected closed relay, got {x:?}"),
    }
}
#[test]
fn same_front_port_switches_and_terminates_previous_persistent_stream() {
    let mut gate = Relay::new(Backend::new(echo(b'A'), || true)).unwrap();
    let port = gate.port();
    let mut old = connect(port);
    reply(&mut old, b'A');
    gate.replace(Some(Backend::new(echo(b'B'), || true)));
    closed(&mut old);
    let mut new = connect(port);
    reply(&mut new, b'B');
    gate.replace(None);
    closed(&mut new);
    closed(&mut connect(port));
    drop(gate);
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}
#[test]
fn dead_backend_never_dials_a_reused_port_or_another_destination() {
    let third_party = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    third_party.set_nonblocking(true).unwrap();
    let alive = Arc::new(AtomicBool::new(false));
    let l = alive.clone();
    let gate = Relay::new(Backend::new(
        third_party.local_addr().unwrap().port(),
        move || l.load(Ordering::Acquire),
    ))
    .unwrap();
    closed(&mut connect(gate.port()));
    assert_eq!(
        third_party.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
fn node(idx: usize) -> Node {
    Node {
        name: format!("Fixture {idx}"),
        outbound: serde_json::json!({"fixture":idx}),
    }
}
#[test]
fn active_import_preserves_current_node_scope_and_selection() {
    let old = Vault {
        nodes: vec![node(0), node(1)],
        enabled: true,
        selected: 1,
        system_scope: false,
    };
    let new = append_while_active(&old, vec![node(1), node(2)]).unwrap();
    assert!(new.enabled && !new.system_scope);
    assert_eq!(new.selected, 1);
    assert_eq!(new.active().unwrap().name, "Fixture 1");
    assert_eq!(new.nodes.len(), 3);
    assert_eq!(old.nodes.len(), 2);
    assert!(append_while_active(&old, (0..=MAX_NODES).map(node).collect()).is_err());
    let system = Vault {
        system_scope: true,
        ..old
    };
    assert!(append_while_active(&system, vec![node(3)]).is_err());
}
