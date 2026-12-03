// SPDX-License-Identifier: AGPL-3.0-or-later
//! This computer, as the vault's device stamp records it beside the device (R-3.3.116,
//! R-3.1.86): a machine id, so that two user accounts of one computer that share a vault
//! folder take each other's state as this computer's, and its name, so that `OneDrive`'s
//! conflict copies (`Note-<computer name>.md`) are told from ordinary names.
//!
//! The machine id comes from the operating system, readable without privileges:
//! `/etc/machine-id` (else `/var/lib/dbus/machine-id`) on Linux, the `IOPlatformUUID` that
//! `ioreg` prints on macOS, the registry's `MachineGuid` that `reg query` prints on Windows. It
//! is kept only as a keyed hash, as machine-id(5) asks of applications, since `.allmend/local/`
//! may be synced. Reading it runs a program on macOS and Windows, so it is read once per
//! process. No crate is added for it (E6): the two programs ship with the systems.

use sha2::{Digest, Sha256};

/// The most computer names a stamp keeps: the latest ones.
pub const MAX_NAMES: usize = 16;

/// This computer as a stamp names it: its machine (a keyed hash of the operating system's
/// machine id) and its name. Either may be unknown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Computer {
    machine: Option<String>,
    name: Option<String>,
}

impl Computer {
    /// A computer with the operating system's machine id `machine_id` (kept only hashed) and
    /// the name `name` (its first DNS label; one `OneDrive` could not put in a file name is
    /// dropped).
    #[must_use]
    pub fn new(machine_id: Option<&str>, name: Option<&str>) -> Self {
        let machine = machine_id
            .map(str::trim)
            .filter(|m| !m.is_empty() && *m != "uninitialized")
            .map(|m| {
                let mut hash = Sha256::new();
                hash.update(b"allmend machine\0");
                hash.update(m.as_bytes());
                hex::encode(&hash.finalize()[..16])
            });
        let name = name
            .map(|n| n.trim().split('.').next().unwrap_or_default().to_owned())
            .filter(|n| is_computer_name(n));
        Self { machine, name }
    }

    /// The machine, hashed; `None` when the system named none.
    #[must_use]
    pub fn machine(&self) -> Option<&str> {
        self.machine.as_deref()
    }

    /// The computer's name; `None` when the system named none.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
}

/// Whether `name` has the shape of a computer name in a `OneDrive` copy's name (`{host}`,
/// R-3.1.86): 1 to 63 ASCII letters, digits or `-`.
#[must_use]
pub fn is_computer_name(name: &str) -> bool {
    (1..=63).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// `names` with `name` as the latest, each name once (equal in any case: the latest kept),
/// only names of a computer name's shape, and at most [`MAX_NAMES`], the latest.
#[must_use]
pub fn with_name(names: &[String], name: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in names.iter().map(String::as_str).chain(name) {
        if is_computer_name(n) {
            out.retain(|kept| !kept.eq_ignore_ascii_case(n));
            out.push(n.to_owned());
        }
    }
    let extra = out.len().saturating_sub(MAX_NAMES);
    out.drain(..extra);
    out
}

/// The `IOPlatformUUID` in what `ioreg -rd1 -c IOPlatformExpertDevice` prints.
#[must_use]
pub fn parse_ioreg(text: &str) -> Option<&str> {
    let line = text.lines().find(|l| l.contains("\"IOPlatformUUID\""))?;
    let value = line.split('=').nth(1)?.trim().trim_matches('"');
    (!value.is_empty()).then_some(value)
}

/// The `MachineGuid` in what `reg query HKLM\SOFTWARE\Microsoft\Cryptography /v MachineGuid`
/// prints (`    MachineGuid    REG_SZ    <guid>`).
#[must_use]
pub fn parse_reg_query(text: &str) -> Option<&str> {
    let line = text
        .lines()
        .find(|l| l.split_whitespace().next() == Some("MachineGuid"))?;
    let mut words = line.split_whitespace().skip(1);
    if words.next() != Some("REG_SZ") {
        return None;
    }
    words.next()
}

/// The operating system's machine id, read without privileges; `None` where there is none.
#[cfg(not(target_arch = "wasm32"))]
fn machine_id() -> Option<String> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        ["/etc/machine-id", "/var/lib/dbus/machine-id"]
            .iter()
            .find_map(|p| std::fs::read_to_string(p).ok())
    }
    #[cfg(target_vendor = "apple")]
    {
        let out = output(std::process::Command::new("/usr/sbin/ioreg").args([
            "-rd1",
            "-c",
            "IOPlatformExpertDevice",
        ]))?;
        parse_ioreg(&out).map(str::to_owned)
    }
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot")?;
        let reg = std::path::Path::new(&root).join("System32").join("reg.exe");
        let out = output(std::process::Command::new(reg).args([
            "query",
            r"HKLM\SOFTWARE\Microsoft\Cryptography",
            "/v",
            "MachineGuid",
            // The 64-bit view, where the value is, whatever this build is.
            "/reg:64",
        ]))?;
        parse_reg_query(&out).map(str::to_owned)
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        windows
    )))]
    {
        None
    }
}

/// What `command` prints when it succeeds, without a console window on Windows.
#[cfg(all(not(target_arch = "wasm32"), any(target_vendor = "apple", windows)))]
fn output(command: &mut std::process::Command) -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        /// `CREATE_NO_WINDOW`, from the Win32 process creation flags.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
}

/// The computer's host name, from the operating system: `COMPUTERNAME` on Windows, else the
/// kernel's host name (`uname -n` where `/proc` has none); `HOSTNAME`, a shell variable most
/// shells do not export, only as a fallback.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn host_name() -> Option<String> {
    let clean = |s: String| Some(s.trim().to_owned()).filter(|n| !n.is_empty());
    #[cfg(windows)]
    let found = std::env::var("COMPUTERNAME").ok().and_then(clean);
    #[cfg(not(windows))]
    let found = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .and_then(clean)
        .or_else(|| {
            std::process::Command::new("uname")
                .arg("-n")
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .and_then(clean)
        });
    found.or_else(|| std::env::var("HOSTNAME").ok().and_then(clean))
}

/// This computer, read from the operating system once per process: what the desktop app and
/// the CLI pass to [`crate::vault::NativeFs::with_computer`].
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn this_computer() -> Computer {
    static THIS: std::sync::OnceLock<Computer> = std::sync::OnceLock::new();
    THIS.get_or_init(|| Computer::new(machine_id().as_deref(), host_name().as_deref()))
        .clone()
}
