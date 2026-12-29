use literust_browser::{
    navigation_context::{Document, Scope, TabKey},
    split_heading_host::{Action, Command, Control, Sender, VisibleSplit},
};
use std::time::{Duration, Instant};
fn parse(s: &str) -> Command {
    serde_json::from_str(s).unwrap()
}
fn cmd(c: &mut Control, p: VisibleSplit, s: &str, now: Instant) -> Action {
    let r = c.state().revision;
    c.command_at(Sender::Toolbar, Some(p), parse(&s.replace('@', &r)), now)
}
#[test]
fn requires_new_opt_in_and_rate_limits_on_native_time_no_queue() {
    let mut c = Control::default();
    let mut p = VisibleSplit {
        panes: [1, 2].map(|tab| Document {
            tab: TabKey {
                scope: Scope::normal(1, 0, 1, false, true).unwrap(),
                tab,
            },
            view: 1,
            navigation: 1,
        }),
        focused: 0,
    };
    let now = Instant::now();
    c.update(Some(p));
    let enable = r#"{"kind":"set","revision":"@","enabled":true}"#;
    let arm = r#"{"kind":"rail","revision":"@","enabled":true}"#;
    let step = r#"{"kind":"step","revision":"@","direction":"next"}"#;
    assert_eq!(cmd(&mut c, p, arm, now), Action::Ignore);
    assert_eq!(cmd(&mut c, p, enable, now), Action::Changed);
    assert_eq!(cmd(&mut c, p, step, now), Action::Ignore);
    assert_eq!(cmd(&mut c, p, arm, now), Action::Changed);
    assert!(c.state().rail);
    let Action::Capture { ticket, .. } = cmd(&mut c, p, step, now) else {
        panic!("expected a capture")
    };
    // Do not let 300ms elapsing start a second in-flight operation.
    assert_eq!(
        cmd(&mut c, p, step, now + Duration::from_secs(1)),
        Action::Ignore
    );
    c.edge(Some(p), ticket);
    assert_eq!(
        cmd(&mut c, p, step, now + Duration::from_millis(299)),
        Action::Ignore
    );
    assert!(matches!(
        cmd(&mut c, p, step, now + Duration::from_millis(300)),
        Action::Capture { .. }
    ));
    p.focused = 1;
    c.update(Some(p));
    assert!(!c.state().rail);
    assert_eq!(
        cmd(&mut c, p, step, now + Duration::from_secs(2)),
        Action::Ignore
    );
    assert!(serde_json::from_str::<Command>(
        r#"{"kind":"step","revision":"2","direction":"next","tab":1}"#
    )
    .is_err());
    assert!(
        serde_json::from_str::<Command>(r#"{"kind":"step","revision":"2","direction":9}"#).is_err()
    );
}
