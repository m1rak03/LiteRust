#[path = "../src/performance_lab_policy.rs"]
mod policy;
use policy::*;
use std::time::Duration;
fn inv(env: Option<u32>, ids: Option<Vec<u32>>) -> Inventory {
    let mut v = Inventory::default();
    v.observe(env, ids, 1);
    v
}
#[test]
fn checked_clock_and_creation_reject_equal_future_unknown_or_jump() {
    assert!(birth_allowed(99, 100));
    for pair in [(0, 100), (100, 100), (101, 100), (1, 0)] {
        assert!(!birth_allowed(pair.0, pair.1));
    }
    let ms = Duration::from_millis(50);
    assert!(clock_consistent(1, 500_001, ms));
    for (a, b, t) in [
        (0, 500_000, ms),
        (101, 100, ms),
        (1, 1, ms),
        (1, 2, ms),
        (1, 2_000_001, ms),
        (1, 30_000_001, Duration::from_secs(3)),
    ] {
        assert!(!clock_consistent(a, b, t));
    }
}
#[test]
fn missing_or_empty_environment_never_proves_full_coverage_even_with_host() {
    for ids in [
        None,
        Some(vec![]),
        Some(vec![0]),
        Some(vec![1]),
        Some(vec![3]),
        Some(vec![3; 129]),
    ] {
        let c = reconcile(inv(Some(2), ids.clone()), inv(Some(2), ids), 1).unwrap();
        assert!(c.partial);
        assert_eq!(c.stable.into_iter().collect::<Vec<_>>(), [1]);
    }
    let c = reconcile(
        inv(Some(2), Some(vec![0, 2, 3])),
        inv(Some(2), Some(vec![0, 2, 3])),
        1,
    )
    .unwrap();
    assert!(c.partial);
    assert_eq!(c.expected.into_iter().collect::<Vec<_>>(), [1, 2, 3]);
}
#[test]
fn changing_inventory_keeps_union_denominator_but_only_intersection_is_sampled() {
    let mut a = inv(Some(2), Some(vec![2, 3]));
    a.observe(Some(2), Some(vec![2, 3]), 1);
    let mut b = inv(Some(2), Some(vec![2, 4]));
    b.observe(Some(2), Some(vec![2, 4]), 1);
    let c = reconcile(a, b, 1).unwrap();
    assert!(c.partial);
    assert_eq!(c.expected.into_iter().collect::<Vec<_>>(), [1, 2, 3, 4]);
    assert_eq!(c.stable.into_iter().collect::<Vec<_>>(), [1, 2]);
    let c = reconcile(
        inv(Some(2), Some(vec![2, 3])),
        inv(Some(2), Some(vec![3, 2])),
        1,
    )
    .unwrap();
    assert!(!c.partial);
    assert_eq!(c.stable, c.expected);
}

#[test]
fn liveness_must_bracket_every_metric_read_and_reject_uncertain_waits() {
    use std::cell::Cell;
    let calls = Cell::new(0);
    for (before, after, allowed, reads) in [
        (258, 258, Some(17), 1),  // WAIT_TIMEOUT: unsignalled at both boundaries.
        (0, 258, None, 0),        // WAIT_OBJECT_0: signalled; process already exited.
        (258, 0, None, 1),        // Process exited during the read.
        (u32::MAX, 258, None, 0), // WAIT_FAILED.
        (258, u32::MAX, None, 1),
        (128, 258, None, 0), // WAIT_ABANDONED/any unexpected result.
        (258, 42, None, 1),
    ] {
        calls.set(0);
        let mut waits = [before, after].into_iter();
        assert_eq!(
            live_read(
                || waits.next().unwrap() == 258,
                || {
                    calls.set(calls.get() + 1);
                    Some(17)
                }
            ),
            allowed
        );
        assert_eq!(calls.get(), reads);
    }
    assert_eq!(live_read(|| true, || None::<u64>), None);
}

#[path = "../src/performance_lab_representatives.rs"]
mod representatives;

#[test]
fn representative_inventory_preserves_actual_membership_and_coverage_policy() {
    use std::collections::BTreeSet;
    #[derive(Clone, Copy)]
    struct View {
        env: u32,
        owner: Option<u32>,
    }
    fn collect<'a>(views: impl Iterator<Item = &'a View>, second: bool, case: u32) -> Inventory {
        let mut seen = BTreeSet::new();
        let mut inventory = Inventory::default();
        for view in views {
            if !seen.insert(view.env) {
                continue;
            }
            let browser = 100 + view.env;
            let mut ids = vec![browser, 500, 600 + view.env];
            // Synthetic variants of the two native GetProcessInfos results.
            // Exercise changing membership and every incomplete path.
            let raw = match (case, second) {
                (1, true) => {
                    ids[2] = 700 + view.env;
                    Some(ids)
                }
                (2, true) => None,
                (3, true) => Some(vec![500, 600 + view.env]),
                (4, true) => Some(vec![browser, 0, 1, 500]),
                (5, true) => Some(vec![]),
                (6, false) => None,
                (7, true) => Some(vec![browser, 500, 500, 600 + view.env]),
                _ => Some(ids),
            };
            inventory.observe(view.owner, raw, 1);
        }
        inventory
    }
    fn fingerprint(a: Inventory, b: Inventory) -> Option<(BTreeSet<u32>, BTreeSet<u32>, bool)> {
        reconcile(a, b, 1).map(|c| (c.expected, c.stable, c.partial))
    }
    for n in 0..=24 {
        for shared in [false, true] {
            for dock_env in [1, 9] {
                for page_env in [1, 2, 9] {
                    for fail_first in [false, true] {
                        for case in 0..8 {
                            let toolbar = View {
                                env: 1,
                                owner: (!fail_first).then_some(101),
                            };
                            let dock = View {
                                env: dock_env,
                                owner: Some(100 + dock_env),
                            };
                            let pages: Vec<_> = (0..n)
                                .map(|i| {
                                    let env = if shared { page_env } else { page_env + i % 3 };
                                    View {
                                        env,
                                        owner: if i == 0 && fail_first {
                                            None
                                        } else {
                                            Some(100 + env)
                                        },
                                    }
                                })
                                .collect();
                            let all = || [&toolbar, &dock].into_iter().chain(pages.iter());
                            let reduced = || {
                                representatives::lab_representatives(
                                    &toolbar,
                                    &dock,
                                    pages.iter(),
                                    shared,
                                )
                            };
                            let old = fingerprint(
                                collect(all(), false, case),
                                collect(all(), true, case),
                            );
                            let new = fingerprint(
                                collect(reduced(), false, case),
                                collect(reduced(), true, case),
                            );
                            assert_eq!(new, old, "n={n} shared={shared} dock={dock_env} page={page_env} fail_first={fail_first} case={case}");
                        }
                    }
                }
            }
        }
    }
}
