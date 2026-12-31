//! Strict share-link importer. Secrets never appear in error strings or UI state.
use base64::{
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
    Engine,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;
pub const MAX_IMPORT: usize = 1024 * 1024;
pub const MAX_NODES: usize = 64;
type Result<T> = std::result::Result<T, &'static str>;
#[derive(Clone, Serialize, Deserialize)]
pub struct Node {
    pub name: String,
    pub outbound: Value,
}
impl std::fmt::Debug for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Node(<redacted>)")
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Vault {
    #[serde(default)]
    pub system_scope: bool,
    pub enabled: bool,
    pub selected: usize,
    pub nodes: Vec<Node>,
}
impl Vault {
    pub fn active(&self) -> Result<&Node> {
        self.nodes.get(self.selected).ok_or("Выберите сервер VPN")
    }
}
fn decode(s: &str) -> Result<String> {
    let compact: String = s.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let s = compact.as_str();
    [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD]
        .iter()
        .find_map(|e| e.decode(s).ok())
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or("Неверный Base64 в ключе")
}
fn unescape(s: &str) -> Result<String> {
    percent_encoding::percent_decode_str(s)
        .decode_utf8()
        .map(|v| v.into_owned())
        .map_err(|_| "Неверная кодировка ключа")
}
fn label(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(80).collect()
}
fn uuid(s: &str) -> Result<String> {
    if s.len() != 36
        || s.chars().enumerate().any(|(i, c)| {
            if [8, 13, 18, 23].contains(&i) {
                c != '-'
            } else {
                !c.is_ascii_hexdigit()
            }
        })
    {
        return Err("Некорректный UUID в ключе. Скопируйте полный ключ из приложения провайдера.");
    }
    Ok(s.to_owned())
}
// URL serialization brackets an IPv6 literal. Dialers and TLS settings take a host,
// not an authority; keep the brackets for HTTP Host headers only.
fn dial_host(u: &Url) -> Option<&str> {
    let host = u.host_str()?;
    Some(
        host.strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
            .unwrap_or(host),
    )
}
fn stream(u: &Url) -> Result<Value> {
    let q: std::collections::HashMap<_, _> = u.query_pairs().into_owned().collect();
    let get = |k: &str, default: &str| q.get(k).cloned().unwrap_or_else(|| default.to_owned());
    if get("allowInsecure", "0") == "1" || get("insecure", "0") == "1" {
        return Err("Ключ отключает проверку TLS. Используйте ключ с корректным сертификатом");
    }
    let network = get("type", "tcp");
    let security = get(
        "security",
        if u.scheme() == "trojan" {
            "tls"
        } else {
            "none"
        },
    );
    let mut s = json!({"network":network,"security":security});
    match network.as_str() {
        "tcp" | "raw" => {
            if get("headerType", "none") != "none" {
                return Err("TCP HTTP-header в этом формате не поддерживается");
            }
        }
        "ws" => {
            s["wsSettings"] =
                json!({"path":get("path","/"),"host":get("host",u.host_str().unwrap_or(""))});
        }
        "grpc" => {
            s["grpcSettings"] =
                json!({"serviceName":get("serviceName",""),"multiMode":get("mode","gun")=="multi"});
        }
        "xhttp" => {
            s["xhttpSettings"] =
                json!({"path":get("path","/"),"host":get("host",""),"mode":get("mode","auto")});
        }
        _ => return Err("Неподдерживаемый транспорт: доступны TCP, WS, gRPC и XHTTP"),
    }
    match security.as_str() {
        "none" => (),
        "tls" => {
            s["tlsSettings"] = json!({"serverName":get("sni",dial_host(u).unwrap_or("")),"allowInsecure":false,"fingerprint":get("fp","chrome")});
            if let Some(alpn) = q.get("alpn") {
                s["tlsSettings"]["alpn"] = json!(alpn.split(',').collect::<Vec<_>>());
            }
        }
        "reality" => {
            let key = get("pbk", "");
            if key.is_empty() {
                return Err("В Reality-ключе отсутствует pbk");
            }
            s["realitySettings"] = json!({"serverName":get("sni",""),"fingerprint":get("fp","chrome"),"publicKey":key,"shortId":get("sid",""),"spiderX":get("spx","/")});
        }
        _ => return Err("Неизвестный режим защиты транспорта"),
    }
    Ok(s)
}
// Schemes and the Happ authority are ASCII case-insensitive; opaque payloads are not.
fn strip_ascii_prefix<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let (head, tail) = input.split_at_checked(prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then_some(tail)
}

// Report only app-owned text. Parser and HTTP errors can contain the entire key or URL.
const UNSUPPORTED_KEY: &str =
    "Протокол ключа не поддерживается. Нужен ключ VLESS, VMess, Trojan, Shadowsocks, SOCKS5 или HTTP(S).";
const INVALID_PORT: &str = "Некорректный порт сервера. Допустимы числа от 1 до 65535.";
const INVALID_HOST: &str = "Некорректный адрес сервера. Проверьте имя или IP-адрес в ключе.";
const MISSING_HOST: &str = "В ключе нет адреса сервера. Скопируйте ключ целиком.";
const PROXY_PATH: &str = "Адрес HTTP(S)-прокси не должен содержать путь или параметры. Для ссылки на подписку выберите «HTTPS-подписка».";

fn supported_key_scheme(scheme: &str) -> bool {
    [
        "vless", "vmess", "trojan", "ss", "socks", "socks5", "http", "https",
    ]
    .iter()
    .any(|known| scheme.eq_ignore_ascii_case(known))
}

fn link_parse_error(error: url::ParseError) -> &'static str {
    use url::ParseError::*;
    match error {
        EmptyHost => MISSING_HOST,
        InvalidPort => INVALID_PORT,
        InvalidIpv4Address | InvalidIpv6Address | InvalidDomainCharacter | IdnaError => {
            INVALID_HOST
        }
        _ => "Некорректная ссылка сервера. Скопируйте полный ключ с названием протокола.",
    }
}

pub fn parse_link(input: &str) -> Result<Node> {
    if input.len() > 16384 {
        return Err("Ключ слишком длинный");
    }
    let input = input.trim();
    // An unsupported scheme is the cause even if its authority has no usable port.
    if input.split_once("://").is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'))
            && !supported_key_scheme(scheme)
    }) {
        return Err(UNSUPPORTED_KEY);
    }
    if let Some(encoded) = strip_ascii_prefix(input, "vmess://") {
        let v: Value =
            serde_json::from_str(&decode(encoded)?).map_err(|_| "Некорректный VMess JSON")?;
        let text = |k: &str| v[k].as_str().unwrap_or("");
        let host = text("add");
        if host.is_empty() {
            return Err("Не задан сервер VMess");
        }
        let port = v["port"]
            .as_u64()
            .or_else(|| text("port").parse().ok())
            .filter(|n| *n > 0 && *n <= 65535)
            .ok_or(INVALID_PORT)?;
        let mut transport = Url::parse("vmess://placeholder:443").unwrap();
        // VMess JSON stores a host, not a URL authority. Passing a bare IPv6
        // literal to set_host() can truncate it at its first colon.
        let host = if host.contains(':') {
            let literal = host
                .strip_prefix('[')
                .and_then(|h| h.strip_suffix(']'))
                .unwrap_or(host);
            let ip = literal
                .parse::<std::net::Ipv6Addr>()
                .map_err(|_| "Некорректный адрес VMess")?;
            transport
                .set_ip_host(ip.into())
                .map_err(|_| "Некорректный адрес VMess")?;
            literal
        } else {
            transport
                .set_host(Some(host))
                .map_err(|_| "Некорректный адрес VMess")?;
            host
        };
        // An explicitly provided value of the wrong JSON type is not an
        // omitted TLS setting. Reject it rather than importing a different route.
        let tls = match v.get("tls") {
            None => "none",
            Some(value) => match value.as_str() {
                Some("" | "none") => "none",
                Some("tls") => "tls",
                _ => return Err("Неизвестный режим TLS в VMess"),
            },
        };
        {
            let mut q = transport.query_pairs_mut();
            q.append_pair(
                "type",
                if text("net").is_empty() {
                    "tcp"
                } else {
                    text("net")
                },
            );
            q.append_pair("security", tls);
            for (src, dst) in [
                ("sni", "sni"),
                ("host", "host"),
                ("path", "path"),
                ("fp", "fp"),
                ("alpn", "alpn"),
            ] {
                if !text(src).is_empty() {
                    q.append_pair(dst, text(src));
                }
            }
            if text("net") == "grpc" {
                q.append_pair("serviceName", text("path"));
            }
        }
        let alter = v["aid"]
            .as_u64()
            .or_else(|| text("aid").parse().ok())
            .unwrap_or(0);
        if alter != 0 {
            return Err("Устаревший VMess alterId не поддерживается; нужен AEAD-ключ");
        }
        let cipher = if text("scy").is_empty() {
            "auto"
        } else {
            text("scy")
        };
        return Ok(Node {
            name: label(if text("ps").is_empty() {
                "VMess"
            } else {
                text("ps")
            }),
            outbound: json!({"tag":"vpn","protocol":"vmess","settings":{"vnext":[{"address":host,"port":port,"users":[{"id":uuid(text("id"))?,"security":cipher}]}]},"streamSettings":stream(&transport)?}),
        });
    }
    // SIP002 plus legacy ss://base64(method:password@server:port).
    let expanded;
    let input = if let Some(rest) = strip_ascii_prefix(input, "ss://") {
        let (payload, tag) = rest.split_at(rest.find('#').unwrap_or(rest.len()));
        if !payload.contains('@') {
            // Legacy userinfo is literal text, not URL-escaped. Re-encode just
            // the credentials into SIP002 form so normal delimiters remain data.
            let decoded = decode(payload)?;
            let (credentials, endpoint) = decoded
                .rsplit_once('@')
                .ok_or("Неверный ключ Shadowsocks")?;
            expanded = format!(
                "ss://{}@{endpoint}{tag}",
                URL_SAFE_NO_PAD.encode(credentials)
            );
            expanded.as_str()
        } else {
            input
        }
    } else {
        input
    };
    let u = Url::parse(input).map_err(link_parse_error)?;
    if !supported_key_scheme(u.scheme()) {
        return Err(UNSUPPORTED_KEY);
    }
    if matches!(u.scheme(), "http" | "https") && (u.path() != "/" || u.query().is_some()) {
        // The outbound stores an origin only: never silently discard a subscription path/token.
        return Err(PROXY_PATH);
    }
    let host = dial_host(&u).ok_or(MISSING_HOST)?;
    let port = match u.port_or_known_default() {
        Some(0) => return Err(INVALID_PORT),
        None => return Err("В ключе нет порта сервера. Скопируйте адрес вместе с портом."),
        Some(port) => port,
    };
    let name = label(
        &u.fragment()
            .map(unescape)
            .transpose()?
            .unwrap_or_else(|| format!("{} · {}", u.scheme(), host)),
    );
    let mut outbound = json!({"tag":"vpn"});
    match u.scheme() {
        "vless" => {
            outbound["protocol"] = json!("vless");
            let q: std::collections::HashMap<_, _> = u.query_pairs().into_owned().collect();
            if q.get("encryption").is_some_and(|s| s != "none") {
                return Err("Этот режим VLESS encryption не поддерживается");
            }
            let flow = q.get("flow").cloned().unwrap_or_default();
            if !matches!(flow.as_str(), "" | "xtls-rprx-vision") {
                return Err("Неизвестный VLESS flow");
            }
            outbound["settings"] = json!({"vnext":[{"address":host,"port":port,"users":[{"id":uuid(u.username())?,"encryption":"none","flow":flow}]}]});
            outbound["streamSettings"] = stream(&u)?;
        }
        "trojan" => {
            outbound["protocol"] = json!("trojan");
            let password = unescape(u.username())?;
            if password.is_empty() {
                return Err("Пустой пароль Trojan");
            }
            outbound["settings"] =
                json!({"servers":[{"address":host,"port":port,"password":password}]});
            outbound["streamSettings"] = stream(&u)?;
        }
        "ss" => {
            if u.query_pairs().any(|(k, _)| k == "plugin") {
                return Err("Shadowsocks plugins не поддерживаются");
            }
            let credentials = if let Some(pass) = u.password() {
                format!("{}:{}", unescape(u.username())?, unescape(pass)?)
            } else {
                decode(&unescape(u.username())?)?
            };
            let (method, password) = credentials
                .split_once(':')
                .ok_or("Неверный ключ Shadowsocks")?;
            if !matches!(
                method,
                "aes-128-gcm"
                    | "aes-256-gcm"
                    | "chacha20-ietf-poly1305"
                    | "2022-blake3-aes-128-gcm"
                    | "2022-blake3-aes-256-gcm"
                    | "2022-blake3-chacha20-poly1305"
            ) {
                return Err("Неподдерживаемый шифр Shadowsocks");
            }
            if password.is_empty() {
                return Err("Пустой пароль Shadowsocks");
            }
            outbound["protocol"] = json!("shadowsocks");
            outbound["settings"] = json!({"servers":[{"address":host,"port":port,"method":method,"password":password}]});
        }
        "socks" | "socks5" | "http" | "https" => {
            if u.username().is_empty() && u.password().is_some() {
                return Err("Для пароля прокси укажите логин");
            }
            outbound["protocol"] = json!(if u.scheme().starts_with("http") {
                "http"
            } else {
                "socks"
            });
            let mut server = json!({"address":host,"port":port});
            if !u.username().is_empty() {
                server["users"] = json!([{"user":unescape(u.username())?,"pass":unescape(u.password().unwrap_or(""))?}]);
            }
            outbound["settings"] = json!({"servers":[server]});
            if u.scheme() == "https" {
                outbound["streamSettings"] = json!({"security":"tls","tlsSettings":{"serverName":host,"allowInsecure":false}});
            }
        }
        _ => return Err(UNSUPPORTED_KEY),
    }
    Ok(Node { name, outbound })
}
// A UTF-8 signature is optional at the start of each text document. Never
// strip it from individual URLs, credentials or labels within the document.
fn document_text(text: &str) -> Result<&str> {
    if text.len() > MAX_IMPORT {
        return Err("Подписка превышает 1 MiB");
    }
    Ok(text.strip_prefix('\u{feff}').unwrap_or(text))
}

pub fn parse_list(text: &str) -> Result<Vec<Node>> {
    parse_list_body(document_text(text)?)
}

fn parse_list_body(text: &str) -> Result<Vec<Node>> {
    parse_list_body_checked(text, false)
}

fn parse_list_body_checked(text: &str, recovery: bool) -> Result<Vec<Node>> {
    let decoded;
    let text = if !text.contains("://") {
        decoded = decode(text).map_err(|_| {
            "Не распознан список ключей. Вставьте полный ключ со схемой или список в Base64."
        })?;
        document_text(&decoded)?
    } else {
        text
    };
    let lines: Vec<_> = text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
        .collect();
    if lines.is_empty() {
        return Err("Список ключей пуст. Вставьте хотя бы один ключ.");
    }
    if lines.len() > MAX_NODES {
        return Err("В списке больше 64 серверов. Импортируйте до 64 серверов за раз.");
    }
    lines
        .into_iter()
        .map(|line| {
            // In offline recovery, a subscription URL must not be interpreted as
            // a proxy address. Check the decoded list, not just the original text.
            if recovery
                && Url::parse(line).is_ok_and(|url| {
                    matches!(url.scheme(), "http" | "https")
                        && (url.path() != "/" || url.query().is_some())
                })
            {
                return Err("Offline recovery requires explicit VPN keys, not subscription URLs");
            }
            parse_link(line)
        })
        .collect()
}

/// Recovery never enters the network subscription path, including wrapped or
/// encoded input. HTTP(S) proxy keys may be explicit origin addresses only.
pub fn import_recovery_keys(text: &str) -> Result<Vec<Node>> {
    let text = document_text(text)?.trim();
    let unwrapped;
    let text = if let Some(inner) = strip_ascii_prefix(text, "happ://add/") {
        unwrapped = if inner.contains("://") {
            inner.to_owned()
        } else {
            unescape(inner)?
        };
        unwrapped.as_str()
    } else {
        text
    };
    parse_list_body_checked(text, true)
}

#[derive(Debug, Default, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ImportKind {
    #[default]
    Auto,
    Keys,
    Subscription,
}
// Keep subscription target classification independently testable without a request.
fn safe_subscription_target(url: &Url) -> bool {
    url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
}

fn subscription_url(text: &str, kind: ImportKind) -> Option<Url> {
    // URL parsing discards newlines and tabs. Only one intact URL can be a
    // subscription; a pasted list must stay in the local key parser.
    if text.chars().any(char::is_control) {
        return None;
    }
    Url::parse(text).ok().filter(|u| {
        safe_subscription_target(u)
            && (kind == ImportKind::Subscription || u.port().is_none() || u.path() != "/")
    })
}

fn subscription_redirect(base: &Url, location: &str) -> Result<Url> {
    let url = base
        .join(location)
        .map_err(|_| "Некорректное перенаправление")?;
    if !safe_subscription_target(&url) {
        return Err("Подписка перенаправляет на небезопасный адрес");
    }
    Ok(url)
}

fn subscription_request_error(error: ureq::Error) -> &'static str {
    // The HTTP response is from the subscription service, not authentication to a VPN node.
    match error {
        ureq::Error::Status(401 | 403, _) => {
            "Сервис подписки отказал в доступе. Проверьте ссылку и статус подписки у провайдера."
        }
        ureq::Error::Status(404 | 410, _) => {
            "Подписка по этой ссылке не найдена. Запросите актуальную ссылку у провайдера."
        }
        ureq::Error::Status(429, _) => {
            "Сервис подписки ограничил частоту запросов. Повторите попытку позже."
        }
        ureq::Error::Status(500..=599, _) => "Ошибка сервиса подписки. Повторите попытку позже.",
        ureq::Error::Status(_, _) => "Сервис подписки вернул ошибку HTTP.",
        ureq::Error::Transport(_) => {
            "Не удалось загрузить подписку по HTTPS. Проверьте соединение и повторите попытку."
        }
    }
}

pub fn import(text: &str, proxy: Option<u16>) -> Result<Vec<Node>> {
    import_with_kind(text, proxy, ImportKind::Auto)
}
pub fn import_with_kind(text: &str, proxy: Option<u16>, kind: ImportKind) -> Result<Vec<Node>> {
    let text = document_text(text)?.trim();
    let unwrapped;
    let text = if let Some(inner) = strip_ascii_prefix(text, "happ://add/") {
        unwrapped = if inner.contains("://") {
            inner.to_owned()
        } else {
            unescape(inner)?
        };
        unwrapped.as_str()
    } else {
        text
    };
    if kind == ImportKind::Keys {
        return parse_list_body(text);
    }
    let subscription = subscription_url(text, kind);
    if kind == ImportKind::Subscription && subscription.is_none() {
        return Err("Подписка должна быть HTTPS-ссылкой без встроенного логина и пароля");
    }
    if let Some(mut url) = subscription {
        let mut builder = ureq::AgentBuilder::new()
            .timeout(std::time::Duration::from_secs(20))
            .redirects(0);
        if let Some(port) = proxy {
            builder = builder.proxy(
                ureq::Proxy::new(format!("http://127.0.0.1:{port}"))
                    .map_err(|_| "Ошибка локального прокси")?,
            );
        }
        let agent = builder.build();
        for _ in 0..5 {
            let response = agent
                .get(url.as_str())
                .call()
                .map_err(subscription_request_error)?;
            if matches!(response.status(), 301 | 302 | 303 | 307 | 308) {
                url = subscription_redirect(
                    &url,
                    response
                        .header("Location")
                        .ok_or("Некорректное перенаправление подписки")?,
                )?;
                continue;
            }
            use std::io::Read;
            let mut body = String::new();
            response
                .into_reader()
                .take(MAX_IMPORT as u64 + 1)
                .read_to_string(&mut body)
                .map_err(|_| "Не удалось прочитать подписку")?;
            return parse_list(&body);
        }
        return Err("Слишком много перенаправлений подписки");
    }
    parse_list_body(text)
}
/// Pin only the dial address; preserve TLS SNI and transport host names.
pub fn pin_address(node: &Node, ip: std::net::IpAddr) -> Node {
    let mut node = node.clone();
    let key = if node.outbound["settings"]["vnext"].is_array() {
        "vnext"
    } else {
        "servers"
    };
    let host = node.outbound["settings"][key][0]["address"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    node.outbound["settings"][key][0]["address"] = json!(ip.to_string());
    let stream = &mut node.outbound["streamSettings"];
    if stream["security"] == "tls"
        && stream["tlsSettings"]["serverName"]
            .as_str()
            .is_none_or(str::is_empty)
    {
        stream["tlsSettings"]["serverName"] = json!(host);
    }
    let path = match stream["network"].as_str().unwrap_or("tcp") {
        "ws" if stream["wsSettings"]["headers"]["Host"]
            .as_str()
            .is_none_or(str::is_empty) =>
        {
            Some(("wsSettings", "host"))
        }
        "grpc" => Some(("grpcSettings", "authority")),
        "xhttp" => Some(("xhttpSettings", "host")),
        "httpupgrade" => Some(("httpupgradeSettings", "host")),
        _ => None,
    };
    if let Some((settings, field)) = path {
        if stream[settings][field].as_str().is_none_or(str::is_empty) {
            stream[settings][field] = json!(host);
        }
    }
    node
}

pub fn config(node: &Node, port: u16) -> Value {
    json!({"log":{"loglevel":"none"},"inbounds":[{"tag":"browser","listen":"127.0.0.1","port":port,"protocol":"http","settings":{}}],"outbounds":[node.outbound.clone()]})
}
pub fn browser_args(port: u16) -> String {
    format!("--proxy-server=http://127.0.0.1:{port} --proxy-bypass-list=<-loopback> --disable-quic --force-webrtc-ip-handling-policy=disable_non_proxied_udp")
}

/// Public metadata only, never address, username, password or UUID.
pub fn description(node: &Node) -> String {
    let protocol = node.outbound["protocol"].as_str().unwrap_or("proxy");
    let transport = node.outbound["streamSettings"]["network"]
        .as_str()
        .unwrap_or("tcp");
    let security = node.outbound["streamSettings"]["security"]
        .as_str()
        .unwrap_or("proxy");
    format!("{protocol} / {transport} / {security}").to_uppercase()
}
/// Explicit user-triggered connectivity/HTTP RTT probe, not ICMP or server load.
pub fn probe(port: u16) -> Result<u128> {
    crate::vpn_probe::check(port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscription_targets_never_accept_userinfo_including_password_only() {
        let language = crate::storage::Language::En;
        assert_eq!(
            crate::i18n::template(
                "Подписка должна быть HTTPS-ссылкой без встроенного логина и пароля",
                language
            ),
            "Subscription must be an HTTPS URL without embedded username or password"
        );
        assert_eq!(
            crate::i18n::template("Для пароля прокси укажите логин", language),
            "A proxy password requires a username"
        );
        let base = Url::parse("https://example.test/subscription").unwrap();
        let targets = [
            "https://user:synthetic@example.test/list",
            "https://:synthetic@example.test/list",
            "http://example.test/list",
        ];
        let invalid = targets
            .iter()
            .enumerate()
            .filter_map(|(i, target)| {
                (subscription_url(target, ImportKind::Subscription).is_some()
                    || subscription_url(target, ImportKind::Auto).is_some()
                    || subscription_redirect(&base, target).is_ok())
                .then_some(i)
            })
            .collect::<Vec<_>>();
        assert!(
            invalid.is_empty(),
            "unsafe subscription cases accepted (indexes): {invalid:?}"
        );
        assert!(subscription_redirect(&base, "//:synthetic@example.test/list").is_err());
        assert_eq!(
            subscription_redirect(&base, "/new-list").unwrap().as_str(),
            "https://example.test/new-list"
        );
        assert!(subscription_url(
            "https://example.test/list?token=synthetic",
            ImportKind::Subscription
        )
        .is_some());
        assert!(subscription_url("https://example.test:8443/", ImportKind::Auto).is_none());
    }

    #[test]
    fn proxy_with_password_only_must_not_silently_discard_password() {
        for scheme in ["http", "https", "socks5"] {
            let proxy = format!("{scheme}://:synthetic@example.test:8443");
            assert!(
                parse_link(&proxy).is_err(),
                "password-only {scheme} accepted, then dropped"
            );
        }
        let authenticated = parse_link("http://user:synthetic@example.test:8080").unwrap();
        assert_eq!(
            authenticated.outbound["settings"]["servers"][0]["users"][0]["pass"],
            "synthetic"
        );
    }

    const ID: &str = "11111111-2222-4333-8444-555555555555";

    fn assert_equivalent_fixture(input: &str, canonical: &str) {
        let expected = import_with_kind(canonical, None, ImportKind::Keys).unwrap();
        let actual = import_with_kind(input, None, ImportKind::Keys).unwrap();
        assert_eq!(actual.len(), expected.len());
        for (a, e) in actual.iter().zip(&expected) {
            assert_eq!(a.name, e.name);
            assert_eq!(a.outbound, e.outbound);
        }
    }

    #[test]
    fn import_format_mixed_case_vmess_scheme_preserves_payload_and_tls() {
        let mut value = json!({"add":"127.0.0.1","port":443,"id":ID,"tls":"tls","ps":"MiXeD"});
        let payload = STANDARD.encode(value.to_string());
        assert_equivalent_fixture(&format!("VmEsS://{payload}"), &format!("vmess://{payload}"));
        value["tls"] = json!("TLS-typo");
        let invalid = format!("VMESS://{}", STANDARD.encode(value.to_string()));
        assert!(import_with_kind(&invalid, None, ImportKind::Keys).is_err());
    }

    #[test]
    fn import_format_mixed_case_shadowsocks_legacy_scheme_preserves_credentials() {
        let payload = STANDARD.encode("aes-128-gcm:Mixed:Pass@127.0.0.1:8388");
        assert_equivalent_fixture(
            &format!("sS://{payload}#Case"),
            &format!("ss://{payload}#Case"),
        );
    }

    #[test]
    fn import_format_mixed_case_clear_happ_wrapper_preserves_escapes() {
        let encoded = "trojan%3A%2F%2FMiXeD%2540Case%40127.0.0.1%3A443%23Label";
        assert_equivalent_fixture(
            &format!("HaPp://AdD/{encoded}"),
            &format!("happ://add/{encoded}"),
        );
        assert!(import_with_kind(
            "HAPP://crypt/not-a-supported-wrapper",
            None,
            ImportKind::Keys
        )
        .is_err());
    }

    #[test]
    fn import_format_local_protocol_matrix_and_atomic_failure() {
        let vmess = json!({"add":"127.0.0.1","port":443,"id":ID,"net":"ws","tls":"tls"});
        let sip002 = URL_SAFE_NO_PAD.encode("aes-128-gcm:MiXeD");
        let legacy = STANDARD.encode("aes-128-gcm:MiXeD@127.0.0.1:8388");
        let fixtures = [
            (
                format!("vless://{ID}@[::1]:443?type=grpc&security=tls"),
                "vless",
            ),
            (
                format!("vmess://{}", STANDARD.encode(vmess.to_string())),
                "vmess",
            ),
            ("trojan://MiXeD@127.0.0.1:443".into(), "trojan"),
            (format!("ss://{sip002}@127.0.0.1:8388"), "shadowsocks"),
            (
                "ss://aes-128-gcm:MiXeD@127.0.0.1:8388".into(),
                "shadowsocks",
            ),
            (format!("ss://{legacy}"), "shadowsocks"),
            ("socks://[::1]:1080".into(), "socks"),
            ("socks5://User:MiXeD@127.0.0.1:1080".into(), "socks"),
            ("http://127.0.0.1:8080".into(), "http"),
            ("https://[::1]:8443".into(), "http"),
        ];
        let keys = fixtures
            .iter()
            .map(|(link, _)| &**link)
            .collect::<Vec<_>>()
            .join("\r\n");
        for document in [
            keys.clone(),
            STANDARD.encode(&keys),
            URL_SAFE_NO_PAD.encode(&keys),
        ] {
            let nodes = import_with_kind(&document, None, ImportKind::Keys).unwrap();
            assert_eq!(nodes.len(), fixtures.len());
            for (n, (_, protocol)) in nodes.iter().zip(&fixtures) {
                assert_eq!(n.outbound["protocol"], *protocol);
            }
        }
        for unknown in ["wireguard", "tuic", "hysteria2"] {
            let partial = format!("{keys}\n{unknown}://127.0.0.1:443");
            assert!(import_with_kind(&partial, None, ImportKind::Keys).is_err());
        }
    }

    #[test]
    fn import_format_utf8_signatures_at_document_boundaries_only() {
        let normal = "trojan://MiXeD%EF%BB%BFCase@127.0.0.1:443#Label\r\nsocks5://[::1]:1080";
        let signed = format!("\u{feff}{normal}");
        for text in [
            signed.clone(),
            STANDARD.encode(&signed),
            format!("\u{feff}{}", STANDARD.encode(normal)),
            format!("\u{feff}{}", URL_SAFE_NO_PAD.encode(&signed)),
        ] {
            assert_equivalent_fixture(&text, normal);
            assert_eq!(parse_list(&text).unwrap().len(), 2);
        }
        let wrapped = "\u{feff}happ://add/socks5%3A%2F%2F127.0.0.1%3A1080";
        assert_equivalent_fixture(wrapped, "socks5://127.0.0.1:1080");
        assert!(parse_list(&format!("\u{feff}{signed}")).is_err());
        assert!(import_with_kind(&format!("\u{feff}{signed}"), None, ImportKind::Keys).is_err());
        let later = "http://127.0.0.1:8080\n\u{feff}socks5://[::1]:1080";
        assert!(parse_list(later).is_err());
        let over_limit = format!("\u{feff}{}", "a".repeat(MAX_IMPORT));
        assert_eq!(
            import_with_kind(&over_limit, None, ImportKind::Keys).unwrap_err(),
            "Подписка превышает 1 MiB"
        );
    }

    #[test]
    fn vmess_explicit_tls_setting_never_defaults_to_plaintext() {
        let import = |tls: Option<Value>| {
            let mut payload = json!({"add":"127.0.0.1","port":443,"id":ID});
            if let Some(tls) = tls {
                payload["tls"] = tls;
            }
            let link = format!("vmess://{}", STANDARD.encode(payload.to_string()));
            import_with_kind(&link, None, ImportKind::Keys)
        };
        for unsupported in [
            json!(true),
            json!(1),
            Value::Null,
            json!({}),
            json!(["tls"]),
        ] {
            assert!(
                import(Some(unsupported)).is_err(),
                "an explicit unrecognized TLS setting must not select plaintext"
            );
        }
        for (value, expected) in [
            (None, "none"),
            (Some(json!("")), "none"),
            (Some(json!("none")), "none"),
            (Some(json!("tls")), "tls"),
        ] {
            let nodes = import(value).unwrap();
            let outbound = &config(&nodes[0], 18080)["outbounds"][0];
            assert_eq!(outbound["streamSettings"]["security"], expected);
            assert_eq!(outbound["settings"]["vnext"][0]["address"], "127.0.0.1");
        }
    }

    #[test]
    fn import_diagnostics_distinguish_scheme_endpoint_port_and_credentials_without_echo() {
        let cases = [
            // Unknown schemes must not be misreported as missing/invalid ports.
            ("happ://crypt/secret-token", UNSUPPORTED_KEY),
            (
                "HyStErIa2://secret-user@private.invalid:bad",
                UNSUPPORTED_KEY,
            ),
            ("file:///secret-token", UNSUPPORTED_KEY),
            ("http://secret-user@:443", MISSING_HOST),
            ("socks5://[bad-secret-token]:1080", INVALID_HOST),
            ("trojan://secret-user@private.invalid:65536", INVALID_PORT),
            ("socks5://private.invalid:0", INVALID_PORT),
            (
                "socks5://private.invalid",
                "В ключе нет порта сервера. Скопируйте адрес вместе с портом.",
            ),
            ("trojan://private.invalid:443", "Пустой пароль Trojan"),
            (
                "vless://secret-token@private.invalid:443",
                "Некорректный UUID в ключе. Скопируйте полный ключ из приложения провайдера.",
            ),
            (
                "secret-token !",
                "Не распознан список ключей. Вставьте полный ключ со схемой или список в Base64.",
            ),
        ];
        for (i, (key, expected)) in cases.iter().enumerate() {
            let actual = import_with_kind(key, None, ImportKind::Keys).unwrap_err();
            assert_eq!(actual, *expected, "diagnostic case {i}");
            assert!(!["secret-token", "secret-user", "private.invalid"]
                .iter()
                .any(|s| actual.contains(s)));
        }
        // The whole list fails; no valid prefix escapes for storage.
        let partial = "socks5://127.0.0.1:1080\nhapp://crypt/secret-token";
        assert_eq!(
            import_with_kind(partial, None, ImportKind::Keys).unwrap_err(),
            UNSUPPORTED_KEY
        );
    }

    #[test]
    fn key_mode_never_silently_discards_subscription_paths_or_query_tokens() {
        for (key, kind) in [
            (
                "https://private.invalid/list/secret-token",
                ImportKind::Keys,
            ),
            (
                "https://private.invalid:8443/?secret-token",
                ImportKind::Keys,
            ),
            ("http://private.invalid/secret-token", ImportKind::Auto),
        ] {
            assert_eq!(import_with_kind(key, None, kind).unwrap_err(), PROXY_PATH);
        }
        // No network I/O: verify the user-selected subscription path remains intact.
        let sub = "https://private.invalid/list?token=synthetic";
        assert_eq!(
            subscription_url(sub, ImportKind::Subscription)
                .unwrap()
                .as_str(),
            sub
        );
        assert_eq!(
            subscription_url(sub, ImportKind::Auto).unwrap().as_str(),
            sub
        );
        let proxy = "https://user:synthetic@127.0.0.1:8443/#Proxy";
        assert_eq!(
            import_with_kind(proxy, None, ImportKind::Keys).unwrap()[0].name,
            "Proxy"
        );
    }

    #[test]
    fn subscription_http_errors_explain_the_service_response_not_the_vpn_credentials() {
        for (status, expected) in [
            (401, "Сервис подписки отказал в доступе. Проверьте ссылку и статус подписки у провайдера."),
            (403, "Сервис подписки отказал в доступе. Проверьте ссылку и статус подписки у провайдера."),
            (404, "Подписка по этой ссылке не найдена. Запросите актуальную ссылку у провайдера."),
            (410, "Подписка по этой ссылке не найдена. Запросите актуальную ссылку у провайдера."),
            (429, "Сервис подписки ограничил частоту запросов. Повторите попытку позже."),
            (503, "Ошибка сервиса подписки. Повторите попытку позже."),
            (400, "Сервис подписки вернул ошибку HTTP."),
        ] {
            let response = ureq::Response::new(status, "secret-reason", "secret-body").unwrap();
            let result = subscription_request_error(ureq::Error::Status(status, response));
            assert_eq!(result, expected);
            assert!(!result.contains("secret-"));
        }
    }

    #[test]
    fn pinning_preserves_transport_hosts() {
        for transport in ["ws", "xhttp", "grpc"] {
            let original = parse_list(&format!(
                "vless://{ID}@example.com:443?security=tls&type={transport}"
            ))
            .unwrap()
            .remove(0);
            let pinned = pin_address(&original, "192.0.2.1".parse().unwrap());
            assert_eq!(
                pinned.outbound["settings"]["vnext"][0]["address"],
                "192.0.2.1"
            );
            assert_eq!(
                pinned.outbound["streamSettings"]["tlsSettings"]["serverName"],
                "example.com"
            );
            let (field, key) = if transport == "grpc" {
                ("grpcSettings", "authority")
            } else if transport == "ws" {
                ("wsSettings", "host")
            } else {
                ("xhttpSettings", "host")
            };
            assert_eq!(pinned.outbound["streamSettings"][field][key], "example.com");
            assert_eq!(
                original.outbound["settings"]["vnext"][0]["address"],
                "example.com"
            );
        }
        let original=parse_list(&format!("vless://{ID}@example.com:443?security=tls&type=ws&host=cdn.example.org&sni=tls.example.org")).unwrap().remove(0);
        let pinned = pin_address(&original, "192.0.2.2".parse().unwrap());
        assert_eq!(
            pinned.outbound["streamSettings"]["wsSettings"]["host"],
            "cdn.example.org"
        );
        assert_eq!(
            pinned.outbound["streamSettings"]["tlsSettings"]["serverName"],
            "tls.example.org"
        );
    }
    #[test]
    fn vless_reality_and_no_direct_fallback() {
        let n=parse_link(&format!("vless://{ID}@example.com:443?security=reality&pbk=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA&sni=example.com&flow=xtls-rprx-vision#Test")).unwrap();
        let c = config(&n, 19080);
        assert_eq!(c["outbounds"].as_array().unwrap().len(), 1);
        assert_eq!(c["inbounds"][0]["listen"], "127.0.0.1");
        assert_eq!(
            c["outbounds"][0]["streamSettings"]["realitySettings"]["publicKey"],
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
        );
        assert!(!c.to_string().contains("freedom"));
    }
    fn legacy_ss_source(password: &str, suffix: &str) -> String {
        let endpoint = format!("aes-128-gcm:{password}@example.test:8388");
        format!("ss://{}{suffix}", STANDARD.encode(endpoint))
    }
    #[test]
    fn legacy_ss_import_preserves_display_label() {
        let labeled = import_with_kind(
            &legacy_ss_source("demo", "#Test%20Profile"),
            None,
            ImportKind::Keys,
        )
        .unwrap();
        assert_eq!(labeled[0].name, "Test Profile");
    }
    #[test]
    fn legacy_ss_import_preserves_literal_password() {
        for password in [
            "token/part",
            "token#part",
            "token?part",
            "literal%20value",
            "u@v:p",
        ] {
            let nodes =
                import_with_kind(&legacy_ss_source(password, ""), None, ImportKind::Keys).unwrap();
            let server = &nodes[0].outbound["settings"]["servers"][0];
            assert_eq!(server["password"], password);
            assert_eq!(server["address"], "example.test");
            assert_eq!(server["port"], 8388);
            assert_eq!(nodes[0].name, "ss · example.test");
        }
    }
    #[test]
    fn ipv6_proxy_import_produces_a_dialable_ip_not_a_url_authority() {
        let expected = "::1".parse::<std::net::IpAddr>().unwrap();
        for scheme in ["http", "https", "socks5"] {
            let nodes = import_with_kind(
                &format!("{scheme}://[::1]:8080#IPv6"),
                None,
                ImportKind::Keys,
            )
            .unwrap();
            let server = &nodes[0].outbound["settings"]["servers"][0];
            // Same numeric-IP check used by the system tunnel before DNS resolution.
            assert_eq!(
                server["address"]
                    .as_str()
                    .unwrap()
                    .parse::<std::net::IpAddr>()
                    .ok(),
                Some(expected)
            );
            assert_eq!(server["port"], 8080);
            assert_eq!(nodes[0].name, "IPv6");
            if scheme == "https" {
                assert_eq!(
                    nodes[0].outbound["streamSettings"]["tlsSettings"]["serverName"],
                    "::1"
                );
            }
        }
    }
    #[test]
    fn vmess_ipv6_keeps_dial_tls_and_websocket_host_forms_distinct() {
        for (address, expected) in [
            ("2001:db8::20", "2001:db8::20"),
            ("[2001:db8::20]", "2001:db8::20"),
            ("::1", "::1"),
        ] {
            let value = json!({"add":address, "port":443, "id":ID, "net":"ws", "tls":"tls"});
            let link = format!("vmess://{}", STANDARD.encode(value.to_string()));
            let nodes = import_with_kind(&link, None, ImportKind::Keys).unwrap();
            let out = &nodes[0].outbound;
            assert_eq!(out["settings"]["vnext"][0]["address"], expected);
            assert_eq!(out["streamSettings"]["tlsSettings"]["serverName"], expected);
            assert_eq!(
                out["streamSettings"]["wsSettings"]["host"],
                format!("[{expected}]")
            );
        }
    }

    #[test]
    fn protocols_and_transports() {
        for link in [
            format!("vless://{ID}@example.com:443?security=tls&type=ws&path=%2Fsocket"),
            format!("vless://{ID}@example.com:443?security=tls&type=grpc&serviceName=test"),
            format!("vless://{ID}@example.com:443?security=tls&type=xhttp&path=%2Ftest"),
            "trojan://password@example.com:443?sni=example.com".into(),
            "socks5://user:pass@example.com:1080".into(),
            "http://user:pass@example.com:8080".into(),
            "https://user:pass@example.com:8443".into(),
            "ss://YWVzLTEyOC1nY206cGFzc3dvcmQ@example.com:8388".into(),
        ] {
            assert!(parse_link(&link).is_ok(), "fixture failed");
        }
        let vmess=format!("vmess://{}",STANDARD.encode(format!(r#"{{"v":"2","ps":"VMess","add":"example.com","port":"443","id":"{ID}","aid":"0","net":"ws","path":"/socket","tls":"tls"}}"#)));
        assert_eq!(parse_link(&vmess).unwrap().outbound["protocol"], "vmess");
    }
    #[test]
    fn rejects_insecure_unsupported_and_malformed() {
        for link in [
            "vless://bad@example.com:443",
            "trojan://password@example.com:443?allowInsecure=1",
            "ss://YWVzLTEyOC1nY206cGFzc3dvcmQ@example.com:8388?plugin=test",
            "hysteria2://secret@example.com:443",
            "file:///tmp/config",
            "vless://11111111-2222-4333-8444-555555555555@example.com:443?type=unknown",
        ] {
            assert!(parse_link(link).is_err());
        }
    }
    #[test]
    fn multiline_proxy_list_is_not_a_subscription_target() {
        for separator in ["\n", "\r\n"] {
            let text = format!(
                "https://first.example.test:8443/{separator}socks5://second.example.test:1080"
            );
            // Assert the network-free dispatch boundary before exercising Auto.
            assert!(subscription_url(&text, ImportKind::Auto).is_none());
            assert!(subscription_url(&text, ImportKind::Subscription).is_none());
            assert!(import_with_kind(&text, None, ImportKind::Subscription).is_err());
            let nodes = import_with_kind(&text, None, ImportKind::Auto).unwrap();
            assert_eq!(nodes.len(), 2);
            assert_eq!(nodes[0].outbound["protocol"], "http");
            assert_eq!(nodes[1].outbound["protocol"], "socks");
        }
        assert!(subscription_url("https://first.example.test/list", ImportKind::Auto).is_some());
    }

    #[test]
    fn subscriptions_and_limits() {
        let list = "socks5://example.com:1080\nhttp://example.com:8080";
        assert_eq!(parse_list(&STANDARD.encode(list)).unwrap().len(), 2);
        assert_eq!(parse_list(list).unwrap().len(), 2);
        assert!(parse_list(&"http://example.com:8080\n".repeat(65)).is_err());
        assert!(parse_list(&"x".repeat(MAX_IMPORT + 1)).is_err());
    }
    #[test]
    fn secrets_not_in_errors_or_debug() {
        let n = parse_link("trojan://SENSITIVE_PASSWORD@example.com:443").unwrap();
        assert!(!format!("{n:?}").contains("SENSITIVE_PASSWORD"));
        let e = parse_link("unsupported://SENSITIVE_PASSWORD@example.com:443").unwrap_err();
        assert!(!e.contains("SENSITIVE_PASSWORD"));
    }
    #[test]
    fn explicit_import_kind_resolves_https_proxy_ambiguity() {
        let nodes = import_with_kind("https://example.com:443", None, ImportKind::Keys).unwrap();
        assert_eq!(nodes[0].outbound["protocol"], "http");
        assert!(
            import_with_kind("http://example.com/list", None, ImportKind::Subscription).is_err()
        );
    }
    #[test]
    fn plain_happ_links_preserve_escaped_secrets() {
        let nodes = import("happ://add/trojan://pa%40ss@example.com:443", None).unwrap();
        assert_eq!(
            nodes[0].outbound["settings"]["servers"][0]["password"],
            "pa@ss"
        );
        assert_eq!(
            import("happ://add/socks5%3A%2F%2Fexample.com%3A1080", None)
                .unwrap()
                .len(),
            1
        );
    }
    #[test]
    fn browser_proxy_disables_bypasses() {
        let args = browser_args(12345);
        assert!(args.contains("127.0.0.1:12345"));
        assert!(args.contains("--disable-quic"));
        assert!(args.contains("disable_non_proxied_udp"));
        assert!(args.contains("<-loopback>"));
    }
}
