#!/usr/bin/env python3
"""Check real adb receipts. A process exit code or test count alone is insufficient."""
import re
from pathlib import Path
import sys

PKG = "com.literust.browser."
WARM_UI = (PKG + "BrowserAcceptanceTest", "userJourneyOnRealWebView")
COLD_UI = (PKG + "BrowserColdStartTest", "restoresSavedPageInANewProcess")
EXPECTED = {
    "warm": {WARM_UI} | {(PKG + "BrowserStoreTest", m) for m in (
        "tabsVisitsAndBookmarksSurviveRecreationAndClosedIdsAreNotReused",
        "invalidUrlsCannotChangeAnExistingSnapshotOrBecomeBookmarks",
        "malformedOrNewerDataIsPreservedAndASeparateRecoveryCanBeReopened",
        "olderInstanceRefusesItsStaleWriteAndAdoptsThePeerSnapshot",
        "deniedFirstCommitDoesNotPublishAnEditOrConsumeAnId",
        "limitsDoNotEvictBookmarksOrOpenTabs",
    )},
    "cold": {COLD_UI},
}
PROOF = {
    "warm": (WARM_UI, "PASS: real Rust JNI and local HTTP WebView; native controls, history, bookmarks, tabs, rotation and recreation"),
    "cold": (COLD_UI, "PASS: new process: saved active page loaded from rebound loopback origin; inactive tab, bookmark and history retained"),
}


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def verify(phase, text):
    expected = EXPECTED[phase]
    owner, proof = PROOF[phase]
    done = set()
    active = None
    total = len(expected)
    received = False
    final = False
    summary = False
    bundle = {}
    for line in text.splitlines():
        if any(s in line for s in ("INSTRUMENTATION_FAILED:", "INSTRUMENTATION_ABORTED:", "FAILURES!!!")):
            raise ValueError("runner failed or aborted")
        if line.startswith("INSTRUMENTATION_STATUS: "):
            key, sep, val = line.removeprefix("INSTRUMENTATION_STATUS: ").partition("=")
            require(not final and not summary and sep and key and key not in bundle, "malformed/duplicate status key")
            bundle[key] = val
        elif line.startswith("INSTRUMENTATION_STATUS_CODE: "):
            require(not final and not summary, "status after completion")
            code = int(line.split(": ", 1)[1])
            if code == 2:
                require(not received and active == owner and bundle == {"literustProof": proof},
                        "missing, misplaced, duplicate or invalid WebView proof")
                received = True
            else:
                require(code in (1, 0), f"non-success/skip test status {code}")
                key = (bundle.get("class"), bundle.get("test"))
                require(key in expected and bundle.get("numtests") == str(total),
                        "unexpected test identity or number of tests")
                if code == 1:
                    require(active is None and key not in done, "overlap or duplicate test start")
                    active = key
                else:
                    require(key == active and key not in done, "completion without matching start")
                    done.add(key)
                    active = None
            bundle = {}
        elif re.fullmatch(r"OK \(\d+ tests?\)", line.strip()):
            require(not final and not summary and not bundle and active is None and done == expected
                    and received and re.fullmatch(rf"OK \({total} tests?\)", line.strip()),
                    "early, missing or wrong test summary")
            summary = True
        elif line.startswith("INSTRUMENTATION_CODE: "):
            require(not final and summary and line == "INSTRUMENTATION_CODE: -1", "invalid final result")
            final = True
    require(final and received and done == expected and active is None and not bundle, "incomplete instrumentation")
    for cls, method in sorted(done):
        print(f"PASS {cls}#{method}")
    print(proof)
    print(f"PASS: {phase} {total}/{total} completed on emulator")


if __name__ == "__main__":
    verify(sys.argv[1], Path(sys.argv[2]).read_text())
