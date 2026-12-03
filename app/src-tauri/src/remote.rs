// SPDX-License-Identifier: AGPL-3.0-or-later
//! Loading a remote image a note embeds (`![alt](https://…)`), only when the user asks for it
//! with "Load image from <host>" (R-3.6.36). The shell fetches the bytes and hands them to the
//! webview, which shows them from a `blob:` URL, so the desktop content security policy keeps
//! `img-src 'self' data: blob:` and the page itself never reaches another origin. Only `https`
//! addresses are fetched, every redirect must stay on `https`, the answer must say it is an
//! image (`Content-Type: image/…`) and may be at most 32 MiB.

use std::path::Path;
use std::time::Duration;

use reqwest::redirect::{Attempt, Policy};
use reqwest::{Client, Url};
use tauri::State;
use tauri::ipc::Response;
use vault_core::session::{ApiError, MAX_ATTACHMENT_BYTES};

use crate::attach::FileOpener;

/// The largest remote image the shell loads: as large as an attachment may be (R-3.10.9).
pub const MAX_REMOTE_IMAGE_BYTES: usize = MAX_ATTACHMENT_BYTES;

/// How long one load may take, connecting, redirects and reading the whole image together.
pub const REMOTE_IMAGE_TIMEOUT: Duration = Duration::from_secs(30);

/// How many redirects a load follows.
pub const MAX_REDIRECTS: usize = 5;

/// The address of a remote image, if the shell may fetch it: an absolute `scheme` URL with a host.
///
/// # Errors
/// `invalid` (field `url`) for anything else.
pub fn remote_image_url(raw: &str, scheme: &str) -> Result<Url, ApiError> {
    let refused = || ApiError {
        field: Some("url"),
        ..ApiError::invalid(format!("only {scheme} images are loaded"))
    };
    let url = Url::parse(raw).map_err(|_| refused())?;
    if url.scheme() != scheme || url.host_str().is_none_or(str::is_empty) {
        return Err(refused());
    }
    Ok(url)
}

/// Whether a redirect is followed: to the same scheme only, and at most [`MAX_REDIRECTS`].
fn follow(scheme: &'static str) -> Policy {
    Policy::custom(move |attempt: Attempt| {
        if attempt.previous().len() > MAX_REDIRECTS || attempt.url().scheme() != scheme {
            attempt.stop()
        } else {
            attempt.follow()
        }
    })
}

/// Fetches remote images over one scheme (`https` in the app; the tests use a local `http`
/// server to drive the same checks).
pub struct RemoteImages {
    client: Client,
    scheme: &'static str,
}

impl RemoteImages {
    /// A fetcher of `scheme` URLs, each load taking at most [`REMOTE_IMAGE_TIMEOUT`].
    ///
    /// # Errors
    /// `internal` when the HTTP client can't be built (no TLS backend).
    pub fn new(scheme: &'static str) -> Result<Self, ApiError> {
        Self::with_timeout(scheme, REMOTE_IMAGE_TIMEOUT)
    }

    /// A fetcher of `scheme` URLs whose loads stop after `timeout`, the whole load counted:
    /// connecting, every redirect and the image's last byte (the async client's timeout; the
    /// blocking one's starts again for each read, so a server trickling the image kept it going).
    ///
    /// # Errors
    /// `internal` when the HTTP client can't be built (no TLS backend).
    pub fn with_timeout(scheme: &'static str, timeout: Duration) -> Result<Self, ApiError> {
        let client = Client::builder()
            .redirect(follow(scheme))
            .timeout(timeout)
            .build()
            .map_err(|e| ApiError::internal(format!("http client: {e}")))?;
        Ok(Self { client, scheme })
    }

    /// The image's bytes and media type.
    ///
    /// # Errors
    /// `invalid` with field `url` for an address that isn't this scheme's; `unavailable` when
    /// the server can't be reached or doesn't answer with the image (an error status, or a
    /// redirect it won't follow); `invalid` with field `contentType` when the answer isn't an
    /// image; `invalid` with field `bytes` when it is larger than [`MAX_REMOTE_IMAGE_BYTES`].
    pub async fn fetch(&self, raw: &str) -> Result<(Vec<u8>, String), ApiError> {
        let url = remote_image_url(raw, self.scheme)?;
        let unavailable = |e: reqwest::Error| ApiError::unavailable(format!("remote image: {e}"));
        let mut response = self
            .client
            .get(url)
            .header(reqwest::header::ACCEPT, "image/*")
            .send()
            .await
            .map_err(unavailable)?;
        let status = response.status();
        if !status.is_success() {
            return Err(ApiError::unavailable(format!(
                "remote image: status {status}"
            )));
        }
        let media = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map_or_else(String::new, |v| {
                v.split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase()
            });
        if !media.starts_with("image/") || media.len() == "image/".len() {
            return Err(ApiError {
                field: Some("contentType"),
                ..ApiError::invalid("the remote file is not an image")
            });
        }
        let too_large = || ApiError {
            field: Some("bytes"),
            ..ApiError::invalid("the remote image is larger than 32 MiB")
        };
        if response
            .content_length()
            .is_some_and(|n| n > MAX_REMOTE_IMAGE_BYTES as u64)
        {
            return Err(too_large());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(unavailable)? {
            if bytes.len() + chunk.len() > MAX_REMOTE_IMAGE_BYTES {
                return Err(too_large());
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok((bytes, media))
    }
}

/// Loads a remote `https` image a note embeds, after the user asked for it (R-3.6.36), as an
/// `ArrayBuffer`: the media type (ASCII), a line feed, then the image's bytes; the webview shows
/// them from a `blob:` URL of that type (an SVG needs its type to show).
///
/// # Errors
/// As [`RemoteImages::fetch`].
#[tauri::command]
pub async fn fetch_remote_image(url: String) -> Result<Response, ApiError> {
    let (bytes, media) = RemoteImages::new("https")?.fetch(&url).await?;
    let mut body = Vec::with_capacity(media.len() + 1 + bytes.len());
    body.extend_from_slice(media.as_bytes());
    body.push(b'\n');
    body.extend_from_slice(&bytes);
    Ok(Response::new(body))
}

/// The address of a web link the shell may hand to the system browser: an absolute `http` or
/// `https` URL with a host (R-3.6.13). Nothing else is opened: a `file:` or `javascript:`
/// address someone synced into a shared vault must not run anything on a click.
///
/// # Errors
/// `invalid` (field `url`) for anything else.
pub fn web_link_url(raw: &str) -> Result<Url, ApiError> {
    remote_image_url(raw, "https")
        .or_else(|_| remote_image_url(raw, "http"))
        .map_err(|_| ApiError {
            field: Some("url"),
            ..ApiError::invalid("only http and https addresses are opened")
        })
}

/// Opens a web link in a task's title in the system browser, after the user clicked it
/// (R-3.6.13): only an `http` or `https` address ([`web_link_url`]), through the same system
/// opener as an attachment, which tests replace so nothing is launched.
///
/// # Errors
/// As [`web_link_url`]; `io` when the system could not open it.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn open_web_link(opener: State<'_, FileOpener>, url: String) -> Result<(), ApiError> {
    let url = web_link_url(&url)?;
    opener
        .open(Path::new(url.as_str()))
        .map_err(|e| ApiError::io(format!("could not open the link: {e}")))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Instant;

    use super::*;

    /// A local HTTP server answering each request with the next of `answers` (raw head, body).
    fn serve(answers: Vec<(String, Vec<u8>)>) -> String {
        serve_at(|_| answers)
    }

    /// [`serve`], with the answers made knowing the server's own address.
    fn serve_at(answers: impl FnOnce(&str) -> Vec<(String, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = format!("http://{}", listener.local_addr().expect("address"));
        let answers = answers(&address);
        thread::spawn(move || {
            for (head, body) in answers {
                let Some(mut stream) = next_request(&listener) else {
                    return;
                };
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        address
    }

    /// The next connection, once its request's head has been read.
    fn next_request(listener: &TcpListener) -> Option<std::net::TcpStream> {
        let (stream, _) = listener.accept().ok()?;
        let mut reader = BufReader::new(stream.try_clone().expect("clone"));
        let mut line = String::new();
        while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
            line.clear();
        }
        Some(stream)
    }

    fn ok(media: &str, body: &[u8]) -> (String, Vec<u8>) {
        (
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {media}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            ),
            body.to_vec(),
        )
    }

    /// Loads `raw` with `images`, as the command does on the app's async runtime.
    fn load(images: &RemoteImages, raw: &str) -> Result<(Vec<u8>, String), ApiError> {
        tauri::async_runtime::block_on(images.fetch(raw))
    }

    /// An `http` fetcher whose `fetch` runs to the end, as [`load`] does.
    struct Http(RemoteImages);

    impl Http {
        fn fetch(&self, raw: &str) -> Result<(Vec<u8>, String), ApiError> {
            load(&self.0, raw)
        }
    }

    fn http() -> Http {
        Http(RemoteImages::new("http").expect("client"))
    }

    fn redirect(to: &str) -> (String, Vec<u8>) {
        (
            format!(
                "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            ),
            Vec::new(),
        )
    }

    #[test]
    fn r_3_6_36_only_https_addresses_with_a_host_are_fetched() {
        assert!(remote_image_url("https://example.com/a.png", "https").is_ok());
        for raw in [
            "http://example.com/a.png",
            "file:///etc/passwd",
            "data:image/png;base64,AAAA",
            "javascript:alert(1)",
            "//example.com/a.png",
            "not a url",
        ] {
            let error = remote_image_url(raw, "https").expect_err(raw);
            assert_eq!((error.code, error.field), ("invalid", Some("url")), "{raw}");
        }
        let error = load(
            &RemoteImages::new("https").expect("client"),
            "http://127.0.0.1:9/a.png",
        )
        .expect_err("http refused before any request");
        assert_eq!(error.field, Some("url"));
    }

    #[test]
    fn r_3_6_13_only_http_and_https_web_links_are_opened() {
        for raw in ["https://example.com/a?b=1#c", "http://example.com/"] {
            assert_eq!(web_link_url(raw).expect(raw).as_str(), raw);
        }
        for raw in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "mailto:sam@example.com",
            "ftp://example.com/a",
            "//example.com/a",
            "not a url",
        ] {
            let error = web_link_url(raw).expect_err(raw);
            assert_eq!((error.code, error.field), ("invalid", Some("url")), "{raw}");
        }
    }

    #[test]
    fn r_3_6_36_loads_an_image_and_says_its_type() -> Result<(), ApiError> {
        let png = [0x89, b'P', b'N', b'G'];
        let base = serve(vec![ok("image/png; charset=binary", &png)]);
        let (bytes, media) = http().fetch(&format!("{base}/a.png"))?;
        assert_eq!((bytes, media.as_str()), (png.to_vec(), "image/png"));
        Ok(())
    }

    #[test]
    fn r_3_6_36_refuses_what_is_not_an_image() {
        let base = serve(vec![
            ok("text/html", b"<script></script>"),
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\n".to_owned(),
                b"x".to_vec(),
            ),
            ok("image/", b"x"),
        ]);
        for _ in 0..3 {
            let error = http()
                .fetch(&format!("{base}/a"))
                .expect_err("not an image");
            assert_eq!((error.code, error.field), ("invalid", Some("contentType")));
        }
    }

    #[test]
    fn r_3_6_36_refuses_an_image_over_32_mib_by_its_length_or_its_bytes() {
        let over = MAX_REMOTE_IMAGE_BYTES + 1;
        let base = serve(vec![
            (
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {over}\r\nConnection: close\r\n\r\n"
                ),
                Vec::new(),
            ),
            (
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nConnection: close\r\n\r\n"
                    .to_owned(),
                vec![0; over],
            ),
        ]);
        for _ in 0..2 {
            let error = http()
                .fetch(&format!("{base}/big.png"))
                .expect_err("too large");
            assert_eq!((error.code, error.field), ("invalid", Some("bytes")));
        }
    }

    #[test]
    fn r_3_6_36_an_error_status_or_a_redirect_off_the_scheme_is_unavailable() {
        let base = serve(vec![
            ("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(), Vec::new()),
            (
                "HTTP/1.1 302 Found\r\nLocation: ftp://example.com/a.png\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
                Vec::new(),
            ),
        ]);
        for _ in 0..2 {
            let error = http()
                .fetch(&format!("{base}/a.png"))
                .expect_err("no image");
            assert_eq!(error.code, "unavailable");
        }
    }

    #[test]
    fn r_3_6_36_follows_a_redirect_on_the_same_scheme() -> Result<(), ApiError> {
        // The redirect points at a second server, over the same scheme.
        let target = serve(vec![ok("image/gif", b"GIF89a")]);
        let first = serve(vec![(
            format!(
                "HTTP/1.1 301 Moved\r\nLocation: {target}/b.gif\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            ),
            Vec::new(),
        )]);
        let (bytes, media) = http().fetch(&format!("{first}/a.gif"))?;
        assert_eq!(
            (bytes.as_slice(), media.as_str()),
            (&b"GIF89a"[..], "image/gif")
        );
        Ok(())
    }

    #[test]
    fn r_3_6_36_follows_at_most_five_redirects() -> Result<(), ApiError> {
        // A chain of exactly MAX_REDIRECTS redirects on one server, then the image.
        let chain = |extra: usize| {
            serve_at(|base| {
                let hops = MAX_REDIRECTS + extra;
                let mut answers: Vec<_> = (1..=hops)
                    .map(|i| redirect(&format!("{base}/hop{i}.png")))
                    .collect();
                answers.push(ok("image/png", b"PNG"));
                answers
            })
        };
        let base = chain(0);
        let (bytes, _) = http().fetch(&format!("{base}/a.png"))?;
        assert_eq!(bytes, b"PNG");
        // One more is not followed: the load is unavailable.
        let base = chain(1);
        let error = http()
            .fetch(&format!("{base}/a.png"))
            .expect_err("too many redirects");
        assert_eq!(error.code, "unavailable");
        Ok(())
    }

    #[test]
    fn r_3_6_36_the_time_limit_covers_the_whole_load() {
        // Regression: the limit started again for each read, so a server sending the image a
        // byte at a time, each sooner than the limit, kept the load going far past it.
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        thread::spawn(move || {
            let Some(mut stream) = next_request(&listener) else {
                return;
            };
            let head = "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 20\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(head.as_bytes());
            for _ in 0..20 {
                if stream
                    .write_all(b"x")
                    .and_then(|()| stream.flush())
                    .is_err()
                {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
        });
        let images =
            RemoteImages::with_timeout("http", Duration::from_millis(400)).expect("client");
        let started = Instant::now();
        let error = load(&images, &format!("{base}/slow.png")).expect_err("stopped at the limit");
        assert_eq!(error.code, "unavailable");
        assert!(
            started.elapsed() < Duration::from_millis(1500),
            "{:?}",
            started.elapsed()
        );
    }
}
