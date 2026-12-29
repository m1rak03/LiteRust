//! Owned synthetic Home renderer allocation instrumentation.
//! Only explicit example invocation; no WebViews, profile IO or network.
use literust_browser::{
    local_profiles::Profile,
    newtab::render_with_profile_localized,
    storage::{Bookmark, BrowserData, Language, ProfileData},
};
use serde_json::json;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    fs,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
};

struct Meter;
static ACTIVE: AtomicBool = AtomicBool::new(false);
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicUsize = AtomicUsize::new(0);
static REALLOCS: AtomicUsize = AtomicUsize::new(0);
static REALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);
// SAFETY: all allocations are delegated to System with identical layouts.
// Recording uses only atomics, with no recursion or allocation.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if ACTIVE.load(Relaxed) {
            ALLOCS.fetch_add(1, Relaxed);
            BYTES.fetch_add(layout.size(), Relaxed);
        }
        // SAFETY: caller provides the allocation layout for System.
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if ACTIVE.load(Relaxed) {
            ALLOCS.fetch_add(1, Relaxed);
            BYTES.fetch_add(layout.size(), Relaxed);
        }
        // SAFETY: caller provides the allocation layout for System.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, old: Layout, size: usize) -> *mut u8 {
        if ACTIVE.load(Relaxed) {
            REALLOCS.fetch_add(1, Relaxed);
            REALLOC_BYTES.fetch_add(size, Relaxed);
        }
        // SAFETY: the pointer and old layout come from the corresponding System allocation.
        unsafe { System.realloc(ptr, old, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the matching allocator and layout are unchanged.
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Meter = Meter;

fn measure(
    data: &BrowserData,
    private: bool,
    profile: &Profile,
    language: Language,
) -> (String, [usize; 4]) {
    assert!(!ACTIVE.load(Relaxed));
    for metric in [&ALLOCS, &BYTES, &REALLOCS, &REALLOC_BYTES] {
        metric.store(0, Relaxed);
    }
    ACTIVE.store(true, Relaxed);
    let html = std::hint::black_box(render_with_profile_localized(
        data,
        private,
        Some(profile),
        language,
    ));
    ACTIVE.store(false, Relaxed);
    (
        html,
        [
            ALLOCS.load(Relaxed),
            BYTES.load(Relaxed),
            REALLOCS.load(Relaxed),
            REALLOC_BYTES.load(Relaxed),
        ],
    )
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let root = std::path::PathBuf::from(args.next().expect("new empty output directory"));
    assert!(
        args.next().is_none(),
        "only an owned output directory is accepted"
    );
    // Fail if the output exists; never overwrite or open a browser profile.
    fs::create_dir(&root).expect("create unique fixture output");
    let profiles = Profile {
        id: "owned-test".into(),
        name: "Фикстура & Fixture".into(),
        avatar: String::new(),
    };
    let template_bytes = include_str!("../ui/start.html")
        .replace("/* HOME_SCRIPT */", include_str!("../ui/home-editor.js"))
        .len();
    for (lang, language) in [("ru", Language::Ru), ("en", Language::En)] {
        for private in [false, true] {
            for count in [0usize, 7, 150] {
                let data = BrowserData {
                    profile: std::rc::Rc::new(ProfileData {
                        bookmarks: (0..count)
                            .map(|i| Bookmark {
                                url: format!("https://owned-{i}.invalid/"),
                                title: format!("Запись {i} & <test>"),
                                added_at: 1_700_000_000 + i as u64,
                                folder: None,
                            })
                            .collect(),
                        ..Default::default()
                    }),
                    ..Default::default()
                };
                // Prime dictionary and any selected lazy initialization outside the measured allocation interval.
                let warm = render_with_profile_localized(&data, private, Some(&profiles), language);
                let key = format!("{lang}-{private}-{count}");
                for trial in 1..=4 {
                    let (html, m) = measure(&data, private, &profiles, language);
                    assert_eq!(html, warm, "render must be byte stable within one process");
                    if trial == 1 {
                        fs::write(root.join(format!("{key}.html")), html.as_bytes())
                            .expect("synthetic snapshot");
                    }
                    println!(
                        "{}",
                        json!({"key":key,"trial":trial,"language":lang,"private":private,"bookmarks":count,"html_bytes":html.len(),
                        "template_bytes":template_bytes,"allocs":m[0],"requested_bytes":m[1],"reallocs":m[2],"realloc_requested_bytes":m[3]})
                    );
                }
            }
        }
    }
}
