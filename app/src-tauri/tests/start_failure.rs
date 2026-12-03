// SPDX-License-Identifier: AGPL-3.0-or-later
//! The "couldn't start" message (R-3.6.139) in the real program: a debug build told to fail
//! creating its window (`ALLMEND_DEBUG_FAIL_START`) shows the native message box on an X server
//! and waits for it to be answered, logs the failure once, and starts nothing else.
//!
//! The box is a GTK dialog no `WebDriver` can reach, so the test watches the X server's screen
//! instead: Xvfb with `-fbdir` keeps its framebuffer in a file, the root window is black (`-br`)
//! and no window manager runs, so the first lit pixels are the box's (the main window is never
//! created on this path). That the box is the start-failure message, in the system's language,
//! with the help page, is pinned by the unit tests of `start.rs`; this test pins that the real
//! program gets there and shows it, and that answering it (a real Escape key press through XTEST,
//! closing the box as "Close" does) ends the program with exit code 1. Linux only: Xvfb is the
//! gate's (CI installs it).

#![cfg(target_os = "linux")]
#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use vault_app::start::FORCE_FAILURE_VAR;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ConnectionExt as _, InputFocus, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, MapState, WindowClass,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::wrapper::ConnectionExt as _;

/// How long the program may take to show the box (a debug build, under coverage too).
const SHOW_WITHIN: Duration = Duration::from_secs(60);

/// How long the program may take to end once the box is answered.
const END_WITHIN: Duration = Duration::from_secs(20);

/// The X keysym of Escape.
const XK_ESCAPE: u32 = 0xff1b;

/// Presses Escape in the message box on `display`: the box is the only mapped window (no window
/// manager runs), so it is given the keyboard focus and the key goes to it as a real key press.
fn answer_with_escape(display: &str) {
    let (conn, screen) = x11rb::connect(Some(display)).unwrap();
    let root = conn.setup().roots[screen].root;
    let setup = conn.setup();
    let (first, last) = (setup.min_keycode, setup.max_keycode);
    let mapping = conn
        .get_keyboard_mapping(first, last - first + 1)
        .unwrap()
        .reply()
        .unwrap();
    let per = usize::from(mapping.keysyms_per_keycode);
    let escape = mapping
        .keysyms
        .chunks(per)
        .position(|syms| syms.contains(&XK_ESCAPE))
        .map(|i| first + u8::try_from(i).unwrap())
        .expect("the keyboard has an Escape key");
    let windows = conn.query_tree(root).unwrap().reply().unwrap().children;
    let shown: Vec<_> = windows
        .into_iter()
        .filter(|w| {
            let a = conn.get_window_attributes(*w).unwrap().reply().unwrap();
            a.map_state == MapState::VIEWABLE && a.class == WindowClass::INPUT_OUTPUT
        })
        .collect();
    assert_eq!(shown.len(), 1, "one window on the screen, the box");
    conn.set_input_focus(InputFocus::POINTER_ROOT, shown[0], x11rb::CURRENT_TIME)
        .unwrap();
    conn.sync().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    for kind in [KEY_PRESS_EVENT, KEY_RELEASE_EVENT] {
        conn.xtest_fake_input(kind, escape, x11rb::CURRENT_TIME, root, 0, 0, 0)
            .unwrap();
    }
    conn.sync().unwrap();
}

/// Kills the process when dropped, so a failed assertion leaves nothing running.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// An Xvfb of its own (a free display number, chosen by Xvfb), its screen in `fbdir`.
fn xvfb(fbdir: &std::path::Path) -> (Running, String) {
    let mut server = Command::new("Xvfb")
        .args([
            "-displayfd",
            "1",
            "-screen",
            "0",
            "800x600x24",
            "-br",
            "-nolisten",
            "tcp",
            "-fbdir",
        ])
        .arg(fbdir)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("Xvfb is needed for this test (`make setup` installs it): {e}"));
    let mut number = String::new();
    let mut out = server.stdout.take().unwrap();
    let mut byte = [0u8; 1];
    while out.read(&mut byte).unwrap() == 1 && byte[0] != b'\n' {
        number.push(char::from(byte[0]));
    }
    assert!(!number.is_empty(), "Xvfb named no display");
    (Running(server), format!(":{number}"))
}

/// How many bytes of the screen's pixels are not black, read from Xvfb's XWD framebuffer file.
fn lit_bytes(screen: &std::path::Path) -> usize {
    let Ok(bytes) = std::fs::read(screen) else {
        return 0;
    };
    let field = |i: usize| -> usize {
        bytes
            .get(i * 4..i * 4 + 4)
            .map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    // XWD header: header_size is field 0, ncolors field 19; a colormap entry is 12 bytes.
    let start = field(0) + field(19) * 12;
    bytes
        .get(start..)
        .map_or(0, |pixels| pixels.iter().filter(|b| **b != 0).count())
}

/// The log without its terminal colours (`ESC [ … m`).
fn without_colours(log: &str) -> String {
    let mut out = String::with_capacity(log.len());
    let mut chars = log.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            chars.by_ref().find(|c| *c == 'm');
        } else {
            out.push(c);
        }
    }
    out
}

#[test]
fn r_3_6_139_a_window_that_cant_be_created_shows_the_native_message_and_starts_nothing() {
    let scratch = tempfile::tempdir().unwrap();
    let fbdir = scratch.path().join("fb");
    let config = scratch.path().join("config");
    let folder = scratch.path().join("folder");
    for dir in [&fbdir, &config, &folder] {
        std::fs::create_dir(dir).unwrap();
    }
    let (_server, display) = xvfb(&fbdir);
    let screen = fbdir.join("Xvfb_screen0");
    assert_eq!(
        lit_bytes(&screen),
        0,
        "the screen is black before the app starts"
    );

    let mut app = Running(
        Command::new(env!("CARGO_BIN_EXE_allmend-app"))
            .arg(&folder)
            .env(FORCE_FAILURE_VAR, "1")
            .env("DISPLAY", &display)
            .env_remove("WAYLAND_DISPLAY")
            .env("XDG_CONFIG_HOME", &config)
            .env("XDG_DATA_HOME", scratch.path().join("data"))
            .env("LANG", "de_CH.UTF-8")
            .env_remove("LC_ALL")
            .env_remove("LC_MESSAGES")
            .env_remove("LANGUAGE")
            .env_remove("ALLMEND_LOG")
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );

    let started = Instant::now();
    while lit_bytes(&screen) < 10_000 {
        assert!(
            app.0.try_wait().unwrap().is_none(),
            "the app ended without showing the message"
        );
        assert!(
            started.elapsed() < SHOW_WITHIN,
            "no message box on the screen"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    // The box waits for an answer: the app is still running, with the message up.
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        app.0.try_wait().unwrap().is_none(),
        "the app did not wait for the answer"
    );

    // Answering the box ("Close", here Escape) ends the app with exit code 1.
    answer_with_escape(&display);
    let ended = Instant::now();
    let status = loop {
        if let Some(status) = app.0.try_wait().unwrap() {
            break status;
        }
        assert!(
            ended.elapsed() < END_WITHIN,
            "the app kept running after the message was answered"
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(status.code(), Some(1), "{status}");
    let mut raw = String::new();
    app.0
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut raw)
        .unwrap();
    let log = without_colours(&raw);
    let errors = test_support::error_log_lines(&log);
    assert_eq!(errors.len(), 1, "{log}");
    assert!(errors[0].contains("the app could not start"), "{log}");
    assert!(errors[0].contains("cause=\"window\""), "{log}");
    assert!(errors[0].contains("locale=\"de-CH\""), "{log}");
    // Nothing else started: the folder named on the command line was not made a vault, and no
    // folder was remembered.
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    assert!(!config.join("app.allmend").join("mounts.json").exists());
}
