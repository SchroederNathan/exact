# Caltrain Home

Build the optional evaluator, publish both modes into a fresh directory, then run the browser comparison.

```sh
rustup component add llvm-tools
export CARGO_INCREMENTAL=0
cargo build --locked -p exact-cli -p exact-web-bake
export EXACT_BIN="$PWD/target/debug/exact"
export EXACT_TEST_TOOLS="{\"CARGO_BIN_EXE_exact\":\"$EXACT_BIN\"}"
export EXACT_WEB_BAKE="$PWD/target/debug/exact-web-bake"
export EXACT_CALTRAIN_SITE=$(mktemp -d)
cargo test --locked -p exact-static-web --test all caltrain_home:: -- --include-ignored
bun test --concurrent web/tests/caltrain-home/*.test.mjs
bun web/tests/caltrain-home/mobile.mjs
```

The station search is under the route stack's `for`, so `search.test.mjs` expects the publisher to refuse ordered early input on all three documents with `repeated-control`. Only `stations/index.html` mounts the field and adopts early edits. Each document carries one copy of the rule that hides covered panes. Home installs it on activation. The other pages ship it in their stylesheet.

The check expands shared style literals and accounts for the pane rule and adoption. The remaining scripts must match byte for byte in both modes. Removing the editor or history return must break the comparison. To compare every published file as well, set `EXACT_CALTRAIN_REFERENCE` to a copy of `exact` built with `EXACT_CONTROL_WRITER_ABSENT=1`.

The runner boots the native Caltrain app. The web fixture stages a Rust crate with four fixed answers from the app's timetable. Each release and development document has its own ceiling. The mobile lab interleaves 41 cold navigations per publication at 390 × 844, 4× CPU slowdown, 150 ms latency, 1,600 kb/s down and 750 kb/s up. It compares the worker, a page-thread trial and the fixture with a plain view in place of the drawing, in both build modes.

The drawing check uses the authored map drawer compiled to a separate Wasm
artifact, with the browser and headless runner reading the same map inputs.
The lab records the first frame with a visible northbound countdown, the first
map frame and the cost of a changed tick. The worker qualifies when its board
median is within 3 ms of the control median and inside the control range. The
page trial runs the same Wasm at accepted publication. The spin seed checks for
a frame during a nonreturning call and releases the browser after 500 ms. The
worker stays selected because it preserves the page's ability to render and
accept input during that fault. Set `EXACT_CALTRAIN_DRAWER_SYMBOLS` to a path outside
`target/` to retain the symbolized module for size attribution.

Run the mobile lab with `EXACT_CALTRAIN_DRAW_TRACE=1` for one release trace
with the carrier request, streaming compilation, worker startup and presenting frames.

The Rust parity checks compile both Home contracts and compare their presented boards and station searches. The full-day check opens every station at midnight, then samples both directions every minute and every second from 05:00 through 05:59:59. The departure-boundary seed drops the on-time train one millisecond early.
