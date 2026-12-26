//! Bounded authenticated readiness for the elevated local TUN helper.
use std::{
    collections::VecDeque,
    io::{self, Read},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};

const MAX_PENDING_PEERS: usize = 16;
struct Peer {
    stream: TcpStream,
    matched: usize,
}

enum Readiness {
    Pending,
    Ready,
    Reject,
}

impl Peer {
    fn poll(&mut self, expected: &[u8]) -> Readiness {
        // The helper uses WriteLine, with LF or CRLF. Read only through the
        // terminator and reject a mismatch immediately, without buffering a line.
        loop {
            let mut byte = [0];
            match self.stream.read(&mut byte) {
                Ok(0) => return Readiness::Reject,
                Ok(_) => {
                    if let Some(&next) = expected.get(self.matched) {
                        if byte[0] != next {
                            return Readiness::Reject;
                        }
                        self.matched += 1;
                    } else if byte[0] == b'\n' {
                        return Readiness::Ready;
                    } else if self.matched == expected.len() && byte[0] == b'\r' {
                        self.matched += 1;
                    } else {
                        return Readiness::Reject;
                    }
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) =>
                {
                    return Readiness::Pending;
                }
                Err(_) => return Readiness::Reject,
            }
        }
    }
}

pub(crate) fn wait_for_ready(
    listener: &TcpListener,
    token: &str,
    timeout: Duration,
) -> io::Result<TcpStream> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + timeout;
    let expected = format!("{token} READY");
    let mut peers: VecDeque<Peer> = VecDeque::new();
    while Instant::now() < deadline {
        // The real helper connects before creating the TUN and can therefore
        // legitimately remain silent for seconds. Never block on a single peer.
        for _ in 0..peers.len() {
            let mut peer = peers.pop_front().expect("bounded queue");
            match peer.poll(expected.as_bytes()) {
                Readiness::Ready if Instant::now() < deadline => return Ok(peer.stream),
                Readiness::Pending => peers.push_back(peer),
                Readiness::Ready | Readiness::Reject => {}
            }
        }
        for _ in 0..MAX_PENDING_PEERS {
            match listener.accept() {
                Ok((stream, _)) => {
                    // Inheritance of nonblocking mode differs by platform.
                    if stream.set_nonblocking(true).is_ok() {
                        if peers.len() == MAX_PENDING_PEERS {
                            // Bound resources even if unrelated local clients
                            // occupy the listener; leave room for a new helper.
                            drop(peers.pop_front());
                        }
                        peers.push_back(Peer { stream, matched: 0 });
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        // Even a continuously busy local listener must not spin the UI
        // startup thread. The genuine helper waits at most one poll interval.
        std::thread::sleep(
            deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(20)),
        );
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "Системный VPN не подтвердил запуск",
    ))
}

pub(crate) fn control_alive(stream: &TcpStream) -> bool {
    // There are no messages after READY. Unexpected bytes must not conceal a
    // closed connection forever: peeking them repeatedly would never see EOF.
    stream
        .peek(&mut [0])
        .is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::Shutdown, thread};
    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    fn listener() -> TcpListener {
        TcpListener::bind(("127.0.0.1", 0)).unwrap()
    }
    fn peer(listener: &TcpListener) -> TcpStream {
        TcpStream::connect(listener.local_addr().unwrap()).unwrap()
    }

    #[test]
    fn readiness_requires_complete_authenticated_line() {
        let listener = listener();
        let mut fake = peer(&listener);
        write!(fake, "{TOKEN} READY").unwrap();
        fake.shutdown(Shutdown::Write).unwrap();
        assert_eq!(
            wait_for_ready(&listener, TOKEN, Duration::from_millis(220))
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
    }

    #[test]
    fn stalled_local_peer_does_not_hide_genuine_elevated_helper() {
        let listener = listener();
        let _stalled = peer(&listener);
        let mut genuine = peer(&listener);
        write!(genuine, "{TOKEN} READY\r\n").unwrap();
        let ready = wait_for_ready(&listener, TOKEN, Duration::from_millis(350))
            .expect("ready helper must not wait behind an unauthenticated peer");
        assert_eq!(ready.peer_addr().unwrap(), genuine.local_addr().unwrap());
        assert!(control_alive(&ready));
    }

    #[test]
    fn helper_may_connect_before_tun_is_ready() {
        let listener = listener();
        let _stalled = peer(&listener);
        let mut genuine = peer(&listener);
        let endpoint = genuine.local_addr().unwrap();
        let sender = thread::spawn(move || {
            // Real helper opens the control connection before starting TUN.
            thread::sleep(Duration::from_millis(100));
            write!(genuine, "{TOKEN} READY\r").unwrap();
            thread::sleep(Duration::from_millis(40));
            genuine.write_all(b"\n").unwrap();
            genuine
        });
        let ready = wait_for_ready(&listener, TOKEN, Duration::from_secs(2)).unwrap();
        let _genuine = sender.join().unwrap();
        assert_eq!(ready.peer_addr().unwrap(), endpoint);
        assert!(control_alive(&ready));
    }

    #[test]
    fn excess_pending_peers_cannot_permanently_fill_the_queue() {
        let listener = listener();
        let _stalled: Vec<_> = (0..MAX_PENDING_PEERS * 2)
            .map(|_| peer(&listener))
            .collect();
        let mut genuine = peer(&listener);
        writeln!(genuine, "{TOKEN} READY").unwrap();
        let ready = wait_for_ready(&listener, TOKEN, Duration::from_secs(2)).unwrap();
        assert_eq!(ready.peer_addr().unwrap(), genuine.local_addr().unwrap());
    }

    #[test]
    fn quiet_control_channel_detects_eof() {
        let listener = listener();
        let mut genuine = peer(&listener);
        writeln!(genuine, "{TOKEN} READY").unwrap();
        let ready = wait_for_ready(&listener, TOKEN, Duration::from_secs(1)).unwrap();
        assert!(control_alive(&ready));
        drop(genuine);
        let deadline = Instant::now() + Duration::from_secs(1);
        while control_alive(&ready) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!control_alive(&ready));
    }

    #[test]
    fn slow_trickle_cannot_extend_the_startup_deadline() {
        let listener = listener();
        let mut peer = peer(&listener);
        // Each chunk arrives before a renewed inactivity timeout would expire,
        // but the complete line is deliberately beyond the startup deadline.
        write!(peer, "{TOKEN}").unwrap();
        let sender = thread::spawn(move || {
            thread::sleep(Duration::from_millis(180));
            let _ = write!(peer, " READY");
            thread::sleep(Duration::from_millis(180));
            let _ = writeln!(peer);
        });
        let result = wait_for_ready(&listener, TOKEN, Duration::from_millis(280));
        sender.join().unwrap();
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn wrong_and_overlong_lines_do_not_authorize_start() {
        let listener = listener();
        let mut wrong = peer(&listener);
        wrong.write_all(b"wrong READY\n").unwrap();
        let mut extra = peer(&listener);
        writeln!(extra, "{TOKEN} READY extra").unwrap();
        let mut genuine = peer(&listener);
        writeln!(genuine, "{TOKEN} READY").unwrap();
        let ready = wait_for_ready(&listener, TOKEN, Duration::from_secs(1)).unwrap();
        assert_eq!(ready.peer_addr().unwrap(), genuine.local_addr().unwrap());
    }

    #[test]
    fn control_connection_allows_silence_not_unexpected_data_or_eof() {
        let listener = listener();
        let mut genuine = peer(&listener);
        writeln!(genuine, "{TOKEN} READY").unwrap();
        let ready = wait_for_ready(&listener, TOKEN, Duration::from_secs(1)).unwrap();
        assert!(
            control_alive(&ready),
            "quiet control channel stays connected"
        );
        genuine.write_all(b"x").unwrap();
        genuine.shutdown(Shutdown::Write).unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        while ready
            .peek(&mut [0])
            .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock)
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            !control_alive(&ready),
            "unexpected buffered data cannot hide a stopped helper"
        );
    }
}
