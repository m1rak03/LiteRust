//! Native Windows acceptance. Never opens the user's actual vault or a remote endpoint.
use literust_browser::{
    vpn::{self, ImportKind, Vault},
    vpn_hot::{append_while_active, Relay},
    vpn_platform::{switch_browser_route, Tunnel},
};
use std::{
    error::Error,
    fs,
    time::{Duration, Instant},
};
use tao::{
    event::Event,
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::run_return::EventLoopExtRunReturn,
    window::WindowBuilder,
};
use wry::{WebContext, WebViewBuilder};
pub(super) fn run() -> Result<(), Box<dyn Error>> {
    let root =
        fs::canonicalize(std::env::var_os("LITERUST_VPN_TEST_ROOT").ok_or("fixture required")?)?;
    if !root.starts_with(fs::canonicalize(std::env::temp_dir())?)
        || !root
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("literust-hot-vpn-"))
    {
        return Err("disposable fixture required".into());
    }
    let port = |k| -> Result<u16, Box<dyn Error>> { Ok(std::env::var(k)?.parse()?) };
    let import =
        |p| vpn::import_with_kind(&format!("http://127.0.0.1:{p}"), None, ImportKind::Keys);
    let old = Vault {
        enabled: true,
        nodes: import(port("LITERUST_VPN_TEST_A")?)?,
        ..Default::default()
    };
    let mut next = append_while_active(&old, import(port("LITERUST_VPN_TEST_B")?)?)?;
    next.selected = 1;
    let direct = port("LITERUST_VPN_TEST_DIRECT")?;
    let mut current = Some(Tunnel::start(&old)?);
    let mut relay = Relay::new(current.as_ref().ok_or("missing engine")?.backend()?)?;
    // Actual Xray and relay must pass the HTTPS CONNECT to fixture A. It
    // deliberately refuses; the probe cannot report success or bypass it.
    if vpn::probe(relay.port()).is_ok() {
        return Err("VPN probe falsely confirmed fixture A".into());
    }
    let mut events = EventLoopBuilder::<String>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_visible(false)
        .with_title("LiteRust VPN fixture")
        .build(&events)?;
    let mut ctx = WebContext::new(Some(root.join("webview")));
    let ipc = events.create_proxy();
    let view = super::routed_builder(
        WebViewBuilder::new_with_web_context(&mut ctx),
        Some(relay.port()),
    )
    .with_url(format!("http://127.0.0.1:{direct}/fixture-page"))
    .with_document_title_changed_handler(move |s| {
        if let Some(s) = s.strip_prefix("TEST:") {
            let _ = ipc.send_event(s.to_owned());
        }
    })
    .build_as_child(&window)?;
    let failed_path = root.join("not-a-directory");
    fs::write(&failed_path, b"fixture")?;
    let vault = root.join("vault");
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut stage = 0u8;
    let mut failed = false;
    events.run_return(|ev,_,flow|{
  *flow=ControlFlow::WaitUntil(deadline);
  if Instant::now()>=deadline{failed=true;*flow=ControlFlow::Exit;return;}
  let Event::UserEvent(title)=ev else{return};
  if title=="FAIL"{failed=true;*flow=ControlFlow::Exit;return;}
  let check=|path:&str,label:&str|format!(r#"(async()=>{{try{{const body=await(await fetch('{path}',{{cache:'no-store'}})).text();if(body!=='B'||!window.originalDocument||document.querySelector('input').value!=='draft-kept')throw 0;document.title='TEST:{label}'}}catch{{document.title='TEST:FAIL'}}}})()"#);
  let js=match (stage,title.as_str()){
   (0,"A")=>"document.querySelector('input').value='draft-kept';window.originalDocument=true;document.title='TEST:ARMED'".into(),
   (1,"ARMED")=>{if switch_browser_route(&vault,&next,&mut relay,&mut current).is_err(){failed=true;*flow=ControlFlow::Exit;return;}check("/fixture-after-switch","SWITCHED")},
   (2,"SWITCHED")=>{if vpn::probe(relay.port()).is_ok()||!switch_browser_route(&failed_path,&old,&mut relay,&mut current).is_err_and(|e| literust_browser::vpn_platform::switch_failure_message(&e) == "Не удалось сохранить защищённые настройки VPN. Маршрут не изменён.")||!literust_browser::vpn_platform::load(&vault).is_ok_and(|v|v.selected==1){failed=true;*flow=ControlFlow::Exit;return;}check("/fixture-after-failed-save","PRESERVED")},
   (3,"PRESERVED")=>{drop(current.take());if vpn::probe(relay.port()).is_ok(){failed=true;*flow=ControlFlow::Exit;return;}"(async()=>{try{await fetch('/fixture-stopped',{cache:'no-store'});document.title='TEST:FAIL'}catch{document.title='TEST:BLOCKED'}})()".into()},
   (4,"BLOCKED")=>{stage=5;*flow=ControlFlow::Exit;return;},_=>return,
  };stage+=1;if view.evaluate_script(&js).is_err(){failed=true;*flow=ControlFlow::Exit;}
 });
    if failed || stage != 5 {
        return Err("native browser-only route acceptance failed".into());
    }
    fs::write(root.join("result.txt"),format!("PASS pid={}: original WebView2 document and unsaved input retained; switched to B; failed save retained B; stopped engine blocked; HTTPS probe did not confirm refused/stopped routes\n",std::process::id()))?;
    Ok(())
}
