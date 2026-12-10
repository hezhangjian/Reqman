# Reqman

Reqman is a native desktop API client built with **Rust + GPUI**.

The initial working implementation comes from the local ApiX GPUI prototype.
Reqman owns its source, fixtures, and packaging; the old prototype is not a build
dependency. This development preview uses GPUI Kit 0.7.3, reqwest, and Tokio.

## Current capabilities

- Edit HTTP methods, URLs, duplicate request headers, and text request bodies.
- Read and copy response headers and UTF-8 bodies, including streamed text and
  characters split across network chunks.
- Cancel requests, set a timeout, inspect non-2xx response bodies, and retain
  received content after cancellation or connection failure.
- Format complete JSON responses and toggle response line wrapping.
- Send with Cmd+Enter on macOS or Ctrl+Enter on Windows/Linux; cancel with Escape.

Only one request runs at a time. Request inputs are disabled while it runs;
request/response tabs remain available. Drafts and responses are held in memory
and are lost when the application exits.

## Run

Install Rust and the platform dependencies required by
[GPUI Kit](https://gpui-kit.com/docs/). On macOS, use the full Xcode installation
with its command-line tools selected.

```sh
export CARGO_TARGET_DIR="${TMPDIR:-/tmp}/reqman-target"
cargo run --locked
```

Run commands from this repository. The examples below use the same
`CARGO_TARGET_DIR` so build intermediates stay in the temporary directory.
The initial URL and quick-start samples use https://httpbin.org; choosing a
sample only fills the request and does not send it.

For local HTTP requests, start the fixture server in another terminal:

```sh
python3 fixtures.py
```

It prints an address such as `http://127.0.0.1:54321`. Set `REQMAN_SAMPLE_BASE`
to that printed address before launching Reqman:

```sh
REQMAN_SAMPLE_BASE=http://127.0.0.1:54321 cargo run --locked
```

`stress-fixture.py` provides a separate local streaming server. Paste its printed
URL into Reqman and append `/?rate=100&seconds=20&padding=1024` to exercise
streaming and cancellation. Both fixture servers listen only on localhost and
can be stopped with Ctrl+C.

## Build and verify

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked -- -D warnings
cargo build --release --locked
python3 package-macos.py release
```

The seven engine tests use local HTTP servers and cover validation, duplicate
headers, HTTP error bodies, UTF-8 chunk boundaries, cancellation before and
during a response, timeout, and truncated responses.

The packaging script reads Cargo's target directory and package version, then
prints the path to `Reqman.app`. Its output defaults to a temporary `reqman-dist`
directory. Use `--output-dir /path/to/output` to choose another destination.
It creates a local unsigned macOS preview (minimum macOS 15.0); Windows/Linux
packaging and platform validation are not yet included.

## Current behavior and limitations

- All responses are displayed as UTF-8 text; HTML is not executed. Full SSE
  event parsing, binary viewers, and other character encodings are not supported.
- GET and HEAD do not send a body. Redirects are not followed automatically.
- The timeout defaults to 30 seconds and accepts 1–3600 seconds. Receiving stops
  when a chunk would exceed the 4 MiB body limit, retaining previous chunks.
- The displayed byte count covers accepted response-body bytes. Elapsed time is
  observed by the UI and includes its roughly 40 ms event-polling interval; it is
  not a server latency measurement.
- HTTPS uses rustls and bundled public roots. Custom enterprise CA configuration
  and explicit proxy settings are not implemented.
- Streaming still replaces the full editor value on each nonempty event batch,
  which resets selection and scroll position. Incremental updates and stable
  scroll anchors remain a priority.
- Line wrapping defaults to off. The prototype exposed expensive whole-document
  rewrapping during window resizing; the 0.7.3 integration still needs performance
  measurement. No large-response performance claim is made.
- The event queue is currently unbounded. Backpressure and response retention
  need further work before raising the body limit.

Collections, environment variables, persistent history, multiple request tabs,
authentication workflows, and additional protocols are planned future work.
Real IME composition and cross-platform interaction require manual validation;
displaying or pasting Chinese text is not a substitute for that check.

## Source layout

| File | Responsibility |
| --- | --- |
| `src/engine.rs` | HTTP execution, validation, decoding, cancellation, and tests |
| `src/main.rs` | Application setup, window creation, and key bindings |
| `src/workbench.rs` | Request editing, response display, and UI state |

Next, stabilize streaming selection/scrolling, validate text input on target
platforms, and add saved requests so Reqman can support daily use.
