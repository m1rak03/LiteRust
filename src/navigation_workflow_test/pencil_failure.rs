//! Categorical read-only diagnostics for the owned hosted pencil fixture.
//! Never render a raw error/URL/path or native input coordinates; unknown
//! errors fall back to an opaque type or "unclassified" in the caller.
pub(super) fn cause(message: &str) -> Option<&'static str> {
    Some(match message {
        "fixture root missing" | "no profile root" => "receipt-scope",
        "invalid synthetic driver receipt" => "receipt-invalid",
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
