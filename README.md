# Silo

Silo is a local HTTP client written in Rust. V1 runs in the terminal. You can build
a collection of requests alongside a project, send them to an API, and inspect
the results without an account, a background service, or cloud sync.

## Run it

Use stable Rust with Cargo and a terminal at least 68 columns wide and 20 rows
tall. Building the TLS dependencies may require a C compiler and CMake.

```sh
cargo run --locked --release
```

To use Silo from other directories, run `cargo install --locked --path .` and
start `silo` in the project where you want to keep your requests.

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

## Keys

| In browse mode | Action |
| --- | --- |
| ↑ / ↓ | Select a request |
| n / d | Create a request or confirm deletion with **y** |
| Tab / Shift+Tab | Move between name, URL, headers and body |
| i / m | Edit the selected field or cycle the HTTP method |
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

## What stays local

- Silo reads `silo.local.json` from the working directory. The first explicit
  save creates the file. Saving writes all request definitions to a temporary
  file in the same directory and replaces the collection. Use one writer at a time.
- **Saved requests are plaintext.** URLs, headers and bodies may contain
  credentials. Keep the file out of version control and synced folders. Add
  `silo.local.json` to the ignore rules of other projects where you run Silo.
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

Run the same checks as CI with stable Rust, rustfmt and Clippy installed.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
```

Tests use temporary directories and a loopback HTTP server. They require no API
account or external service.

## License

[MIT](LICENSE)
