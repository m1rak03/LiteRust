//! Real native WebView2 PDF reader fixture. Only generated files and one
//! controlled loopback URL are used. No native printer or file dialog.
use super::office_pdf_reader::{PdfReader, ReaderStatus, MAX_PDF_BYTES};
use std::{
    cell::{Cell, RefCell},
    fs::{self, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::run_return::EventLoopExtRunReturn,
    window::WindowBuilder,
};
use webview2_com::{CapturePreviewCompletedHandler, Microsoft::Web::WebView2::Win32::*};
use windows::{
    core::{Interface, HSTRING},
    Win32::{
        System::Com::{IStream, STREAM_SEEK_SET},
        UI::Shell::SHCreateMemStream,
    },
};
use wry::{Rect, WebContext, WebViewBuilder, WebViewExtWindows};

fn root() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let parent = PathBuf::from(
        std::env::var_os("LITERUST_PDF_READER_TEST_PARENT").ok_or("Missing fixture parent")?,
    )
    .canonicalize()?;
    let root = PathBuf::from(
        std::env::var_os("LITERUST_PDF_READER_TEST_ROOT").ok_or("Missing fixture root")?,
    );
    let token = std::env::var("LITERUST_PDF_READER_TEST_TOKEN")?;
    if !root.is_absolute()
        || token.len() != 32
        || !token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || !root
            .file_name()
            .and_then(|v| v.to_str())
            .is_some_and(|v| v.starts_with("literust-pdf-reader-"))
        || root.canonicalize()? != parent.join(root.file_name().ok_or("Fixture name missing")?)
    {
        return Err("Expected fresh fixture directory".into());
    }
    let mut entries = fs::read_dir(&root)?;
    let marker = entries
        .next()
        .transpose()?
        .ok_or("Fixture marker missing")?;
    if marker.file_name() != "fixture-token"
        || !marker.file_type()?.is_file()
        || marker.metadata()?.len() != 32
        || entries.next().is_some()
        || fs::read_to_string(marker.path())? != token
    {
        return Err("Fixture directory is not fresh or token mismatched".into());
    }
    Ok(root)
}

// Minimal original one-page PDF. Bright green block proves the native viewer
// rendered PDF drawing content, not merely an HTML error page or successful
// top-level navigation. Text marker is independent evidence of fixture bytes.
fn fixture_pdf() -> Vec<u8> {
    let contents=b"0.12 0.85 0.19 rg\n25 40 350 420 re f\n0 0 0 rg\nBT /F1 18 Tf 40 470 Td (LiteRust PDF reader fixture 71) Tj ET\n";
    let objects=[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 500] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
        [format!("<< /Length {} >>\nstream\n",contents.len()).as_bytes(),contents,b"endstream"].concat(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for (n, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", n + 1).as_bytes());
        pdf.extend_from_slice(object);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref = pdf.len();
    pdf.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    pdf
}

fn write_new(path: &std::path::Path, bytes: &[u8]) -> io::Result<()> {
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?
        .write_all(bytes)
}

fn read_stream(stream: &IStream) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut out = Vec::new();
    unsafe {
        stream.Seek(0, STREAM_SEEK_SET, None)?;
    }
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let mut read = 0;
        unsafe {
            stream
                .Read(
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    Some(&mut read),
                )
                .ok()?;
        }
        if read == 0 {
            break;
        }
        if out.len() + read as usize > 16 * 1024 * 1024 || read as usize > buffer.len() {
            return Err("Capture exceeds fixture size limit".into());
        }
        out.extend_from_slice(&buffer[..read as usize]);
    }
    Ok(out)
}

type Capture = Rc<RefCell<Option<Result<Vec<u8>, Box<dyn std::error::Error>>>>>;
fn capture(reader: &PdfReader, ready: Capture) -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        let stream = SHCreateMemStream(None).ok_or("Capture stream unavailable")?;
        let result_stream = stream.clone();
        reader.view().webview().CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
            &stream,
            &CapturePreviewCompletedHandler::create(Box::new(move |result| {
                *ready.borrow_mut() = Some(if result.is_ok() {
                    read_stream(&result_stream)
                } else {
                    Err("WebView2 capture failed".into())
                });
                Ok(())
            })),
        )?;
    }
    Ok(())
}

fn green_pixels(bytes: &[u8]) -> Result<usize, Box<dyn std::error::Error>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info()?;
    if reader.info().width > 2500 || reader.info().height > 2500 {
        return Err("Unexpected capture dimensions".into());
    }
    let mut pixels = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("Capture dimensions overflow")?
    ];
    let result = reader.next_frame(&mut pixels)?;
    let channels = match result.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        _ => return Ok(0),
    };
    Ok(pixels[..result.buffer_size()]
        .chunks_exact(channels)
        .filter(|pixel| {
            let [r, g, b] = [
                i16::from(pixel[0]),
                i16::from(pixel[1]),
                i16::from(pixel[2]),
            ];
            g > 140 && g - r > 60 && g - b > 60
        })
        .count())
}

#[derive(Debug)]
enum Stage {
    Render,
    DeniedNetwork,
    DeniedFile,
    Complete,
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let root = root()?;
    for key in [
        "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
        "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
        "WEBVIEW2_USER_DATA_FOLDER",
        "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
    ] {
        std::env::remove_var(key);
    }
    let mut log = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(root.join("results.log"))?;
    let selected = root.join("selected.pdf");
    let unrelated = root.join("unrelated.pdf");
    let screenshot = root.join("native-reader.png");
    let invalid = root.join("wrong.pdf");
    let too_big = root.join("large.pdf");
    write_new(&selected, &fixture_pdf())?;
    write_new(&unrelated, b"%PDF-unrelated fixture only")?;
    write_new(&invalid, b"not a PDF")?;
    let oversized = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&too_big)?;
    oversized.set_len(MAX_PDF_BYTES as u64 + 1)?;
    drop(oversized);
    let port = std::env::var("LITERUST_PDF_READER_TEST_PORT")?.parse::<u16>()?;
    if port == 0 {
        return Err("Invalid loopback test port".into());
    }
    let loopback = format!(
        "http://127.0.0.1:{port}/{}",
        std::env::var("LITERUST_PDF_READER_TEST_TOKEN")?
    );
    let unrelated_url = url::Url::from_file_path(&unrelated)
        .map_err(|_| "Unrelated fixture URL")?
        .to_string();

    let mut events = EventLoopBuilder::<()>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("LiteRust local PDF fixture")
        .with_inner_size(LogicalSize::new(800.0, 650.0))
        .with_visible(false)
        .build(&events)?;
    let bounds = Rect {
        position: LogicalPosition::new(0., 0.).into(),
        size: LogicalSize::new(800., 650.).into(),
    };
    // Use a small separate ordinary WebView to check profile-level viewer
    // settings do not leak to ordinary browsing.
    let mut normal_context = WebContext::new(Some(root.join("normal-webview")));
    let normal = WebViewBuilder::new_with_web_context(&mut normal_context)
        .with_visible(false)
        .with_html("<!doctype html><title>ordinary</title>")
        .build_as_child(&window)?;
    let ordinary_settings: ICoreWebView2Settings7 = unsafe { normal.webview().Settings()?.cast()? };
    let mut before = COREWEBVIEW2_PDF_TOOLBAR_ITEMS_NONE;
    unsafe {
        ordinary_settings.HiddenPdfToolbarItems(&mut before)?;
    }
    for path in [&invalid, &too_big] {
        if PdfReader::open(&window, path, bounds).is_ok() {
            return Err("Invalid fixture unexpectedly opened a reader".into());
        }
    }
    writeln!(
        log,
        "PASS: invalid and oversized PDF files rejected before WebView creation"
    )?;
    let callback = Rc::new(Cell::new(ReaderStatus::Loading));
    let status = callback.clone();
    let reader =
        PdfReader::open_with_callback(&window, &selected, bounds, move |value| status.set(value))?;
    reader.set_bounds(bounds)?;
    reader.set_visible(true)?;
    window.set_visible(true);
    let pdf_settings: ICoreWebView2Settings7 =
        unsafe { reader.view().webview().Settings()?.cast()? };
    let mut hidden = COREWEBVIEW2_PDF_TOOLBAR_ITEMS_NONE;
    let mut after = COREWEBVIEW2_PDF_TOOLBAR_ITEMS_NONE;
    unsafe {
        pdf_settings.HiddenPdfToolbarItems(&mut hidden)?;
        ordinary_settings.HiddenPdfToolbarItems(&mut after)?;
    }
    let disabled = COREWEBVIEW2_PDF_TOOLBAR_ITEMS_PRINT
        | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_SAVE
        | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_SAVE_AS;
    let retained = COREWEBVIEW2_PDF_TOOLBAR_ITEMS_PAGE_SELECTOR
        | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_ZOOM_IN
        | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_ZOOM_OUT
        | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_SEARCH;
    if (hidden & disabled) != disabled
        || (hidden & retained) != COREWEBVIEW2_PDF_TOOLBAR_ITEMS_NONE
        || before != after
    {
        return Err(
            "Reader controls leaked into ordinary WebView or expected flags missing".into(),
        );
    }
    writeln!(log,"PASS: separate reader profile hides print/save while preserving page/zoom/search flags; ordinary viewer settings unchanged")?;

    let started = Instant::now();
    let mut next_capture = started;
    let mut capture_pending = false;
    let captured: Capture = Default::default();
    let mut stage = Stage::Render;
    let mut source = None;
    let mut blocked = 0;
    let mut result: Result<(), Box<dyn std::error::Error>> =
        Err("Native PDF reader fixture timed out".into());
    events.run_return(|_,_,flow|{
        *flow=ControlFlow::WaitUntil(Instant::now()+Duration::from_millis(50));
        if started.elapsed()>Duration::from_secs(50){
            let _=writeln!(log,"FAIL {stage:?}: timed out; status {:?}, counters {:?}, capture_pending {capture_pending}",reader.status(),reader.stats());
            *flow=ControlFlow::Exit;return;
        }
        let work=(||->Result<(),Box<dyn std::error::Error>>{
            match stage {
                Stage::Render=>{
                    if reader.status()==ReaderStatus::Failed{return Err("Native reader reported failed navigation/process".into());}
                    if reader.status()!=ReaderStatus::Navigated||callback.get()!=ReaderStatus::Navigated{return Ok(());}
                    if let Some(value)=captured.borrow_mut().take(){
                        capture_pending=false;
                        if let Ok(bytes)=value{
                            let green=green_pixels(&bytes)?;
                            if green>=10_000{
                                write_new(&screenshot,&bytes)?;
                                source=Some(reader.view().url()?);
                                blocked=reader.stats().blocked_navigation;
                                writeln!(log,"PASS: real WebView2 rendered selected PDF drawing; {green} green pixels, served {} exact resources",reader.stats().served)?;
                                unsafe{reader.view().webview().Navigate(&HSTRING::from(&loopback))?;}
                                stage=Stage::DeniedNetwork;
                                return Ok(());
                            }
                        }
                        next_capture=Instant::now()+Duration::from_millis(300);
                    }
                    if !capture_pending&&Instant::now()>=next_capture{
                        capture(&reader,captured.clone())?;capture_pending=true;
                    }
                }
                Stage::DeniedNetwork if reader.stats().blocked_navigation>blocked=>{
                    if Some(reader.view().url()?)!=source{return Err("Rejected loopback navigation changed PDF view".into());}
                    writeln!(log,"PASS: unrelated loopback navigation denied")?;
                    blocked=reader.stats().blocked_navigation;
                    unsafe{reader.view().webview().Navigate(&HSTRING::from(&unrelated_url))?;}
                    stage=Stage::DeniedFile;
                }
                Stage::DeniedFile if reader.stats().blocked_navigation>blocked=>{
                    if Some(reader.view().url()?)!=source||reader.status()!=ReaderStatus::Navigated{return Err("Rejected local fixture navigation changed selected PDF".into());}
                    reader.set_visible(false)?;
                    writeln!(log,"PASS: unrelated local PDF URI denied; selected view retained")?;
                    stage=Stage::Complete;result=Ok(());*flow=ControlFlow::Exit;
                }
                _=>{}
            }
            Ok(())
        })();
        if let Err(error)=work{let _=writeln!(log,"FAIL {stage:?}: {error}");result=Err(error);*flow=ControlFlow::Exit;}
    });
    result
}
