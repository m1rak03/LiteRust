//! Hosted, standalone geometry capability probe; never wired to product.
//! No external page, generic script runner, data capture, screenshots or release flag.
#[cfg(all(windows, feature = "desktop"))]
#[path = "annotation_layer/startup.rs"]
mod startup;

#[cfg(all(windows, feature = "desktop"))]
mod native {
    use serde::Deserialize;
    use serde_json::{json, Value};
    use std::{
        io::Write,
        rc::Rc,
        time::{Duration, Instant},
    };
    use tao::{
        dpi::LogicalSize,
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
        platform::{run_return::EventLoopExtRunReturn, windows::WindowExtWindows},
        window::WindowBuilder,
    };
    use webview2_com::{CallDevToolsProtocolMethodCompletedHandler, CoTaskMemPWSTR};
    use windows::{
        core::{PCWSTR, PWSTR},
        Win32::{
            Foundation::{HWND, RECT},
            UI::{
                HiDpi::GetDpiForWindow,
                WindowsAndMessaging::{IsChild, IsWindow},
            },
        },
    };
    use wry::{
        dpi::{LogicalPosition, LogicalSize as WSize},
        NewWindowResponse, PermissionResponse, Rect, WebContext, WebView, WebViewBuilder,
        WebViewBuilderExtWindows, WebViewExtWindows,
    };
    const MAX_REPLY: usize = 16_384;
    const HTML: &str = include_str!("pencil_geometry/fixture.html");
    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

    #[derive(Copy, Clone)]
    enum Command {
        Frame,
        Enable,
        Move(&'static str),
        Hit(i32, i32, bool),
        Box,
        Content,
        Visible,
    }
    struct Step {
        phase: &'static str,
        label: &'static str,
        cmd: Command,
    }
    fn plan() -> Vec<Step> {
        let mut p = vec![
            Step {
                phase: "startup",
                label: "frame",
                cmd: Command::Frame,
            },
            Step {
                phase: "startup",
                label: "enable",
                cmd: Command::Enable,
            },
        ];
        for (phase, points) in [
            ("initial", vec![("target", 200, 290, true)]),
            (
                "top",
                vec![
                    ("raw_viewport", 200, 240, false),
                    ("adjusted", 200, 290, false),
                ],
            ),
            ("outer", vec![("target", 200, 255, false)]),
            (
                "inner",
                vec![
                    ("outside_top", 200, 204, false),
                    ("inside_top", 200, 205, false),
                    ("inside_bottom", 200, 234, false),
                    ("outside_bottom", 200, 235, false),
                ],
            ),
            (
                "hidden",
                vec![
                    ("hidden_top", 200, 160, false),
                    ("hidden_mid", 200, 180, false),
                    ("hidden_bottom", 200, 199, false),
                ],
            ),
            ("reset", vec![("target", 200, 290, false)]),
            ("covered", vec![("target", 200, 290, false)]),
        ] {
            p.push(Step {
                phase,
                label: "move",
                cmd: Command::Move(phase),
            });
            p.push(Step {
                phase,
                label: "frame_before",
                cmd: Command::Frame,
            });
            for (label, x, y, capture) in points {
                p.push(Step {
                    phase,
                    label,
                    cmd: Command::Hit(x, y, capture),
                });
            }
            p.push(Step {
                phase,
                label: "box",
                cmd: Command::Box,
            });
            p.push(Step {
                phase,
                label: "content",
                cmd: Command::Content,
            });
            p.push(Step {
                phase,
                label: "visible",
                cmd: Command::Visible,
            });
            p.push(Step {
                phase,
                label: "frame_after",
                cmd: Command::Frame,
            });
        }
        p
    }

    #[derive(Debug, Clone, PartialEq)]
    struct Owner {
        parent: HWND,
        browser_pid: u32,
        dpi: u32,
        zoom: f64,
        bounds: [i32; 4],
    }
    fn owner(view: &WebView, root: HWND, init: &super::startup::InitialHtml) -> Result<Owner> {
        if !init.admitted() || view.url()? != "about:blank" {
            return Err("wrong fixture document".into());
        }
        unsafe {
            let ctl = view.controller();
            let mut parent = HWND::default();
            ctl.ParentWindow(&mut parent)?;
            if !IsWindow(Some(parent)).as_bool()
                || (parent != root && !IsChild(root, parent).as_bool())
            {
                return Err("wrong native owner".into());
            }
            let mut browser_pid = 0u32;
            view.webview().BrowserProcessId(&mut browser_pid)?;
            let dpi = GetDpiForWindow(parent);
            let mut zoom = 0.0;
            ctl.ZoomFactor(&mut zoom)?;
            let mut r = RECT::default();
            ctl.Bounds(&mut r)?;
            if browser_pid == 0
                || !(72..=768).contains(&dpi)
                || zoom != 1.0
                || r.right - r.left < 420
                || r.bottom - r.top < 340
                || r.right - r.left > 4000
                || r.bottom - r.top > 4000
            {
                return Err("unexpected native metrics".into());
            }
            Ok(Owner {
                parent,
                browser_pid,
                dpi,
                zoom,
                bounds: [r.left, r.top, r.right, r.bottom],
            })
        }
    }
    fn version(view: &WebView) -> Result<String> {
        unsafe {
            let mut raw = PWSTR::null();
            let status = view.environment().BrowserVersionString(&mut raw);
            let mem = CoTaskMemPWSTR::from(raw);
            status?;
            let ptr = mem.as_ref().as_pcwstr().0;
            if ptr.is_null() {
                return Err("missing native runtime version".into());
            }
            let mut data = Vec::new();
            for i in 0..=96 {
                let n = *ptr.add(i);
                if n == 0 {
                    let s = String::from_utf16(&data)?;
                    if s.is_empty()
                        || !s
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b" .-_".contains(&c))
                    {
                        return Err("invalid runtime version".into());
                    }
                    return Ok(s);
                }
                data.push(n);
            }
            Err("runtime version too long".into())
        }
    }
    enum Reply {
        Json(Value),
        Failed(i32),
        Invalid,
    }
    enum EventOp {
        Ready,
        Reply(usize, Reply),
    }
    fn submit(
        view: &WebView,
        proxy: &EventLoopProxy<EventOp>,
        index: usize,
        cmd: Command,
        target: Option<u32>,
    ) -> Result<()> {
        let id = || target.ok_or("target ID missing");
        let (method, args) = match cmd {
            Command::Frame => ("Page.getFrameTree", json!({})),
            Command::Enable => ("DOM.enable", json!({})),
            Command::Move(phase) => (
                "Runtime.evaluate",
                json!({
                    "expression":format!("globalThis.ownedGeometryStep({})",serde_json::to_string(phase)?),
                    "returnByValue":true,"awaitPromise":true,"silent":true,"userGesture":false
                }),
            ),
            Command::Hit(x, y, _) => ("DOM.getNodeForLocation", json!({"x":x,"y":y})),
            Command::Box => ("DOM.getBoxModel", json!({"backendNodeId":id()?})),
            Command::Content => ("DOM.getContentQuads", json!({"backendNodeId":id()?})),
            Command::Visible => ("DOM.getVisibleContentQuads", json!({"backendNodeId":id()?})),
        };
        let out = proxy.clone();
        let cb =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, raw| {
                let v = match result {
                    Ok(()) if raw.len() <= MAX_REPLY => serde_json::from_str::<Value>(&raw)
                        .map(Reply::Json)
                        .unwrap_or(Reply::Invalid),
                    Ok(()) => Reply::Invalid,
                    Err(e) => Reply::Failed(e.code().0),
                };
                let _ = out.send_event(EventOp::Reply(index, v));
                Ok(())
            }));
        let method: Vec<u16> = method.encode_utf16().chain([0]).collect();
        let params: Vec<u16> = args.to_string().encode_utf16().chain([0]).collect();
        unsafe {
            view.webview().CallDevToolsProtocolMethod(
                PCWSTR(method.as_ptr()),
                PCWSTR(params.as_ptr()),
                &cb,
            )?;
        }
        Ok(())
    }
    fn valid_id(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= 128
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields, rename_all = "camelCase")]
    struct Hit {
        backend_node_id: u32,
        frame_id: String,
        // A frontend NodeId is not needed when the backend identity is returned.
        #[serde(default, rename = "nodeId")]
        _node_id: Option<u32>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Metrics {
        scroll: [i32; 3],
        closed: [bool; 2],
        viewport: [u32; 2],
        dpr: f64,
        cover: bool,
    }
    fn quad(v: &Value) -> Result<Vec<f64>> {
        let a = v.as_array().ok_or("quad is not array")?;
        if a.len() != 8 {
            return Err("wrong quad length".into());
        }
        let mut out = Vec::new();
        for p in a {
            let n = p.as_f64().ok_or("quad not numeric")?;
            if !n.is_finite() || n.abs() > 16384.0 {
                return Err("quad outside bounds".into());
            }
            out.push(n);
        }
        Ok(out)
    }
    fn quads(v: &Value) -> Result<Vec<Vec<f64>>> {
        let a = v.as_array().ok_or("quads is not array")?;
        if a.len() > 8 {
            return Err("too many fixture quads".into());
        }
        a.iter().map(quad).collect()
    }
    fn response(
        step: &Step,
        reply: Reply,
        stamp: &mut Option<(String, String)>,
        target: &mut Option<u32>,
    ) -> Result<Value> {
        let optional = matches!(step.cmd, Command::Visible | Command::Content);
        let v = match reply {
            Reply::Json(v) if v.is_object() => v,
            Reply::Failed(hresult) if optional => {
                return Ok(json!({"state":"unproven","hresult":hresult}))
            }
            _ => return Err("missing or invalid bounded CDP reply".into()),
        };
        // Some runtimes expose a protocol error object rather than an HRESULT.
        // Only the precisely recognized optional Method-not-found code is retained;
        // it is still explicitly unproven, never affirmative capability evidence.
        if optional
            && v.as_object().is_some_and(|v| v.len() == 1)
            && v.pointer("/error/code").and_then(Value::as_i64) == Some(-32601)
        {
            return Ok(json!({"state":"unproven","cdp_code":-32601}));
        }
        if v.get("exceptionDetails").is_some() || v.get("error").is_some() {
            return Err("CDP reply exception or protocol error".into());
        }
        match step.cmd {
            Command::Frame => {
                let t = v.get("frameTree").ok_or("frame tree missing")?;
                if t.get("childFrames")
                    .is_some_and(|c| c.as_array().is_none_or(|a| !a.is_empty()))
                {
                    return Err("unexpected child frame".into());
                }
                let f = t.get("frame").ok_or("root frame missing")?;
                if f.get("url").and_then(Value::as_str) != Some("about:blank") {
                    return Err("wrong frame source".into());
                }
                let id = f
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| valid_id(s))
                    .ok_or("invalid frame ID")?;
                let loader = f
                    .get("loaderId")
                    .and_then(Value::as_str)
                    .filter(|s| valid_id(s))
                    .ok_or("invalid loader ID")?;
                let current = (id.to_owned(), loader.to_owned());
                if stamp.as_ref().is_some_and(|s| s != &current) {
                    return Err("frame or loader changed".into());
                }
                *stamp = Some(current);
                Ok(json!({"matched":true}))
            }
            Command::Enable => {
                if v != json!({}) {
                    return Err("unexpected enable evidence".into());
                }
                Ok(json!({"enabled":true}))
            }
            Command::Move(_) => {
                let m: Metrics = serde_json::from_value(
                    v.pointer("/result/value").ok_or("metrics missing")?.clone(),
                )?;
                if m.closed != [true, true]
                    || m.viewport.iter().any(|&n| !(340..=4000).contains(&n))
                    || !m.dpr.is_finite()
                    || !(0.75..=8.0).contains(&m.dpr)
                    || m.scroll.iter().any(|&n| !(0..=200).contains(&n))
                {
                    return Err("fixture metrics outside bounds".into());
                }
                Ok(
                    json!({"scroll":m.scroll,"closed":m.closed,"viewport":m.viewport,"dpr":m.dpr,"cover":m.cover}),
                )
            }
            Command::Hit(_, _, capture) => {
                let h: Hit = serde_json::from_value(v)?;
                if h.backend_node_id == 0 || stamp.as_ref().is_none_or(|s| s.0 != h.frame_id) {
                    return Err("hit outside original frame".into());
                }
                if capture && target.replace(h.backend_node_id).is_some() {
                    return Err("duplicate target capture".into());
                }
                Ok(json!({"id":h.backend_node_id,"same_frame":true}))
            }
            Command::Box => {
                Ok(json!({"border":quad(v.pointer("/model/border").ok_or("box missing")?)?}))
            }
            Command::Content => {
                Ok(json!({"state":"ok","quads":quads(v.get("quads").ok_or("quads missing")?)?}))
            }
            Command::Visible => {
                let ratio = v
                    .get("intersectionRatio")
                    .and_then(Value::as_f64)
                    .filter(|n| n.is_finite() && (0.0..=1.0).contains(n))
                    .ok_or("intersection ratio missing")?;
                Ok(
                    json!({"state":"ok","quads":quads(v.get("quads").ok_or("visible quads missing")?)?,"ratio":ratio}),
                )
            }
        }
    }
    fn emit(v: Value) -> Result<()> {
        let mut out = std::io::stdout().lock();
        writeln!(out, "GEOMETRY {}", v)?;
        out.flush()?;
        Ok(())
    }
    pub fn run() -> Result<()> {
        if std::env::args().skip(1).collect::<Vec<_>>() != ["--hosted-synthetic-window"]
            || std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true")
            || std::env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted")
            || std::env::var("RUNNER_OS").as_deref() != Ok("Windows")
        {
            return Err("restricted to disposable hosted Windows".into());
        }
        let mut events = EventLoopBuilder::<EventOp>::with_user_event().build();
        let proxy = events.create_proxy();
        let ready = proxy.clone();
        let window = WindowBuilder::new()
            .with_title("LiteRust owned geometry probe")
            .with_inner_size(LogicalSize::new(640., 400.))
            .build(&events)?;
        let root = HWND(window.hwnd() as _);
        let dir =
            std::env::temp_dir().join(format!("literust-owned-geometry-{}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let mut ctx = WebContext::new(Some(dir));
        let init = Rc::new(super::startup::InitialHtml::default());
        let nav = init.clone();
        let view=WebViewBuilder::new_with_web_context(&mut ctx)
            .with_incognito(true).with_html(HTML).with_devtools(false)
            .with_additional_browser_args("--disable-background-networking --disable-component-update --disable-sync --no-proxy-server --host-resolver-rules=\"MAP * ~NOTFOUND\"")
            .with_navigation_handler(move |url|nav.allow(&url))
            .with_permission_handler(|_|PermissionResponse::Deny)
            .with_new_window_req_handler(|_,_|NewWindowResponse::Deny)
            .with_bounds(Rect{position:LogicalPosition::new(0.,0.).into(),size:WSize::new(640.,400.).into()})
            .with_ipc_handler(move|r|{if r.uri()=="about:blank"&&r.body()=="geometry-ready-v1"{let _=ready.send_event(EventOp::Ready);}})
            .build_as_child(&window)?;
        let p = plan();
        let mut index = 0usize;
        let mut pending = None;
        let mut bound = None;
        let mut stamp = None;
        let mut target = None;
        let limit = Instant::now() + Duration::from_secs(65);
        let mut outcome: Result<()> = Err("incomplete geometry probe".into());
        events.run_return(|event,_,flow|{
            *flow=ControlFlow::WaitUntil(limit);
            if Instant::now()>=limit{outcome=Err("geometry probe deadline".into());*flow=ControlFlow::Exit;return;}
            let result:Result<()>= (||{
                match event {
                    Event::UserEvent(EventOp::Ready)=>{
                        if bound.is_some()||pending.is_some(){return Err("duplicate ready".into());}
                        let o=owner(&view,root,&init)?;
                        emit(json!({"kind":"native","schema":1,"runtime":version(&view)?,"dpi":o.dpi,"zoom":o.zoom,
                                   "physical":[o.bounds[2]-o.bounds[0],o.bounds[3]-o.bounds[1]],"owned":true}))?;
                        bound=Some(o);
                    },
                    Event::UserEvent(EventOp::Reply(ticket,r))=>{
                        if pending.take()!=Some(ticket)||ticket!=index||bound.as_ref()!=Some(&owner(&view,root,&init)?){
                            return Err("stale ticket or changed ownership".into());
                        }
                        let s=p.get(index).ok_or("unexpected completion")?;
                        let value=response(s,r,&mut stamp,&mut target)?;
                        emit(json!({"kind":"step","phase":s.phase,"label":s.label,"data":value}))?;
                        index+=1;
                        if index==p.len(){emit(json!({"kind":"complete","steps":index,"productReady":false,"frameAtomicityProven":false}))?;
                            outcome=Ok(());*flow=ControlFlow::Exit;return Ok(());}
                    },
                    Event::WindowEvent{event:WindowEvent::CloseRequested,..}=>return Err("fixture window closed".into()),
                    _=>return Ok(()),
                }
                if bound.as_ref()!=Some(&owner(&view,root,&init)?){return Err("owner changed before request".into());}
                if pending.is_some(){return Err("overlapping requests".into());}
                pending=Some(index);
                submit(&view,&proxy,index,p.get(index).ok_or("plan exhausted")?.cmd,target)
            })();
            if let Err(e)=result{outcome=Err(e);*flow=ControlFlow::Exit;}
        });
        outcome
    }
}

#[cfg(all(windows, feature = "desktop"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    native::run()
}
#[cfg(not(all(windows, feature = "desktop")))]
fn main() {
    eprintln!("Requires hosted Windows WebView2");
    std::process::exit(1);
}
