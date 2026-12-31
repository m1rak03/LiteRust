//! Windows user-bound encrypted vault and an owned, kill-on-close Xray process.
use crate::{
    vpn::{self, Vault},
    vpn_file,
};
use std::{
    io::{self, Write},
    net::TcpListener,
    os::windows::{
        io::{AsHandle, AsRawHandle},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL, WAIT_TIMEOUT},
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
        System::{JobObjects::*, Threading::WaitForSingleObject},
    },
};
fn fail(message: &str) -> io::Error {
    io::Error::other(message)
}
pub(crate) fn crypt(bytes: &[u8], encrypt: bool) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes
            .len()
            .try_into()
            .map_err(|_| fail("VPN-профиль слишком большой"))?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let result = if encrypt {
            CryptProtectData(
                &input,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        result.map_err(|_| {
            fail("Не удалось открыть защищённый VPN-профиль этого пользователя Windows")
        })?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(bytes)
    }
}
pub fn load(root: &Path) -> io::Result<Vault> {
    let Some(stored) = vpn_file::read_ciphertext(root)? else {
        return Ok(Vault::default());
    };
    let bytes = crypt(&stored, false)?;
    let vault: Vault = serde_json::from_slice(&bytes).map_err(|_| fail("Повреждён VPN-профиль"))?;
    vpn_file::validate(&vault)?;
    Ok(vault)
}
pub fn save(root: &Path, vault: &Vault) -> io::Result<()> {
    vpn_file::validate(vault)?;
    let data = serde_json::to_vec(vault).map_err(|_| fail("Не удалось сохранить VPN"))?;
    vpn_file::replace_ciphertext(root, &crypt(&data, true)?)
}
struct Job(HANDLE);
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
pub struct Tunnel {
    child: Child,
    _job: Job,
    pub port: u16,
    pub socks_port: u16,
}
impl Drop for Tunnel {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Tunnel {
    pub fn start(vault: &Vault) -> io::Result<Self> {
        let mut node = vault.active().map_err(fail)?.clone();
        if vault.system_scope {
            use std::net::ToSocketAddrs;
            let key = if node.outbound["settings"]["vnext"].is_array() {
                "vnext"
            } else {
                "servers"
            };
            let host = node.outbound["settings"][key][0]["address"]
                .as_str()
                .ok_or_else(|| fail("Нет адреса VPN-сервера"))?
                .to_string();
            if host.parse::<std::net::IpAddr>().is_err() {
                let port = node.outbound["settings"][key][0]["port"]
                    .as_u64()
                    .unwrap_or(443) as u16;
                let ip = (host.as_str(), port)
                    .to_socket_addrs()?
                    .next()
                    .ok_or_else(|| fail("Не удалось разрешить адрес VPN"))?
                    .ip();
                node = vpn::pin_address(&node, ip);
            }
        }
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let socks_listener = TcpListener::bind(("127.0.0.1", 0))?;
        let socks_port = socks_listener.local_addr()?.port();
        drop(listener);
        drop(socks_listener);
        let engine = std::env::current_exe()?
            .parent()
            .ok_or_else(|| fail("Не найдена папка приложения"))?
            .join("xray.exe");
        if !engine.is_file() {
            return Err(fail(
                "Рядом с браузером нет xray.exe. Распакуйте полный комплект LiteRust",
            ));
        }
        let job = Job(unsafe {
            CreateJobObjectW(None, PCWSTR::null())
                .map_err(|_| fail("Не удалось создать группу VPN-процессов"))?
        });
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            )
            .map_err(|_| fail("Не удалось настроить остановку VPN"))?;
        }
        let mut child = Command::new(engine)
            .args(["run", "-config", "stdin:", "-format", "json"])
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| fail("Не удалось запустить движок VPN"))?;
        if unsafe { AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle())) }.is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(fail("Не удалось привязать VPN к процессу браузера"));
        }
        let mut tunnel = Self {
            child,
            _job: job,
            port,
            socks_port,
        };
        let mut config = vpn::config(&node, port);
        config["inbounds"].as_array_mut().unwrap().push(serde_json::json!({"tag":"system","listen":"127.0.0.1","port":socks_port,"protocol":"socks","settings":{"auth":"noauth","udp":true}}));
        let data = serde_json::to_vec(&config).map_err(|_| fail("Ошибка VPN-конфигурации"))?;
        tunnel
            .child
            .stdin
            .take()
            .ok_or_else(|| fail("Не удалось передать настройки VPN"))?
            .write_all(&data)?;
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if tunnel.child.try_wait()?.is_some() {
                return Err(fail("Движок VPN отклонил ключ или не смог запуститься"));
            }
            if owns_loopback_listeners(tunnel.child.id(), [port, socks_port])? && tunnel.alive() {
                return Ok(tunnel);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err(fail("Движок VPN не открыл локальный порт за 5 секунд"))
    }
    /// Monitor this particular owned child, not a PID that could be reused.
    pub fn backend(&self) -> io::Result<crate::vpn_hot::Backend> {
        let child = self.child.as_handle().try_clone_to_owned()?;
        Ok(crate::vpn_hot::Backend::new(self.port, move || unsafe {
            WaitForSingleObject(HANDLE(child.as_raw_handle()), 0) == WAIT_TIMEOUT
        }))
    }
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

/// Start and verify the candidate's local listener before committing either disk or
/// traffic. A failed startup/DPAPI save leaves the old route untouched, never DIRECT.
pub fn switch_browser_route(
    root: &Path,
    next: &Vault,
    relay: &mut crate::vpn_hot::Relay,
    current: &mut Option<Tunnel>,
) -> io::Result<()> {
    if !next.enabled || next.system_scope {
        return Err(fail("Недопустимый режим для смены VPN-сервера"));
    }
    let mut candidate = Tunnel::start(next)?;
    let backend = candidate.backend()?;
    if !candidate.alive() {
        return Err(fail("Новый движок VPN остановился"));
    }
    save(root, next).map_err(|_| fail("Не удалось сохранить защищённые настройки VPN"))?;
    relay.replace(Some(backend));
    *current = Some(candidate);
    Ok(())
}

/// Present only known, fixed categories. Raw engine/OS errors may contain
/// private paths or credentials and must never be shown in the hub.
pub fn switch_failure_message(error: &io::Error) -> &'static str {
    match error.to_string().as_str() {
        "Рядом с браузером нет xray.exe. Распакуйте полный комплект LiteRust" =>
            "Не найден xray.exe. Установите полный комплект LiteRust. Маршрут не изменён.",
        "Не удалось запустить движок VPN" =>
            "Не удалось запустить xray.exe. Маршрут не изменён.",
        "Движок VPN отклонил ключ или не смог запуститься" =>
            "Движок не принял конфигурацию или завершился. Проверьте параметры ключа. Маршрут не изменён.",
        "Движок VPN не открыл локальный порт за 5 секунд" =>
            "VPN не открыл локальный порт за 5 секунд. Маршрут не изменён.",
        "Не удалось сохранить защищённые настройки VPN" =>
            "Не удалось сохранить защищённые настройки VPN. Маршрут не изменён.",
        _ => "Не удалось применить новый VPN-сервер. Маршрут не изменён.",
    }
}

/// Exclusive binding prevents another listener from sharing the address pinned by WebView2.
pub(crate) fn exclusive_relay_listener() -> io::Result<TcpListener> {
    use std::os::windows::io::{FromRawSocket, OwnedSocket, RawSocket};
    use windows::Win32::Networking::WinSock::*;
    // Initialize Winsock through the standard library before calling Winsock directly.
    let _init = std::net::UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    unsafe {
        let socket = WSASocketW(
            AF_INET.0.into(),
            SOCK_STREAM.0,
            IPPROTO_TCP.0,
            None,
            0,
            WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT,
        )
        .map_err(|_| io::Error::from_raw_os_error(WSAGetLastError().0))?;
        let owned = OwnedSocket::from_raw_socket(socket.0 as RawSocket);
        if setsockopt(
            socket,
            SOL_SOCKET,
            SO_EXCLUSIVEADDRUSE,
            Some(&1_i32.to_ne_bytes()),
        ) == SOCKET_ERROR
        {
            return Err(io::Error::from_raw_os_error(WSAGetLastError().0));
        }
        let addr = SOCKADDR_IN {
            sin_family: AF_INET,
            sin_port: 0,
            sin_addr: IN_ADDR {
                S_un: IN_ADDR_0 {
                    S_addr: u32::from_ne_bytes([127, 0, 0, 1]),
                },
            },
            sin_zero: [0; 8],
        };
        if bind(
            socket,
            (&addr as *const SOCKADDR_IN).cast(),
            std::mem::size_of_val(&addr) as i32,
        ) == SOCKET_ERROR
            || listen(socket, 64) == SOCKET_ERROR
        {
            return Err(io::Error::from_raw_os_error(WSAGetLastError().0));
        }
        Ok(TcpListener::from(owned))
    }
}
/// Validate both listeners against the real candidate PID, not merely TCP connect success.
fn owns_loopback_listeners(pid: u32, ports: [u16; 2]) -> io::Result<bool> {
    use windows::Win32::{
        Foundation::ERROR_INSUFFICIENT_BUFFER,
        NetworkManagement::IpHelper::{
            GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
            TCP_TABLE_OWNER_PID_LISTENER,
        },
        Networking::WinSock::AF_INET,
    };
    let mut size = 0;
    let mut words = Vec::<u32>::new();
    for _ in 0..4 {
        let ptr = if words.is_empty() {
            None
        } else {
            Some(words.as_mut_ptr().cast())
        };
        let status = unsafe {
            GetExtendedTcpTable(
                ptr,
                &mut size,
                false,
                AF_INET.0.into(),
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if status == ERROR_INSUFFICIENT_BUFFER.0 {
            if !(4..=4 * 1024 * 1024).contains(&size) {
                return Err(fail("Не удалось проверить локальные порты VPN"));
            }
            words.resize((size as usize).div_ceil(4), 0);
            continue;
        }
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let Some(&count) = words.first() else {
            return Ok(false);
        };
        let row_start = std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table);
        let bytes = (size as usize).min(words.len() * 4);
        let row_size = std::mem::size_of::<MIB_TCPROW_OWNER_PID>();
        if row_start > bytes || count as usize > (bytes - row_start) / row_size {
            return Err(fail("Некорректная таблица локальных портов VPN"));
        }
        let mut owned = [false; 2];
        for index in 0..count as usize {
            // POD row, extent checked against the allocated storage above.
            let row = unsafe {
                words
                    .as_ptr()
                    .byte_add(row_start + index * row_size)
                    .cast::<MIB_TCPROW_OWNER_PID>()
                    .read_unaligned()
            };
            let address = row.dwLocalAddr.to_ne_bytes();
            if address != [127, 0, 0, 1] && address != [0; 4] {
                continue;
            }
            let port = u16::from_be(row.dwLocalPort as u16);
            if let Some(i) = ports.iter().position(|p| *p == port) {
                if row.dwOwningPid != pid || address != [127, 0, 0, 1] {
                    return Ok(false);
                }
                owned[i] = true;
            }
        }
        return Ok(owned == [true; 2]);
    }
    Err(fail(
        "Не удалось подтвердить владельца локальных портов VPN",
    ))
}
#[cfg(test)]
mod listener_owner_tests {
    use super::*;
    #[test]
    fn readiness_requires_both_exact_loopback_listeners_in_the_expected_process() {
        let a = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let b = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let ports = [
            a.local_addr().unwrap().port(),
            b.local_addr().unwrap().port(),
        ];
        let pid = std::process::id();
        assert!(owns_loopback_listeners(pid, ports).unwrap());
        assert!(!owns_loopback_listeners(pid.wrapping_add(1), ports).unwrap());
        drop(b);
        assert!(!owns_loopback_listeners(pid, ports).unwrap());
    }
}

#[cfg(test)]
mod vault_tests {
    use super::*;
    use std::fs;

    #[test]
    fn rejected_save_retains_last_loadable_dpapi_vault() {
        let root = std::env::temp_dir().join(format!(
            "literust-dpapi-{}",
            crate::profile::unique_id().unwrap()
        ));
        let original = Vault {
            enabled: true,
            nodes: vec![vpn::parse_link("socks5://127.0.0.1:1080").unwrap()],
            ..Default::default()
        };
        save(&root, &original).unwrap();
        let path = root.join("vpn.dpapi");
        let original_bytes = fs::read(&path).unwrap();
        let mut next = original.clone();
        // A synthetic JSON payload just below the size ceiling: the native
        // DPAPI envelope puts the actual stored file over that ceiling.
        let limit = 2 * 1024 * 1024;
        next.nodes[0].outbound["fixture"] = serde_json::json!("");
        let base_len = serde_json::to_vec(&next).unwrap().len();
        next.nodes[0].outbound["fixture"] = serde_json::json!("x".repeat(limit - base_len - 1));
        assert_eq!(serde_json::to_vec(&next).unwrap().len(), limit - 1);
        assert_eq!(
            save(&root, &next).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(fs::read(&path).unwrap() == original_bytes);
        next = original.clone();
        next.selected = next.nodes.len();
        assert!(save(&root, &next).is_err());
        assert!(fs::read(&path).unwrap() == original_bytes);
        let reopened = load(&root).unwrap();
        assert!(reopened.enabled);
        assert_eq!(
            reopened.active().unwrap().outbound,
            original.active().unwrap().outbound
        );
        fs::remove_dir_all(root).unwrap();
    }
}
