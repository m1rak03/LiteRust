//! Scoped black-box UI Automation client. Only a disposable descendant job and
//! its verified foreground root/owned popup are eligible for input.
use super::{can_reacquire, source_click_point, source_hit_ok, ApiKind};
use std::{
    env,
    error::Error,
    fmt,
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
        UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};
type R<T> = Result<T, Box<dyn Error>>;
type El = IUIAutomationElement;
#[derive(Debug)]
struct ApiFailure {
    name: &'static str,
    kind: ApiKind,
    hresult: u32,
}
impl fmt::Display for ApiFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.hresult == 0 {
            write!(f, "{}: no COM/Win32 result (HRESULT 0x00000000)", self.name)
        } else {
            write!(f, "{}: HRESULT 0x{:08X}", self.name, self.hresult)
        }
    }
}
impl Error for ApiFailure {}
fn api<T>(name: &'static str, kind: ApiKind, result: windows::core::Result<T>) -> R<T> {
    result.map_err(|e| {
        Box::new(ApiFailure {
            name,
            kind,
            hresult: e.code().0 as u32,
        }) as Box<dyn Error>
    })
}
// Stage names are compile-time fixture labels only, never provider-supplied text.
fn phase<T>(name: &'static str, result: R<T>) -> R<T> {
    result.map_err(|e| {
        let detail = e.downcast_ref::<windows::core::Error>().map_or_else(
            || e.to_string(),
            |w| format!("HRESULT 0x{:08X}", w.code().0 as u32),
        );
        format!("{name}: {detail}").into()
    })
}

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
        let handle = Owned(api(
            "OpenProcess(provider)",
            ApiKind::Strict,
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p),
        )?);
        let mut yes = windows::core::BOOL::default();
        api(
            "IsProcessInJob(provider)",
            ApiKind::Strict,
            IsProcessInJob(handle.0, Some(self.app.job.0), &mut yes),
        )?;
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
            .map(|h| {
                api(
                    "ElementFromHandle",
                    ApiKind::QueryObject,
                    self.ui.ElementFromHandle(h),
                )
            })
            .collect()
    }
    unsafe fn items(&self, root: &El, t: UIA_CONTROLTYPE_ID) -> R<Vec<El>> {
        let c = api(
            "CreatePropertyCondition",
            ApiKind::Strict,
            self.ui
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(t.0)),
        )?;
        let list = api(
            "FindAll(Descendants)",
            ApiKind::QueryObject,
            root.FindAll(TreeScope_Descendants, &c),
        )?;
        let n = api("ElementArray.Length", ApiKind::QueryProperty, list.Length())?;
        ok((0..=512).contains(&n), "unexpected accessibility subtree")?;
        (0..n)
            .map(|i| {
                api(
                    "ElementArray.GetElement",
                    ApiKind::QueryObject,
                    list.GetElement(i),
                )
            })
            .collect()
    }
    unsafe fn guard(&self, e: &El, menu: bool) -> R<()> {
        self.foreground()?;
        self.member(
            api(
                "target.CurrentProcessId",
                ApiKind::Strict,
                e.CurrentProcessId(),
            )?
            .try_into()?,
        )?;
        ok(
            api(
                "CurrentIsEnabled",
                ApiKind::QueryProperty,
                e.CurrentIsEnabled(),
            )?
            .as_bool()
                && !api(
                    "CurrentIsOffscreen",
                    ApiKind::QueryProperty,
                    e.CurrentIsOffscreen(),
                )?
                .as_bool(),
            "target disabled or offscreen",
        )?;
        let roots = self.roots(menu)?;
        let walker = api("RawViewWalker", ApiKind::Strict, self.ui.RawViewWalker())?;
        let mut at = e.clone();
        for _ in 0..48 {
            for root in &roots {
                if api(
                    "CompareElements(ancestor, root)",
                    ApiKind::Strict,
                    self.ui.CompareElements(&at, root),
                )?
                .as_bool()
                {
                    return Ok(());
                }
            }
            // Never walk through an unrelated provider or across a foreign HWND.
            self.member(
                api(
                    "ancestor.CurrentProcessId",
                    ApiKind::Strict,
                    at.CurrentProcessId(),
                )?
                .try_into()?,
            )?;
            let h = api(
                "ancestor.CurrentNativeWindowHandle",
                ApiKind::Strict,
                at.CurrentNativeWindowHandle(),
            )?;
            if !h.is_invalid() {
                self.window(h)?;
            }
            at = api(
                "RawView.GetParentElement",
                ApiKind::QueryObject,
                walker.GetParentElement(&at),
            )?;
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
                if (!id.is_empty()
                    && api(
                        "CurrentAutomationId",
                        ApiKind::QueryProperty,
                        e.CurrentAutomationId(),
                    )? != id)
                    || (!names.is_empty()
                        && !names.contains(
                            &api("CurrentName", ApiKind::QueryProperty, e.CurrentName())?
                                .to_string()
                                .as_str(),
                        ))
                    || !api(
                        "CurrentIsEnabled",
                        ApiKind::QueryProperty,
                        e.CurrentIsEnabled(),
                    )?
                    .as_bool()
                    || api(
                        "CurrentIsOffscreen",
                        ApiKind::QueryProperty,
                        e.CurrentIsOffscreen(),
                    )?
                    .as_bool()
                {
                    continue;
                }
                if let Some(prev) = &found {
                    ok(
                        api(
                            "CompareElements(unique target)",
                            ApiKind::Strict,
                            self.ui.CompareElements(prev, &e),
                        )?
                        .as_bool(),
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
        let mut last_transient = None;
        while Instant::now() < until {
            // Each new observation traverses only owner-verified roots; a
            // disappearing element/ancestor is not permission to dispatch.
            match self.find(t, names, id, menu) {
                Ok(Some(e)) => {
                    if let Some(detail) = last_transient {
                        eprintln!("Reacquired the exact owned UIA target after: {detail}");
                    }
                    return Ok(e);
                }
                Ok(None) => {}
                Err(e)
                    if e.downcast_ref::<ApiFailure>()
                        .is_some_and(|a| can_reacquire(a.kind, a.hresult)) =>
                {
                    self.foreground()?;
                    last_transient = Some(e.to_string());
                }
                Err(e) => return Err(e),
            }
            thread::sleep(
                Duration::from_millis(85).min(until.saturating_duration_since(Instant::now())),
            );
        }
        let detail =
            last_transient.map_or_else(String::new, |e| format!("; last lost observation: {e}"));
        Err(format!("not exposed in owned UIA tree: {id} {names:?}{detail}").into())
    }
    unsafe fn invoke(&self, e: &El, menu: bool) -> R<()> {
        let p: IUIAutomationInvokePattern = api(
            "GetCurrentPatternAs(Invoke)",
            ApiKind::Strict,
            e.GetCurrentPatternAs(UIA_InvokePatternId),
        )?;
        phase("Invoke owner guard", self.guard(e, menu))?;
        api("Invoke", ApiKind::Strict, p.Invoke())?;
        Ok(())
    }
    unsafe fn show(&self, e: &El) -> R<()> {
        let target = api(
            "cast IUIAutomationElement3",
            ApiKind::Strict,
            e.cast::<IUIAutomationElement3>(),
        )?;
        phase("ShowContextMenu owner guard", self.guard(e, false))?;
        api("ShowContextMenu", ApiKind::Strict, target.ShowContextMenu())?;
        Ok(())
    }
    unsafe fn tab(&self, title: &str) -> R<El> {
        let ru = format!("{title} Закрыть вкладку");
        let en = format!("{title} Close tab");
        self.wait(UIA_ButtonControlTypeId, &[title, &ru, &en], "", false)
    }
    // Only the L22 Source fixture tab uses a physical body click. C8s
    // stopped before dispatch because GetCurrentPatternAs(Invoke) returned
    // NULL. Do not keep trying alternative inputs after any dispatched action.
    unsafe fn source_title(&self, tab: &El) -> R<El> {
        self.guard(tab, false)?;
        let mut found = self
            .items(tab, UIA_TextControlTypeId)?
            .into_iter()
            .filter_map(|e| match e.CurrentName() {
                Ok(name) if name == "L22 Source" => Some(Ok(e)),
                Ok(_) => None,
                Err(error) => Some(Err(error)),
            });
        let title = found
            .next()
            .ok_or("literal source title is not exposed inside its button")??;
        ok(found.next().is_none(), "ambiguous literal source title")?;
        self.guard(&title, false)?;
        Ok(title)
    }
    unsafe fn source_point(&self, tab: &El, title: &El) -> R<POINT> {
        let rect = |e: &El| -> R<[i32; 4]> {
            let r = api(
                "CurrentBoundingRectangle(source)",
                ApiKind::Strict,
                e.CurrentBoundingRectangle(),
            )?;
            Ok([r.left, r.top, r.right, r.bottom])
        };
        let [x, y] = source_click_point(rect(tab)?, rect(title)?)
            .ok_or("source title does not have a visible body inside its tab")?;
        Ok(POINT { x, y })
    }
    unsafe fn source_hit(&self, tab: &El, title: &El, point: POINT) -> R<()> {
        self.guard(tab, false)?;
        self.guard(title, false)?;
        ok(
            GetForegroundWindow() == self.root,
            "source click requires original foreground frame",
        )?;
        let h = WindowFromPhysicalPoint(point);
        self.window(h)?;
        let hit = api(
            "ElementFromPoint(source title)",
            ApiKind::Strict,
            self.ui.ElementFromPoint(point),
        )?;
        self.guard(&hit, false)?;
        let button = self.ui.CompareElements(&hit, tab)?.as_bool();
        let text = self.ui.CompareElements(&hit, title)?.as_bool();
        let now = self.source_point(tab, title)?;
        ok(
            source_hit_ok(
                GetAncestor(h, GA_ROOT) == self.root
                    && IsWindowVisible(h).as_bool()
                    && IsWindowEnabled(h).as_bool(),
                now == point,
                button,
                text,
            ),
            "source title point does not hit the exact owned tab/title",
        )
    }
    unsafe fn source_input_ready(&self) -> R<()> {
        self.foreground()?;
        ok(
            GetForegroundWindow() == self.root,
            "lost original foreground before source click",
        )?;
        let mut gui = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        api(
            "GetGUIThreadInfo(source)",
            ApiKind::Strict,
            GetGUIThreadInfo(0, &mut gui),
        )?;
        ok(
            gui.hwndActive == self.root
                && gui.hwndCapture.is_invalid()
                && gui.hwndMenuOwner.is_invalid()
                && gui.hwndMoveSize.is_invalid()
                && (gui.flags.0 & (GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE).0) == 0,
            "active input capture/menu/move is incompatible with exact source click",
        )?;
        ok(
            [
                VK_LBUTTON,
                VK_RBUTTON,
                VK_MBUTTON,
                VK_XBUTTON1,
                VK_XBUTTON2,
                VK_CONTROL,
                VK_SHIFT,
                VK_MENU,
                VK_LWIN,
                VK_RWIN,
            ]
            .iter()
            .all(|k| GetAsyncKeyState(i32::from(k.0)) >= 0),
            "mouse button or modifier already held",
        )?;
        Ok(())
    }
    unsafe fn source_input_idle(&self, point: POINT) -> R<()> {
        self.source_input_ready()?;
        let mut cursor = POINT::default();
        api(
            "GetPhysicalCursorPos(source)",
            ApiKind::Strict,
            GetPhysicalCursorPos(&mut cursor),
        )?;
        let h = WindowFromPhysicalPoint(cursor);
        self.window(h)?;
        ok(
            cursor == point
                && GetAncestor(h, GA_ROOT) == self.root
                && GetForegroundWindow() == self.root,
            "source cursor or owner changed before dispatch",
        )
    }
    unsafe fn select_source(&self) -> R<()> {
        let tab = phase("source tab lookup", self.tab("L22 Source"))?;
        let title = phase("source title lookup", self.source_title(&tab))?;
        let point = self.source_point(&tab, &title)?;
        phase("source pre-move hit", self.source_hit(&tab, &title, point))?;
        // Do not move the cursor with a held button or an active native
        // capture/menu (that would turn a mere move into a drag).
        self.source_input_ready()?;
        api(
            "SetPhysicalCursorPos(source)",
            ApiKind::Strict,
            SetPhysicalCursorPos(point.x, point.y),
        )?;
        // Cursor movement may reveal hover content. Obtain the same unique
        // target again and prove the physical point against the actual UIA hit.
        let fresh = self
            .find(
                UIA_ButtonControlTypeId,
                &[
                    "L22 Source",
                    "L22 Source Close tab",
                    "L22 Source Закрыть вкладку",
                ],
                "",
                false,
            )?
            .ok_or("source tab disappeared after cursor movement")?;
        let fresh_title = self.source_title(&fresh)?;
        ok(
            self.ui.CompareElements(&tab, &fresh)?.as_bool()
                && self.ui.CompareElements(&title, &fresh_title)?.as_bool(),
            "source tab/title changed before physical click",
        )?;
        phase(
            "source actual hit",
            self.source_hit(&fresh, &fresh_title, point),
        )?;
        self.source_input_idle(point)?;
        let mouse = |flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        // Exactly one down/up pair, in one native call. Any partial or failed
        // dispatch fails the test; no second click or other input path.
        ok(
            SendInput(
                &[mouse(MOUSEEVENTF_LEFTDOWN), mouse(MOUSEEVENTF_LEFTUP)],
                size_of::<INPUT>() as i32,
            ) == 2,
            "source physical click dispatch did not complete exactly once",
        )?;
        eprintln!("Dispatched one exact owned source-title click; awaiting source document.");
        Ok(())
    }
    unsafe fn related(&self, name: &str, title: &str) -> R<()> {
        let e = phase(
            "related hyperlink lookup",
            self.wait(UIA_HyperlinkControlTypeId, &[name], "", false),
        )?;
        phase("related hyperlink context menu", self.show(&e))?;
        let item = phase(
            "native custom menu lookup",
            self.wait(
                UIA_MenuItemControlTypeId,
                &[
                    "Open link as a related tab",
                    "Открыть ссылку с привязкой к этой странице",
                ],
                "",
                true,
            ),
        )?;
        let walker = api(
            "ControlViewWalker",
            ApiKind::Strict,
            self.ui.ControlViewWalker(),
        )?;
        let parent = api(
            "ControlView.GetParentElement(menu item)",
            ApiKind::Strict,
            walker.GetParentElement(&item),
        )?;
        ok(
            parent.CurrentControlType()? == UIA_MenuControlTypeId,
            "named custom item is not in a native menu",
        )?;
        phase("native custom menu invoke", self.invoke(&item, true))?;
        phase("related tab observation", self.tab(title))?;
        Ok(())
    }
    unsafe fn inside_id(&self, e: &El, id: &str) -> R<()> {
        self.guard(e, false)?;
        let walker = api("RawViewWalker", ApiKind::Strict, self.ui.RawViewWalker())?;
        let mut at = e.clone();
        let root = self.ui.ElementFromHandle(self.root)?;
        for _ in 0..32 {
            if self.ui.CompareElements(&at, &root)?.as_bool() {
                break;
            }
            self.member(
                api(
                    "ancestor.CurrentProcessId",
                    ApiKind::QueryProperty,
                    at.CurrentProcessId(),
                )?
                .try_into()?,
            )?;
            if at.CurrentAutomationId()? == id {
                return Ok(());
            }
            at = api(
                "RawView.GetParentElement",
                ApiKind::QueryObject,
                walker.GetParentElement(&at),
            )?;
        }
        Err("target is not inside the expected dialog".into())
    }
    unsafe fn preview(&self) -> R<()> {
        phase(
            "related tab ShowContextMenu",
            self.show(&phase("L22 B lookup", self.tab("L22 B"))?),
        )?;
        let b = phase(
            "related-group preview action lookup",
            self.wait(
                UIA_ButtonControlTypeId,
                &[
                    "Group tabs from the same page…",
                    "Сгруппировать вкладки с одной страницы…",
                ],
                "group-related",
                false,
            ),
        )?;
        phase(
            "related-group preview action invoke",
            self.invoke(&b, false),
        )?;
        let list = phase(
            "related-group members lookup",
            self.wait(UIA_ListControlTypeId, &[], "group-related-members", false),
        )?;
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
    let scope = phase(
        "candidate foreground start",
        Scope::start(phase("job launch", launch(&exe, url))?),
    )?;
    // This fresh profile shows Accounts on its first Ready. The toolbar
    // covers/hides the page WebView until the service's actual Close control
    // is invoked. Don't bypass onboarding with a seed profile or injected IPC.
    let close_accounts = phase(
        "first-run Accounts Close lookup",
        scope.wait(
            UIA_ButtonControlTypeId,
            &["Закрыть", "Close"],
            "accounts-close",
            false,
        ),
    )?;
    phase(
        "first-run Accounts Close invoke",
        scope.invoke(&close_accounts, false),
    )?;
    eprintln!("Invoked the owned first-run Accounts Close control; awaiting the fixture page.");
    let link = phase(
        "ordinary popup link lookup",
        scope.wait(UIA_HyperlinkControlTypeId, &["Ordinary popup"], "", false),
    )?;
    phase("ordinary popup link invoke", scope.invoke(&link, false))?;
    eprintln!("Invoked ordinary popup fixture hyperlink; awaiting owned popup tab.");
    phase("ordinary popup tab observation", scope.tab("L22 Popup"))?;
    eprintln!("Observed owned popup tab; returning to source.");
    phase("source selection before A", scope.select_source())?;
    eprintln!("Awaiting Related A hyperlink in the returned source tab.");
    phase("related A", scope.related("Related A", "L22 A"))?;
    eprintln!("Observed related A tab; returning to source.");
    phase("source selection before B", scope.select_source())?;
    phase("related B", scope.related("Related B", "L22 B"))?;
    phase("first related preview", scope.preview())?;
    let cancel = scope.wait(UIA_ButtonControlTypeId, &[], "group-menu-close", false)?;
    scope.invoke(&cancel, false)?;
    handshake("PREVIEW_CANCELLED", "CONFIRM")?;
    phase("second related preview", scope.preview())?;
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
