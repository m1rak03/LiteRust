# Link-owner transaction foundation (test only)
This isolated rustc harness compiles actual repository navigation_context.rs and
link_lineage.rs and a two-stage owner transaction prototype. It is not included
in the desktop build, does not enable #22, and does not connect to WebView2,
website IPC, service profiles, or the actual toolbar. Tab storage, URL
allowlist, controller acknowledgement and publication are synthetic adapters.
Use pinned Rust 1.101.0:
    rustc --edition=2021 --test -D warnings tools/link-owner-stage/harness.rs -o link-owner-stage-tests
    ./link-owner-stage-tests
A passing result verifies model contracts only, not successful Windows native
controller creation, persistence, manual TabGroups/pin/collapse or normal
Ctrl/middle/_blank/Enter semantics. Before production integration, prove
the real hidden-controller factory and owner lifecycle without navigation or
publication until commit; then exercise native failure, rollback, background
and Split View, real manual groups, privacy, and link provenance.
