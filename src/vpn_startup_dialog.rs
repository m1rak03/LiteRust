//! Native pre-WebView dialog: no browser, direct connection, or subscription
//! request is created while recovery is active.
use literust_browser::{
    vpn::{Vault, MAX_IMPORT},
    vpn_platform::{self, Tunnel},
    vpn_startup_recovery::Recovery,
};
use std::{io, path::Path};
use windows::{
    core::HSTRING,
    Win32::{
        Foundation::HGLOBAL,
        System::{
            DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        },
        UI::WindowsAndMessaging::*,
    },
};

fn message(text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from("LiteRust — восстановление VPN"),
            style,
        )
    }
}

fn alert(text: &str) {
    message(text, MB_OK | MB_ICONWARNING);
}

fn clipboard_keys() -> io::Result<String> {
    // Read only after the user explicitly agrees in the native dialog.
    struct Clipboard;
    impl Drop for Clipboard {
        fn drop(&mut self) {
            let _ = unsafe { CloseClipboard() };
        }
    }
    let err = || io::Error::other("Не удалось прочитать ключ из буфера обмена");
    unsafe {
        OpenClipboard(None).map_err(|_| err())?;
        let _clipboard = Clipboard;
        // CF_UNICODETEXT = 13 (Win32 clipboard format).
        let memory = HGLOBAL(GetClipboardData(13).map_err(|_| err())?.0);
        let bytes = GlobalSize(memory);
        if !(2..=(MAX_IMPORT + 1) * 2).contains(&bytes) {
            return Err(err());
        }
        let data = GlobalLock(memory);
        if data.is_null() {
            return Err(err());
        }
        let units = std::slice::from_raw_parts(data.cast::<u16>(), bytes / 2);
        let result = units
            .iter()
            .position(|&unit| unit == 0)
            .ok_or_else(err)
            .and_then(|len| String::from_utf16(&units[..len]).map_err(|_| err()));
        let _ = GlobalUnlock(memory);
        result
    }
}

pub(super) fn start(
    root: &Path,
    original: &mut Vault,
    private: bool,
) -> io::Result<Option<Tunnel>> {
    let mut recovery = Recovery::new(original, private);
    loop {
        let error = match recovery.attempt(Tunnel::start, |vault| vpn_platform::save(root, vault)) {
            Ok(tunnel) => {
                *original = recovery.candidate().clone();
                return Ok(Some(tunnel));
            }
            Err(error) => error,
        };
        super::startup_log("VPN startup or recovery failed; direct connection blocked");
        // Show only fixed categories, never raw OS/engine errors or keys.
        let reason = match error.to_string().as_str() {
            "Рядом с браузером нет xray.exe. Распакуйте полный комплект LiteRust" => {
                "Не найден xray.exe. Установите полный комплект LiteRust."
            }
            "Движок VPN отклонил ключ или не смог запуститься" => {
                "Движок VPN отклонил ключ или завершился."
            }
            "Движок VPN не открыл локальный порт за 5 секунд" => {
                "VPN не открыл локальный порт за 5 секунд."
            }
            "Не удалось запустить движок VPN" => {
                "Не удалось запустить xray.exe."
            }
            _ => "Не удалось запустить или сохранить настройки VPN.",
        };
        if !retry_requested(&mut recovery, reason, private) {
            return Ok(None);
        }
    }
}

// A dismissed clipboard prompt, rejected paste, or empty alternate-server
// list is not consent to start the previous route again. Keep the same
// error on screen until an explicit retry or a valid server choice.
fn retry_requested(recovery: &mut Recovery<'_>, reason: &str, private: bool) -> bool {
    let prompt = if private {
        "VPN не запустился. Прямое соединение заблокировано.\n\nПовторить попытку?\nДля изменения ключа откройте обычное окно LiteRust."
    } else {
        "VPN не запустился. Интернет через LiteRust заблокирован.\n\nДа — повторить попытку.\nНет — выбрать другой сервер или вставить новый ключ.\nОтмена — закрыть LiteRust без изменений."
    };
    loop {
        let response = message(
            &format!("{reason}\n\n{prompt}"),
            if private {
                MB_RETRYCANCEL | MB_ICONWARNING | MB_DEFBUTTON2
            } else {
                MB_YESNOCANCEL | MB_ICONWARNING | MB_DEFBUTTON3
            },
        );
        if response == IDYES || response == IDRETRY {
            return true;
        }
        if private || response != IDNO {
            return false;
        }
        match message(
            "Да — попробовать следующий сохранённый сервер VPN.\nНет — импортировать ключ из буфера обмена (не HTTPS-подписку).\nОтмена — закрыть LiteRust без изменений.\n\nСтарые ключи сохраняются даже при неудачной попытке.",
            MB_YESNOCANCEL | MB_ICONQUESTION | MB_DEFBUTTON3,
        ) {
            IDYES => {
                if recovery.next_saved() {
                    return true;
                }
                alert("Нет другого сохранённого сервера. Можно импортировать ключ.");
            }
            IDNO => {
                if message(
                    "Скопируйте готовый ключ VPN в буфер обмена и нажмите «Да», чтобы LiteRust прочитал его локально.\n\nHTTPS-подписки не загружаются. Старые ключи не удаляются.",
                    MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                ) == IDYES
                {
                    if clipboard_keys()
                        .ok()
                        .is_some_and(|value| recovery.stage_keys(&value).is_ok())
                    {
                        return true;
                    }
                    alert("Нет совместимого ключа или список VPN заполнен. Сохранённые настройки не изменены.");
                }
            }
            _ => return false,
        }
    }
}
