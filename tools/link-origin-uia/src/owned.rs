//! Scoped black-box UI Automation client. Only a disposable descendant job and
//! its verified foreground root/owned popup are eligible for input.
use std::{
    env,
    error::Error,
    io::{self, Write},
    mem::size_of,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{Interface, BSTR, PCWSTR, PWSTR},
    Win32::{
        Foundation::*,
        System::{Com::*, JobObjects::*, Threading::*, Variant::VARIANT},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
};
type R<T> = Result<T, Box<dyn Error>>;
type El = IUIAutomationElement;
struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
struct Launched {
    job: Owned,
    process: Owned,
    pid: u32,
}
unsafe fn launch(exe: &Path, url: &str) -> R<Launched> {
    let job = Owned(CreateJobObjectW(None, None)?);
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    SetInformationJobObject(
        job.0,
        JobObjectExtendedLimitInformation,
        &info as *const _ as *const std::ffi::c_void,
        size_of_val(&info) as u32,
    )?;
    let app: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
    // An explicit application path and only fixture-validated arguments. No shell, inherited handles or public URL.
    let mut cmd: Vec<u16> = format!("\"literust-browser.exe\" --profile main --open-url {url}")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    CreateProcessW(
        PCWSTR(app.as_ptr()),
        Some(PWSTR(cmd.as_mut_ptr())),
        None,
        None,
        false,
        CREATE_SUSPENDED,
        None,
        None,
        &si,
        &mut pi,
    )?;
    let process = Owned(pi.hProcess);
    let main_thread = Owned(pi.hThread);
    if let Err(e) = AssignProcessToJobObject(job.0, process.0) {
        TerminateProcess(process.0, 1)?;
        return Err(e.into());
    }
    if ResumeThread(main_thread.0) != 1 {
        return Err("Could not start the owned candidate exactly once".into());
    }
    Ok(Launched {
        job,
        process,
        pid: pi.dwProcessId,
    })
}
fn ok(v: bool, msg: &'static str) -> R<()> {
    if v {
        Ok(())
    } else {
        Err(msg.into())
    }
}
unsafe fn pid(h: HWND) -> u32 {
    let mut p = 0;
    GetWindowThreadProcessId(h, Some(&mut p));
    p
}
struct Scope {
    app: Launched,
    root: HWND,
    ui: IUIAutomation,
}
impl Scope {
    unsafe fn start(app: Launched) -> R<Self> {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        let ui2 = ui.cast::<IUIAutomation2>()?;
        ui2.SetConnectionTimeout(2500)?;
        ui2.SetTransactionTimeout(3500)?;
        let until = Instant::now() + Duration::from_secs(25);
        loop {
            ok(
                WaitForSingleObject(app.process.0, 0) == WAIT_TIMEOUT,
                "candidate exited before startup",
            )?;
            let h = GetForegroundWindow();
            if !h.is_invalid()
                && pid(h) == app.pid
                && GetAncestor(h, GA_ROOTOWNER) == h
                && IsWindowVisible(h).as_bool()
            {
                return Ok(Self { app, root: h, ui });
            }
            ok(
                Instant::now() < until,
                "exact candidate foreground HWND not observed; interactive desktop required",
            )?;
            thread::sleep(Duration::from_millis(80));
        }
    }
    unsafe fn member(&self, p: u32) -> R<()> {
        ok(p != 0, "missing provider PID")?;
        let handle = Owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p)?);
        let mut yes = windows::core::BOOL::default();
        IsProcessInJob(handle.0, Some(self.app.job.0), &mut yes)?;
        ok(
            yes.as_bool(),
            "provider process is not in this disposable job",
        )
    }
    unsafe fn window(&self, h: HWND) -> R<()> {
        ok(
            !h.is_invalid() && (h == self.root || GetAncestor(h, GA_ROOTOWNER) == self.root),
            "window is not owned by the candidate root",
        )?;
        self.member(pid(h))
    }
    unsafe fn foreground(&self) -> R<()> {
        ok(
            WaitForSingleObject(self.app.process.0, 0) == WAIT_TIMEOUT
                && pid(self.root) == self.app.pid
                && IsWindowVisible(self.root).as_bool(),
            "candidate closed or changed",
        )?;
        self.window(GetForegroundWindow())
    }
    unsafe fn roots(&self, menu: bool) -> R<Vec<El>> {
        self.foreground()?;
        let mut handles = vec![self.root];
        if menu {
            for h in [
                GetForegroundWindow(),
                GetLastActivePopup(self.root),
                GetWindow(self.root, GW_ENABLEDPOPUP).unwrap_or_default(),
            ] {
                if !h.is_invalid() && !handles.contains(&h) && IsWindowVisible(h).as_bool() {
                    self.window(h)?;
                    handles.push(h);
                }
            }
        }
        handles
            .into_iter()
            .map(|h| Ok(self.ui.ElementFromHandle(h)?))
            .collect()
    }
    unsafe fn items(&self, root: &El, t: UIA_CONTROLTYPE_ID) -> R<Vec<El>> {
        let c = self
            .ui
            .CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(t.0))?;
        let list = root.FindAll(TreeScope_Descendants, &c)?;
        let n = list.Length()?;
        ok((0..=512).contains(&n), "unexpected accessibility subtree")?;
        (0..n).map(|i| Ok(list.GetElement(i)?)).collect()
    }
    unsafe fn guard(&self, e: &El, menu: bool) -> R<()> {
        self.foreground()?;
        self.member(e.CurrentProcessId()?.try_into()?)?;
        ok(
            e.CurrentIsEnabled()?.as_bool() && !e.CurrentIsOffscreen()?.as_bool(),
            "target disabled or offscreen",
        )?;
        let roots = self.roots(menu)?;
        let walker = self.ui.RawViewWalker()?;
        let mut at = e.clone();
        for _ in 0..48 {
            for root in &roots {
                if self.ui.CompareElements(&at, root)?.as_bool() {
                    return Ok(());
                }
            }
            // Never walk through an unrelated provider or across a foreign HWND.
            self.member(at.CurrentProcessId()?.try_into()?)?;
            let h = at.CurrentNativeWindowHandle()?;
            if !h.is_invalid() {
                self.window(h)?;
            }
            at = walker.GetParentElement(&at)?;
        }
        Err("could not bind target to a known root".into())
    }
    // No desktop tree search. Match a visible unique type plus exact name or HTML AutomationId.
    unsafe fn find(
        &self,
        t: UIA_CONTROLTYPE_ID,
        names: &[&str],
        id: &str,
        menu: bool,
    ) -> R<Option<El>> {
        let mut found: Option<El> = None;
        for root in self.roots(menu)? {
            for e in self.items(&root, t)? {
                if (!id.is_empty() && e.CurrentAutomationId()? != id)
                    || (!names.is_empty()
                        && !names.contains(&e.CurrentName()?.to_string().as_str()))
                    || !e.CurrentIsEnabled()?.as_bool()
                    || e.CurrentIsOffscreen()?.as_bool()
                {
                    continue;
                }
                if let Some(prev) = &found {
                    ok(
                        self.ui.CompareElements(prev, &e)?.as_bool(),
                        "ambiguous named UIA target",
                    )?;
                } else {
                    found = Some(e);
                }
            }
        }
        if let Some(e) = &found {
            self.guard(e, menu)?;
        }
        Ok(found)
    }
    unsafe fn wait(&self, t: UIA_CONTROLTYPE_ID, names: &[&str], id: &str, menu: bool) -> R<El> {
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(e) = self.find(t, names, id, menu)? {
                return Ok(e);
            }
            if Instant::now() >= until {
                return Err(format!("not exposed in owned UIA tree: {id} {names:?}").into());
            }
            thread::sleep(Duration::from_millis(85));
        }
    }
    unsafe fn invoke(&self, e: &El, menu: bool) -> R<()> {
        let p: IUIAutomationInvokePattern = e.GetCurrentPatternAs(UIA_InvokePatternId)?;
        self.guard(e, menu)?;
        p.Invoke()?;
        Ok(())
    }
    unsafe fn show(&self, e: &El) -> R<()> {
        let target = e.cast::<IUIAutomationElement3>()?;
        self.guard(e, false)?;
        target.ShowContextMenu()?;
        Ok(())
    }
    unsafe fn tab(&self, title: &str) -> R<El> {
        let ru = format!("{title} Закрыть вкладку");
        let en = format!("{title} Close tab");
        self.wait(UIA_ButtonControlTypeId, &[title, &ru, &en], "", false)
    }
    unsafe fn select_source(&self) -> R<()> {
        self.invoke(&self.tab("L22 Source")?, false)
    }
    unsafe fn related(&self, name: &str, title: &str) -> R<()> {
        let e = self.wait(UIA_HyperlinkControlTypeId, &[name], "", false)?;
        self.show(&e)?;
        let item = self.wait(
            UIA_MenuItemControlTypeId,
            &[
                "Open link as a related tab",
                "Открыть ссылку с привязкой к этой странице",
            ],
            "",
            true,
        )?;
        let parent = self.ui.ControlViewWalker()?.GetParentElement(&item)?;
        ok(
            parent.CurrentControlType()? == UIA_MenuControlTypeId,
            "named custom item is not in a native menu",
        )?;
        self.invoke(&item, true)?;
        self.tab(title)?;
        Ok(())
    }
    unsafe fn inside_id(&self, e: &El, id: &str) -> R<()> {
        self.guard(e, false)?;
        let walker = self.ui.RawViewWalker()?;
        let mut at = e.clone();
        let root = self.ui.ElementFromHandle(self.root)?;
        for _ in 0..32 {
            if self.ui.CompareElements(&at, &root)?.as_bool() {
                break;
            }
            self.member(at.CurrentProcessId()?.try_into()?)?;
            if at.CurrentAutomationId()? == id {
                return Ok(());
            }
            at = walker.GetParentElement(&at)?;
        }
        Err("target is not inside the expected dialog".into())
    }
    unsafe fn preview(&self) -> R<()> {
        self.show(&self.tab("L22 B")?)?;
        let b = self.wait(
            UIA_ButtonControlTypeId,
            &[
                "Group tabs from the same page…",
                "Сгруппировать вкладки с одной страницы…",
            ],
            "group-related",
            false,
        )?;
        self.invoke(&b, false)?;
        let list = self.wait(UIA_ListControlTypeId, &[], "group-related-members", false)?;
        let rows = self.items(&list, UIA_ListItemControlTypeId)?;
        ok(rows.len() == 2, "preview is not two items")?;
        for (el, title) in rows.iter().zip(["L22 A", "L22 B"]) {
            self.guard(el, false)?;
            let name = el.CurrentName()?.to_string();
            if name != title {
                ok(name.is_empty(), "incorrect preview member name")?;
                let text = self.items(el, UIA_TextControlTypeId)?;
                ok(
                    text.iter()
                        .map(|t| t.CurrentName())
                        .collect::<windows::core::Result<Vec<_>>>()?
                        .into_iter()
                        .map(|v| v.to_string())
                        .filter(|s| !s.trim().is_empty())
                        .collect::<Vec<_>>()
                        == [title],
                    "wrong preview order or text",
                )?;
            }
        }
        Ok(())
    }
}
fn handshake(out: &str, expected: &str) -> R<()> {
    println!("{out}");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    ok(
        line.trim_end() == expected,
        "external evidence checkpoint failed",
    )
}
pub unsafe fn run() -> R<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    ok(
        args.len() == 2,
        "expected verified EXE and local synthetic URL",
    )?;
    let exe = PathBuf::from(&args[0]).canonicalize()?;
    ok(
        exe.file_name().and_then(|v| v.to_str()) == Some("literust-browser.exe"),
        "not the candidate binary",
    )?;
    let url = args[1].to_str().ok_or("invalid URL")?;
    let nonce = super::address(url).ok_or("requires exact nonce-scoped IPv4 loopback URL")?;
    let root =
        PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("missing test root")?).canonicalize()?;
    let leaf = root
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("bad fixture root")?;
    let suffix = leaf
        .strip_prefix(&format!("literust-l22-uia-{nonce}-"))
        .ok_or("wrong fixture root name")?;
    ok(
        root.parent() == Some(env::temp_dir().canonicalize()?.as_path())
            && suffix.len() == 6
            && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
            && root.read_dir()?.next().is_none(),
        "not a fresh test directory",
    )?;
    let scope = Scope::start(launch(&exe, url)?)?;
    // This fresh profile shows Accounts on its first Ready. The toolbar
    // covers/hides the page WebView until the service's actual Close control
    // is invoked. Don't bypass onboarding with a seed profile or injected IPC.
    let close_accounts = scope.wait(
        UIA_ButtonControlTypeId,
        &["Закрыть", "Close"],
        "accounts-close",
        false,
    )?;
    scope.invoke(&close_accounts, false)?;
    eprintln!("Invoked the owned first-run Accounts Close control; awaiting the fixture page.");
    let link = scope.wait(UIA_HyperlinkControlTypeId, &["Ordinary popup"], "", false)?;
    scope.invoke(&link, false)?;
    scope.tab("L22 Popup")?;
    scope.select_source()?;
    scope.related("Related A", "L22 A")?;
    scope.select_source()?;
    scope.related("Related B", "L22 B")?;
    scope.preview()?;
    let cancel = scope.wait(UIA_ButtonControlTypeId, &[], "group-menu-close", false)?;
    scope.invoke(&cancel, false)?;
    handshake("PREVIEW_CANCELLED", "CONFIRM")?;
    scope.preview()?;
    let input = scope.wait(UIA_EditControlTypeId, &[], "group-title", false)?;
    let value: IUIAutomationValuePattern = input.GetCurrentPatternAs(UIA_ValuePatternId)?;
    let name = format!("L22-{}", &nonce[..12]);
    scope.guard(&input, false)?;
    value.SetValue(&BSTR::from(&*name))?;
    ok(
        value.CurrentValue()? == name.as_str(),
        "group name not accepted",
    )?;
    let submit = scope.wait(UIA_ButtonControlTypeId, &["Сохранить", "Save"], "", false)?;
    scope.inside_id(&submit, "tab-group-menu")?;
    scope.invoke(&submit, false)?;
    handshake("CONFIRMED", "CLOSE")?;
    scope.foreground()?;
    PostMessageW(Some(scope.root), WM_CLOSE, WPARAM(0), LPARAM(0))?;
    // Web pages do not certify themselves clean. Confirm the genuine window-close
    // review for these known fixture tabs, never a blocked prompt or another dialog.
    let admit = scope.wait(
        UIA_ButtonControlTypeId,
        &["Закрыть окно", "Close window"],
        "smart-close-confirm",
        false,
    )?;
    scope.inside_id(&admit, "smart-close-dialog")?;
    scope.invoke(&admit, false)?;
    ok(
        WaitForSingleObject(scope.app.process.0, 20000) == WAIT_OBJECT_0,
        "normal window close did not exit",
    )?;
    let mut code = 1;
    GetExitCodeProcess(scope.app.process.0, &mut code)?;
    ok(code == 0, "candidate exit was not clean")?;
    println!("CLEAN_EXIT");
    Ok(())
}
