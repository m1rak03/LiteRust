//! Manual end-to-end check of the current browser proxy, not an account/credential test.
use std::error::Error;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};
use ureq::{Agent, AgentBuilder, ErrorKind, OrAnyStatus, Proxy, Transport};

const ENDPOINT: &str = "https://www.gstatic.com/generate_204";
const TIMEOUT: Duration = Duration::from_secs(12);
const LOCAL: &str = "Локальный прокси VPN недоступен. Переподключите VPN и повторите проверку.";
const TUNNEL: &str = "Прокси не открыл соединение с сайтом проверки. Повторите попытку или выберите другой VPN-сервер.";
const TIMED_OUT: &str =
    "Истекло время проверки. Попробуйте ещё раз или выберите другой VPN-сервер.";
const TLS: &str = "Не удалось подтвердить защищённое соединение с сайтом проверки. Проверьте дату и время устройства.";
const HTTP: &str = "Сайт проверки ответил, но не вернул HTTP 204. Соединение не подтверждено.";
const INTERRUPTED: &str =
    "HTTPS-проверка не завершилась. Проверьте доступность VPN-сервера и повторите попытку.";

fn resolve_proxy_only(endpoint: SocketAddr, netloc: &str) -> io::Result<Vec<SocketAddr>> {
    // Never let even a changed HTTP-client routing policy resolve/dial the origin directly.
    if netloc.parse::<SocketAddr>() == Ok(endpoint) {
        Ok(vec![endpoint])
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

fn builder(port: u16, timeout: Duration) -> Result<AgentBuilder, &'static str> {
    if port == 0 {
        return Err(LOCAL);
    }
    let endpoint = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let proxy = Proxy::new(format!("http://{endpoint}")).map_err(|_| LOCAL)?;
    Ok(AgentBuilder::new()
        .try_proxy_from_env(false)
        .proxy(proxy)
        .resolver(move |netloc: &str| resolve_proxy_only(endpoint, netloc))
        .https_only(true)
        .redirects(0)
        .timeout_connect(timeout)
        .timeout(timeout))
}

fn diagnosis(error: Transport) -> &'static str {
    // Never forward an error's Display/message/source, URL, or headers into UI/logs.
    if let Some(io) = error.source().and_then(|e| e.downcast_ref::<io::Error>()) {
        match io.kind() {
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => return TIMED_OUT,
            io::ErrorKind::ConnectionRefused if error.kind() == ErrorKind::ConnectionFailed => {
                return LOCAL;
            }
            _ => {}
        }
        if io.get_ref().is_some_and(|e| e.is::<ureq::rustls::Error>()) {
            return TLS;
        }
    }
    match error.kind() {
        // A 401/407 during CONNECT is from the proxy, not proof that a VPN key is invalid.
        ErrorKind::ProxyConnect | ErrorKind::ProxyUnauthorized => TUNNEL,
        _ => INTERRUPTED,
    }
}

fn measure(agent: Agent) -> Result<u128, &'static str> {
    let started = Instant::now();
    let response = agent
        .get(ENDPOINT)
        .call()
        .or_any_status()
        .map_err(diagnosis)?;
    if response.status() != 204 {
        return Err(HTTP);
    }
    Ok(started.elapsed().as_millis())
}

pub(crate) fn check(port: u16) -> Result<u128, &'static str> {
    measure(builder(port, TIMEOUT)?.build())
}

#[cfg(test)]
mod tests;
