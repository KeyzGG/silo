//! HTTP transport shared by the terminal and any future frontends.

use std::time::{Duration, Instant};

use reqwest::header::{CONTENT_LENGTH, HOST, HeaderName, TRANSFER_ENCODING};
use reqwest::redirect::Policy;
use reqwest::{Client, RequestBuilder, StatusCode, Url};

use crate::credentials::{self, Native, Secrets};
use crate::request::Request;

const BODY_LIMIT: usize = 256 * 1024;

pub(crate) struct Response {
    pub(crate) status: StatusCode,
    pub(crate) elapsed: Duration,
    pub(crate) headers: String,
    pub(crate) body: Vec<u8>,
    pub(crate) truncated: bool,
}

pub(crate) fn client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .no_proxy()
        .build()
}

/// Validate before dispatch so malformed headers never result in a partial request.
pub(crate) fn prepare(client: &Client, request: &Request) -> Result<RequestBuilder, String> {
    prepare_with(client, request, &Native)
}

fn prepare_with(
    client: &Client,
    request: &Request,
    store: &impl Secrets,
) -> Result<RequestBuilder, String> {
    let url = Url::parse(request.url.trim()).map_err(|error| format!("Invalid URL: {error}"))?;
    credentials::check_url(&url).map_err(|error| error.to_string())?;
    let mut builder = client.request(request.method.into(), url.clone());
    for (index, line) in request.headers.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let invalid = || format!("Expected a valid Name: value on header line {}", index + 1);
        let (name, value) = line.split_once(':').ok_or_else(invalid)?;
        let name = HeaderName::from_bytes(name.trim().as_bytes()).map_err(|_| invalid())?;
        if name == HOST || name == CONTENT_LENGTH || name == TRANSFER_ENCODING {
            return Err(format!("Silo sets {name} automatically"));
        }
        let value = credentials::resolve(store, &url, &name, value.trim())
            .map_err(|error| format!("Header {}: {error}", index + 1))?;
        builder = builder.header(name, value);
    }
    if !request.body.is_empty() {
        builder = builder.body(request.body.clone());
    }
    Ok(builder)
}

pub(crate) async fn send(builder: RequestBuilder) -> Result<Response, reqwest::Error> {
    use std::fmt::Write;

    let start = Instant::now();
    let mut response = builder.send().await?;
    let mut headers = String::new();
    for (name, value) in response.headers() {
        let value = String::from_utf8_lossy(value.as_bytes());
        writeln!(headers, "{name}: {value}").expect("writing to a String cannot fail");
    }

    // Enforce this while streaming, even for peers that omit Content-Length.
    let mut body = Vec::new();
    let mut truncated = false;
    while let Some(chunk) = response.chunk().await? {
        let remaining = BODY_LIMIT - body.len();
        body.extend_from_slice(&chunk[..remaining.min(chunk.len())]);
        if chunk.len() > remaining {
            truncated = true;
            break;
        }
    }
    Ok(Response {
        status: response.status(),
        elapsed: start.elapsed(),
        headers,
        body,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::net::TcpListener;
    use std::thread;

    use tokio::runtime::Builder;

    use super::*;
    use crate::request::Method;

    #[test]
    fn rejects_invalid_input_before_sending() -> Result<(), Box<dyn Error>> {
        let client = client()?;
        let mut request = Request {
            url: "file:///tmp/data".into(),
            ..Request::default()
        };
        assert!(prepare(&client, &request).is_err());
        request.url = "http://localhost".into();
        for headers in [
            "Bad Header",
            "X: a\rb",
            "content-length: 3",
            "Transfer-Encoding: chunked",
        ] {
            request.headers = headers.into();
            assert!(prepare(&client, &request).is_err(), "accepted {headers:?}");
        }
        Ok(())
    }

    #[test]
    fn sends_custom_request_and_bounds_error_response() -> Result<(), Box<dyn Error>> {
        use std::io::{self, BufRead, BufReader, Read, Write};

        let server = TcpListener::bind("127.0.0.1:0")?;
        let request = Request {
            url: format!("http://{}/items?q=1", server.local_addr()?),
            method: Method::Patch,
            headers: "X-Test: a:b".into(),
            body: "hello".into(),
            ..Request::default()
        };
        let builder = prepare(&client()?, &request)?;
        let peer = thread::spawn(move || -> io::Result<()> {
            let (mut socket, _) = server.accept()?;
            socket.set_read_timeout(Some(Duration::from_secs(5)))?;
            let mut reader = BufReader::new(&socket);
            let mut headers = String::new();
            while reader.read_line(&mut headers)? > 0 && !headers.ends_with("\r\n\r\n") {}
            assert!(
                headers.starts_with("PATCH /items?q=1 HTTP/1.1\r\n"),
                "{headers}"
            );
            assert!(headers.contains("x-test: a:b\r\n"), "{headers}");
            let mut body = [0; 5];
            reader.read_exact(&mut body)?;
            assert_eq!(&body, b"hello");
            socket.write_all(b"HTTP/1.1 422 Error\r\nX-Reason: invalid\r\n\r\n")?;
            socket.write_all(&vec![b'x'; BODY_LIMIT + 1])
        });
        let response = Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(send(builder))?;
        peer.join().expect("server thread panicked")?;
        assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(response.headers.contains("x-reason: invalid"));
        assert!(response.truncated);
        assert_eq!(response.body.len(), BODY_LIMIT);
        Ok(())
    }

    #[test]
    fn secrets_are_scoped_to_the_origin_and_header() -> Result<(), Box<dyn Error>> {
        use crate::credentials::tests::Memory;

        let client = client()?;
        let store = Memory::default();
        let mut request = Request {
            url: "https://example.org:443/".into(),
            ..Request::default()
        };
        credentials::insert(&store, &mut request, "X-Custom: private-token")?;
        assert!(!request.headers.contains("private-token"));
        request.url = "https://example.org/other".into();
        let outgoing = prepare_with(&client, &request, &store)?.build()?;
        assert_eq!(outgoing.headers()["x-custom"], "private-token");
        assert!(outgoing.headers()["x-custom"].is_sensitive());
        assert!(!format!("{outgoing:?}").contains("private-token"));

        for url in [
            "https://example.net",
            "http://example.org",
            "https://example.org:8443",
        ] {
            request.url = url.into();
            assert!(prepare_with(&client, &request, &store).is_err(), "{url}");
        }
        request.url = "https://example.org/".into();
        request.headers = request.headers.replace("x-custom", "other");
        assert!(prepare_with(&client, &request, &store).is_err());
        request.headers = "X-Custom: {{silo:bad}}".into();
        assert!(prepare_with(&client, &request, &store).is_err());
        Ok(())
    }
}
