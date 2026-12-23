// SPDX-License-Identifier: AGPL-3.0-or-later
//! `allmend login <email address or domain>` (R-3.3.61, R-3.8.22): the server is looked up through
//! `/.well-known/allmend`, as the desktop sign-in does (R-3.6.173), and `GET /info` (R-3.8.20)
//! says whether it takes a password before one is sent. Against a real `allmend-server` (E5,
//! SQLite accounts, `SeaweedFS` store; Docker or Podman required, never skipped) and, for the
//! domain's own part, a small local web server playing the organisation's domain.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

use test_support::{Seaweed, Server};

const BIN: &str = env!("CARGO_BIN_EXE_allmend");
const EMAIL: &str = "owner@example.com";
const PASSWORD: &str = "correct horse battery";

/// `allmend login` with `args`, the keychain off and the user's files in `home`.
fn login(home: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .envs(test_support::no_user_data())
        .arg("login")
        .args(args)
        .env_remove("ALLMEND_EMAIL")
        .env("ALLMEND_KEYRING", "off")
        .env("XDG_CONFIG_HOME", home)
        .env("ALLMEND_PASSWORD", PASSWORD)
        .env("ALLMEND_LOG", "error")
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A request the domain's web server got: its first line and its body.
type Seen = Arc<Mutex<Vec<(String, String)>>>;

/// A web server on this computer answering each request with what `answer(first line)` gives
/// (status line and headers, then the body), recording what it got. Its `localhost:<port>` is
/// the organisation's domain.
fn domain(answer: impl Fn(&str) -> (String, String) + Send + 'static) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Seen::default();
    let record = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut length = 0;
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                if header.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = header.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let first = first.trim().to_owned();
            let (head, content) = answer(&first);
            record.lock().unwrap().push((first, text(&body)));
            let reply = format!(
                "{head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{content}",
                content.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (format!("localhost:{port}"), seen)
}

/// The JSON answer `body` with status 200.
fn json_answer(body: &str) -> (String, String) {
    (
        "HTTP/1.1 200 OK\r\nContent-Type: application/json".into(),
        body.into(),
    )
}

/// A port nothing listens on.
fn closed_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[test]
fn r_3_3_61_login_by_domain_or_email_finds_the_server() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, &format!("login-{}", std::process::id()));
    let url = server.url.clone();
    let _ = test_support::owner_with_vault(&url, EMAIL, PASSWORD, "Shared");
    let home = tempfile::tempdir().unwrap();

    // The server's own domain publishes its own address (R-3.8.22).
    let own = url.trim_start_matches("http://").to_owned();
    let signed = login(home.path(), &[&own, "--email", EMAIL]);
    let (out, err) = (text(&signed.stdout), text(&signed.stderr));
    assert!(signed.status.success(), "{out}{err}");
    assert!(
        out.starts_with(&format!("Logged in to {url} as device ")),
        "{out}"
    );
    assert!(
        err.contains(&format!("note: {own} names the server {url} ({own})")),
        "{err}"
    );
    assert!(test_support::error_log_lines(&err).is_empty(), "{err}");

    // An organisation's domain redirects to it; an email address there finds the same server.
    let target = format!("{url}/.well-known/allmend");
    let (org, seen) = domain(move |_| {
        (
            format!("HTTP/1.1 302 Found\r\nLocation: {target}"),
            String::new(),
        )
    });
    let at = format!("owner@{org}");
    let signed = login(home.path(), &[&at, "--email", EMAIL, "--json"]);
    let out = text(&signed.stdout);
    assert!(signed.status.success(), "{out}{}", text(&signed.stderr));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["server"], url.as_str());
    assert_eq!(asked(&seen), ["GET /.well-known/allmend HTTP/1.1"]);
    // The login is kept for the server found, not for the domain.
    let accounts = std::fs::read_to_string(home.path().join("allmend/accounts.json")).unwrap();
    assert!(accounts.contains(&url), "{accounts}");
    assert!(!accounts.contains(&org), "{accounts}");
    server.assert_no_error_lines();
}

/// Asserts that `allmend login` with `args` exits with `exit` and says `says` on stderr.
fn refused(home: &Path, args: &[&str], exit: i32, says: &str) {
    let o = login(home, args);
    let err = text(&o.stderr);
    assert_eq!(o.status.code(), Some(exit), "{args:?}: {err}");
    assert!(err.contains(says), "{args:?}: {err}");
    // A refusal is an expected outcome, never logged as an error (E9).
    assert!(
        test_support::error_log_lines(&err).is_empty(),
        "{args:?}: {err}"
    );
}

/// A domain whose `/.well-known/allmend` names a server at the domain itself, which answers
/// everything else with `rest`.
fn self_naming(rest: fn() -> (String, String)) -> (String, Seen) {
    let port = Arc::new(Mutex::new(String::new()));
    let me = Arc::clone(&port);
    let (org, seen) = domain(move |first| {
        if first.starts_with("GET /.well-known/allmend") {
            let here = me.lock().unwrap().clone();
            json_answer(&format!(r#"{{"server":"http://{here}/"}}"#))
        } else {
            rest()
        }
    });
    org.clone_into(&mut port.lock().unwrap());
    (org, seen)
}

/// The first lines of the requests `seen`.
fn asked(seen: &Seen) -> Vec<String> {
    seen.lock().unwrap().iter().map(|r| r.0.clone()).collect()
}

#[test]
fn r_3_3_61_a_domain_naming_no_server_or_out_of_reach_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let h = home.path();
    let (org, _) = domain(|_| ("HTTP/1.1 404 Not Found".into(), "nothing here".into()));
    let says = format!("no server is named at http://{org}/.well-known/allmend");
    refused(h, &[&org, "--email", EMAIL], 1, &says);

    let (org, _) = domain(|_| json_answer(r#"{"name":"not ours"}"#));
    refused(
        h,
        &[&org, "--email", EMAIL],
        1,
        "the document names no server",
    );

    // A domain naming a server over plain http on another computer gets no password (R-3.4.33).
    let (org, seen) = domain(|_| json_answer(r#"{"server":"http://sync.example.org"}"#));
    let says = format!("{org} names the server http://sync.example.org over plain http");
    refused(h, &[&org, "--email", EMAIL], 1, &says);
    assert_eq!(asked(&seen), ["GET /.well-known/allmend HTTP/1.1"]);
    // Nor one naming a server with a user name in its address, as the desktop sign-in refuses it.
    let (org, seen) = domain(|_| json_answer(r#"{"server":"https://ann@sync.example.org"}"#));
    let says = format!("{org} names the server https://ann@sync.example.org with a user name");
    refused(h, &[&org, "--email", EMAIL], 1, &says);
    assert_eq!(asked(&seen), ["GET /.well-known/allmend HTTP/1.1"]);
    // Nor one naming an address that does not parse, refused as that and not as something else.
    for bad in ["https://sync.example.org:99999", "https://sync example.org"] {
        let (org, seen) = domain(move |_| json_answer(&format!(r#"{{"server":"{bad}"}}"#)));
        let says = format!("{org} names the server {bad} at an address that is not a server's URL");
        refused(h, &[&org, "--email", EMAIL], 1, &says);
        assert_eq!(asked(&seen), ["GET /.well-known/allmend HTTP/1.1"]);
    }

    let away = format!("localhost:{}", closed_port());
    refused(h, &[&away, "--email", EMAIL], 6, "cannot reach");
    let says = "is not an email address or a domain";
    refused(h, &["not an address", "--email", EMAIL], 1, says);
    // Without an email given, too: the text is refused before an email is asked for.
    refused(h, &["not an address"], 1, says);
    assert!(!h.join("allmend/accounts.json").exists());
}

#[test]
fn r_3_8_20_a_server_without_password_sign_in_never_gets_the_password() {
    let home = tempfile::tempdir().unwrap();
    let (org, seen) = self_naming(|| {
        json_answer(
            r#"{"name":"Elsewhere","url":"http://elsewhere","signup":"invite","sign_in":["oidc"],"limits":{"vaults_per_account":null,"members_per_vault":null,"file_bytes":1}}"#,
        )
    });
    let says = format!("http://{org} does not sign in with a password (it offers: oidc)");
    refused(home.path(), &[&org, "--email", EMAIL], 1, &says);
    assert_eq!(
        asked(&seen),
        ["GET /.well-known/allmend HTTP/1.1", "GET /info HTTP/1.1"]
    );
}

#[test]
fn r_3_3_61_an_email_address_given_is_the_account_s_email() {
    let home = tempfile::tempdir().unwrap();
    // An older server: no `/info`, and this password is wrong.
    let (org, seen) = self_naming(|| {
        (
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json".into(),
            r#"{"title":"Wrong email or password."}"#.into(),
        )
    });
    let at = format!("ann@{org}");
    refused(home.path(), &[&at], 1, "Wrong email or password.");
    let sent = seen
        .lock()
        .unwrap()
        .iter()
        .find(|r| r.0.starts_with("POST /auth/login"))
        .map(|r| r.1.clone())
        .expect("the login was sent");
    let body: serde_json::Value = serde_json::from_str(&sent).unwrap();
    assert_eq!(body["email"], at.as_str());
    // Without one given, a bare domain asks for the email, before any request.
    let before = asked(&seen).len();
    refused(home.path(), &[&org], 2, "give --email");
    assert_eq!(asked(&seen).len(), before);
}
