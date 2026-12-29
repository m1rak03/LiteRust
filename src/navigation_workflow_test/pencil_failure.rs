//! Categorical read-only diagnostics for the owned hosted pencil fixture.
//! Never render a raw error/URL/path or native input coordinates; unknown
//! errors fall back to an opaque type or "unclassified" in the caller.
/// Exact Finished oracle, with fixed failure categories. Never retain or log
/// request IDs, actual modes, the owner or an adapter error.
pub(super) fn final_ack_issue<M: Copy + Eq>(
    acks: Option<&[(u64, bool, M)]>,
    expected: [M; 4],
) -> Option<&'static str> {
    let Some(ack) = acks else {
        return Some("final ack witness missing");
    };
    match ack.len() {
        0 => return Some("final ack count zero"),
        1 => return Some("final ack count one"),
        2 => return Some("final ack count two"),
        3 => return Some("final ack count three"),
        4 => {}
        _ => return Some("final ack count surplus"),
    }
    let refused = [
        "final ack begin refused",
        "final ack undo refused",
        "final ack done refused",
        "final ack action refused",
    ];
    let wrong_mode = [
        "final ack begin mode",
        "final ack undo mode",
        "final ack done mode",
        "final ack action mode",
    ];
    for (i, ((_, ok, actual), wanted)) in ack.iter().zip(expected).enumerate() {
        if !*ok {
            return Some(refused[i]);
        }
        if *actual != wanted {
            return Some(wrong_mode[i]);
        }
    }
    if ack.windows(2).any(|a| a[0].0 >= a[1].0) {
        return Some("final ack order");
    }
    None
}

/// A complete negative ACK is append-only in this synthetic fixture. Report it
/// even while the old Review model is live. On a partial receipt we can wait;
/// neither a successful ACK nor an unavailable model alone ever grants PASS.
pub(super) fn finished_witness<M: Copy + Eq>(
    live: bool,
    acks: Option<&[(u64, bool, M)]>,
    expected: [M; 4],
) -> Result<Option<&'static str>, &'static str> {
    if live && acks.is_none_or(|a| a.len() < expected.len()) {
        return Ok(Some("finished-acks-pending"));
    }
    if let Some(e) = final_ack_issue(acks, expected) {
        return Err(e);
    }
    Ok(live.then_some("finished-model-retiring"))
}

/// Explain only a proved final-action refusal. The source is the fixture's
/// first negative-ACK witness, never a raw host or storage error. This cannot
/// change the oracle or turn an incomplete/failed receipt into a PASS.
pub(super) fn final_refusal_detail(
    error: &'static str,
    witness: Option<&'static str>,
) -> &'static str {
    match (error, witness) {
        ("final ack action refused", Some("command-refused")) => "final ack action command refused",
        ("final ack action refused", Some("save-host-busy")) => "final ack action save host busy",
        ("final ack action refused", Some("save-storage-refused")) => {
            "final ack action save storage refused"
        }
        _ => error,
    }
}

pub(super) fn cause(message: &str) -> Option<&'static str> {
    Some(match message {
        "fixture root missing" | "no profile root" => "receipt-scope",
        "invalid synthetic driver receipt" => "receipt-invalid",
        "final ack witness missing" => "final-ack-witness-missing",
        "final ack count zero" => "final-ack-count-zero",
        "final ack count one" => "final-ack-count-one",
        "final ack count two" => "final-ack-count-two",
        "final ack count three" => "final-ack-count-three",
        "final ack count surplus" => "final-ack-count-surplus",
        "final ack begin refused" => "final-ack-begin-refused",
        "final ack undo refused" => "final-ack-undo-refused",
        "final ack done refused" => "final-ack-done-refused",
        "final ack action refused" => "final-ack-action-refused",
        "final ack action command refused" => "final-ack-action-command-refused",
        "final ack action save host busy" => "final-ack-action-save-host-busy",
        "final ack action save storage refused" => "final-ack-action-save-storage-refused",
        "final ack begin mode" => "final-ack-begin-mode",
        "final ack undo mode" => "final-ack-undo-mode",
        "final ack done mode" => "final-ack-done-mode",
        "final ack action mode" => "final-ack-action-mode",
        "final ack order" => "final-ack-order",
        "drawing sidecar appeared before explicit Save" => "prior-sidecar",
        "native pencil owner changed"
        | "reload changed intended owner"
        | "missing original owner" => "owner-changed",
        "fixture source changed" => "source-changed",
        "fixture owner/viewport changed" => "viewport-changed",
        "fixture window count changed" => "window-count",
        "native child replaced during Draw"
        | "Undo replaced native child"
        | "native child recreated after review" => "child-replaced",
        "missing previously observed HWND" | "missing original child" | "missing fixture page" => {
            "child-missing"
        }
        "missing native path count" => "path-count-missing",
        "unexpected stroke count" => "path-count-unexpected",
        "Unexpected trusted command before native Draw"
        | "unexpected trusted pencil command order" => "command-order",
        "unexpected review click witness"
        | "missing reload ack witness"
        | "unexpected reload pencil acknowledgments"
        | "missing fixture ack witness"
        | "missing successful actual Begin/Undo/Done/final toolbar acknowledgments" => "wrong-ack",
        "Done did not destroy child before Review" => "review-child-not-destroyed",
        "reload did not retire exact pencil lease" | "drawing survived same-address reload" => {
            "reload-not-revoked"
        }
        "invalid protected fixture sidecar size"
        | "fixture sidecar not protected"
        | "missing drawings"
        | "unexpected stored pencil identity"
        | "missing paths"
        | "stored source, geometry or undo mismatch"
        | "stored native path lost its corner"
        | "invalid saved point"
        | "stored path does not match first native stroke" => "stored-invalid",
        "Missing owned pencil fixture trace" => "trace-missing",
        "Unknown categorical pencil readiness reason" => "invalid-readiness",
        "Controller or navigation changed during UI operation" => "input-owner-changed",
        "Owned controller rejected native input" => "input-rejected",
        "Lost owned foreground before native input; stopped" => "input-foreground-lost",
        "Hit target invalidated during pointer sequence: document" => "hit-document",
        "Hit target invalidated during pointer sequence: target/ancestor motion" => "hit-motion",
        "Hit target invalidated during pointer sequence: new target" => "hit-candidate",
        "Hit target invalidated during pointer sequence: rendered owned dock hover peek" => {
            "hit-peek"
        }
        "Hit target invalidated during pointer sequence: unavailable target" => "hit-unavailable",
        "Hit target invalidated during pointer sequence: center occluded" => "hit-center-occluded",
        "Hit target invalidated during pointer sequence: press point occluded" => {
            "hit-origin-occluded"
        }
        "Hit target invalidated during pointer sequence: target replaced"
        | "Owned dock target replaced after pointer approach" => "hit-replaced",
        "Hit target invalidated during pointer sequence: controller" => "hit-controller",
        "Hit target invalidated during pointer sequence: panel owner not ready" => {
            "hit-panel-owner"
        }
        "Hit target invalidated during pointer sequence: dock covered or resizing" => {
            "hit-dock-resizing"
        }
        "Hit target invalidated during pointer sequence: owned default dock hover peek" => {
            "hit-dock-peek"
        }
        "Unexpected pointer diagnostic" | "Invalid hit target coordinates" => "hit-invalid",
        "Pointer target moved during click: horizontal" => "hit-position-horizontal",
        "Pointer target moved during click: vertical" => "hit-position-vertical",
        "Pointer target moved during click: both axes" => "hit-position-both",
        "Text input field does not have focus" => "hit-focus-lost",
        "Invalid callback" => "callback-invalid",
        s if s.starts_with("Timed out waiting for exact native condition (") => "fixture-deadline",
        _ => return None,
    })
}
