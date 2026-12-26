//! Browser-only relay. WebView2 pins this IPv4 loopback listener for its lifetime.
//! It never parses CONNECT, resolves client-supplied names, or chooses a direct route.
use crate::vpn::{Node, Vault, MAX_NODES};
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

pub fn append_while_active(old: &Vault, nodes: Vec<Node>) -> Result<Vault, &'static str> {
    if old.system_scope || !old.enabled || old.active().is_err() {
        return Err("Импорт недоступен в этом режиме VPN");
    }
    let mut next = old.clone();
    for node in nodes {
        if next.nodes.iter().any(|n| n.outbound == node.outbound) {
            continue;
        }
        if next.nodes.len() >= MAX_NODES {
            return Err("Список VPN заполнен. Отключите VPN, чтобы заменить список");
        }
        next.nodes.push(node);
    }
    Ok(next)
}

const MAX_CONNECTIONS: usize = 64;
const CONNECT_TIMEOUT: Duration = Duration::from_millis(250);
const READ_TICK: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(20);
const IDLE_TIMEOUT: Duration = Duration::from_secs(300);
fn lock<T>(v: &Mutex<T>) -> MutexGuard<'_, T> {
    v.lock().unwrap_or_else(|e| e.into_inner())
}
fn local(port: u16) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, port).into()
}

// Only the native tunnel owner constructs a Backend. No endpoint is accepted from IPC.
pub struct Backend {
    port: u16,
    alive: Box<dyn Fn() -> bool + Send + Sync>,
}
impl Backend {
    pub fn new(port: u16, alive: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self {
            port,
            alive: Box::new(alive),
        }
    }
}
struct Pair {
    client: TcpStream,
    engine: TcpStream,
    last_io: Mutex<Instant>,
}
impl Pair {
    fn abort(&self) {
        let _ = self.client.shutdown(Shutdown::Both);
        let _ = self.engine.shutdown(Shutdown::Both);
    }
    fn pump(&self, mut from: &TcpStream, mut to: &TcpStream) {
        let mut buf = [0; 8192];
        loop {
            match from.read(&mut buf) {
                Ok(0) => {
                    let _ = to.shutdown(Shutdown::Write);
                    return;
                }
                Ok(n) => {
                    if to.write_all(&buf[..n]).is_err() {
                        break;
                    }
                    *lock(&self.last_io) = Instant::now();
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    if lock(&self.last_io).elapsed() < IDLE_TIMEOUT {
                        continue;
                    }
                    break;
                }
                Err(_) => break,
            }
        }
        self.abort();
    }
    fn serve(&self) {
        thread::scope(|scope| {
            match thread::Builder::new()
                .name("vpn-upstream".into())
                .stack_size(128 * 1024)
                .spawn_scoped(scope, || self.pump(&self.client, &self.engine))
            {
                Ok(_) => self.pump(&self.engine, &self.client),
                Err(_) => self.abort(),
            }
        })
    }
}
struct State {
    stopping: bool,
    backend: Option<Backend>,
    active: HashMap<u64, Arc<Pair>>,
}
pub struct Relay {
    // Hold the endpoint even if the accept worker unexpectedly returns.
    _port_lease: TcpListener,
    port: u16,
    state: Arc<Mutex<State>>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Relay {
    pub fn new(backend: Backend) -> io::Result<Self> {
        #[cfg(windows)]
        let socket = crate::vpn_platform::exclusive_relay_listener()?;
        #[cfg(not(windows))]
        let socket = TcpListener::bind(local(0))?;
        let port = socket.local_addr()?.port();
        let port_lease = socket.try_clone()?;
        let state = Arc::new(Mutex::new(State {
            stopping: false,
            backend: Some(backend),
            active: HashMap::new(),
        }));
        let owner = state.clone();
        let worker = thread::Builder::new()
            .name("vpn-local-relay".into())
            .spawn(move || {
                let mut next = 0u64;
                loop {
                    if lock(&owner).stopping {
                        break;
                    }
                    let (client, peer) = match socket.accept() {
                        Ok(pair) => pair,
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    };
                    if !peer.ip().is_loopback() {
                        continue;
                    }
                    // Pair admission and route replacement serialize. A switch cannot leave a
                    // previously accepted connection attached to the retired engine.
                    let mut state = lock(&owner);
                    if state.stopping {
                        break;
                    }
                    if state.active.len() >= MAX_CONNECTIONS {
                        continue;
                    }
                    let Some(backend) = &state.backend else {
                        continue;
                    };
                    if !(backend.alive)() {
                        continue;
                    }
                    let Ok(engine) =
                        TcpStream::connect_timeout(&local(backend.port), CONNECT_TIMEOUT)
                    else {
                        continue;
                    };
                    // Never pass bytes to a subsequently reused port after the owned engine died.
                    if !(backend.alive)() {
                        continue;
                    }
                    if [&client, &engine].iter().any(|s| {
                        s.set_read_timeout(Some(READ_TICK)).is_err()
                            || s.set_write_timeout(Some(WRITE_TIMEOUT)).is_err()
                    }) {
                        continue;
                    }
                    let pair = Arc::new(Pair {
                        client,
                        engine,
                        last_io: Mutex::new(Instant::now()),
                    });
                    let id = next;
                    next = next.wrapping_add(1);
                    state.active.insert(id, pair.clone());
                    let shared = owner.clone();
                    if thread::Builder::new()
                        .name("vpn-downstream".into())
                        .stack_size(128 * 1024)
                        .spawn(move || {
                            pair.serve();
                            lock(&shared).active.remove(&id);
                        })
                        .is_err()
                    {
                        state.active.remove(&id);
                    }
                }
            })?;
        Ok(Self {
            _port_lease: port_lease,
            port,
            state,
            worker: Some(worker),
        })
    }
    pub fn port(&self) -> u16 {
        self.port
    }
    pub fn replace(&mut self, backend: Option<Backend>) {
        let mut state = lock(&self.state);
        for pair in state.active.values() {
            pair.abort();
        }
        // Old pairs remain counted against the cap until their last pump finishes.
        state.backend = backend;
    }
}
impl Drop for Relay {
    fn drop(&mut self) {
        {
            let mut state = lock(&self.state);
            state.stopping = true;
            state.backend = None;
            for pair in state.active.values() {
                pair.abort();
            }
        }
        // Wake the blocking accept; on a full backlog accept is already runnable.
        let _ = TcpStream::connect_timeout(&local(self.port), CONNECT_TIMEOUT);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
