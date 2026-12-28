use crate::model::{admit, exact_match, stamp, unchanged, url_kind, Native, Sample};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{DeviceEvent, Event, MouseScrollDelta, WindowEvent},
    event_loop::{ControlFlow, DeviceEventFilter, EventLoopBuilder, EventLoopProxy},
    platform::{run_return::EventLoopExtRunReturn, windows::WindowExtWindows},
    window::WindowBuilder,
};
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{HWND, POINT},
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetFocus, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
            },
            WindowsAndMessaging::{
                GetCursorPos, GetForegroundWindow, IsChild, IsIconic, IsWindowVisible,
                WindowFromPoint,
            },
        },
    },
};
use wry::{
    dpi::{LogicalPosition as Pos, LogicalSize as Size},
    NewWindowResponse, PageLoadEvent, PermissionResponse, Rect, WebContext, WebView,
    WebViewBuilder, WebViewExtWindows,
};

const HTML: &str = include_str!("fixture.html");
const OBSERVER: &str = include_str!("observer.js");
const PHASE_HOSTED: Duration = Duration::from_secs(6);
const PHASE_ATTENDED: Duration = Duration::from_secs(20);
const CDP_TIMEOUT: Duration = Duration::from_secs(8);

struct Server {
    listener_stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    urls: [String; 2],
}
impl Server {
    fn start() -> std::io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                if let Ok((mut socket, peer)) = listener.accept() {
                    if !peer.ip().is_loopback() {
                        continue;
                    }
                    let _ = socket.set_read_timeout(Some(Duration::from_millis(400)));
                    let _ = socket.set_write_timeout(Some(Duration::from_millis(400)));
                    let mut buffer = [0u8; 4096];
                    if let Ok(n) = socket.read(&mut buffer) {
                        let line = buffer[..n]
                            .split(|&b| b == b'\n')
                            .next()
                            .unwrap_or_default();
                        let (status, body) = if line.starts_with(b"GET /left HTTP/1.")
                            || line.starts_with(b"GET /right HTTP/1.")
                        {
                            ("200 OK", HTML)
                        } else {
                            ("404 Not Found", "")
                        };
                        let _=write!(socket,"HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{body}",body.len());
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(10))
                }
            }
        });
        Ok(Self {
            listener_stop: stop,
            thread: Some(thread),
            urls: [
                format!("http://127.0.0.1:{port}/left"),
                format!("http://127.0.0.1:{port}/right"),
            ],
        })
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.listener_stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Step {
    Frame,
    World,
    Object,
    Verify,
    Sample,
}
enum Op {
    Loaded(usize, &'static str),
    Reply {
        pane: usize,
        step: Step,
        value: Option<Value>,
    },
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn call(
    view: &WebView,
    proxy: &EventLoopProxy<Op>,
    pane: usize,
    step: Step,
    method: &str,
    params: Value,
) -> Result<(), Box<dyn std::error::Error>> {
    let proxy = proxy.clone();
    let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, raw| {
        let value = result.ok().and_then(|_| {
            if raw.len() > 8192 {
                return None;
            }
            let v: Value = serde_json::from_str(&raw).ok()?;
            (v.is_object() && v.get("exceptionDetails").is_none() && v.get("error").is_none())
                .then_some(v)
        });
        let _ = proxy.send_event(Op::Reply { pane, step, value });
        Ok(())
    }));
    let method = wide(method);
    let params = wide(&params.to_string());
    unsafe {
        view.webview().CallDevToolsProtocolMethod(
            PCWSTR(method.as_ptr()),
            PCWSTR(params.as_ptr()),
            &done,
        )?
    }
    Ok(())
}
fn object(v: &Value) -> Option<String> {
    if v.pointer("/result/type")?.as_str()? != "object" {
        return None;
    }
    let s = v.pointer("/result/objectId")?.as_str()?;
    (!s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)).then(|| s.to_owned())
}
#[derive(serde::Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct Wire {
    trusted: u32,
    rejected: u32,
    y: i32,
    direction: i32,
    age_ms: Option<u64>,
}
impl Wire {
    fn read(v: &Value) -> Option<Self> {
        let w: Self = serde_json::from_value(v.pointer("/result/value")?.clone()).ok()?;
        (w.trusted <= 65535
            && w.rejected <= 65535
            && (0..=10000).contains(&w.y)
            && (-1..=1).contains(&w.direction)
            && w.age_ms.is_none_or(|a| a <= 300000))
        .then_some(w)
    }
    fn sample(self) -> Sample {
        Sample {
            trusted: self.trusted,
            rejected: self.rejected,
            y: self.y,
            direction: self.direction,
        }
    }
}
#[derive(Default)]
struct Pane {
    completion_source: Option<&'static str>,
    stamp: Option<(String, String)>,
    object: Option<String>,
    expected: Option<Step>,
    sample: Option<Wire>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Baseline,
    Left,
    Right,
    Foreign,
}
impl Phase {
    fn name(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::Left => "left",
            Self::Right => "right",
            Self::Foreign => "foreign",
        }
    }
    fn claim(self) -> Option<(usize, i32)> {
        match self {
            Self::Left => Some((0, 1)),
            Self::Right => Some((1, 1)),
            _ => None,
        }
    }
}
fn owned(parent: HWND, h: HWND) -> bool {
    !h.is_invalid() && (h == parent || unsafe { IsChild(parent, h) }.as_bool())
}
fn route(root: HWND, parents: [HWND; 2], lines: f32) -> Native {
    let owner = unsafe {
        GetForegroundWindow() == root
            && IsWindowVisible(root).as_bool()
            && !IsIconic(root).as_bool()
    };
    let mut cursor = POINT::default();
    let hit = if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
        unsafe { WindowFromPoint(cursor) }
    } else {
        HWND::default()
    };
    let focus = unsafe { GetFocus() };
    let side = |h| parents.iter().position(|&parent| owned(parent, h));
    let modified = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
        .iter()
        .any(|k| unsafe { GetAsyncKeyState(i32::from(k.0)) } < 0);
    Native {
        owner,
        focus: side(focus),
        hit: side(hit),
        modified,
        lines,
    }
}
fn emit(v: Value) {
    println!("{v}");
    let _ = std::io::stdout().flush();
}
fn request_samples(
    views: &[WebView; 2],
    proxy: &EventLoopProxy<Op>,
    panes: &mut [Pane; 2],
) -> Result<(), Box<dyn std::error::Error>> {
    for i in 0..2 {
        panes[i].sample = None;
        panes[i].expected = Some(Step::Verify);
        call(
            &views[i],
            proxy,
            i,
            Step::Verify,
            "Page.getFrameTree",
            json!({}),
        )?
    }
    Ok(())
}
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let hosted = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [a] if a == "--attended-synthetic-window" => false,
        [a] if a == "--hosted-synthetic-window"
            && std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
            && std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted")
            && std::env::var("RUNNER_OS").as_deref() == Ok("Windows") =>
        {
            true
        }
        _ => return Err("Requires explicit synthetic attended or hosted test mode".into()),
    };
    let server = Server::start()?;
    let mut events = EventLoopBuilder::<Op>::with_user_event().build();
    events.set_device_event_filter(DeviceEventFilter::Unfocused);
    let proxy = events.create_proxy();
    let window = WindowBuilder::new()
        .with_title("LiteRust #24: LEFT and RIGHT synthetic panes")
        .with_inner_size(LogicalSize::new(700., 400.))
        .with_position(LogicalPosition::new(35., 35.))
        .with_resizable(false)
        .build(&events)?;
    let other = WindowBuilder::new()
        .with_title("LiteRust #24: unrelated synthetic owner (no WebView)")
        .with_inner_size(LogicalSize::new(420., 230.))
        .with_position(LogicalPosition::new(110., 90.))
        .with_resizable(false)
        .with_visible(false)
        .build(&events)?;
    let root = HWND(window.hwnd() as _);
    let foreign = HWND(other.hwnd() as _);
    let dir = std::env::temp_dir().join(format!(
        "literust-wheel-probe-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    std::fs::create_dir(&dir)?;
    let mut context = WebContext::new(Some(dir.clone()));
    let mut make = |i: usize| {
        let expected = server.urls[i].clone();
        let completion_expected = expected.clone();
        let loaded = proxy.clone();
        WebViewBuilder::new_with_web_context(&mut context)
            .with_incognito(true)
            .with_url(&server.urls[i])
            .with_navigation_handler(move |url| url == expected)
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_bounds(Rect {
                position: Pos::new((i * 350) as f64, 0.).into(),
                size: Size::new(350., 400.).into(),
            })
            .with_on_page_load_handler(move |event, url| {
                if matches!(event, PageLoadEvent::Finished) {
                    let _ = loaded
                        .send_event(Op::Loaded(i, url_kind(Some(&url), &completion_expected)));
                }
            })
            .build_as_child(&window)
    };
    let views = [make(0)?, make(1)?];
    let mut parents = [HWND::default(); 2];
    for i in 0..2 {
        unsafe { views[i].controller().ParentWindow(&mut parents[i])? }
    }
    if parents[0] == parents[1] || parents.iter().any(|&p| p == root || !owned(root, p)) {
        return Err("No distinct owned native child HWNDs".into());
    }
    let duration = if hosted { PHASE_HOSTED } else { PHASE_ATTENDED };
    let mut panes: [Pane; 2] = Default::default();
    let mut phase = Phase::Baseline;
    let mut before = [Sample::default(); 2];
    let mut claim = None;
    let mut raw = 0u32;
    let mut rejected = 0u32;
    let mut foreign_wheel = 0u32;
    let mut stage_start = Instant::now();
    let mut deadline = stage_start + Duration::from_secs(25);
    let mut collecting = true;
    let mut outcome: Result<(), Box<dyn std::error::Error>> = Err("probe interrupted".into());
    events.run_return(|event,target,flow|{
        *flow=ControlFlow::WaitUntil(deadline);
        let now=Instant::now();
        let result=(||->Result<bool,Box<dyn std::error::Error>>{
            match event{
                Event::WindowEvent{event:WindowEvent::CloseRequested,..}=>return Err("fixture closed before proof".into()),
                Event::WindowEvent{window_id,event:WindowEvent::MouseWheel{..},..} if window_id==other.id()&&!collecting&&phase==Phase::Foreign=>{
                    foreign_wheel=foreign_wheel.saturating_add(1);
                }
                Event::DeviceEvent{event:DeviceEvent::MouseWheel{delta:MouseScrollDelta::LineDelta(x,y),..},..} if !collecting&&phase!=Phase::Baseline=>{
                    raw=raw.saturating_add(1);
                    if x==0.0 {
                        if let Some(c)=admit(route(root,parents,y)){
                            // One raw wheel per phase; any additional candidate fails exact correlation.
                            if claim.is_some(){return Err("multiple routed device wheel events".into())}
                            claim=Some((c,now));
                        }else{rejected=rejected.saturating_add(1)}
                    }else{rejected=rejected.saturating_add(1)}
                }
                Event::UserEvent(Op::Loaded(i,source))=>{
                    if phase!=Phase::Baseline||panes[i].expected.is_some()||panes[i].object.is_some(){return Err("unexpected document load".into())}
                    panes[i].completion_source=Some(source);
                    panes[i].expected=Some(Step::Frame);
                    call(&views[i],&proxy,i,Step::Frame,"Page.getFrameTree",json!({}))?;
                }
                Event::UserEvent(Op::Reply{pane:i,step,value})=>{
                    if panes[i].expected!=Some(step){return Err("unexpected CDP callback".into())}
                    panes[i].expected=None;
                    let v=value.ok_or("CDP response missing or invalid")?;
                    let next=match step{
                        Step::Frame=>{
                            let s=stamp(&v,&server.urls[i]).map_err(|reason| format!(
                                "unexpected root frame/loader: pane={i} completion_source={} reason={reason}",
                                panes[i].completion_source.unwrap_or("missing-or-invalid")
                            ))?;
                            let params=json!({"frameId":s.0,"worldName":format!("LiteRustWheelProbe{i}"),"grantUniveralAccess":false});
                            panes[i].stamp=Some(s);
                            Some((Step::World,"Page.createIsolatedWorld",params))
                        }
                        Step::World=>{
                            let context=v.get("executionContextId").and_then(Value::as_u64).filter(|&c|c>0&&c<=i32::MAX as u64).ok_or("no isolated context")?;
                            let expression=format!("(()=>{{if(location.href!=={})return null;return({OBSERVER})}})()",json!(server.urls[i]));
                            Some((Step::Object,"Runtime.evaluate",json!({"contextId":context,"expression":expression,"returnByValue":false,"objectGroup":format!("LiteRustWheelProbe{i}"),"silent":true,"userGesture":false})))
                        }
                        Step::Object=>{panes[i].object=Some(object(&v).ok_or("missing retained observer object")?);None}
                        Step::Verify=>{
                            let current=stamp(&v,&server.urls[i]).map_err(|reason| format!(
                                "frame or loader changed: pane={i} reason={reason}"
                            ))?;
                            let previous=panes[i].stamp.as_ref().ok_or("missing retained baseline stamp")?;
                            if current.0!=previous.0{return Err(format!("frame or loader changed: pane={i} reason=frame-id-changed").into())}
                            if current.1!=previous.1{return Err(format!("frame or loader changed: pane={i} reason=loader-id-changed").into())}
                            Some((Step::Sample,"Runtime.callFunctionOn",json!({"objectId":panes[i].object.as_ref().ok_or("no observer")?,"functionDeclaration":"function(){return this.sample()}","returnByValue":true,"silent":true,"userGesture":false})))
                        }
                        Step::Sample=>{panes[i].sample=Some(Wire::read(&v).ok_or("invalid isolated sample")?);None}
                    };
                    if let Some((s,method,params))=next{panes[i].expected=Some(s);call(&views[i],&proxy,i,s,method,params)?}
                    else if phase==Phase::Baseline&&step==Step::Object&&panes.iter().all(|p|p.object.is_some()){
                        request_samples(&views,&proxy,&mut panes)?;
                    }
                    if panes.iter().all(|p|p.sample.is_some()){
                        let after=panes.each_ref().map(|p|p.sample.unwrap().sample());
                        let age=panes.each_ref().map(|p|p.sample.unwrap().age_ms);
                        emit(json!({"result":phase.name(),"raw":raw,"rejected_raw":rejected,"foreign_window_wheels":foreign_wheel,"trusted":after.map(|p|p.trusted),"rejected_page":after.map(|p|p.rejected),"scroll_y":after.map(|p|p.y)}));
                        match phase{
                            Phase::Baseline=>if after!=[Sample::default();2]{return Err("unexpected baseline motion".into())},
                            Phase::Left|Phase::Right=>{
                                let expected=phase.claim().unwrap();
                                let Some((actual,at))=claim else{return Err("no native Tao raw wheel despite isolated result (hosted synthetic input may not yield raw HID events)".into())};
                                let age=age[expected.0].ok_or("no trusted wheel timestamp")?;
                                let native_age=now.saturating_duration_since(at).as_millis();
                                if actual!=expected||raw!=1||rejected!=0||admit(route(root,parents,-1.0))!=Some(expected)||!exact_match(&before,&after,actual)||native_age.abs_diff(u128::from(age))>700{
                                    return Err("native routing, trusted wheel, actual root displacement or timestamp mismatch".into())
                                }
                            }
                            Phase::Foreign=>{
                                if claim.is_some()||raw==0||raw!=rejected||foreign_wheel==0||unsafe{GetForegroundWindow()}!=foreign||!unchanged(&before,&after){return Err("unrelated owner's wheel wasn't observed and rejected without pane movement".into())}
                                return Ok(true)
                            }
                        }
                        before=after;
                        phase=match phase{Phase::Baseline=>Phase::Left,Phase::Left=>Phase::Right,Phase::Right=>Phase::Foreign,Phase::Foreign=>unreachable!()};
                        for p in &mut panes{p.sample=None}
                        claim=None;raw=0;rejected=0;foreign_wheel=0;
                        if phase==Phase::Foreign{other.set_visible(true)}
                        stage_start=Instant::now();deadline=stage_start+duration;collecting=false;
                        emit(json!({"stage":phase.name(),"pid":std::process::id(),"root":root.0 as usize,"panes":parents.map(|p|p.0 as usize),"foreign":foreign.0 as usize,"seconds":duration.as_secs()}));
                    }
                }
                _=>()
            }
            if now>=deadline{
                if collecting{return Err("phase deadline waiting for isolated callbacks".into())}
                collecting=true;
                request_samples(&views,&proxy,&mut panes)?;deadline=now+CDP_TIMEOUT;
            }
            *flow=ControlFlow::WaitUntil(deadline);
            Ok(false)
        })();
        match result{
            Ok(true)=>{target.set_device_event_filter(DeviceEventFilter::Always);outcome=Ok(());*flow=ControlFlow::Exit}
            Ok(false)=>(),
            Err(error)=>{target.set_device_event_filter(DeviceEventFilter::Always);outcome=Err(error);*flow=ControlFlow::Exit}
        }
    });
    drop(views);
    drop(context);
    drop(other);
    drop(window);
    let _ = std::fs::remove_dir_all(dir);
    outcome?;
    emit(
        json!({"pass":"native-raw-wheel-plus-isolated-root-motion-and-unrelated-owner","physical_hid_claim":false}),
    );
    Ok(())
}
