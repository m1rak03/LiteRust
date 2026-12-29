# Performance Lab (0.23 candidate)

Open **Settings → Performance → Performance Lab** in a normal window. This
opens a service tab. Opening it does not measure anything. The original
settings resource controls and normal page behavior remain unchanged.

- **Measure now**: deduplicated process IDs from the toolbar, dock and loaded
  content view environments for this window, plus the LiteRust process. It
  does not inspect site content, attribute RAM to tabs, or include separate
  VPN helpers or unrelated/private windows' environments. Shared environments
  may include processes also used by another window.
- **Private committed memory** is not the same as resident RAM. **Summed
  working sets** can count shared resident pages more than once. CPU is
  normalized to the sampler's processor count for a ~450 ms interval.
  On request, the lab uses two bounded WebView2 process inventories. It
  requires each reported environment's browser PID, retains the same live OS
  handles across the second inventory, checks process creation before the
  first capture and reads CPU from those same objects. The process handle
  requests SYNCHRONIZE and checks `WaitForSingleObject(handle, 0) == WAIT_TIMEOUT`
  before and after each metric read. A signalled, failed or unexpected wait
  is rejected; the undefined live-process exit timestamp is not used. The denominator keeps
  all observed positive IDs from both valid lists and the separately
  identified host. Missing or unstable lists, unknown/equal/new births,
  inaccessible or exited processes and anomalous clocks cannot establish
  full coverage. The lab records only aggregate values; an OS process can
  still be shared, and membership is only an observation of that time.
  Coverage is reported per metric; ≥ indicates an incomplete observed sum;
  a dash means unavailable, not zero. Tab counts are for the selected
  workspace, captured when the native PID inventory is requested.
- **Run 5 samples**: at most five, with a one-second pause after each
  completed sample. Stop, hiding the panel, leaving its owner, or losing
  focus cancels pending display work. One existing noninterruptible native
  interval may finish; a stale reply cannot update the panel.
- **Set comparison baseline**: a local arithmetic difference in private
  commit. Only complete samples with matching build, runtime, platform,
  tab counts and process count are compared. Counts are not identities;
  this is not a controlled A/B experiment or evidence of savings.
- **Measure panel frame intervals**: 24 actual requestAnimationFrame
  intervals of this panel, median and nearest-rank p95, with a 3 s timeout.
  These are not GPU timings, site responsiveness, browser startup or
  end-to-end input latency. No synthetic click is issued to a site.
- **Measure timer lateness**: separately from frame intervals, measures the
  lateness of 24 callbacks in the panel event loop (one 50 ms timer at a time).
  The planned wait is subtracted; the results are median and nearest-rank p95
  of nonnegative deadline lateness in ms, not callback execution time, global
  input latency, native controller latency or website FPS. Timer resolution,
  scheduling, policy and background load may affect the observed delay.
  The probe stops on scope/visibility/focus loss or Stop, runs for at most
  5 seconds of monotonic time and displays no partial result. It sends no IPC,
  executes no site code, and runs no workload except the measurement itself.
- No automatic launch-time tests, metrics upload, site inputs or saved
  history. The last 12 successful observations stay in the panel until
  the owner/panel changes. There is no memory-saving toggle here.

## Reproducible checks

1. Chromium: `node tools/test-performance-lab.cjs` (Playwright, optionally
   set `LITERUST_CHROMIUM`). Uses the real toolbar and actual rendered frame
   intervals, with injected Win32-shaped resource values, never real Win32
   memory/CPU. Checks Settings clicks, both languages, stop/caps, private and
   stale scope boundaries, zero/unknown/partial and no network requests.
2. Real Windows/WebView2 gate, explicitly opt in on a disposable test machine:
   `node tools/test-nav-workflows-windows.cjs <path-to-literust-browser.exe> performance-lab`.
   This uses the app's isolated owned-workflow harness, not a user profile,
   not part of the default suite. Checks the normal toolbar click path,
   complete native coverage, positive process inventory, CPU, private commit
   and working-set display, the actual active runtime, visible frame timings,
   and no owned fixture-page loads. The gate must actually be run before
   claiming runtime verification. Playback or other user content is not tested.

The independent timer regression runs against the real toolbar in Chromium:
`node tools/test-performance-lab-timers.cjs`. It checks real callback lateness,
synthetic clock deadlines, both languages, keyboard focus and cancellation,
without executing or benchmarking external web content.

The opt-in native Windows phase retains the original nine acceptance stages
and appends three timer stages: verify no unsolicited timer result, click the
real owned toolbar timer control, and require a valid completed n=24 result
with finite nonnegative median <= p95 < 5000 ms. The memory history and
frame result must remain unchanged. This checks actual panel callback
timing in the fixture, not native input latency, CPU oracle, or website FPS.
The ordinary UI workflow also runs the separate RU/EN timer regression.

After the twelve successful native Lab stages an additional read-only
test fixture saves one bounded `LAB_SAMPLE` JSON line in the existing
native evidence log. It reads only the still-owned Lab's displayed
private commit and summed working sets (rounded MiB), CPU percentage,
process count and observed coverage, build/runtime versions, and the
two panel-only n=24 timing observations (median/p95). Unavailable fields
are explicit null, not zero or copied values. Unexpected units, malformed
or partial complete-fixture values, inconsistent coverage, or scope loss
fail the receipt; the preceding acceptance conditions are not relaxed.
The line contains no tab names, URLs, process IDs, profile paths, or raw
page data. A separate portable parser in the existing workflow validates
the single receipt, its schema and ordering before the unchanged terminal
PASS and zero owned fixture documents. These are observed display
values (rounded, not exact raw bytes), not a new resource sample, Windows
benchmark baseline, memory-savings claim, or user-PC measurement.

The Lab inventory retains both actual UI views, and with a known common
page environment selects only the first actual live page. If the common
environment is unavailable it walks all live pages as before. An empty
live set does not use a retained environment. The two strict native
inventories and PID/coverage rules are unchanged. The isolated preview
workflow has an additional opt-in Split gate after the 13 Lab receipts:
`LITERUST_SPLIT_LAB_REPRESENTATIVES=1` for the existing Windows Split launcher.
The ordinary and private synthetic fixtures must prove that all live page
COM pointers match the retained cache and that the selector preserves
both actual UI views and the first actual page. The existing ordinary
secondary window must retain only its actual UI representatives when
its inherited page cache exists but no page is live. The latter is not
a proof of the second window with a live page. This opt-in is unset/0 by
default for historical launchers and produces a separate Split fixture
log. It must run on actual Windows/WebView2 before claiming these native
identity assertions passed; the synthetic differential counts alone
establish no CPU, RAM or latency improvement.


The separate hosted-only `performance-lab-many` fixture is opt-in and
excluded from the default launcher's `all`. It seeds a fresh isolated
profile with one named Home, and ordinary workspace 23 Home tabs plus
the toolbar-only Lab service. Only normal owner-queued workspace/tab
selection loads actual controllers; each readiness callback is tied to
its full document owner. The 24 global page controllers (23 current + 1
parked) are required, not 24 current ordinary tabs. The fixture checks the
actual cached COM identity and selected representatives, then one
hit-tested manual refresh on the existing Lab. Exactly one typed request
and matching completed native result, complete coverage, bounded rounded
display values matching the native sample, exact current counts (23
loaded, 0 unloaded, 1 service) and a quiet post-result interval must
pass. No additional Lab, synthetic sample, direct sampler, timer/frame
test or served HTTP document. Incomplete or unavailable native data
fails without retry; it is not converted to 0 or a smaller success.
This is a test-only additional preview gate after the previous Lab and
Split fixtures, with separate evidence. Actual native execution is
required; it proves an ownership/count/display invariant, not RAM,
CPU, or latency improvement.


The many-Lab fresh fixture explicitly stores an empty valid local Dashboard
(shared by its named and ordinary workspaces). It must not inherit
the legacy default site's remote favicon tiles, wallpaper or custom
icons. This is fixture seed only; browser defaults remain unchanged.
The independent local generated-Home test uses a guard on remote image
source assignments and aborts every browser request: the empty fixture
homes must produce zero assignments and requests, while legacy fallback
is the deliberately intercepted negative control. No external content is
fetched. The complete-display oracle uses the unscaled decimal half
threshold, not rounded multiplication of a binary64, and requires exact
nearest-tenth agreement (not tolerance). The portable synthetic vectors
are cross-checked against actual Intl EN/RU in Node; the same runner can
also check local Chromium. These are test data, not extra Lab samples.
