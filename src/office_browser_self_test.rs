//! Integrated Windows Browser + Office toolbar acceptance. Only the destination
//! normally returned by native file pickers is supplied by this disposable
//! fixture. All UI requests, replies, preview guards and output completion
//! events use the real Browser. No printer dialog or existing user file.
use super::{
    create_browser, dispatch_browser_event, office_self_test, windows_platform, AppEvent, Browser,
    Paper, PdfLayout, TranslationDocument, UiCommand, WindowMessage, WindowOptions,
};
use literust_browser::{
    local_profiles::Catalog,
    office_capture::Evidence,
    office_document::{OfficeDocument, OfficeRevision, OfficeSession},
    office_print::{PrintLayout, PrintOrientation, PrintPaper},
    storage::{self, BrowserData, Language, Tab},
};
use serde::Deserialize;
use std::{
    fs::OpenOptions,
    io::Write,
    sync::{
        atomic::{AtomicI8, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tao::{
    event::Event,
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::run_return::EventLoopExtRunReturn,
};

#[derive(Deserialize)]
struct Fixture {
    title: String,
    paragraphs: Vec<String>,
    foreign: String,
}

impl Fixture {
    fn same_doc(&self, doc: &OfficeDocument) -> bool {
        // Compare strict typed documents rather than depending on the
        // internal Rust representation of paragraph and table blocks.
        let expected = serde_json::json!({
            "title": self.title,
            "blocks": self.paragraphs.iter().map(|text| serde_json::json!({
                "kind":"paragraph", "runs":[{"text":text}]
            })).collect::<Vec<_>>()
        });
        serde_json::from_value::<OfficeDocument>(expected).is_ok_and(|value| value == *doc)
    }
    // Edit the real contenteditable and textarea, and generate their actual
    // input events. No synthetic native replies or editor-model injection.
    fn edit_script(&self) -> String {
        format!(
            r#"(()=>{{
const host=document.getElementById('office-editor-host');
const title=host?.querySelector('.office-editor__title'),body=host?.querySelector('.office-editor__body');
if(!title||!body||host.inert)return false;
title.value={title};title.dispatchEvent(new InputEvent('input',{{bubbles:true,inputType:'insertText'}}));
body.replaceChildren(...{paragraphs}.map(text=>{{const p=document.createElement('p');p.textContent=text;return p;}}));
body.dispatchEvent(new InputEvent('input',{{bubbles:true,inputType:'insertText'}}));
const save=host.querySelector('[data-office-action=save]');if(!save||save.disabled)return false;save.click();return true;
}})()"#,
            title = serde_json::to_string(&self.title).unwrap(),
            paragraphs = serde_json::to_string(&self.paragraphs).unwrap()
        )
    }
    fn editor_probe(&self, require_unlocked: bool) -> String {
        format!(
            r#"(()=>{{
const host=document.getElementById('office-editor-host'),title=host?.querySelector('.office-editor__title'),body=host?.querySelector('.office-editor__body');
return !!title&&!!body&&(!{unlocked}||!host.inert)&&title.value==={title}&&JSON.stringify([...body.querySelectorAll('p')].map(p=>p.textContent))===JSON.stringify({paragraphs});
}})()"#,
            unlocked = require_unlocked,
            title = serde_json::to_string(&self.title).unwrap(),
            paragraphs = serde_json::to_string(&self.paragraphs).unwrap()
        )
    }
    fn preview_script(&self) -> String {
        format!(
            r#"(()=>{{
const host=document.getElementById('office-preview'),paper=document.getElementById('office-preview-page');
const title=paper?.querySelector('h1')?.textContent;
const paragraphs=Array.from(paper?.querySelectorAll('p')||[],p=>p.textContent);
return !!host&&!host.hidden&&title==={title}&&JSON.stringify(paragraphs)===JSON.stringify({paragraphs})&&!document.getElementById('office-pdf').disabled;
}})()"#,
            title = serde_json::to_string(&self.title).unwrap(),
            paragraphs = serde_json::to_string(&self.paragraphs).unwrap()
        )
    }
}

const A4: PrintLayout = PrintLayout {
    paper: PrintPaper::A4,
    orientation: PrintOrientation::Portrait,
    margins: 15,
};
const LETTER: PrintLayout = PrintLayout {
    paper: PrintPaper::Letter,
    orientation: PrintOrientation::Landscape,
    margins: 23,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Boot,
    OfficeLoad,
    Save,
    PrepareA4,
    A4Ready,
    Ordinary,
    OrdinaryProbe,
    OfficeBack,
    OfficeBackProbe,
    RejectOutput,
    A4Output,
    Layout,
    PrepareLetter,
    LetterReady,
    LetterOutput,
    OrdinaryExport,
    CleanOfficeBack,
    CleanSave,
    CleanOpen,
    CleanReview,
    CleanConflict,
    CleanConflictProbe,
    CleanOutput,
    CleanOutputProbe,
    CleanCancel,
    CleanCancelProbe,
    OtherLoad,
    CaptureSelect,
    CaptureSelected,
    CaptureTools,
    CaptureAwait,
    StaleOffice,
    StaleProbe,
    EvidenceOpen,
    EvidenceProbe,
    AfterCancel,
    AfterAdd,
    SheetInspect,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureAttempt {
    Stale,
    Cancel,
    Add,
}

// All sample content is synthetic and used only in the disposable profile.
const CLEAN_TITLE: &str = "Чистая копия";
const CLEAN_EMAIL: &str = "Контакт person@example.invalid";
const CLEAN_TOKEN: &str = "token=dummy-clean-token-71";
const CLEAN_MANUAL: &str = "Оставить фразу MANUAL-ONLY-LOCAL";
const CLEAN_RAW: &str =
    "Чистая копия\n\nКонтакт person@example.invalid\n\ntoken=dummy-clean-token-71\n\nОставить фразу MANUAL-ONLY-LOCAL";
const CLEAN_REDACTED: &str =
    "Чистая копия\n\nКонтакт [СКРЫТО]\n\ntoken=[СКРЫТО]\n\nОставить фразу [СКРЫТО]\n\nПроверено вручную";
const CLEAN_OCCUPIED: &[u8] = b"disposable existing file - do not replace";

fn clean_review_script() -> String {
    // Click real suggestion controls and manual redaction; an explicit edit
    // invalidates review, so refresh and confirm again before Save Copy.
    format!(
        r#"(()=>{{
const host=document.getElementById('office-clean-host'),editor=document.getElementById('office-editor-host'),q=key=>host?.querySelector('[data-clean-export="'+key+'"]');
const text=q('text'),apply=q('apply'),manual=q('manual'),review=q('review'),save=q('export');
if(!host||host.hidden||!editor.inert||!text||text.value!=={raw}||!save?.disabled)return false;
const email=[...host.querySelectorAll('[data-clean-kind~="email"] input')],secret=[...host.querySelectorAll('[data-clean-kind~="secret"] input')];
if(email.length!==1||secret.length!==1||email[0].checked||secret[0].checked)return false;
email[0].click();secret[0].click();if(apply.disabled)return false;apply.click();
if(text.value.includes('person@example.invalid')||text.value.includes('dummy-clean-token-71')||!text.value.includes('MANUAL-ONLY-LOCAL'))return false;
const a=text.value.indexOf('MANUAL-ONLY-LOCAL');text.focus();text.setSelectionRange(a,a+'MANUAL-ONLY-LOCAL'.length);manual.click();
text.value+='\n\nПроверено вручную';text.dispatchEvent(new InputEvent('input',{{bubbles:true,inputType:'insertText'}}));
if(text.value!=={redacted}||!save.disabled||review.checked)return false;
q('refresh').click();review.click();return review.checked&&!save.disabled&&text.value==={redacted};
}})()"#,
        raw = serde_json::to_string(CLEAN_RAW).unwrap(),
        redacted = serde_json::to_string(CLEAN_REDACTED).unwrap()
    )
}

const CLEAN_CLICK: &str = "(()=>{const h=document.getElementById('office-clean-host'),save=h.querySelector('[data-clean-export=export]'),text=h.querySelector('[data-clean-export=text]'),cancel=h.querySelector('[data-clean-export=cancel]');if(!save||save.disabled||text.disabled)return false;save.click();return save.disabled&&text.disabled&&cancel.disabled;})()";

fn clean_ack_script(success: bool, original: &Fixture) -> String {
    format!(
        r#"(()=>{{
const host=document.getElementById('office-clean-host'),q=key=>host?.querySelector('[data-clean-export="'+key+'"]');
return !!host&&!host.hidden&&q('text')?.value==={redacted}&&!q('text').disabled&&!q('export').disabled&&q('review')?.checked&&q('status')?.textContent.includes({status})&&{original};
}})()"#,
        redacted = serde_json::to_string(CLEAN_REDACTED).unwrap(),
        status = serde_json::to_string(if success {
            "Текстовая копия сохранена."
        } else {
            "Копия не сохранена"
        })
        .unwrap(),
        original = original.editor_probe(false),
    )
}

const BLANK_SHEET: &str = "(()=>{const root=document.getElementById('office-sheet-host'),cells=[...root.querySelectorAll('[data-cell]')];return !document.querySelector('[data-evidence-preview]')&&cells.length===40&&cells.every(cell=>cell.textContent==='');})()";

fn selection_script(expected: &str) -> String {
    format!(
        r#"(()=>{{const main=document.querySelector('main');if(!main)return false;const range=document.createRange();range.selectNodeContents(main);const selection=window.getSelection();selection.removeAllRanges();selection.addRange(range);return selection.toString()==={};}})()"#,
        serde_json::to_string(expected).unwrap()
    )
}

fn evidence_probe(
    view: &wry::WebView,
    evidence: &Evidence,
    flag: &Arc<AtomicI8>,
    date: &Arc<Mutex<Option<String>>>,
) -> Result<(), wry::Error> {
    flag.store(0, Ordering::Relaxed);
    if let Ok(mut value) = date.lock() {
        *value = None;
    }
    let result = flag.clone();
    let value = date.clone();
    let script = format!(
        r#"(()=>{{
const root=document.getElementById('office-sheet-host'),card=root.querySelector('[data-evidence-preview]');
if(!card||root.hidden||document.getElementById('office').hidden)return null;
const field=name=>card.querySelector('[data-evidence-field="'+name+'"]')?.textContent;
const expectedDate=new Date({time}*1000).toISOString(),cells=[...root.querySelectorAll('[data-cell]')];
if(field('text')!=={text}||field('url')!=={url}||field('date')!==expectedDate||cells.length!==40||!cells.every(cell=>cell.textContent===''))return null;
return expectedDate;
}})()"#,
        time = evidence.unix_seconds,
        text = serde_json::to_string(&evidence.text).unwrap(),
        url = serde_json::to_string(&evidence.url).unwrap()
    );
    view.evaluate_script_with_callback(&script, move |json| {
        if let Ok(actual) = serde_json::from_str::<String>(&json) {
            if let Ok(mut output) = value.lock() {
                *output = Some(actual);
                result.store(1, Ordering::Relaxed);
                return;
            }
        }
        result.store(-1, Ordering::Relaxed);
    })
}

fn added_sheet_script(evidence: &Evidence, date: &str) -> String {
    format!(
        r#"(()=>{{
const root=document.getElementById('office-sheet-host'),cells=[...root.querySelectorAll('[data-cell]')],get=label=>root.querySelector('[data-cell="'+label+'"]')?.textContent;
return !root.hidden&&!document.querySelector('[data-evidence-preview]')&&cells.length===45&&cells.slice(0,40).every(cell=>cell.textContent==='')&&get('A9')==={text}&&get('B9')==={url}&&get('C9')==={date}&&get('D9')===''&&get('E9')==='';
}})()"#,
        text = serde_json::to_string(&evidence.text).unwrap(),
        url = serde_json::to_string(&evidence.url).unwrap(),
        date = serde_json::to_string(date).unwrap()
    )
}

fn sheet_expected(evidence: &Evidence, date: &str) -> serde_json::Value {
    let blank = serde_json::json!({"kind":"text","value":""});
    let mut rows = vec![vec![blank.clone(); 5]; 8];
    rows.push(vec![
        serde_json::json!({"kind":"text","value":evidence.text}),
        serde_json::json!({"kind":"text","value":evidence.url}),
        serde_json::json!({"kind":"text","value":date}),
        blank.clone(),
        blank,
    ]);
    serde_json::json!({"version":1,"rows":rows})
}

#[derive(Default)]
struct Job {
    request: Option<u32>,
    ack: Option<bool>,
    verified: Option<OfficeRevision>,
    pdf: Option<bool>,
}

impl Job {
    fn start(&mut self, request: u32) -> Result<(), &'static str> {
        if self.request.is_some() {
            return Err("Unexpected duplicate Office request");
        }
        self.request = Some(request);
        Ok(())
    }
    fn clear(&mut self) {
        *self = Self::default();
    }
}

fn eval(view: &wry::WebView, script: &str, flag: &Arc<AtomicI8>) -> Result<(), wry::Error> {
    flag.store(0, Ordering::Relaxed);
    let answer = flag.clone();
    view.evaluate_script_with_callback(script, move |json| {
        answer.store(if json == "true" { 1 } else { -1 }, Ordering::Relaxed);
    })
}

fn check(flag: &Arc<AtomicI8>) -> Result<bool, &'static str> {
    match flag.load(Ordering::Relaxed) {
        1 => Ok(true),
        -1 => Err("Native WebView DOM assertion returned false"),
        _ => Ok(false),
    }
}

fn select(browser: &mut Browser, id: u64) -> Result<(), &'static str> {
    let index = browser
        .data
        .tabs
        .iter()
        .position(|tab| tab.id == id)
        .ok_or("Fixture tab missing")?;
    browser.handle(UiCommand::SelectTab {
        index,
        tab_id: Some(id),
    });
    Ok(())
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let root = office_self_test::root()?;
    // Browser construction may persist settings and create WebView profiles;
    // insist that LOCALAPPDATA and app root point inside the fresh fixture.
    let local = std::path::PathBuf::from(
        std::env::var_os("LOCALAPPDATA").ok_or("Fixture LOCALAPPDATA missing")?,
    );
    if local.canonicalize()? != root.canonicalize()? || !super::profile_root().starts_with(&local) {
        return Err("Integrated Office test requires isolated browser profile".into());
    }
    for key in [
        "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
        "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
        "WEBVIEW2_USER_DATA_FOLDER",
        "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
    ] {
        std::env::remove_var(key);
    }
    let fixture: Fixture =
        serde_json::from_str(include_str!("../tools/office-acceptance.fixture.json"))?;
    let port = std::env::var("LITERUST_OFFICE_TEST_PORT")?.parse::<u16>()?;
    if port == 0 {
        return Err("Fixture port must be allocated".into());
    }
    let token = std::env::var("LITERUST_OFFICE_TEST_TOKEN")?;
    let url = format!("http://127.0.0.1:{port}/{token}");
    let other_url = format!("{url}/other");
    let path = root.join("fixture.literust-office");
    let rejected_path = root.join("rejected.pdf");
    let a4_path = root.join("fixture-print.pdf");
    let letter_path = root.join("letter-landscape.pdf");
    let normal_path = root.join("ordinary-print.pdf");
    let clean_original_path = root.join("clean-original.literust-office");
    let clean_output_path = root.join("clean-redacted.txt");
    let clean_conflict_path = root.join("clean-occupied.txt");
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&clean_conflict_path)?
        .write_all(CLEAN_OCCUPIED)?;
    let clean_fixture = Fixture {
        title: CLEAN_TITLE.into(),
        paragraphs: vec![CLEAN_EMAIL.into(), CLEAN_TOKEN.into(), CLEAN_MANUAL.into()],
        foreign: String::new(),
    };
    let mut log = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join("results.log"))?;
    let mut events = EventLoopBuilder::<WindowMessage>::with_user_event().build();
    let mut data = BrowserData {
        tabs: vec![Tab::web(&url)],
        ..BrowserData::default()
    }
    .clean();
    data.account_prompt_seen = true;
    data.auto_discard = false;
    data.browser_settings.language = Language::Ru;
    let ordinary = data.tabs[0].id;
    let options = WindowOptions {
        private_mode: false,
        downloads: Default::default(),
        local_profiles: Catalog::load(&super::app_root())?,
        vpn_vault: Default::default(),
        vpn_port: None,
        vpn_running: false,
        system_vpn_active: false,
    };
    let mut browser = create_browser(&events, &events.create_proxy(), data, options, None)?;
    let mut office_id = None;
    let mut job = Job::default();
    let mut prepared_request: Option<u32> = None;
    let mut prepared_revision: Option<OfficeRevision> = None;
    let mut clean_revision: Option<OfficeRevision> = None;
    let mut clean_preview_signal = false;
    let mut clean_writes = 0;
    let mut original_saved_bytes: Option<Vec<u8>> = None;
    let mut clean_saved_bytes: Option<Vec<u8>> = None;
    let mut stage = Stage::Boot;
    let toolbar_probe = Arc::new(AtomicI8::new(0));
    let page_probe = Arc::new(AtomicI8::new(0));
    let mut ordinary_pdf = None;
    let mut ordinary_started = false;
    let mut other_id = None;
    let mut capture_mode = CaptureAttempt::Stale;
    let mut capture_source: Option<TranslationDocument> = None;
    let mut capture_started = 0;
    let mut capture_count = 0;
    let mut captured_evidence: Option<Evidence> = None;
    let captured_date = Arc::new(Mutex::new(None::<String>));
    let mut sheet_dirty_signal = false;
    let mut sheet_checked = false;
    let ordinary_busy = std::rc::Rc::new(std::cell::Cell::new(false));
    let started = Instant::now();
    let mut result: Result<(), Box<dyn std::error::Error>> =
        Err("Integrated Office test timed out".into());

    events.run_return(|event,_,flow| {
        *flow=ControlFlow::WaitUntil(Instant::now()+Duration::from_millis(50));
        if started.elapsed()>=Duration::from_secs(100) {
            let _=writeln!(log,"FAIL: timed out at {stage:?}; request={:?}, ack={:?}, verified={}, pdf={:?}",job.request,job.ack,job.verified.is_some(),job.pdf);
            *flow=ControlFlow::Exit;
            return;
        }

        // Use actual events posted from the native toolbar. Only substitute
        // the picker destination; the guarded native export and its callback
        // must still be exercised. A wrong preview request is injected once
        // to prove the native guard as well as the host's success path.
        let event_result=(||->Result<(),Box<dyn std::error::Error>> {
            if let Event::UserEvent(WindowMessage::Browser{window,event})=event {
                if window!=browser.window.id(){return Ok(());}
                match &event {
                    AppEvent::Ui(UiCommand::OfficeLoad{request}) => {
                        if stage!=Stage::OfficeLoad {return Err("Unexpected Office load".into());}
                        job.start(*request)?;
                        office_id=Some(browser.active_id());
                        if browser.current_url()!=storage::OFFICE || browser.pages.contains_key(&browser.active_id()) {
                            return Err("Office did not open as a separate toolbar-only service".into());
                        }
                    }
                    AppEvent::Ui(UiCommand::OfficeSave{request,expected,document,save_as}) => {
                        if *save_as{return Err("Unexpected Save As picker".into());}
                        let destination=match stage{
                            Stage::Save if fixture.same_doc(document)=>path.clone(),
                            Stage::CleanSave if clean_fixture.same_doc(document)&&prepared_revision.as_ref()==Some(expected)=>{
                                let mut next=expected.clone();
                                next.sequence=next.sequence.checked_add(1).ok_or("Fixture revision limit")?;
                                clean_revision=Some(next);
                                clean_original_path.clone()
                            }
                            _=>return Err("Unexpected editor save payload; refusing unplanned picker".into())
                        };
                        job.start(*request)?;
                        browser.office_fixture_set_path(destination);
                    }
                    AppEvent::Ui(UiCommand::OfficeCleanPreview{session,open}) => {
                        if clean_revision.as_ref().map(|v|v.session.as_str())!=Some(session.as_str())
                            || !matches!((stage,*open),(Stage::CleanOpen,true)|(Stage::CleanCancel,false))
                            || clean_preview_signal==*open {
                            return Err("Unexpected clean-preview state or session".into());
                        }
                        // Dispatch the actual UI event below; native state must
                        // block closing while the clean copy preview is open.
                        clean_preview_signal = *open;
                    }
                    AppEvent::Ui(UiCommand::OfficePrepare{request,document,layout,..}) => {
                        let expected=match stage{Stage::PrepareA4=>A4,Stage::PrepareLetter=>LETTER,_=>return Err("Unexpected preview command".into())};
                        if *layout!=expected||!fixture.same_doc(document){return Err("Preview IPC changed content or layout".into());}
                        job.start(*request)?;
                    }
                    AppEvent::OfficePreviewVerified{request,revision} if job.request==Some(*request) => {
                        if !matches!(stage,Stage::PrepareA4|Stage::PrepareLetter){return Err("Unexpected preview verification event".into());}
                        job.verified=Some(revision.clone());
                    }
                    AppEvent::Ui(UiCommand::OfficeCaptureSelection) => {
                        if stage!=Stage::CaptureAwait||capture_source.is_some()||browser.active_id()!=ordinary||browser.current_url()!=url||browser.panel.as_deref()!=Some("tools"){
                            return Err("Unexpected fragment capture IPC or source".into());
                        }
                        capture_source=Some(browser.translation_document().ok_or("Ordinary capture has no live document identity")?);
                        capture_started=super::unix_seconds();
                    }
                    AppEvent::Ui(UiCommand::OfficeSheetDirty{session,dirty:true}) => {
                        if stage!=Stage::AfterAdd||capture_mode!=CaptureAttempt::Add||clean_revision.as_ref().map(|v|v.session.as_str())!=Some(session.as_str()){
                            return Err("Unexpected sheet dirty event or session".into());
                        }
                        sheet_dirty_signal=true;
                    }
                    AppEvent::Ui(UiCommand::OfficeAck{request,dirty,sheet_dirty,..}) if job.request==Some(*request) => {
                        if *sheet_dirty || *dirty {return Err("Fixture document remained dirty after saved operation".into());}
                        job.ack=Some(true);
                    }
                    AppEvent::OfficePdfFinished{request,success} if job.request==Some(*request)=>{
                        job.pdf=Some(*success);
                    }
                    AppEvent::PdfFinished{path,success} if path==&normal_path=>{
                        ordinary_pdf=Some(*success);
                    }
                    _=>{}
                }
                if let AppEvent::Ui(UiCommand::OfficeCleanExport{request,expected,text})=&event {
                    if clean_revision.as_ref()!=Some(expected)||!clean_preview_signal||!browser.office.blocked()
                        ||text!=CLEAN_REDACTED {
                        return Err("Unexpected clean copy request/revision or unsanitized text".into());
                    }
                    let target=match stage{
                        Stage::CleanConflict if clean_writes==0=>clean_conflict_path.clone(),
                        Stage::CleanOutput if clean_writes==1=>clean_output_path.clone(),
                        _=>return Err("Unexpected or duplicate clean copy output request".into())
                    };
                    clean_writes+=1;
                    job.start(*request)?;
                    browser.office_clean_fixture_export(*request,expected.clone(),text.clone(),target);
                    return Ok(());
                }
                if let AppEvent::Ui(UiCommand::OfficeOutput{request,expected,preview_request,pdf})=&event {
                    if !*pdf||prepared_request!=Some(*preview_request)||prepared_revision.as_ref()!=Some(expected) {
                        return Err("Unexpected print source or physical print request".into());
                    }
                    job.start(*request)?;
                    let (target,preview)=match stage{
                        Stage::RejectOutput=>(rejected_path.clone(),preview_request.checked_add(1).ok_or("Fixture request limit")?),
                        Stage::A4Output=>(a4_path.clone(),*preview_request),
                        Stage::LetterOutput=>(letter_path.clone(),*preview_request),
                        _=>return Err("Unexpected Office output command".into())
                    };
                    browser.office_fixture_output(*request,expected.clone(),preview,target);
                    return Ok(());
                }
                if let AppEvent::OfficeSelectionCaptured{request,document,evidence}=&event {
                    if stage!=Stage::CaptureAwait||*request==0||capture_source.take()!=Some(*document)||browser.translation_document()!=Some(*document) {
                        return Err("Fragment completion did not match actual originating document".into());
                    }
                    let evidence=evidence.as_ref().ok_or("Native capture returned no literal evidence")?;
                    if evidence.text!=fixture.foreign||evidence.url!=url||evidence.unix_seconds<capture_started||evidence.unix_seconds>super::unix_seconds(){
                        return Err("Native capture changed selection, address or capture time".into());
                    }
                    capture_count+=1;
                    if capture_mode==CaptureAttempt::Stale{
                        // Deliver the actual asynchronous completion only after
                        // a real switch to another loaded ordinary document.
                        // Keep Tools active so the document identity itself
                        // (not merely the panel name) is tested.
                        let other=other_id.ok_or("Unrelated fixture tab missing")?;
                        select(&mut browser,other)?;
                        browser.handle(UiCommand::AppearancePanel{open:true,name:Some("tools".into())});
                        if browser.active_id()!=other||browser.current_url()!=other_url||browser.panel.as_deref()!=Some("tools")
                            ||browser.translation_document().is_none_or(|current|current.tab!=other||current==*document){
                            return Err("Stale test did not establish distinct live source in Tools".into());
                        }
                        dispatch_browser_event(&mut browser,event);
                        if browser.active_id()!=other||browser.current_url()!=other_url{
                            return Err("Stale fragment result switched to Office".into());
                        }
                        select(&mut browser,office_id.ok_or("Office tab missing")?)?;
                        stage=Stage::StaleOffice;
                    }else{
                        captured_evidence=Some(evidence.clone());
                        dispatch_browser_event(&mut browser,event);
                        if browser.current_url()!=storage::OFFICE||Some(browser.active_id())!=office_id{
                            return Err("Valid native capture did not open existing Office service".into());
                        }
                        stage=Stage::EvidenceOpen;
                    }
                    return Ok(());
                }
                if let AppEvent::Ui(UiCommand::OfficeSheetSave{expected,sheet,..})=&event{
                    // Only inspect the real typed explicit Save Copy IPC.
                    // Do NOT dispatch to a native picker or claim a write.
                    if stage!=Stage::SheetInspect||clean_revision.as_ref()!=Some(expected)||!sheet_dirty_signal||!browser.office.blocked(){
                        return Err("Unexpected sheet save IPC".into());
                    }
                    let evidence=captured_evidence.as_ref().ok_or("Missing captured evidence")?;
                    let date=captured_date.lock().map_err(|_|"Date probe unavailable")?.clone().ok_or("Missing verified UTC date")?;
                    sheet.validate()?;
                    if serde_json::to_value(sheet)?!=sheet_expected(evidence,&date){
                        return Err("Captured row was not a literal typed 9×5 save payload".into());
                    }
                    sheet_checked=true;
                    return Ok(());
                }
                // No arbitrary/native file selection or physical dialog in the
                // fixture. Any unexpected UI command that could open one fails.
                if matches!(&event,AppEvent::Ui(UiCommand::OfficeOpen{..}|UiCommand::OfficePdfOpen{..}|UiCommand::OfficeCleanExport{..}|UiCommand::OfficeSheetSave{..}|UiCommand::OfficeExportFinish{..}|UiCommand::PrintNative{..}|UiCommand::PrintPdf{..})) {
                    return Err("Fixture attempted an unplanned native dialog".into());
                }
                dispatch_browser_event(&mut browser,event);
            }
            Ok(())
        })();
        if let Err(error)=event_result {
            let _=writeln!(log,"FAIL {stage:?}: {error}");
            result=Err(error);*flow=ControlFlow::Exit;return;
        }

        let ready=|browser:&Browser| browser.ready && browser.pages.get(&ordinary).is_some_and(|p|!p.loading&&p.view.url().is_ok_and(|u|u==url));
        let progress=(||->Result<(),Box<dyn std::error::Error>>{
            match stage {
                Stage::Boot if ready(&browser)=>{
                    if browser.print_source().is_none(){return Err("Ordinary page lacks print source".into());}
                    browser.toolbar.evaluate_script("document.getElementById('tool-office').click()")?;
                    stage=Stage::OfficeLoad;
                }
                Stage::OfficeLoad if job.ack==Some(true)&&!browser.office.blocked()=>{
                    if office_id!=Some(browser.active_id())||!browser.office.has_session(){return Err("Office load lost its service session".into());}
                    job.clear();
                    eval(&browser.toolbar,&fixture.edit_script(),&toolbar_probe)?;
                    stage=Stage::Save;
                }
                Stage::Save if check(&toolbar_probe)?&&job.ack==Some(true)&&!browser.office.blocked()=>{
                    let session=OfficeSession::open(&path)?;
                    if session.is_dirty()||!fixture.same_doc(session.document()){return Err("Actual toolbar save lost content".into());}
                    writeln!(log,"PASS: real Office service entry, native load/editor input/save IPC and re-read of selected fixture file")?;
                    job.clear();
                    browser.toolbar.evaluate_script("document.querySelector('[data-office-action=preview]').click()")?;
                    stage=Stage::PrepareA4;
                }
                Stage::PrepareA4|Stage::PrepareLetter if job.ack==Some(true)&&!browser.office.blocked()=>{
                    prepared_request=job.request;
                    prepared_revision=Some(job.verified.clone().ok_or("Preview acknowledged without native DOM marker verification")?);
                    let next=if stage==Stage::PrepareA4{Stage::A4Ready}else{Stage::LetterReady};
                    job.clear();
                    eval(&browser.toolbar,&fixture.preview_script(),&toolbar_probe)?;
                    stage=next;
                }
                Stage::A4Ready if check(&toolbar_probe)?=>{
                    select(&mut browser,ordinary)?;
                    stage=Stage::Ordinary;
                }
                Stage::Ordinary if browser.active_id()==ordinary&&ready(&browser)=>{
                    let source=browser.print_source().ok_or("Normal page lost print source while Office preview exists")?;
                    if source.is_empty(){return Err("Normal page has empty print identity".into());}
                    let expected=serde_json::to_string(&fixture.foreign)?;
                    let script=format!("document.querySelector('main')?.textContent==={expected}");
                    eval(&browser.pages[&ordinary].view,&script,&page_probe)?;
                    eval(&browser.toolbar,"(()=>{window.openPanel('tools');document.getElementById('tool-print').click();return document.getElementById('office').hidden&&!document.getElementById('print').hidden&&!document.getElementById('print-pdf').disabled;})()",&toolbar_probe)?;
                    stage=Stage::OrdinaryProbe;
                }
                Stage::OrdinaryProbe if check(&toolbar_probe)?&&check(&page_probe)?=>{
                    select(&mut browser,office_id.ok_or("Office tab missing")?)?;
                    stage=Stage::OfficeBack;
                }
                Stage::OfficeBack if browser.current_url()==storage::OFFICE=>{
                    if browser.print_source().is_some(){return Err("Office impersonated ordinary print source".into());}
                    eval(&browser.toolbar,&fixture.preview_script(),&toolbar_probe)?;
                    stage=Stage::OfficeBackProbe;
                }
                Stage::OfficeBackProbe if check(&toolbar_probe)?=>{
                    writeln!(log,"PASS: real service tab switched to unrelated ordinary page/print panel and back; Office preview retained")?;
                    browser.toolbar.evaluate_script("document.getElementById('office-pdf').click()")?;
                    stage=Stage::RejectOutput;
                }
                Stage::RejectOutput if job.ack==Some(true)&&!browser.office.blocked()=>{
                    if rejected_path.exists()||job.pdf.is_some(){return Err("Native bridge accepted incorrect preview request".into());}
                    writeln!(log,"PASS: native Office output rejected wrong preview identity before writing any PDF")?;
                    job.clear();
                    browser.toolbar.evaluate_script("document.getElementById('office-pdf').click()")?;
                    stage=Stage::A4Output;
                }
                Stage::A4Output if job.ack==Some(true)&&!browser.office.blocked()=>{
                    if job.pdf!=Some(true)||!a4_path.is_file(){return Err("Actual Office A4 PDF export failed".into());}
                    writeln!(log,"PASS: actual Office native PDF completion and acknowledgement (A4 portrait, 15 mm)")?;
                    job.clear();
                    eval(&browser.toolbar,"(()=>{for(const [id,value,event]of [['office-paper','Letter','change'],['office-orientation','landscape','change'],['office-margins','23','input']]){const e=document.getElementById(id);e.value=value;e.dispatchEvent(new Event(event,{bubbles:true}));}return document.getElementById('office-preview').hidden;})()",&toolbar_probe)?;
                    stage=Stage::Layout;
                }
                Stage::Layout if check(&toolbar_probe)?=>{
                    // Actual Office shortcut branch must create a fresh
                    // preview, not invoke the ordinary physical print path.
                    browser.run_shortcut("print");
                    stage=Stage::PrepareLetter;
                }
                Stage::LetterReady if check(&toolbar_probe)?=>{
                    browser.toolbar.evaluate_script("document.getElementById('office-pdf').click()")?;
                    stage=Stage::LetterOutput;
                }
                Stage::LetterOutput if job.ack==Some(true)&&!browser.office.blocked()=>{
                    if job.pdf!=Some(true)||!letter_path.is_file(){return Err("Actual Office landscape Letter output failed".into());}
                    writeln!(log,"PASS: changed page layout invalidated old preview; Office Print shortcut prepared Letter landscape, 23 mm; native PDF completed")?;
                    job.clear();
                    select(&mut browser,ordinary)?;
                    stage=Stage::OrdinaryExport;
                }
                Stage::OrdinaryExport if ordinary_pdf.is_some()=>{
                    if ordinary_pdf!=Some(true)||ordinary_busy.get()||!normal_path.is_file(){return Err("Ordinary output failed".into());}
                    writeln!(log,"PASS: real ordinary WebView exported separately using ordinary native PDF backend")?;
                    original_saved_bytes=Some(std::fs::read(&path)?);
                    select(&mut browser,office_id.ok_or("Office tab missing")?)?;
                    stage=Stage::CleanOfficeBack;
                }
                Stage::OrdinaryExport if ready(&browser)&&browser.active_id()==ordinary&&!ordinary_started=>{
                    let source=browser.print_source().ok_or("Ordinary print source missing on return")?;
                    if !browser.confirm_print_source(&source){return Err("Ordinary print source guard rejected own document".into());}
                    windows_platform::print_pdf(&browser.pages[&ordinary].view,normal_path.clone(),
                        windows_platform::PdfOptions{header:"",footer:"",captions:false,backgrounds:false,layout:PdfLayout{paper:Paper::A4,landscape:false,scale_percent:100,margin_mm:15}},
                        ordinary_busy.clone(),browser.proxy.clone())?;
                    ordinary_started=true;
                }
                Stage::CleanOfficeBack if browser.current_url()==storage::OFFICE&&!browser.office.blocked()=>{
                    job.clear();
                    eval(&browser.toolbar,&clean_fixture.edit_script(),&toolbar_probe)?;
                    stage=Stage::CleanSave;
                }
                Stage::CleanSave if check(&toolbar_probe)?&&job.ack==Some(true)&&!browser.office.blocked()=>{
                    let session=OfficeSession::open(&clean_original_path)?;
                    if session.is_dirty()||!clean_fixture.same_doc(session.document())||
                        original_saved_bytes.as_ref()!=Some(&std::fs::read(&path)?){
                        return Err("Synthetic clean source was not saved separately or prior Office fixture changed".into());
                    }
                    clean_saved_bytes=Some(std::fs::read(&clean_original_path)?);
                    job.clear();
                    browser.toolbar.evaluate_script("document.getElementById('office-clean-export').click()")?;
                    stage=Stage::CleanOpen;
                }
                Stage::CleanOpen if clean_preview_signal&&browser.office.blocked()=>{
                    // The editor was clean before opening the preview, so the
                    // native close guard must be specifically due to preview.
                    let id=office_id.ok_or("Office tab missing")?;
                    let index=browser.data.tabs.iter().position(|tab|tab.id==id).ok_or("Office tab vanished")?;
                    let tabs=browser.data.tabs.len();
                    browser.handle(UiCommand::CloseTab{index,tab_id:Some(id)});
                    if browser.data.tabs.len()!=tabs||browser.active_id()!=id||browser.current_url()!=storage::OFFICE{
                        return Err("Native close guard did not protect open clean preview".into());
                    }
                    writeln!(log,"PASS: actual clean preview open IPC blocked native tab close with a saved Office source")?;
                    eval(&browser.toolbar,&clean_review_script(),&toolbar_probe)?;
                    stage=Stage::CleanReview;
                }
                Stage::CleanReview if check(&toolbar_probe)?=>{
                    eval(&browser.toolbar,CLEAN_CLICK,&toolbar_probe)?;
                    stage=Stage::CleanConflict;
                }
                Stage::CleanConflict if check(&toolbar_probe)?&&job.ack==Some(true)=>{
                    if clean_writes!=1||!browser.office.blocked()||clean_output_path.exists()||
                        std::fs::read(&clean_conflict_path)?!=CLEAN_OCCUPIED||
                        clean_saved_bytes.as_ref()!=Some(&std::fs::read(&clean_original_path)?){
                        return Err("Clean Save Copy replaced an existing fixture file or changed source".into());
                    }
                    eval(&browser.toolbar,&clean_ack_script(false,&clean_fixture),&toolbar_probe)?;
                    stage=Stage::CleanConflictProbe;
                }
                Stage::CleanConflictProbe if check(&toolbar_probe)?=>{
                    writeln!(log,"PASS: actual reviewed clean copy IPC rejected existing local TXT destination, preserved preview and source; retry enabled")?;
                    job.clear();
                    eval(&browser.toolbar,CLEAN_CLICK,&toolbar_probe)?;
                    stage=Stage::CleanOutput;
                }
                Stage::CleanOutput if check(&toolbar_probe)?&&job.ack==Some(true)=>{
                    if clean_writes!=2||!browser.office.blocked()||
                        std::fs::read(&clean_output_path)?!=CLEAN_REDACTED.as_bytes()||
                        clean_saved_bytes.as_ref()!=Some(&std::fs::read(&clean_original_path)?)||
                        original_saved_bytes.as_ref()!=Some(&std::fs::read(&path)?){
                        return Err("Clean copy mismatch or original document changed".into());
                    }
                    eval(&browser.toolbar,&clean_ack_script(true,&clean_fixture),&toolbar_probe)?;
                    stage=Stage::CleanOutputProbe;
                }
                Stage::CleanOutputProbe if check(&toolbar_probe)?=>{
                    writeln!(log,"PASS: actual clean Save Copy retry produced exact redacted TXT bytes through native no-clobber path and acknowledged; original editor/file unchanged")?;
                    job.clear();
                    browser.toolbar.evaluate_script("document.querySelector('#office-clean-host [data-clean-export=cancel]').click()")?;
                    stage=Stage::CleanCancel;
                }
                Stage::CleanCancel if !clean_preview_signal&&!browser.office.blocked()=>{
                    let script=format!("(()=>document.getElementById('office-clean-host').hidden&&{})()",clean_fixture.editor_probe(true));
                    eval(&browser.toolbar,&script,&toolbar_probe)?;
                    stage=Stage::CleanCancelProbe;
                }
                Stage::CleanCancelProbe if check(&toolbar_probe)?=>{
                    if clean_saved_bytes.as_ref()!=Some(&std::fs::read(&clean_original_path)?)||!browser.office.has_session(){
                        return Err("Closing clean preview changed saved source or lost Office".into());
                    }
                    writeln!(log,"PASS: explicit Cancel closed clean preview and released native close block; original document retained")?;
                    browser.new_tab(Some(&other_url));
                    let other=browser.active_id();
                    if other==ordinary||Some(other)==office_id{return Err("Could not create distinct ordinary source tab".into());}
                    other_id=Some(other);
                    stage=Stage::OtherLoad;
                }
                Stage::OtherLoad if other_id.is_some_and(|other|browser.active_id()==other&&browser.pages.get(&other).is_some_and(|page|!page.loading&&page.view.url().is_ok_and(|actual|actual==other_url)))=>{
                    select(&mut browser,ordinary)?;
                    stage=Stage::CaptureSelect;
                }
                Stage::CaptureSelect if browser.active_id()==ordinary&&ready(&browser)=>{
                    eval(&browser.pages[&ordinary].view,&selection_script(&fixture.foreign),&page_probe)?;
                    stage=Stage::CaptureSelected;
                }
                Stage::CaptureSelected if check(&page_probe)?=>{
                    browser.toolbar.evaluate_script("window.openPanel('tools')")?;
                    stage=Stage::CaptureTools;
                }
                Stage::CaptureTools if browser.panel.as_deref()==Some("tools")&&browser.translation_document().is_some_and(|d|d.tab==ordinary)=>{
                    // Real trusted toolbar click invokes native selection capture.
                    browser.toolbar.evaluate_script("document.getElementById('tool-office-fragment').click()")?;
                    stage=Stage::CaptureAwait;
                }
                Stage::StaleOffice if browser.current_url()==storage::OFFICE=>{
                    eval(&browser.toolbar,BLANK_SHEET,&toolbar_probe)?;
                    stage=Stage::StaleProbe;
                }
                Stage::StaleProbe if check(&toolbar_probe)?=>{
                    if browser.office.blocked()||sheet_dirty_signal{return Err("Stale completion dirtied the sheet".into());}
                    writeln!(log,"PASS: actual delayed selection completion rejected after switching to unrelated loaded ordinary document; no preview or row")?;
                    capture_mode=CaptureAttempt::Cancel;
                    select(&mut browser,ordinary)?;
                    stage=Stage::CaptureSelect;
                }
                Stage::EvidenceOpen if browser.current_url()==storage::OFFICE=>{
                    evidence_probe(&browser.toolbar,captured_evidence.as_ref().ok_or("Captured evidence missing")?,&toolbar_probe,&captured_date)?;
                    stage=Stage::EvidenceProbe;
                }
                Stage::EvidenceProbe if check(&toolbar_probe)?=>{
                    if browser.office.blocked()||sheet_dirty_signal{return Err("Evidence preview changed sheet before Add".into());}
                    match capture_mode{
                        CaptureAttempt::Cancel=>{
                            writeln!(log,"PASS: native fragment preview shows literal selection, exact source URL and UTC capture timestamp; grid unchanged")?;
                            let script=format!("(()=>{{document.querySelector('[data-action=cancel-evidence]').click();return {BLANK_SHEET};}})()");
                            eval(&browser.toolbar,&script,&toolbar_probe)?;
                            stage=Stage::AfterCancel;
                        }
                        CaptureAttempt::Add=>{
                            let evidence=captured_evidence.as_ref().ok_or("Captured evidence missing")?;
                            let date=captured_date.lock().map_err(|_|"Date probe unavailable")?.clone().ok_or("Missing UTC date")?;
                            let verify=added_sheet_script(evidence,&date);
                            let script=format!("(()=>{{document.querySelector('[data-action=add-evidence]').click();return {verify};}})()");
                            eval(&browser.toolbar,&script,&toolbar_probe)?;
                            stage=Stage::AfterAdd;
                        }
                        CaptureAttempt::Stale=>return Err("Stale evidence reached preview".into())
                    }
                }
                Stage::AfterCancel if check(&toolbar_probe)?=>{
                    if browser.office.blocked()||sheet_dirty_signal{return Err("Cancel dirtied the sheet".into());}
                    writeln!(log,"PASS: explicit Cancel discarded only fragment preview; all 40 sheet cells unchanged and clean")?;
                    capture_mode=CaptureAttempt::Add;
                    captured_evidence=None;
                    select(&mut browser,ordinary)?;
                    stage=Stage::CaptureSelect;
                }
                Stage::AfterAdd if check(&toolbar_probe)?&&sheet_dirty_signal=>{
                    if !browser.office.blocked(){return Err("Native dirty sheet did not block data loss".into());}
                    writeln!(log,"PASS: explicit Add appended one visible literal A9/B9/C9 row and actual native OfficeSheetDirty guarded unsaved sheet")?;
                    browser.toolbar.evaluate_script("document.querySelector('#office-sheet-host [data-action=save-file]').click()")?;
                    stage=Stage::SheetInspect;
                }
                Stage::SheetInspect if sheet_checked=>{
                    if capture_count!=3||root.join("LiteRust-sheet.json").exists(){return Err("Unexpected number of captures or unrequested sheet write".into());}
                    writeln!(log,"PASS: typed Save Copy IPC contains exactly one captured all-text row with original source and UTC date; intercepted before picker, no sheet write")?;
                    stage=Stage::Complete;result=Ok(());*flow=ControlFlow::Exit;
                }
                _=>{}
            }
            Ok(())
        })();
        if let Err(error)=progress{
            let _=writeln!(log,"FAIL {stage:?}: {error}");result=Err(error);*flow=ControlFlow::Exit;
        }
    });
    result
}
