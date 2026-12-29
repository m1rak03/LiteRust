#[path = "../src/performance_lab_representatives.rs"]
mod representatives;

use representatives::lab_representatives;
use std::{cell::Cell, collections::HashSet};

#[derive(Debug)]
struct View {
    env: u32,
    browser_pid: Option<u32>,
}

fn observed<'a>(
    views: impl Iterator<Item = &'a View>,
    calls: &Cell<usize>,
) -> Vec<(u32, Option<u32>)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for v in views {
        // Models the identical environment() clone/dedup boundary in the
        // actual native capture. No real COM/Win32 calls are performed.
        calls.set(calls.get() + 1);
        if seen.insert(v.env) {
            out.push((v.env, v.browser_pid));
        }
    }
    out
}

#[test]
fn representative_selection_keeps_exact_first_owners_even_with_distinct_dock() {
    for pages_len in 0..=24 {
        for dock_env in [1, 3] {
            for page_env in [1, 2, 3] {
                for toolbar_pid in [None, Some(100)] {
                    for dock_pid in [None, Some(999)] {
                        for first_page_pid in [None, Some(200)] {
                            let toolbar = View {
                                env: 1,
                                browser_pid: toolbar_pid,
                            };
                            let dock = View {
                                env: dock_env,
                                browser_pid: dock_pid,
                            };
                            let pages: Vec<_> = (0..pages_len)
                                .map(|i| View {
                                    env: page_env,
                                    browser_pid: if i == 0 { first_page_pid } else { Some(888) },
                                })
                                .collect();
                            let old_calls = Cell::new(0);
                            let new_calls = Cell::new(0);
                            let old = observed(
                                [&toolbar, &dock].into_iter().chain(pages.iter()),
                                &old_calls,
                            );
                            let new = observed(
                                lab_representatives(&toolbar, &dock, pages.iter(), true),
                                &new_calls,
                            );
                            // Includes zero live pages, separate dock, shared
                            // UI/page environment, and first owner lookup failure.
                            // No fallback to a different BrowserProcessId.
                            assert_eq!(new, old);
                            assert_eq!(old_calls.get(), 2 + pages_len);
                            assert_eq!(new_calls.get(), 2 + usize::from(pages_len != 0));
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn unknown_page_environment_uses_the_complete_original_walk() {
    for n in 0..=24 {
        let toolbar = View {
            env: 1,
            browser_pid: None,
        };
        let dock = View {
            env: 9,
            browser_pid: Some(9),
        };
        let pages: Vec<_> = (0..n)
            .map(|i| View {
                env: 2 + i % 4,
                browser_pid: Some(i),
            })
            .collect();
        let old_calls = Cell::new(0);
        let new_calls = Cell::new(0);
        let old = observed(
            [&toolbar, &dock].into_iter().chain(pages.iter()),
            &old_calls,
        );
        let new = observed(
            lab_representatives(&toolbar, &dock, pages.iter(), false),
            &new_calls,
        );
        assert_eq!(old, new);
        assert_eq!(old_calls.get(), new_calls.get());
    }
}

#[test]
fn only_the_first_actual_live_page_is_selected_not_a_cached_environment() {
    let visits = Cell::new(0);
    let toolbar = View {
        env: 1,
        browser_pid: Some(1),
    };
    let dock = View {
        env: 9,
        browser_pid: Some(9),
    };
    let pages: Vec<_> = (0..24)
        .map(|_| View {
            env: 2,
            browser_pid: Some(2),
        })
        .collect();
    let selection: Vec<_> = lab_representatives(
        &toolbar,
        &dock,
        pages.iter().inspect(|_| visits.set(visits.get() + 1)),
        true,
    )
    .collect();
    assert_eq!(selection.len(), 3);
    assert_eq!(visits.get(), 1);
    assert!(std::ptr::eq(selection[0], &toolbar));
    assert!(std::ptr::eq(selection[1], &dock));
    assert!(std::ptr::eq(selection[2], &pages[0]));
    let absent: Vec<_> = lab_representatives(&toolbar, &dock, std::iter::empty(), true).collect();
    assert_eq!(absent.len(), 2);
}
