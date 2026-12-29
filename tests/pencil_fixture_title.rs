#[path = "../src/navigation_workflow_test/pencil_title.rs"]
mod contract;

#[test]
fn native_pencil_begin_expects_the_exact_served_title() {
    let bytes = include_str!("../tools/pencil-browser-fixture.html");
    let expected = contract::expected_title("pencil");
    assert_eq!(expected, Some("Owned pencil test"));
    assert_eq!(expected, contract::title_from_fixture(bytes));
    assert_ne!(expected, contract::expected_title("checkpoint"));
}

#[test]
fn other_phase_expectations_and_invalid_title_refusal_do_not_change() {
    assert_eq!(contract::expected_title("smart"), Some("Fixture form"));
    assert_eq!(
        contract::expected_title("evidence"),
        Some("Fixture evidence")
    );
    assert_eq!(
        contract::expected_title("checkpoint"),
        Some("Fixture scroll")
    );
    for invalid in [
        "",
        "<title></title>",
        "<title>x",
        "<title><b>x</b></title>",
        "<title>x</title><title>y</title>",
    ] {
        assert!(contract::title_from_fixture(invalid).is_none());
    }
}
