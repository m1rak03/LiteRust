// A separate test executable. Never compiled into the shipped browser.
#[cfg(windows)]
mod owned;
#[cfg(any(windows, test))]
fn address(s: &str) -> Option<&str> {
    let rest = s.strip_prefix("http://127.0.0.1:")?;
    let (port, route) = rest.split_once('/')?;
    let p: u16 = port.parse().ok()?;
    let nonce = route.strip_suffix("/replacement")?;
    (p != 0
        && port == p.to_string()
        && nonce.len() == 32
        && nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    .then_some(nonce)
}
#[cfg(windows)]
fn main() {
    if let Err(e) = unsafe { owned::run() } {
        eprintln!("UIA gate failed: {e}");
        std::process::exit(1);
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("Real Windows/WebView2 is required");
    std::process::exit(1);
}
#[test]
fn exact_local_route_only() {
    let n = "ab".repeat(16);
    let good = format!("http://127.0.0.1:31703/{n}/replacement");
    assert_eq!(address(&good), Some(n.as_str()));
    for bad in [
        good.replace("127.0.0.1", "localhost"),
        good.replace("31703", "0"),
        good.replace("31703", "031703"),
        good.replace("31703", "65536"),
        good.replace("/replacement", "/a"),
        good.replace(&n, &n.to_uppercase()),
        format!("{good}?x"),
        format!("{good}/"),
        good.replace(&n, "a/b"),
    ] {
        assert!(address(&bad).is_none());
    }
}
