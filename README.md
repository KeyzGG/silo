# Silo

Silo is a local HTTP client written in Rust. V1 runs in the terminal. You can build
a collection of requests alongside a project, send them to an API, and inspect
the results without a Silo account or cloud sync.

## Run it

Use stable Rust with Cargo and a terminal at least 68 columns wide and 20 rows
tall. Building the TLS dependencies may require a C compiler and CMake.

```sh
cargo run --locked --release
```

To use Silo from other directories, run `cargo install --locked --path .` and
start `silo` in the project where you want to keep your requests.

### Download a build

Choose **Rust CI** under GitHub Actions and open a successful run. Download
the artifact for your system and extract it. On Linux and macOS, run
`chmod +x silo` after extracting the ZIP. These CI binaries are unsigned.

| System | x86-64 | ARM64 |
| --- | --- | --- |
| Linux (glibc) | `silo-x86_64-unknown-linux-gnu` | `silo-aarch64-unknown-linux-gnu` |
| macOS | `silo-x86_64-apple-darwin` | `silo-aarch64-apple-darwin` |
| Windows | `silo-x86_64-pc-windows-msvc` | `silo-aarch64-pc-windows-msvc` |

## Try a request

1. Start your API. For a local demo, run `python3 -m http.server 9000 --bind 127.0.0.1`
   in an empty directory in a second terminal.
2. In Silo, press **i**, type `http://127.0.0.1:9000/`, then press **Esc**.
3. Press **Enter** to send. The response shows the HTTP status, elapsed time,
   byte count and body. Press **h** to inspect response headers.
4. Press **Shift+Tab** to select the name, then **i** to edit it. Type a name
   and press **Ctrl+S** to save the collection.

For a JSON request, cycle to POST with **m**, set the header
`Content-Type: application/json`, and enter JSON in the body. Put query
parameters directly in the URL. Silo accepts GET, POST, PUT, PATCH, DELETE,
HEAD and OPTIONS.

## Mouse controls

In a terminal with mouse reporting, click a request to select it or click a
field to edit at the pointer. Click the HTTP method above the URL to cycle
methods. Use **New**, **Secret**, **Save** and **Send** in the top bar.
**Cancel** appears while waiting for a response.

Scroll over the sidebar to switch requests, or over the response or active
editor to scroll its contents. Click the response title to switch between
body and headers. **F2** toggles mouse capture so you can select and copy text
using your terminal. Credential entry and confirmation prompts use the keyboard.

## Keys

| In browse mode | Action |
| --- | --- |
| ↑ / ↓ | Select a request |
| n / d | Create a request or confirm deletion with **y** |
| Tab / Shift+Tab | Move between name, URL, headers and body |
| i / m | Edit the selected field or cycle the HTTP method |
| a | Add or replace a masked credential header |
| Enter | Send the selected request |
| j / k or Page Down / Page Up | Scroll the response |
| h | Switch between response body and headers |
| s | Save all requests |
| q | Quit, with a prompt to discard unsaved edits |

In edit mode, **Enter** adds a line in headers and body. Use one `Name: value`
per header. **Esc** applies the edit in memory. **Tab** applies it and moves
to the next field. **Ctrl+R** sends and **Ctrl+S** saves from either mode.

While a request is running, **Esc** stops waiting. The server may already have
received the request. Silo times out after 30 seconds, shows redirects directly,
and previews the first 256 KiB of the response body as UTF-8 text. Switching
requests or changing a request clears its response.

## Credentials

Set the destination URL first. Press **a**, then type or paste one complete
header such as `Authorization: Bearer example-token`. The input is masked.
**Esc** cancels. **Enter** writes the value to your OS credential store
immediately. Press **s** to save its random reference in the collection.

Silo uses the macOS login Keychain, Windows Credential Manager with local
persistence, or Linux Secret Service over the session bus. On Linux you need
a running, unlocked provider such as GNOME Keyring. Public requests work
without a keyring. If the store is unavailable, protected operations fail.

- A reference resolves only for the original scheme, host, port and header
  name. Changing paths within an origin is allowed. Use HTTPS for real secrets.
- To replace a credential, press **a** and use the same header name. Remove
  unused entries in your OS credential manager under `io.github.keyzgg.silo`.
  Removing a request or discarding edits leaves existing keyring entries intact.
- Saving migrates literal Authorization, Proxy-Authorization, Cookie, API-Key,
  ApiKey, X-API-Key, X-Auth-Token, X-Access-Token and Private-Token headers.
  The ordinary editor can show previously typed literals. Use **a** for
  custom secret headers. Rotate any previously exposed credentials and
  check backups and Git history separately.
- Embedded URL credentials and common secret query parameters are rejected.
  Arbitrary query strings, bodies and unrecognized headers can still contain
  sensitive data. Responses may echo credentials. Review requests before sending.

## What stays local

- Silo reads `silo.local.json` from the working directory. The first explicit
  save creates the file. Saving writes all request definitions to a temporary
  file in the same directory and replaces the collection. Use one writer at a time.
- **The collection itself is plaintext.** Only protected header values
  are held separately. Keep `silo.local.json` out of version control and
  synced folders in every project.
- Responses live in memory. Silo has no telemetry or cloud backend. Sending a
  request contacts the API you specify, which can be local or remote. Silo
  connects directly and ignores system proxy settings.

## Development

The request model, storage and HTTP modules are independent of Ratatui. A
future desktop interface could reuse them. The terminal workflow is the
priority for V1.

Follow the general [Google Rust Style Guide](https://google.github.io/styleguide/rustguide.html)
and the [Rust Style Guide](https://doc.rust-lang.org/style-guide/). In review,
check module boundaries, borrowing, recoverable errors and tests for changed
behavior. Platform-specific Google rules apply only to their named codebases.

Run the core checks with stable Rust, rustfmt and Clippy installed.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
```

Standard tests use temporary directories, an in-memory credential store and
a loopback HTTP server. CI also runs the opt-in native test on each platform
with `cargo test --locked native_round_trip -- --ignored`. It creates, reads
and deletes a disposable entry in the OS credential store.

Linux CI tests real mouse reports, saving and terminal cleanup against the
release executable. To reproduce with Python 3.11 or newer, run
`python3 tests/terminal_smoke.py target/release/silo`. It reports first-frame
time and executable size to help compare builds on the same machine.

CI checks locked dependencies against RustSec and rejects unknown package
sources with `cargo deny --locked check advisories sources`. For a coverage
summary, install cargo-llvm-cov and run `cargo llvm-cov --locked --summary-only`.
Dependabot checks for Cargo and GitHub Actions updates weekly.

## License

[MIT](LICENSE)
