//! Exact owned product-path fixture. The external hosted driver performs the
//! actual Win32 pointer batches and compositor probes; this driver clicks the
//! browser's real toolbar, checks the exact model, and inspects only its own
//! synthetic sealed sidecar. No raw web input, no alternate host entry.
use super::*;
use literust_browser::{
    pencil_adapter_state::{Action, Mode},
    pencil_drawing::{Point, Viewport},
    pencil_host::NativeSnapshot,
};
use tao::platform::windows::WindowExtWindows;
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GetForegroundWindow, GetParent, IsWindow, IsWindowVisible},
};

pub(super) fn hosted() -> bool {
    env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
        && env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted")
        && env::var("RUNNER_OS").as_deref() == Ok("Windows")
        && matches!(
            env::var("LITERUST_PENCIL_TEST_ACTION").as_deref(),
            Ok("save" | "dismiss" | "revoke")
        )
}
fn save() -> bool {
    env::var("LITERUST_PENCIL_TEST_ACTION").as_deref() == Ok("save")
}
fn revoke() -> bool {
    env::var("LITERUST_PENCIL_TEST_ACTION").as_deref() == Ok("revoke")
}
#[derive(Clone, Copy)]
pub(super) enum Step {
    Baseline,
    Draw,
    Undo,
    Review,
    Finished,
    Revoked,
}
pub(super) fn plan() -> Vec<super::Step> {
    use super::Surface::Toolbar as T;
    let mut p = vec![
        (
            "owned product toolbar and empty profile",
            Op::Host(Check::Begin),
        ),
        (
            "sample exact synthetic baseline",
            Op::Pencil(Step::Baseline),
        ),
        (
            "open real pencil toolbar",
            Op::Click(T, "#pencil-toggle", 1),
        ),
        (
            "begin via real pencil toolbar",
            Op::Click(T, "#pencil-begin", 1),
        ),
        (
            "two actual native pointer paths and compositor",
            Op::Pencil(Step::Draw),
        ),
        (
            "undo on actual browser toolbar",
            Op::Click(T, "#pencil-undo", 1),
        ),
        ("second path erased only", Op::Pencil(Step::Undo)),
    ];
    if revoke() {
        p.extend([
            ("real reload during drawing", Op::Click(T, "#reload", 1)),
            (
                "revoke on same-address navigation",
                Op::Pencil(Step::Revoked),
            ),
        ]);
        return p;
    }
    p.extend([
        (
            "Done via actual toolbar and destroy child",
            Op::Click(T, "#pencil-done", 1),
        ),
        (
            "review: underlying trusted pointer and keys; no sidecar",
            Op::Pencil(Step::Review),
        ),
    ]);
    if save() {
        p.push(("explicit Save via toolbar", Op::Click(T, "#pencil-save", 1)));
    } else {
        p.extend([
            (
                "dismiss unsaved drawing",
                Op::Click(T, "#pencil-dismiss", 1),
            ),
            (
                "confirm explicit discard",
                Op::Click(T, "#pencil-confirm-discard", 1),
            ),
        ]);
    }
    p.push(("exact saved or discarded state", Op::Pencil(Step::Finished)));
    p
}
/// Fixed synthetic stage only. Never print the selector, path or native error.
pub(super) fn failure_phase(op: &Op) -> &'static str {
    match op {
        Op::Host(Check::Begin) => "startup",
        Op::Pencil(Step::Baseline) => "baseline",
        Op::Click(super::Surface::Toolbar, "#pencil-toggle", 1) => "toggle",
        Op::Click(super::Surface::Toolbar, "#pencil-begin", 1) => "begin-toolbar",
        Op::Pencil(Step::Draw) => "draw",
        Op::Click(super::Surface::Toolbar, "#pencil-undo", 1) => "undo-toolbar",
        Op::Pencil(Step::Undo) => "undo",
        Op::Click(super::Surface::Toolbar, "#pencil-done", 1) => "done-toolbar",
        Op::Pencil(Step::Review) => "review",
        Op::Click(super::Surface::Toolbar, "#pencil-save", 1) => "save-toolbar",
        Op::Click(super::Surface::Toolbar, "#pencil-dismiss", 1) => "dismiss-toolbar",
        Op::Click(super::Surface::Toolbar, "#pencil-confirm-discard", 1) => "discard-toolbar",
        Op::Click(super::Surface::Toolbar, "#reload", 1) => "reload-toolbar",
        Op::Pencil(Step::Revoked) => "revoked",
        Op::Pencil(Step::Finished) => "finished",
        _ => "unknown-phase",
    }
}
#[derive(Default)]
pub(super) struct State {
    owner: Option<NativeSnapshot>,
    child: Option<HWND>,
    announced: u8,
    seen: Vec<Action>,
    reloads: usize,
    last_wait: Option<&'static str>,
    draw_wait: Option<(&'static str, &'static str)>,
}
fn received(path: &Path, name: &str) -> Result<bool> {
    let root = path
        .parent()
        .and_then(Path::parent)
        .ok_or("fixture root missing")?;
    let p = root.join(name);
    match fs::symlink_metadata(&p) {
        Ok(m) if m.is_file() && m.len() == 3 => Ok(fs::read(&p)? == b"ok\n"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err("invalid synthetic driver receipt".into()),
    }
}
fn sidecar(path: &Path) -> Result<PathBuf> {
    Ok(path
        .parent()
        .ok_or("no profile root")?
        .join("pencil-drawings.json"))
}
fn blank(path: &Path) -> Result<()> {
    if sidecar(path)?.exists() {
        return Err("drawing sidecar appeared before explicit Save".into());
    }
    Ok(())
}
fn parents(b: &Browser, n: &NativeSnapshot) -> Result<(HWND, HWND, HWND)> {
    let root = HWND(b.window.hwnd() as _);
    let page = HWND(n.parent as _);
    let mut toolbar = HWND::default();
    unsafe {
        b.toolbar.controller().ParentWindow(&mut toolbar)?;
        if GetForegroundWindow() != root
            || GetParent(page).ok() != Some(root)
            || GetParent(toolbar).ok() != Some(root)
            || page == toolbar
            || !IsWindowVisible(page).as_bool()
            || !IsWindowVisible(toolbar).as_bool()
        {
            return Err("native pencil owner changed".into());
        }
    }
    Ok((root, page, toolbar))
}
impl State {
    pub(super) fn wait(&mut self, log: &mut fs::File, reason: &'static str) -> Result<bool> {
        if !include_str!("../../tools/pencil-readiness-categories.txt")
            .lines()
            .any(|category| category == reason)
        {
            return Err("Unknown categorical pencil readiness reason".into());
        }
        if self.last_wait != Some(reason) {
            self.last_wait = Some(reason);
            writeln!(log, "pencil-wait: {reason}")?;
            log.flush()?;
        }
        Ok(false)
    }
    pub(super) fn observe(&mut self, e: &AppEvent) {
        match e {
            AppEvent::PencilCommand(c) => self.seen.push(c.command),
            AppEvent::Ui(UiCommand::Reload) => self.reloads += 1,
            _ => {}
        }
    }
    pub(super) fn advance(
        &mut self,
        step: Step,
        w: &[Browser],
        url: &str,
        path: &Path,
        log: &mut fs::File,
        io: &mut Io,
    ) -> Result<bool> {
        let [b] = w else {
            return Err("fixture window count changed".into());
        };
        let n = match b.pencil_fixture_snapshot() {
            Ok(n) => n,
            Err(reason) => return self.wait(log, reason),
        };
        if n.source != url {
            return Err("fixture source changed".into());
        }
        if !matches!(step, Step::Revoked) && self.owner.as_ref().is_some_and(|old| old != &n) {
            return Err("fixture owner/viewport changed".into());
        }
        let (root, parent, toolbar) = parents(b, &n)?;
        let model = b.pencil_toolbar_model();
        match step {
            Step::Baseline => {
                if !model.is_some_and(|m| m.mode == Mode::Idle) {
                    return self.wait(log, b.pencil_fixture_model_wait(&n));
                }
                blank(path)?;
                if self.announced == 0 {
                    self.wait(log, "baseline-owner-verified")?;
                    self.owner = Some(n);
                    self.announced = 1;
                    writeln!(
                        log,
                        "PENCIL_BASELINE {} {} {}",
                        root.0 as usize, parent.0 as usize, toolbar.0 as usize
                    )?;
                    log.flush()?;
                }
                received(path, "pencil-baseline.receipt")
            }
            Step::Draw => {
                let Some(child) = b.pencil_fixture_surface() else {
                    let (stage, cause) = match self.seen.as_slice() {
                        [] => ("draw-begin-not-observed", "draw-awaiting"),
                        [Action::Begin] => b
                            .pencil_fixture_begin_trace()
                            .ok_or("Missing owned pencil fixture trace")?,
                        _ => return Err("Unexpected trusted command before native Draw".into()),
                    };
                    if self.draw_wait != Some((stage, cause)) {
                        self.draw_wait = Some((stage, cause));
                        writeln!(log, "pencil-draw-wait: {stage} {cause}")?;
                        log.flush()?;
                    }
                    return Ok(false);
                };
                if !model.is_some_and(|m| m.mode == Mode::Drawing) {
                    return self.wait(log, "draw-model-pending");
                }
                if self.announced == 1 {
                    self.child = Some(child);
                    self.announced = 2;
                    writeln!(log, "PENCIL_DRAW {}", child.0 as usize)?;
                    log.flush()?;
                }
                if self.child != Some(child) {
                    return Err("native child replaced during Draw".into());
                }
                let count = b
                    .pencil_fixture_count()
                    .ok_or("missing native path count")?;
                if count > 2 {
                    return Err("unexpected stroke count".into());
                }
                blank(path)?;
                Ok(count == 2 && received(path, "pencil-draw.receipt")?)
            }
            Step::Undo => {
                if b.pencil_fixture_count() != Some(1) {
                    return self.wait(log, "undo-count-pending");
                }
                if b.pencil_fixture_surface() != self.child {
                    return Err("Undo replaced native child".into());
                }
                if self.announced == 2 {
                    self.announced = 3;
                    writeln!(log, "PENCIL_UNDO")?;
                    log.flush()?;
                }
                blank(path)?;
                received(path, "pencil-undo.receipt")
            }
            Step::Review => {
                if !model.is_some_and(|m| m.mode == Mode::Review && m.can_save) {
                    return self.wait(log, "review-model-pending");
                }
                let child = self.child.ok_or("missing previously observed HWND")?;
                if b.pencil_fixture_surface().is_some()
                    || unsafe { IsWindow(Some(child)).as_bool() }
                {
                    return Err("Done did not destroy child before Review".into());
                }
                blank(path)?;
                let p = b.pages.get(&b.active_id()).ok_or("missing fixture page")?;
                if self.announced < 5 {
                    // A fresh trusted click is required BEFORE any page key.
                    // The exact owner and destroyed child are checked above on
                    // every evaluation tick; no input originates in this read.
                    let script="(()=>{const b=document.querySelector('#target');if(!b||b.dataset.digits!==undefined)return 'invalid';if(b.dataset.click===undefined)return 'empty';return b.dataset.click==='yes'?'clicked':'invalid'})()";
                    let Some(witness) = io.evaluate(&p.view, script)? else {
                        return Ok(false);
                    };
                    match (self.announced, witness.as_str()) {
                        (3, Some("empty")) => {
                            self.announced = 4;
                            writeln!(log, "PENCIL_REVIEW")?;
                        }
                        (4, Some("empty")) => return Ok(false),
                        (4, Some("clicked")) => {
                            self.announced = 5;
                            writeln!(log, "PENCIL_CLICK")?;
                        }
                        _ => return Err("unexpected review click witness".into()),
                    }
                    log.flush()?;
                    return Ok(false);
                }
                if !received(path, "pencil-review.receipt")? {
                    return self.wait(log, "review-driver-receipt-pending");
                }
                // Read only an exact, trusted-input witness in the synthetic HTML.
                let script="document.querySelector('#target')?.dataset.click==='yes' && document.querySelector('#target')?.dataset.digits==='8264'";
                match io.evaluate(&p.view, script)? {
                    Some(Value::Bool(true)) => Ok(true),
                    None => self.wait(log, "review-page-witness-pending"),
                    Some(_) => self.wait(log, "review-page-witness-not-ready"),
                }
            }
            Step::Revoked => {
                let old = self.owner.as_ref().ok_or("missing original owner")?;
                if n.window != old.window
                    || n.workspace != old.workspace
                    || n.tab != old.tab
                    || n.source != old.source
                {
                    return Err("reload changed intended owner".into());
                }
                if n.navigation == old.navigation {
                    return Ok(false);
                }
                if self.reloads != 1
                    || self.seen != [Action::Begin, Action::Undo]
                    || model.is_some()
                {
                    return Err("reload did not retire exact pencil lease".into());
                }
                let child = self.child.ok_or("missing original child")?;
                if b.pencil_fixture_surface().is_some()
                    || unsafe { IsWindow(Some(child)).as_bool() }
                {
                    return Err("drawing survived same-address reload".into());
                }
                let acks = b
                    .pencil_fixture_acks()
                    .ok_or("missing reload ack witness")?;
                if acks.len() != 2
                    || acks
                        .iter()
                        .any(|(_, ok, mode)| !*ok || *mode != Mode::Drawing)
                {
                    return Err("unexpected reload pencil acknowledgments".into());
                }
                blank(path)?;
                writeln!(log, "PENCIL_REVOKED")?;
                log.flush()?;
                Ok(true)
            }
            Step::Finished => {
                let expected = if save() {
                    Action::Save
                } else {
                    Action::Dismiss
                };
                let sequence = [Action::Begin, Action::Undo, Action::Done, expected];
                if self.seen.len() > sequence.len() || sequence[..self.seen.len()] != self.seen {
                    return Err("unexpected trusted pencil command order".into());
                }
                if self.seen != sequence {
                    return self.wait(log, "finished-command-pending");
                }
                if b.pencil_fixture_surface().is_some() {
                    return Err("native child recreated after review".into());
                }
                let ack = b.pencil_fixture_acks();
                match super::pencil_failure::finished_witness(
                    model.is_some(),
                    ack.as_deref(),
                    [Mode::Drawing, Mode::Drawing, Mode::Review, Mode::Idle],
                ) {
                    Ok(Some(reason)) => return self.wait(log, reason),
                    Ok(None) => {}
                    Err(error) => {
                        // No extra native probe. Never weaken the rejection if
                        // writing the already-bounded diagnostic trace fails.
                        if let Some((stage, cause)) = b.pencil_fixture_begin_trace() {
                            let _ = writeln!(log, "pencil-draw-wait: {stage} {cause}");
                            let _ = log.flush();
                        }
                        return Err(super::pencil_failure::final_refusal_detail(
                            error,
                            b.pencil_fixture_final_refusal(),
                        )
                        .into());
                    }
                }
                if save() {
                    let f = sidecar(path)?;
                    let meta = fs::symlink_metadata(&f)?;
                    if !meta.is_file() || meta.len() > 320 * 1024 {
                        return Err("invalid protected fixture sidecar size".into());
                    }
                    let sealed = fs::read(f)?;
                    if !sealed.starts_with(b"LiteRustDPAPI1\0") {
                        return Err("fixture sidecar not protected".into());
                    }
                    let wire: Value = serde_json::from_slice(&protected_data::open(&sealed)?)?;
                    let drawings = wire["drawings"].as_array().ok_or("missing drawings")?;
                    if wire["version"] != 1 || wire["revision"] != 1 || drawings.len() != 1 {
                        return Err("unexpected stored pencil identity".into());
                    }
                    let d = &drawings[0];
                    let expected = Viewport {
                        left: n.left,
                        top: n.top,
                        width: n.width,
                        height: n.height,
                        dpi: n.dpi,
                        zoom_bp: n.zoom_bp,
                        scroll_x: 0,
                        scroll_y: 0,
                    };
                    let actual: Viewport = serde_json::from_value(d["viewport"].clone())?;
                    let strokes = d["strokes"].as_array().ok_or("missing paths")?;
                    if d["source"] != url
                        || d["workspace"] != 0
                        || actual != expected
                        || strokes.len() != 1
                    {
                        return Err("stored source, geometry or undo mismatch".into());
                    }
                    let points: Vec<Point> = serde_json::from_value(strokes[0]["points"].clone())?;
                    if points.len() < 3 {
                        return Err("stored native path lost its corner".into());
                    }
                    let (x, y) = expected.pixel(points[0]).ok_or("invalid saved point")?;
                    let px = |v: i32| (v * i32::from(n.dpi) + 48) / 96;
                    if (x - px(68)).abs() > 1 || (y - px(124)).abs() > 1 {
                        return Err("stored path does not match first native stroke".into());
                    }
                } else {
                    blank(path)?;
                }
                Ok(true)
            }
        }
    }
}
