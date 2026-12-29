//! Explicit hosted test-only owner driver. Never constructs a WebView, samples
//! directly, clicks global input, or navigates a fixture site.
use super::lab_many_contract::{
    self as contract, Events, Metrics, PageStamp, TicketKey, HOMES, LIVE,
};
use super::*;
use literust_browser::{
    storage::PERFORMANCE_LAB,
    tab_resources::{BackgroundPolicy, Mode},
};
use windows::core::Interface;
const HOME_READY: &str = "document.readyState==='complete' && location.href==='about:blank' && document.querySelector('#clock')!==null";

pub(super) fn hosted() -> bool {
    env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
        && env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted")
        && env::var("RUNNER_OS").as_deref() == Ok("Windows")
        && env::var("RUNNER_ARCH").as_deref() == Ok("X64")
        && env::var("GITHUB_REPOSITORY").as_deref() == Ok("m1rak03/LiteRust")
        && env::var("GITHUB_REF").as_deref() == Ok("refs/heads/dot/0.23-performance-preview")
}

#[derive(Clone, Copy)]
pub(super) enum Stage {
    Named,
    Switch,
    Ordinary,
    Cohort,
    Lab,
    Idle,
    Click,
    Read,
    Quiet,
}
pub(super) fn plan() -> Vec<Step> {
    use Stage::*;
    [
        ("owned hosted named Home ready", Named),
        ("ordinary workspace selected through owner queue", Switch),
        ("23 distinct ordinary Home controllers ready", Ordinary),
        (
            "24 global live page controllers and shared COM representatives",
            Cohort,
        ),
        ("existing Lab service selected through owner queue", Lab),
        ("exact Lab owner and no unsolicited sample", Idle),
        ("one manual hit-tested toolbar measurement", Click),
        (
            "one matching real sample and exact current workspace counts",
            Read,
        ),
        (
            "bounded display receipt and unchanged cohort with no additional requests",
            Quiet,
        ),
    ]
    .into_iter()
    .map(|(label, stage)| (label, Op::LabMany(stage)))
    .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Switch,
    Select(usize, u64),
}

#[derive(Default)]
pub(super) struct State {
    focus_requested: bool,
    named: Option<PageStamp>,
    home_pending: Option<PageStamp>,
    ids: Vec<u64>,
    ordinary: Vec<PageStamp>,
    service: Option<u64>,
    queued: Option<(Action, bool)>,
    events: Events,
    request: Option<super::super::performance_lab::Ticket>,
    sample: Option<Metrics>,
    error: Option<&'static str>,
    display: Option<Value>,
    click_at: Option<Instant>,
    quiet_since: Option<Instant>,
}

fn ticket(
    t: &super::super::performance_lab::Ticket,
) -> std::result::Result<TicketKey, &'static str> {
    serde_json::to_value(t)
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .ok_or("Invalid Lab ticket shape")
}

fn page_stamp(b: &Browser, id: u64) -> Option<PageStamp> {
    let p = b.pages.get(&id)?;
    if p.loading
        || !p.allow_internal_navigation.get()
        || p.pending_html_navigation.get()
        || b.data.tab_in_workspace(p.workspace, id)?.url != NEW_TAB
    {
        return None;
    }
    Some(PageStamp {
        window: b.print_window_instance,
        tab: id,
        generation: p.generation,
        navigation: p.navigation_serial.get(),
        workspace: p.workspace,
    })
}
fn home_ready(
    b: &Browser,
    id: u64,
    io: &mut Io,
    pending: &mut Option<PageStamp>,
) -> Result<Option<PageStamp>> {
    if b.active_id() != id || b.current_url() != NEW_TAB {
        return Err("Unexpected active Home owner".into());
    }
    let Some(stamp) = page_stamp(b, id) else {
        if pending.is_some() || io.owner.is_some() {
            return Err("Home callback owner became unavailable".into());
        }
        return Ok(None);
    };
    if stamp.workspace != b.workspace_id() {
        return Err("Home workspace mismatch".into());
    }
    if pending.replace(stamp).is_some_and(|old| old != stamp) {
        return Err("Stale Home readiness callback ownership".into());
    }
    io.bind((stamp.window, stamp.tab, stamp.generation, stamp.navigation))?;
    let reply = io.evaluate(&b.pages[&id].view, HOME_READY)?;
    let current = page_stamp(b, id).ok_or("Home callback owner missing")?;
    if !contract::callback_matches(stamp, current, true)
        || b.active_id() != id
        || b.workspace_id() != stamp.workspace
    {
        return Err("Stale Home readiness callback".into());
    }
    if reply == Some(Value::Bool(true)) {
        *pending = None;
        Ok(Some(stamp))
    } else {
        Ok(None)
    }
}

impl State {
    fn acknowledge(&mut self, a: Action) -> std::result::Result<(), &'static str> {
        match self.queued.as_mut() {
            Some((expected, ack)) if *expected == a && !*ack => {
                *ack = true;
                Ok(())
            }
            _ => Err("Unexpected or duplicate owner selection event"),
        }
    }
    pub(super) fn observe(&mut self, e: &AppEvent) {
        if self.error.is_some() {
            return;
        }
        use AppEvent::Ui;
        let result = match e {
            Ui(UiCommand::WorkspaceSwitch { id: 0 }) => self.acknowledge(Action::Switch),
            Ui(UiCommand::WorkspaceSwitch { .. }) => Err("Unexpected workspace switch"),
            Ui(UiCommand::SelectTab {
                index,
                tab_id: Some(id),
            }) => self.acknowledge(Action::Select(*index, *id)),
            Ui(UiCommand::SelectTab { .. }) => Err("Unscoped owner selection"),
            Ui(UiCommand::ShowPerformanceLab) => Err("Unexpected creation of Lab service"),
            Ui(UiCommand::PerformanceLabSample(t)) => ticket(t).and_then(|key| {
                self.events.request(key)?;
                self.request = Some(*t);
                Ok(())
            }),
            AppEvent::PerformanceLabMeasured(t, s) => {
                if self.request != Some(*t) {
                    Err("Wrong typed Lab completion")
                } else {
                    ticket(t).and_then(|key| {
                        self.events.result(key)?;
                        self.sample = Some(Metrics {
                            processes: s.process_count,
                            memory_coverage: s.memory_coverage,
                            cpu_coverage: s.cpu_coverage,
                            partial: s.partial_inventory,
                            private_bytes: s.private_bytes,
                            working_bytes: s.working_set_bytes,
                            cpu: s.cpu_percent,
                        });
                        Ok(())
                    })
                }
            }
            _ => Ok(()),
        };
        if let Err(e) = result {
            self.error = Some(e);
        }
    }

    fn queue(&mut self, b: &Browser, a: Action) -> Result<bool> {
        match self.queued {
            None => {
                self.queued = Some((a, false));
                let command = match a {
                    Action::Switch => UiCommand::WorkspaceSwitch { id: 0 },
                    Action::Select(index, id) => UiCommand::SelectTab {
                        index,
                        tab_id: Some(id),
                    },
                };
                if !b.proxy.send_event(AppEvent::Ui(command)) {
                    return Err("Owner queue unavailable".into());
                }
                Ok(false)
            }
            Some((expected, ack)) if expected == a => Ok(ack),
            _ => Err("Overlapping owner selection".into()),
        }
    }
    fn verify_ordinary_model(&self, b: &Browser) -> Result<()> {
        let service = self.service.ok_or("Missing fixture service")?;
        if b.workspace_id() != 0
            || b.data.tabs.len() != LIVE
            || b.data.tabs[HOMES].id != service
            || b.data.tabs[HOMES].url != PERFORMANCE_LAB
            || b.data.tabs[..HOMES]
                .iter()
                .map(|t| t.id)
                .ne(self.ids.iter().copied())
            || b.data.tabs[..HOMES].iter().any(|t| t.url != NEW_TAB)
            || b.data.split.is_some()
        {
            return Err("Ordinary logical model changed".into());
        }
        let p = self.named.ok_or("Missing named owner")?;
        let parked = b
            .data
            .workspaces
            .get(p.workspace)
            .and_then(|s| s.session.as_ref())
            .ok_or("Missing parked workspace model")?;
        if parked.tabs.len() != 1
            || parked.tabs[0].id != p.tab
            || parked.tabs[0].url != NEW_TAB
            || parked.active != 0
            || b.data.workspace.ordinary.is_some()
            || page_stamp(b, p.tab) != Some(p)
        {
            return Err("Parked Home identity or model changed".into());
        }
        Ok(())
    }
    fn verify_cohort(&self, b: &Browser) -> Result<()> {
        self.verify_ordinary_model(b)?;
        if b.pages.len() != LIVE {
            return Err(
                format!("Expected 24 actual live pages; observed {}", b.pages.len()).into(),
            );
        }
        let actual = b
            .pages
            .keys()
            .map(|id| page_stamp(b, *id))
            .collect::<Option<Vec<_>>>()
            .ok_or("Unexpected non-ready or non-Home live page")?;
        if !contract::cohort(
            self.named.ok_or("Missing named owner")?,
            &self.ordinary,
            self.service.ok_or("Missing service owner")?,
            &actual,
        ) {
            return Err("Exact 23 current plus 1 parked cohort changed".into());
        }
        Ok(())
    }
    fn lab_owner(&self, b: &Browser) -> Result<bool> {
        self.verify_cohort(b)?;
        if Some(b.active_id()) != self.service
            || b.current_url() != PERFORMANCE_LAB
            || b.pages.contains_key(&b.active_id())
        {
            return Err("Wrong Lab owner or service page controller".into());
        }
        Ok(b.appearance_open
            && b.panel.as_deref() == Some("performance-lab")
            && b.smart_close_foreground()
            && fixture_enabled(&b.toolbar)?)
    }
    fn bind_lab(&self, b: &Browser, io: &mut Io) -> Result<()> {
        io.bind((
            b.print_window_instance,
            b.active_id(),
            u64::from(b.workspace_id()),
            0,
        ))
    }
    fn read_display(&self, b: &Browser, io: &mut Io) -> Result<Option<Value>> {
        self.bind_lab(b, io)?;
        let script = format!(
            "({})({})",
            include_str!("../../tools/lab-many-native-read.js"),
            b.active_id()
        );
        let Some(raw) = io.evaluate(&b.toolbar, &script)? else {
            return Ok(None);
        };
        if raw.is_null() {
            return Ok(None);
        }
        let display = lab_receipt::parse(&raw, env!("CARGO_PKG_VERSION"))
            .ok_or("Invalid exact many-Lab display values")?;
        let v = serde_json::to_value(display)?;
        if v["build_version"].as_str() != Some(env!("CARGO_PKG_VERSION"))
            || v["runtime_version"].as_str().is_none()
            || v["platform"] != "windows"
            || !v["frame_intervals"].is_null()
            || !v["timer_lateness"].is_null()
            || !self.sample.ok_or("Missing native measurement")?.agrees(&v)
        {
            return Err("Displayed rounded numbers differ from native completed sample".into());
        }
        Ok(Some(v))
    }
    pub(super) fn failure(&self, windows: &[Browser], e: &dyn std::error::Error) -> String {
        let message = e.to_string();
        let reason = if let Some(error) = self.error {
            error
        } else if message.starts_with("Expected 24 actual live pages") {
            "live count mismatch"
        } else if message.starts_with("Native sample incomplete:") {
            "partial or unavailable native sample"
        } else if message.starts_with("Timed out waiting") {
            "fixture stage deadline"
        } else {
            match message.as_str() {
                "Unexpected many-Lab fixture configuration" => {
                    "fixture configuration or local Home isolation mismatch"
                }
                "Wrong isolated named startup model" | "Wrong ordinary fixture on owner switch" => {
                    "startup model mismatch"
                }
                "Home callback owner became unavailable"
                | "Stale Home readiness callback ownership"
                | "Stale Home readiness callback"
                | "Controller or navigation changed during UI operation" => {
                    "stale Home/controller callback"
                }
                "Previously ready Home was changed or released"
                | "Parked Home identity or model changed"
                | "Exact 23 current plus 1 parked cohort changed" => {
                    "cohort ownership changed or released"
                }
                "Actual cached page environment differs"
                | "Actual representative selection changed" => "COM representative mismatch",
                "One-shot sample or display deadline expired"
                | "Quiet display deadline expired" => "sample/display deadline",
                "Displayed rounded numbers differ from native completed sample"
                | "Invalid exact many-Lab display values" => "display/native sample mismatch",
                "Lab lost exact foreground owner during manual click"
                | "Lab lost exact owner after click" => "lost Lab foreground owner",
                _ => "owned fixture check or native operation rejected",
            }
        };
        let live = windows.first().map(|b| b.pages.len()).unwrap_or(0);
        let mut report = format!(
            "{reason}; windows={}; actual_live={live}; ordinary_ready={}; parked_ready={}",
            windows.len(),
            self.ordinary.len(),
            self.named.is_some()
        );
        if let Some(s) = self.sample {
            report.push_str(&format!(
                "; process_count={:?}; memory_coverage={}; cpu_coverage={}; partial_inventory={}",
                s.processes, s.memory_coverage, s.cpu_coverage, s.partial
            ));
        }
        report
    }
    pub(super) fn advance(
        &mut self,
        stage: Stage,
        windows: &[Browser],
        io: &mut Io,
        log: &mut fs::File,
    ) -> Result<bool> {
        if let Some(e) = self.error {
            return Err(e.into());
        }
        let [b] = windows else {
            return Err("Expected one owned fixture window".into());
        };
        if b.private_mode
            || b.vpn_running
            || b.system_vpn_active
            || b.data.resource_mode != Some(Mode::Manual)
            || b.data.auto_discard
            || b.data.background_policy != BackgroundPolicy::Off
            || b.data.online_suggestions
            || b.data
                .active_home()
                .is_none_or(|h| !h.valid() || !h.tiles.is_empty())
            || !b.data.background.is_empty()
            || !b.data.custom_icons.is_empty()
            || !b.data.bookmarks.is_empty()
        {
            return Err("Unexpected many-Lab fixture configuration".into());
        }
        if !b.ready || b.initial_page_pending {
            return Ok(false);
        }
        if !matches!(stage, Stage::Named) && !b.smart_close_foreground() {
            return Err("Lost owned foreground before fixture action".into());
        }
        match stage {
            Stage::Named => {
                if !self.focus_requested {
                    self.focus_requested = true;
                    b.window.set_focus();
                }
                if !b.smart_close_foreground() {
                    return Ok(false);
                }
                if b.workspace_id() == 0
                    || b.data.tabs.len() != 1
                    || b.current_url() != NEW_TAB
                    || b.data.workspaces.items().len() != 1
                    || b.data.workspace.ordinary.as_ref().is_none_or(|s| {
                        s.tabs.len() != LIVE
                            || s.active != 0
                            || s.tabs[..HOMES].iter().any(|t| t.url != NEW_TAB)
                            || s.tabs[HOMES].url != PERFORMANCE_LAB
                    })
                    || b.data.split.is_some()
                    || !self.events.idle()
                {
                    return Err("Wrong isolated named startup model".into());
                }
                let Some(p) = home_ready(b, b.active_id(), io, &mut self.home_pending)? else {
                    return Ok(false);
                };
                if b.pages.len() != 1 {
                    return Err("Named fixture has unexpected live pages".into());
                }
                self.named = Some(p);
            }
            Stage::Switch => {
                if !self.queue(b, Action::Switch)? || b.workspace_id() != 0 {
                    return Ok(false);
                }
                if b.data.tabs.len() != LIVE
                    || b.data.active != 0
                    || b.data.tabs[..HOMES].iter().any(|t| t.url != NEW_TAB)
                    || b.data.tabs[HOMES].url != PERFORMANCE_LAB
                {
                    return Err("Wrong ordinary fixture on owner switch".into());
                }
                self.ids = b.data.tabs[..HOMES].iter().map(|t| t.id).collect();
                self.service = Some(b.data.tabs[HOMES].id);
                self.verify_ordinary_model(b)?;
                self.queued = None;
            }
            Stage::Ordinary => {
                self.verify_ordinary_model(b)?;
                for p in &self.ordinary {
                    if page_stamp(b, p.tab) != Some(*p) {
                        return Err("Previously ready Home was changed or released".into());
                    }
                }
                let index = self.ordinary.len();
                if index >= HOMES {
                    return Err("Unbounded Home sequence".into());
                }
                let id = self.ids[index];
                if index != 0 {
                    if !self.queue(b, Action::Select(index, id))? || b.active_id() != id {
                        return Ok(false);
                    }
                } else if b.active_id() != id {
                    return Err("Unexpected first ordinary Home".into());
                }
                let Some(p) = home_ready(b, id, io, &mut self.home_pending)? else {
                    return Ok(false);
                };
                self.ordinary.push(p);
                self.queued = None;
                *io = Io::default();
                if self.ordinary.len() != HOMES {
                    return Ok(false);
                }
            }
            Stage::Cohort => {
                self.verify_cohort(b)?;
                let first = b.pages.values().next().ok_or("Missing first live page")?;
                let cached = b
                    .page_environment
                    .as_ref()
                    .ok_or("Missing shared page environment")?;
                if b.pages
                    .values()
                    .any(|p| p.view.environment().as_raw() != cached.as_raw())
                {
                    return Err("Actual cached page environment differs".into());
                }
                let views: Vec<_> =
                    super::super::performance_lab::representatives::lab_representatives(
                        &b.toolbar,
                        &b.dock,
                        b.pages.values().map(|p| &p.view),
                        b.page_environment.is_some(),
                    )
                    .collect();
                if views.len() != 3
                    || !std::ptr::eq(views[0], &b.toolbar)
                    || !std::ptr::eq(views[1], &b.dock)
                    || !std::ptr::eq(views[2], &first.view)
                {
                    return Err("Actual representative selection changed".into());
                }
            }
            Stage::Lab => {
                self.verify_cohort(b)?;
                let service = self.service.ok_or("Missing Lab logical tab")?;
                if !self.queue(b, Action::Select(HOMES, service))? || b.active_id() != service {
                    return Ok(false);
                }
                if !self.lab_owner(b)? {
                    return Ok(false);
                }
                self.queued = None;
            }
            Stage::Idle => {
                if !self.lab_owner(b)? {
                    return Ok(false);
                }
                if !self.events.idle() {
                    return Err("Unsolicited sample before click".into());
                }
                self.bind_lab(b, io)?;
                let script=format!("(() => document.readyState==='complete' && document.hasFocus() && !document.hidden && state.current_workspace===0 && state.tabs.length===24 && state.tabs[state.active]?.id==={} && state.service_panel==='performance-lab' && panelName==='performance-lab' && document.querySelectorAll('#lab-history li').length===0 && ['private','working','cpu','process','loaded','unloaded','service','frame-result','loop-result'].every(k=>document.getElementById('lab-'+k).textContent==='—') && !document.getElementById('lab-refresh').disabled && document.getElementById('lab-stop').disabled)()",b.active_id());
                return Ok(io.evaluate(&b.toolbar, &script)? == Some(Value::Bool(true)));
            }
            Stage::Click => {
                if !self.lab_owner(b)? {
                    return Err("Lab lost exact foreground owner during manual click".into());
                }
                self.bind_lab(b, io)?;
                let done = io.input(
                    b,
                    &b.toolbar,
                    Surface::Toolbar,
                    "",
                    "#lab-refresh",
                    Input::Click(1),
                )?;
                // Identical normal CDP controller release-admission point as
                // the other owned input phases. No direct Lab IPC or sampler.
                if io.n == 1 && io.sent.is_some() && !self.events.armed() {
                    self.events.arm(b.active_id())?;
                    self.click_at = Some(Instant::now());
                }
                if !done {
                    return Ok(false);
                }
                if !self.events.armed() {
                    return Err("No manual click release grant".into());
                }
            }
            Stage::Read => {
                if self.click_at.ok_or("Missing click timestamp")?.elapsed()
                    > Duration::from_secs(8)
                {
                    return Err("One-shot sample or display deadline expired".into());
                }
                if !self.lab_owner(b)? {
                    return Err("Lab lost exact owner after click".into());
                }
                if !self.events.complete() {
                    return Ok(false);
                }
                let s = self.sample.ok_or("Missing native completed sample")?;
                if !s.complete() {
                    return Err(format!("Native sample incomplete: processes {:?}; memory coverage {}; CPU coverage {}; partial inventory {}",s.processes,s.memory_coverage,s.cpu_coverage,s.partial).into());
                }
                let Some(v) = self.read_display(b, io)? else {
                    return Ok(false);
                };
                self.display = Some(v);
                self.quiet_since = Some(Instant::now());
            }
            Stage::Quiet => {
                if self.quiet_since.ok_or("Missing quiet interval")?.elapsed()
                    > Duration::from_secs(4)
                {
                    return Err("Quiet display deadline expired".into());
                }
                if !self.lab_owner(b)? || !self.events.complete() {
                    return Err("Lost exact owner or one-shot result".into());
                }
                if self.quiet_since.ok_or("Missing quiet interval")?.elapsed()
                    < Duration::from_millis(1300)
                {
                    return Ok(false);
                }
                let Some(v) = self.read_display(b, io)? else {
                    return Ok(false);
                };
                if self.display.as_ref() != Some(&v) {
                    return Err("Display changed after one completed sample".into());
                }
                let report = json!({"schema":1,"scope":"owned-native-lab-many-display","global_live":LIVE,
                    "current_live":HOMES,"parked_live":1,"current_total":LIVE,"current_service":1,"current_unloaded":0,
                    "manual_requests":1,"matched_results":1,"display":v});
                let encoded = serde_json::to_string(&report)?;
                if encoded.len() > 2048 {
                    return Err("Oversized many-Lab receipt".into());
                }
                writeln!(log, "LAB_MANY_SAMPLE {encoded}")?;
            }
        }
        Ok(true)
    }
}
