//! Opt-in Lab only. Do not change the legacy collector copied into old releases.
//! Pin live process objects across a second COM inventory. Numeric PIDs alone
//! cannot establish identity across an asynchronous OpenProcess call.
use super::{performance_lab_policy as policy, webview_resources::Sample};
use std::{
    collections::{BTreeMap, HashSet},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    time::{Duration, Instant},
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment8;
use windows::{
    core::Interface,
    Win32::{
        Foundation::{FILETIME, HANDLE, WAIT_TIMEOUT},
        System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
            SystemInformation::GetSystemTimePreciseAsFileTime,
            Threading::{
                GetProcessTimes, OpenProcess, WaitForSingleObject,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            },
        },
    },
};
use wry::{WebView, WebViewExtWindows};

type Env = (Option<u32>, Option<ICoreWebView2Environment8>);

fn ticks(t: FILETIME) -> u64 {
    u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)
}
fn clock() -> u64 {
    ticks(unsafe { GetSystemTimePreciseAsFileTime() })
}
fn enumerate(envs: &[Env], host: u32) -> policy::Inventory {
    let mut inventory = policy::Inventory::default();
    for (browser, env) in envs {
        let found = env.as_ref().and_then(|env| unsafe {
            let list = env.GetProcessInfos().ok()?;
            let mut count = 0;
            list.Count(&mut count).ok()?;
            if count == 0 || count as usize > policy::LIMIT {
                return None;
            }
            (0..count)
                .map(|i| {
                    let mut id = 0;
                    list.GetValueAtIndex(i).ok()?.ProcessId(&mut id).ok()?;
                    u32::try_from(id).ok()
                })
                .collect()
        });
        inventory.observe(*browser, found, host);
    }
    inventory
}

struct Bound {
    // OwnedHandle is Send; the OS object cannot silently change between reads.
    handle: OwnedHandle,
    birth: u64,
}
impl Bound {
    fn is_live(h: &OwnedHandle) -> bool {
        // A process object is signalled when it terminates. WAIT_FAILED,
        // unexpected statuses and exited processes are all rejected.
        // A zero timeout must never block the owner UI thread.
        unsafe { WaitForSingleObject(HANDLE(h.as_raw_handle()), 0) == WAIT_TIMEOUT }
    }
    fn counters(h: &OwnedHandle) -> Option<(u64, u64)> {
        policy::live_read(
            || Self::is_live(h),
            || {
                // GetProcessTimes writes exit time, but its value is explicitly
                // undefined for a live process. Never infer liveness from it.
                let (mut created, mut _exit_time, mut kernel, mut user) = Default::default();
                unsafe {
                    GetProcessTimes(
                        HANDLE(h.as_raw_handle()),
                        &mut created,
                        &mut _exit_time,
                        &mut kernel,
                        &mut user,
                    )
                }
                .ok()?;
                Some((ticks(created), ticks(kernel).checked_add(ticks(user))?))
            },
        )
    }
    fn open(id: u32, cutoff: u64) -> Option<Self> {
        let raw = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                false,
                id,
            )
        }
        .ok()?;
        // OpenProcess succeeded. Transfer ownership exactly once.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw.0) };
        let (birth, _) = Self::counters(&handle)?;
        policy::birth_allowed(birth, cutoff).then_some(Self { handle, birth })
    }
    fn cpu(&self) -> Option<u64> {
        let (birth, cpu) = Self::counters(&self.handle)?;
        (birth == self.birth).then_some(cpu)
    }
    fn memory(&self) -> Option<(u64, u64)> {
        policy::live_read(
            || Self::is_live(&self.handle),
            || {
                let mut value = PROCESS_MEMORY_COUNTERS_EX {
                    cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
                    ..Default::default()
                };
                unsafe {
                    GetProcessMemoryInfo(
                        HANDLE(self.handle.as_raw_handle()),
                        std::ptr::from_mut(&mut value).cast(),
                        value.cb,
                    )
                }
                .ok()?;
                Some((value.PrivateUsage as u64, value.WorkingSetSize as u64))
            },
        )
    }
}
pub(super) struct Capture {
    handles: Vec<Bound>,
    expected: usize,
    partial: bool,
}
pub(super) fn capture<'a>(views: impl IntoIterator<Item = &'a WebView>) -> Option<Capture> {
    let host = std::process::id();
    let mut seen = HashSet::new();
    let mut envs = Vec::new();
    for view in views {
        let env = view.environment();
        if !seen.insert(env.as_raw()) {
            continue;
        }
        let mut id = 0;
        let owner = unsafe { view.webview().BrowserProcessId(&mut id) }
            .ok()
            .map(|()| id);
        envs.push((owner, env.cast::<ICoreWebView2Environment8>().ok()));
    }
    // Do not sleep on the owner thread. Bound enumeration and handle acquisition
    // run only after an explicit trusted-tab request; the CPU interval is off-thread.
    let steady = Instant::now();
    let cutoff = clock();
    let first = enumerate(&envs, host);
    if first.ids.len() >= policy::LIMIT {
        return None;
    }
    let mut handles = BTreeMap::new();
    for id in first.ids.iter().copied().chain(std::iter::once(host)) {
        if let Some(h) = Bound::open(id, cutoff) {
            handles.insert(id, h);
        }
    }
    let second = enumerate(&envs, host);
    if !policy::clock_consistent(cutoff, clock(), steady.elapsed()) {
        return None;
    }
    let cohort = policy::reconcile(first, second, host)?;
    let handles = handles
        .into_iter()
        .filter_map(|(id, h)| (cohort.stable.contains(&id) && h.cpu().is_some()).then_some(h))
        .collect();
    Some(Capture {
        handles,
        expected: cohort.expected.len(),
        partial: cohort.partial,
    })
}

impl Capture {
    pub(super) fn sample(self) -> Sample {
        let mut s = Sample {
            process_count: Some(self.expected),
            partial_inventory: self.partial,
            ..Default::default()
        };
        let mut before = Vec::with_capacity(self.handles.len());
        let start = Instant::now();
        for h in &self.handles {
            let cpu = h.cpu();
            before.push(cpu);
            if let Some((private, working)) = cpu.and_then(|_| h.memory()) {
                s.private_bytes = Some(s.private_bytes.unwrap_or(0).saturating_add(private));
                s.working_set_bytes =
                    Some(s.working_set_bytes.unwrap_or(0).saturating_add(working));
                s.memory_coverage += 1;
            }
        }
        if before.iter().all(Option::is_none) {
            return s;
        }
        std::thread::sleep(Duration::from_millis(450));
        let mut sum = 0u64;
        for (h, first) in self.handles.iter().zip(before) {
            if let Some(delta) = first.and_then(|a| h.cpu()?.checked_sub(a)) {
                sum = sum.saturating_add(delta);
                s.cpu_coverage += 1;
            }
        }
        if s.cpu_coverage > 0 {
            // Without processor count a normalized percentage is unknown, not zero.
            if let Ok(n) = std::thread::available_parallelism() {
                s.cpu_percent = Some(
                    (sum as f64 / (start.elapsed().as_secs_f64() * 100_000.0 * n.get() as f64))
                        .min(100.0),
                );
            } else {
                s.cpu_coverage = 0;
            }
        }
        s
    }
}
