#[path = "../src/navigation_workflow_test/cold_restore_contract.rs"]
mod contract;
use contract::*;

const ACTIVE: PageStamp = PageStamp {
    window: 10,
    tab: ACTIVE_ID,
    generation: 1,
    navigation: 7,
    workspace: 0,
};
const PEER: PageStamp = PageStamp {
    window: 10,
    tab: PEER_ID,
    generation: 2,
    navigation: 9,
    workspace: 0,
};
const fn observed(stamp: PageStamp) -> ObservedPage {
    ObservedPage {
        stamp,
        foreground: true,
        visible: true,
        internal: true,
    }
}

#[test]
fn real_generation_numbers_define_creation_order_not_map_iteration_order() {
    let pages = [observed(PEER), observed(ACTIVE)];
    assert_eq!(cohort(10, ACTIVE_ID, 3, &pages), Some([ACTIVE, PEER]));
    let swapped = [
        observed(PageStamp {
            generation: 1,
            ..PEER
        }),
        observed(PageStamp {
            generation: 2,
            ..ACTIVE
        }),
    ];
    assert_eq!(cohort(10, ACTIVE_ID, 3, &swapped), None);
}

#[test]
fn rejects_extra_failed_or_discarded_creation_even_if_two_live_pages_remain() {
    let pages = [observed(ACTIVE), observed(PEER)];
    assert_eq!(cohort(10, ACTIVE_ID, 4, &pages), None);
    assert_eq!(cohort(10, ACTIVE_ID, 2, &pages), None);
    let extra = observed(PageStamp {
        tab: PIN_IDS[0],
        generation: 3,
        ..PEER
    });
    assert_eq!(cohort(10, ACTIVE_ID, 4, &[pages[0], pages[1], extra]), None);
    assert_eq!(cohort(10, ACTIVE_ID, 3, &pages[..1]), None);
    assert_eq!(cohort(10, ACTIVE_ID, 3, &[pages[0], pages[0]]), None);
}

#[test]
fn rejects_wrong_owner_id_pin_parked_or_unready_and_hidden_controller() {
    let pages = [observed(ACTIVE), observed(PEER)];
    assert_eq!(cohort(0, ACTIVE_ID, 3, &pages), None);
    assert_eq!(cohort(10, PEER_ID, 3, &pages), None);
    for changed in [
        observed(PageStamp { window: 11, ..PEER }),
        observed(PageStamp {
            workspace: PARKED_WORKSPACE,
            ..PEER
        }),
        observed(PageStamp {
            tab: PIN_IDS[0],
            ..PEER
        }),
        observed(PageStamp {
            tab: PARKED_ID,
            ..PEER
        }),
        observed(PageStamp {
            navigation: 0,
            ..PEER
        }),
        ObservedPage {
            visible: false,
            ..pages[1]
        },
        ObservedPage {
            foreground: false,
            ..pages[1]
        },
        ObservedPage {
            internal: false,
            ..pages[1]
        },
    ] {
        assert_eq!(cohort(10, ACTIVE_ID, 3, &[pages[0], changed]), None);
    }
}

#[test]
fn receipt_has_exact_same_generation_document_and_owner() {
    assert!(receipt_matches(ACTIVE, ACTIVE, true));
    assert!(!receipt_matches(ACTIVE, ACTIVE, false));
    assert!(!receipt_matches(ACTIVE, PEER, true));
    assert!(!receipt_matches(
        ACTIVE,
        PageStamp {
            navigation: 8,
            ..ACTIVE
        },
        true
    ));
    assert!(!receipt_matches(
        ACTIVE,
        PageStamp {
            generation: 2,
            ..ACTIVE
        },
        true
    ));
    assert!(!receipt_matches(
        ACTIVE,
        PageStamp {
            window: 11,
            ..ACTIVE
        },
        true
    ));
    assert!(!receipt_matches(
        ACTIVE,
        PageStamp {
            workspace: PARKED_WORKSPACE,
            ..ACTIVE
        },
        true
    ));
}

#[test]
fn exactly_one_ready_then_one_initialize_and_never_an_external_action() {
    let mut e = Events::default();
    assert!(!e.complete());
    assert!(!e.failed());
    e.observe(OwnerEvent::Ready);
    assert!(!e.complete());
    e.observe(OwnerEvent::Initialize);
    assert!(e.complete());
    e.observe(OwnerEvent::Initialize);
    assert!(e.failed());
    let mut e = Events::default();
    e.observe(OwnerEvent::Initialize);
    e.observe(OwnerEvent::Ready);
    assert!(e.failed());
    let mut e = Events::default();
    e.observe(OwnerEvent::Ready);
    e.observe(OwnerEvent::Ready);
    assert!(e.failed());
    let mut e = Events::default();
    e.observe(OwnerEvent::Ready);
    e.observe(OwnerEvent::Initialize);
    e.observe(OwnerEvent::Unexpected);
    assert!(e.failed());
    assert!(!e.complete());
}
