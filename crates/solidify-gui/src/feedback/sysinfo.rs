// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The operating system, for the report, read with the standard library only.
//!
//! | System | Where from |
//! |---|---|
//! | Linux and the BSDs | `/etc/os-release` (`PRETTY_NAME`), `/proc/sys/kernel/osrelease`, `XDG_SESSION_TYPE`, `XDG_CURRENT_DESKTOP`, and what the program itself chose (`backend`, `retry`); no process is started |
//! | Windows | `reg query` of four values of `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion` (`ProductName`, `CurrentBuildNumber`, `DisplayVersion`, `UBR`, one `/v` each: never the whole key, which also holds the name of the registered owner and the product id), else `cmd /d /c ver`; both started by their full path under `%SystemRoot%\System32`; the processor from the environment |
//! | macOS | `/usr/bin/sw_vers -productVersion` and `-buildVersion`, `/usr/sbin/sysctl -n sysctl.proc_translated` (1 under Rosetta) |
//!
//! The parsers are pure functions of text, tested with real files where the server has them
//! (Linux) and with the formats the systems document elsewhere. A command runs with a time
//! limit and without a console window, and its output is read while it runs (a long output or
//! a grandchild that keeps the pipe open cannot stall it); any failure gives "unknown" and
//! never an error. The build number decides between Windows 10 and 11, because the product
//! name in the registry still says 10 on 11. Never read: `/proc/version` (it names the machine
//! that built the kernel), `uname -a`, the host name, the user name. What is read goes through
//! `scrub` before it is kept (a path in a kernel string or a distribution name would not
//! leave).
//!
//! [`detect`] starts commands: call it from a thread of its own.

use std::env::consts::{ARCH, OS};
use std::ffi::OsString;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::scrub::scrub;
use crate::backend::{self, Backend};
use crate::retry;
use crate::settings::Os;

/// How long a command may take before it is given up.
const COMMAND_LIMIT: Duration = Duration::from_secs(2);
/// How long the output of a command is waited for after the command has ended: a grandchild
/// that inherited the pipe may keep it open long after.
const OUTPUT_GRACE: Duration = Duration::from_millis(250);
/// The most of the output of a command that is kept (what is past it is read and dropped).
const OUTPUT_LIMIT: usize = 256 * 1024;

/// What is known of the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemInfo {
    /// The name, the version and the processor on one line: what the person may edit.
    pub text: String,
    /// More lines for the technical details (`Kernel: ...`), in English.
    pub details: Vec<String>,
}

impl SystemInfo {
    /// The same with every file path taken out of its lines (the name of a distribution, the
    /// release of a kernel and a version line are text that somebody else wrote).
    pub fn scrubbed(self) -> Self {
        SystemInfo {
            text: scrub(&self.text),
            details: self.details.iter().map(|line| scrub(line)).collect(),
        }
    }

    /// What is said when nothing could be read.
    pub fn unknown() -> Self {
        SystemInfo {
            text: format!("{} (version unknown), {ARCH}", os_name(OS)),
            details: Vec::new(),
        }
    }
}

/// The name of a system as `std::env::consts::OS` gives it, for people.
pub fn os_name(os: &str) -> &str {
    match os {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        "freebsd" => "FreeBSD",
        "openbsd" => "OpenBSD",
        "netbsd" => "NetBSD",
        other => other,
    }
}

/// Reads the system this program runs on. Starts commands on Windows and macOS (with a time
/// limit each), so call it from a thread of its own.
pub fn detect() -> SystemInfo {
    let var = |name: &str| std::env::var_os(name);
    match Os::current() {
        Os::Windows => detect_windows(&var),
        Os::Mac => detect_mac(),
        Os::Other => detect_linux(&var),
    }
    .scrubbed()
}

// ---------------------------------------------------------------------------------------------
// Linux
// ---------------------------------------------------------------------------------------------

/// The name of the distribution from the text of `/etc/os-release`: `PRETTY_NAME`, else
/// `NAME` and `VERSION`.
pub fn parse_os_release(text: &str) -> Option<String> {
    let (mut pretty, mut name, mut version) = (None, None, None);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = unquote(value.trim());
        match key.trim() {
            "PRETTY_NAME" => pretty = Some(value),
            "NAME" => name = Some(value),
            "VERSION" => version = Some(value),
            _ => {}
        }
    }
    pretty
        .filter(|pretty| !pretty.is_empty())
        .or_else(|| match (name, version) {
            (Some(name), Some(version)) if !name.is_empty() => Some(format!("{name} {version}")),
            (Some(name), None) if !name.is_empty() => Some(name),
            _ => None,
        })
}

/// A value of `os-release` as the shell reads it: quotes removed, a backslash makes the next
/// character plain.
fn unquote(value: &str) -> String {
    let quoted = value.len() >= 2
        && ((value.starts_with('"') && value.ends_with('"'))
            || (value.starts_with('\'') && value.ends_with('\'')));
    let inner = if quoted {
        &value[1..value.len() - 1]
    } else {
        value
    };
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(next) = chars.next()
        {
            out.push(next);
        } else {
            out.push(c);
        }
    }
    out
}

/// The lines of the technical details for a Linux system: the kernel (and WSL), the session
/// and the desktop, and what the program asked of the window system.
pub fn linux_details(kernel: Option<&str>, var: &impl Fn(&str) -> Option<OsString>) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(kernel) = kernel.map(str::trim).filter(|kernel| !kernel.is_empty()) {
        let wsl = if kernel.to_ascii_lowercase().contains("microsoft") {
            " (WSL)"
        } else {
            ""
        };
        lines.push(format!("Kernel: {kernel}{wsl}"));
    }
    let word = |name: &str| {
        var(name)
            .and_then(|value| value.into_string().ok())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let (session, desktop) = (word("XDG_SESSION_TYPE"), word("XDG_CURRENT_DESKTOP"));
    if session.is_some() || desktop.is_some() {
        lines.push(format!(
            "Session: {}, desktop: {}",
            session.as_deref().unwrap_or("unknown"),
            desktop.as_deref().unwrap_or("unknown")
        ));
    }
    lines.push(window_system(var));
    lines
}

/// What the program asked of the window system and of OpenGL (see `backend.rs` and
/// `retry.rs`): the facts behind "it opens on X11 under Wayland" and "it fell back to
/// software rendering".
pub fn window_system(var: &impl Fn(&str) -> Option<OsString>) -> String {
    let asked = match backend::choose(var) {
        Backend::X11 => "X11 requested",
        Backend::Wayland => "Wayland requested",
        Backend::Auto => "the toolkit chooses",
    };
    format!(
        "Window system: {asked}, OpenGL level {}",
        retry::gl_level(var)
    )
}

fn detect_linux(var: &impl Fn(&str) -> Option<OsString>) -> SystemInfo {
    let release = std::fs::read_to_string("/etc/os-release")
        .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
        .ok();
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").ok();
    let name = release
        .as_deref()
        .and_then(parse_os_release)
        .unwrap_or_else(|| os_name(OS).to_string());
    SystemInfo {
        text: format!("{name}, {ARCH}"),
        details: linux_details(kernel.as_deref(), var),
    }
}

// ---------------------------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------------------------

/// What `reg query` of the `CurrentVersion` key says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registry {
    /// `ProductName` ("Windows 10 Pro", which is also what Windows 11 says).
    pub product_name: Option<String>,
    /// `CurrentBuildNumber`.
    pub build: Option<u32>,
    /// `DisplayVersion` ("23H2"), else `ReleaseId` ("2009").
    pub display_version: Option<String>,
    /// `UBR`, the revision of the build.
    pub revision: Option<u32>,
}

/// The lines `    Name    REG_SZ    value` of the output of `reg query`.
pub fn parse_reg_query(text: &str) -> Registry {
    let mut found = Registry::default();
    let mut release_id = None;
    for line in text.lines() {
        // The values are indented; the lines of keys are not.
        if !line.starts_with(char::is_whitespace) {
            continue;
        }
        let Some((name, rest)) = line.trim().split_once(char::is_whitespace) else {
            continue;
        };
        let Some((kind, value)) = rest.trim_start().split_once(char::is_whitespace) else {
            continue;
        };
        let value = value.trim();
        let text = || Some(value.to_string()).filter(|value| !value.is_empty());
        match name {
            "ProductName" => found.product_name = text(),
            "CurrentBuildNumber" => found.build = value.parse().ok(),
            "CurrentBuild" if found.build.is_none() => found.build = value.parse().ok(),
            "DisplayVersion" => found.display_version = text(),
            "ReleaseId" => release_id = text(),
            "UBR" if kind == "REG_DWORD" => {
                found.revision = u32::from_str_radix(value.trim_start_matches("0x"), 16).ok();
            }
            _ => {}
        }
    }
    if found.display_version.is_none() {
        found.display_version = release_id;
    }
    found
}

/// The number that `cmd /c ver` prints: `Microsoft Windows [Version 10.0.22631.4460]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// 10 for Windows 10 and 11.
    pub major: u32,
    /// 0 for them.
    pub minor: u32,
    /// The build: 22000 and more is Windows 11.
    pub build: u32,
    /// The revision, when there is one.
    pub revision: Option<u32>,
}

/// The dotted number inside the brackets of the output of `ver`, whatever the language of
/// the word before it ("Version", "versione", "version").
pub fn parse_ver(text: &str) -> Option<Version> {
    let inside = text
        .split_once('[')
        .and_then(|(_, rest)| rest.split_once(']'))
        .map_or(text, |(inside, _)| inside);
    inside.split_whitespace().find_map(|word| {
        let numbers = word
            .split('.')
            .map(|part| part.parse::<u32>().ok())
            .collect::<Option<Vec<_>>>()?;
        (numbers.len() >= 3).then(|| Version {
            major: numbers[0],
            minor: numbers[1],
            build: numbers[2],
            revision: numbers.get(3).copied(),
        })
    })
}

/// The line for Windows: the build decides between 10 and 11.
pub fn windows_text(registry: &Registry, ver: Option<&Version>, arch: &str) -> String {
    let build = registry.build.or(ver.map(|ver| ver.build));
    let revision = registry.revision.or(ver.and_then(|ver| ver.revision));
    let eleven = build.is_some_and(|build| build >= 22_000);
    let name = match (&registry.product_name, ver) {
        (Some(product), _) if eleven && product.starts_with("Windows 10") => {
            product.replacen("Windows 10", "Windows 11", 1)
        }
        (Some(product), _) => product.clone(),
        (None, _) if eleven => "Windows 11".to_string(),
        (None, Some(ver)) if (ver.major, ver.minor) == (10, 0) => "Windows 10".to_string(),
        (None, Some(ver)) => format!("Windows {}.{}", ver.major, ver.minor),
        (None, None) => "Windows".to_string(),
    };
    let version = registry
        .display_version
        .as_ref()
        .map_or(String::new(), |version| format!(" {version}"));
    let build = match (build, revision) {
        (Some(build), Some(revision)) => format!(" (build {build}.{revision})"),
        (Some(build), None) => format!(" (build {build})"),
        _ => String::new(),
    };
    format!("{name}{version}{build}, {arch}")
}

/// The processor of the computer from the environment: `PROCESSOR_ARCHITEW6432` is the real
/// one for a program that runs under WOW64.
pub fn windows_arch(var: &impl Fn(&str) -> Option<OsString>) -> String {
    let word = |name: &str| var(name).and_then(|value| value.into_string().ok());
    let raw = word("PROCESSOR_ARCHITEW6432").or_else(|| word("PROCESSOR_ARCHITECTURE"));
    match raw.as_deref().map(str::trim) {
        Some("AMD64") => "x86_64".to_string(),
        Some("ARM64") => "aarch64".to_string(),
        Some(other) if !other.is_empty() => other.to_ascii_lowercase(),
        _ => ARCH.to_string(),
    }
}

/// The key that the Windows version is read from.
const CURRENT_VERSION_KEY: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion";

/// The values that are asked for, one `reg query` each: the key also holds the name of the
/// registered owner and the product id, which the report has no use for.
const REGISTRY_VALUES: [&str; 4] = ["ProductName", "CurrentBuildNumber", "DisplayVersion", "UBR"];

/// The arguments of `reg query` for one value of the key.
pub fn reg_args(value: &str) -> Vec<String> {
    ["query", CURRENT_VERSION_KEY, "/v", value]
        .map(str::to_string)
        .to_vec()
}

/// The full path of a program of `%SystemRoot%\System32` (`C:\Windows\System32\reg.exe`): a
/// program started by its bare name is looked for in the folder of the executable first, and
/// a copy of `reg.exe` or `cmd.exe` next to it (a tool unpacked in Downloads) would run.
pub fn system32_program(var: &impl Fn(&str) -> Option<OsString>, file: &str) -> String {
    let root = ["SystemRoot", "windir"]
        .into_iter()
        .filter_map(|name| var(name).and_then(|value| value.into_string().ok()))
        .map(|value| value.trim().trim_end_matches(['\\', '/']).to_string())
        .find(|value| value.as_bytes().get(1) == Some(&b':') && value.len() > 2)
        .unwrap_or_else(|| r"C:\Windows".to_string());
    format!(r"{root}\System32\{file}")
}

fn detect_windows(var: &impl Fn(&str) -> Option<OsString>) -> SystemInfo {
    let reg = system32_program(var, "reg.exe");
    let mut said = String::new();
    for value in REGISTRY_VALUES {
        let args = reg_args(value);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        if let Some(output) = run(&reg, &args, &[]).filter(|output| output.success) {
            said.push_str(&output.stdout);
            said.push('\n');
        }
    }
    let registry = parse_reg_query(&said);
    let ver = if registry.build.is_some() {
        None
    } else {
        run(&system32_program(var, "cmd.exe"), &["/d", "/c", "ver"], &[])
            .and_then(|output| parse_ver(&output.stdout))
    };
    SystemInfo {
        text: windows_text(&registry, ver.as_ref(), &windows_arch(var)),
        details: Vec::new(),
    }
}

// ---------------------------------------------------------------------------------------------
// macOS
// ---------------------------------------------------------------------------------------------

/// The number `sw_vers -productVersion` or `-buildVersion` prints: one word of letters,
/// digits and points on the first line.
pub fn parse_sw_vers(text: &str) -> Option<String> {
    let word = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    let plain = !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '.');
    plain.then(|| word.to_string())
}

/// Whether `sysctl -n sysctl.proc_translated` says that the program runs under Rosetta
/// (`1`); the key is missing on an Intel Mac, and `sysctl` then fails.
pub fn parse_translated(success: bool, stdout: &str) -> bool {
    success && stdout.trim() == "1"
}

/// The line for macOS.
pub fn mac_text(
    version: Option<&str>,
    build: Option<&str>,
    arch: &str,
    translated: bool,
) -> String {
    let mut text = match (version, build) {
        (Some(version), Some(build)) => format!("macOS {version} ({build})"),
        (Some(version), None) => format!("macOS {version}"),
        _ => "macOS (version unknown)".to_string(),
    };
    let arch = if arch == "aarch64" { "arm64" } else { arch };
    text.push_str(&format!(", {arch}"));
    if translated {
        text.push_str(" build running under Rosetta");
    }
    text
}

/// Where macOS keeps the two programs (by full path, for the reason given at
/// [`system32_program`]).
const SW_VERS: &str = "/usr/bin/sw_vers";
const SYSCTL: &str = "/usr/sbin/sysctl";

fn detect_mac() -> SystemInfo {
    // A program built for an old SDK is told 10.16 by macOS 11 and later: ask for the truth.
    let env = [("SYSTEM_VERSION_COMPAT", "0")];
    let value = |flag: &str| {
        run(SW_VERS, &[flag], &env)
            .filter(|output| output.success)
            .and_then(|output| parse_sw_vers(&output.stdout))
    };
    let version = value("-productVersion");
    let build = value("-buildVersion");
    let translated = run(SYSCTL, &["-n", "sysctl.proc_translated"], &[])
        .is_some_and(|output| parse_translated(output.success, &output.stdout));
    SystemInfo {
        text: mac_text(version.as_deref(), build.as_deref(), ARCH, translated),
        details: Vec::new(),
    }
}

// ---------------------------------------------------------------------------------------------
// Running a command
// ---------------------------------------------------------------------------------------------

/// What a command said.
struct Output {
    success: bool,
    stdout: String,
}

/// Runs `program` with `args` and `env`, waits at most [`COMMAND_LIMIT`] (the command is
/// killed after that) and returns what it printed; `None` if it did not start or did not end.
fn run(program: &str, args: &[&str], env: &[(&str, &str)]) -> Option<Output> {
    run_within(program, args, env, COMMAND_LIMIT)
}

fn run_within(
    program: &str,
    args: &[&str],
    env: &[(&str, &str)],
    limit: Duration,
) -> Option<Output> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (name, value) in env {
        command.env(name, value);
    }
    // A console program started by the window must not flash a console window.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().ok()?;
    // The output is read while the command runs: a command that prints more than a pipe holds
    // would wait for a reader that comes after it ends, and a grandchild that keeps the pipe
    // open would make the reading wait as long as it lives.
    let mut said = Vec::new();
    let reader = child.stdout.take().map(|pipe| {
        let kept = Arc::new(Mutex::new(Vec::new()));
        let (ended, ending) = mpsc::channel::<()>();
        let sink = Arc::clone(&kept);
        std::thread::spawn(move || {
            read_some(pipe, &sink);
            let _ = ended.send(());
        });
        (kept, ending)
    });
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    if let Some((kept, ending)) = reader {
        // Whatever the reader has when it has ended, or when it has been waited for a moment.
        let _ = ending.recv_timeout(OUTPUT_GRACE);
        if let Ok(bytes) = kept.lock() {
            said.extend_from_slice(&bytes);
        }
    }
    Some(Output {
        success: status.success(),
        stdout: String::from_utf8_lossy(&said).into_owned(),
    })
}

/// Reads `pipe` to its end into `kept` (what is past [`OUTPUT_LIMIT`] is read and dropped, so
/// that the command is never kept waiting).
fn read_some(mut pipe: impl std::io::Read, kept: &Mutex<Vec<u8>>) {
    let mut chunk = [0u8; 8192];
    loop {
        match pipe.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(count) => {
                if let Ok(mut bytes) = kept.lock() {
                    let room = OUTPUT_LIMIT.saturating_sub(bytes.len());
                    bytes.extend_from_slice(&chunk[..count.min(room)]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// `/etc/os-release` of the development server (AlmaLinux 8.10).
    const ALMA: &str = r#"NAME="AlmaLinux"
VERSION="8.10 (Cerulean Leopard)"
ID="almalinux"
ID_LIKE="rhel centos fedora"
VERSION_ID="8.10"
PLATFORM_ID="platform:el8"
PRETTY_NAME="AlmaLinux 8.10 (Cerulean Leopard)"
ANSI_COLOR="0;34"
LOGO="fedora-logo-icon"
CPE_NAME="cpe:/o:almalinux:almalinux:8::baseos"
HOME_URL="https://almalinux.org/"
DOCUMENTATION_URL="https://wiki.almalinux.org/"
BUG_REPORT_URL="https://bugs.almalinux.org/"

ALMALINUX_MANTISBT_PROJECT="AlmaLinux-8"
ALMALINUX_MANTISBT_PROJECT_VERSION="8.10"
REDHAT_SUPPORT_PRODUCT="AlmaLinux"
REDHAT_SUPPORT_PRODUCT_VERSION="8.10"
SUPPORT_END=2029-06-01
"#;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), OsString::from(v)))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn the_distribution_comes_from_os_release() {
        assert_eq!(
            parse_os_release(ALMA).as_deref(),
            Some("AlmaLinux 8.10 (Cerulean Leopard)")
        );
        // Other distributions, in the formats their documentation shows.
        let samples = [
            (
                "NAME=\"Ubuntu\"\nVERSION=\"24.04.1 LTS (Noble Numbat)\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nID=ubuntu\n",
                "Ubuntu 24.04.1 LTS",
            ),
            (
                "PRETTY_NAME=\"Debian GNU/Linux 12 (bookworm)\"\nNAME=\"Debian GNU/Linux\"\n",
                "Debian GNU/Linux 12 (bookworm)",
            ),
            (
                "NAME=\"Arch Linux\"\nPRETTY_NAME=\"Arch Linux\"\nBUILD_ID=rolling\n",
                "Arch Linux",
            ),
            (
                "PRETTY_NAME=\"NixOS 24.05 (Uakari)\"\n",
                "NixOS 24.05 (Uakari)",
            ),
            (
                "PRETTY_NAME=\"Fedora Linux 40 (Workstation Edition)\"\nVARIANT=\"Workstation Edition\"\n",
                "Fedora Linux 40 (Workstation Edition)",
            ),
            // No PRETTY_NAME: the name and the version, quoted or not.
            ("NAME=Alpine\nVERSION=3.19.1\n", "Alpine 3.19.1"),
            ("NAME='Void Linux'\n", "Void Linux"),
            // Comments, blank lines, spaces and an escaped quote.
            (
                "# a comment\n\n  PRETTY_NAME = \"A \\\"quoted\\\" name\"  \n",
                "A \"quoted\" name",
            ),
        ];
        for (text, name) in samples {
            assert_eq!(parse_os_release(text).as_deref(), Some(name), "{text}");
        }
        assert_eq!(parse_os_release(""), None);
        assert_eq!(parse_os_release("ID=x\nVERSION_ID=1\n"), None);
        assert_eq!(
            parse_os_release("PRETTY_NAME=\"\"\nNAME=\"Fallback\"\n").as_deref(),
            Some("Fallback")
        );
    }

    #[test]
    fn linux_details_give_the_kernel_the_session_and_what_the_program_asked() {
        // The server: no desktop at all.
        let none = env(&[]);
        assert_eq!(
            linux_details(Some("4.18.0-553.170.1.el8_10.x86_64\n"), &none),
            [
                "Kernel: 4.18.0-553.170.1.el8_10.x86_64",
                "Window system: the toolkit chooses, OpenGL level 0"
            ]
        );
        // A Wayland session that also runs X11: the program asks for X11, and fell back once.
        let wayland = env(&[
            ("XDG_SESSION_TYPE", "wayland"),
            ("XDG_CURRENT_DESKTOP", "GNOME"),
            ("WAYLAND_DISPLAY", "wayland-0"),
            ("DISPLAY", ":0"),
            ("SOLIDIFY_GL", "1"),
        ]);
        assert_eq!(
            linux_details(Some("6.8.0-45-generic"), &wayland),
            [
                "Kernel: 6.8.0-45-generic",
                "Session: wayland, desktop: GNOME",
                "Window system: X11 requested, OpenGL level 1"
            ]
        );
        // WSL says so in its kernel, and a missing kernel file is left out.
        let wsl = linux_details(Some("5.15.90.1-microsoft-standard-WSL2"), &none);
        assert_eq!(wsl[0], "Kernel: 5.15.90.1-microsoft-standard-WSL2 (WSL)");
        assert_eq!(linux_details(None, &none).len(), 1);
        // What the person set by hand is what the report says.
        let forced = env(&[("SOLIDIFY_BACKEND", "wayland"), ("SOLIDIFY_GL", "2")]);
        assert_eq!(
            window_system(&forced),
            "Window system: Wayland requested, OpenGL level 2"
        );
        // A desktop with no session type, and the other way round.
        assert_eq!(
            linux_details(None, &env(&[("XDG_CURRENT_DESKTOP", "KDE")]))[0],
            "Session: unknown, desktop: KDE"
        );
        assert_eq!(
            linux_details(None, &env(&[("XDG_SESSION_TYPE", "tty")]))[0],
            "Session: tty, desktop: unknown"
        );
    }

    /// The output of `reg query` on a Windows 11 whose product name still says 10.
    const REG_11: &str = r"
HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion
    SystemRoot    REG_SZ    C:\WINDOWS
    BaseBuildRevisionNumber    REG_DWORD    0x1
    BuildLab    REG_SZ    22621.ni_release.220506-1250
    CurrentBuild    REG_SZ    22631
    CurrentBuildNumber    REG_SZ    22631
    CurrentMajorVersionNumber    REG_DWORD    0xa
    CurrentVersion    REG_SZ    6.3
    DisplayVersion    REG_SZ    23H2
    EditionID    REG_SZ    Professional
    ProductName    REG_SZ    Windows 10 Pro
    ReleaseId    REG_SZ    2009
    UBR    REG_DWORD    0x116c

HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Accessibility
";

    #[test]
    fn windows_11_is_told_by_its_build_whatever_the_product_name_says() {
        let registry = parse_reg_query(REG_11);
        assert_eq!(
            registry,
            Registry {
                product_name: Some("Windows 10 Pro".into()),
                build: Some(22631),
                display_version: Some("23H2".into()),
                revision: Some(4460),
            }
        );
        assert_eq!(
            windows_text(&registry, None, "x86_64"),
            "Windows 11 Pro 23H2 (build 22631.4460), x86_64"
        );
    }

    #[test]
    fn windows_10_and_a_server_keep_their_names() {
        let windows_10 = parse_reg_query(
            "\n    ProductName    REG_SZ    Windows 10 Home\n    CurrentBuildNumber    REG_SZ    19045\n    ReleaseId    REG_SZ    2009\n    UBR    REG_DWORD    0xd47\n",
        );
        assert_eq!(
            windows_text(&windows_10, None, "x86_64"),
            "Windows 10 Home 2009 (build 19045.3399), x86_64"
        );
        let server = parse_reg_query(
            "    ProductName    REG_SZ    Windows Server 2022 Standard\n    CurrentBuildNumber    REG_SZ    20348\n    DisplayVersion    REG_SZ    21H2\n    UBR    REG_DWORD    0x77f\n",
        );
        assert_eq!(
            windows_text(&server, None, "x86_64"),
            "Windows Server 2022 Standard 21H2 (build 20348.1919), x86_64"
        );
        // Windows 11 on ARM.
        assert_eq!(
            windows_text(&parse_reg_query(REG_11), None, "aarch64"),
            "Windows 11 Pro 23H2 (build 22631.4460), aarch64"
        );
    }

    #[test]
    fn the_registry_is_asked_for_four_values_and_never_the_whole_key() {
        assert_eq!(
            REGISTRY_VALUES,
            ["ProductName", "CurrentBuildNumber", "DisplayVersion", "UBR"]
        );
        for value in REGISTRY_VALUES {
            assert_eq!(
                reg_args(value),
                [
                    "query",
                    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion",
                    "/v",
                    value
                ]
            );
        }
        // Nothing that a person owns is among them.
        for name in [
            "RegisteredOwner",
            "RegisteredOrganization",
            "ProductId",
            "DigitalProductId",
        ] {
            assert!(!REGISTRY_VALUES.contains(&name), "{name}");
        }
        // The four answers, one `reg query` each, put together as `detect_windows` does.
        let said = [
            "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\r\n    ProductName    REG_SZ    Windows 10 Pro\r\n\r\n",
            "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\r\n    CurrentBuildNumber    REG_SZ    22631\r\n\r\n",
            "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\r\n    DisplayVersion    REG_SZ    23H2\r\n\r\n",
            "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\r\n    UBR    REG_DWORD    0x116c\r\n\r\n",
        ]
        .join("\n");
        assert_eq!(
            windows_text(&parse_reg_query(&said), None, "x86_64"),
            "Windows 11 Pro 23H2 (build 22631.4460), x86_64"
        );
        // One value missing (`DisplayVersion` before 20H2) leaves the rest.
        let without = said.replace("DisplayVersion", "Other");
        assert_eq!(
            windows_text(&parse_reg_query(&without), None, "x86_64"),
            "Windows 11 Pro (build 22631.4460), x86_64"
        );
    }

    #[test]
    fn the_programs_of_the_system_are_started_by_their_full_path() {
        let root = env(&[("SystemRoot", r"C:\WINDOWS")]);
        assert_eq!(
            system32_program(&root, "reg.exe"),
            r"C:\WINDOWS\System32\reg.exe"
        );
        assert_eq!(
            system32_program(&root, "cmd.exe"),
            r"C:\WINDOWS\System32\cmd.exe"
        );
        // A trailing slash, the other name of the variable, and a system on another drive.
        assert_eq!(
            system32_program(&env(&[("SystemRoot", r"D:\Win\")]), "reg.exe"),
            r"D:\Win\System32\reg.exe"
        );
        assert_eq!(
            system32_program(&env(&[("windir", "E:/Windows")]), "reg.exe"),
            r"E:/Windows\System32\reg.exe"
        );
        // No variable, or one that is not a path with a drive (a bare name would be looked
        // for in the folder of the program first): the usual place.
        for none in [
            env(&[]),
            env(&[("SystemRoot", "reg")]),
            env(&[("SystemRoot", "")]),
        ] {
            assert_eq!(
                system32_program(&none, "reg.exe"),
                r"C:\Windows\System32\reg.exe"
            );
        }
        // On macOS too: the full paths of the two programs.
        assert!(SW_VERS.starts_with("/usr/bin/") && SYSCTL.starts_with("/usr/sbin/"));
    }

    #[test]
    fn ver_is_the_fallback_in_any_language() {
        for (text, expected) in [
            (
                "\r\nMicrosoft Windows [Version 10.0.22631.4460]\r\n",
                "Windows 11 (build 22631.4460), x86_64",
            ),
            (
                "\nMicrosoft Windows [versione 10.0.19045.3693]\n",
                "Windows 10 (build 19045.3693), x86_64",
            ),
            (
                "Microsoft Windows [version 10.0.19045]",
                "Windows 10 (build 19045), x86_64",
            ),
            (
                "Microsoft Windows [Version 6.3.9600]",
                "Windows 6.3 (build 9600), x86_64",
            ),
        ] {
            let ver = parse_ver(text).expect(text);
            assert_eq!(
                windows_text(&Registry::default(), Some(&ver), "x86_64"),
                expected,
                "{text}"
            );
        }
        assert_eq!(
            parse_ver("[Version 10.0.22631.4460]"),
            Some(Version {
                major: 10,
                minor: 0,
                build: 22631,
                revision: Some(4460)
            })
        );
        assert_eq!(parse_ver("nothing here"), None);
        assert_eq!(parse_ver(""), None);
        // Nothing at all is still a line.
        assert_eq!(
            windows_text(&Registry::default(), None, "x86_64"),
            "Windows, x86_64"
        );
        assert_eq!(
            parse_reg_query("ERROR: Access is denied.\n"),
            Registry::default()
        );
    }

    #[test]
    fn the_processor_of_windows_comes_from_the_environment() {
        assert_eq!(
            windows_arch(&env(&[("PROCESSOR_ARCHITECTURE", "AMD64")])),
            "x86_64"
        );
        assert_eq!(
            windows_arch(&env(&[("PROCESSOR_ARCHITECTURE", "ARM64")])),
            "aarch64"
        );
        // A 32-bit program on a 64-bit system sees x86; the other variable has the truth.
        assert_eq!(
            windows_arch(&env(&[
                ("PROCESSOR_ARCHITECTURE", "x86"),
                ("PROCESSOR_ARCHITEW6432", "AMD64")
            ])),
            "x86_64"
        );
        assert_eq!(
            windows_arch(&env(&[("PROCESSOR_ARCHITECTURE", "x86")])),
            "x86"
        );
        assert_eq!(windows_arch(&env(&[])), ARCH);
    }

    #[test]
    fn macos_is_told_by_sw_vers_and_sysctl() {
        assert_eq!(parse_sw_vers("14.4.1\n").as_deref(), Some("14.4.1"));
        assert_eq!(parse_sw_vers("\n23E224\n").as_deref(), Some("23E224"));
        assert_eq!(parse_sw_vers("26.0\n").as_deref(), Some("26.0"));
        assert_eq!(parse_sw_vers("sw_vers: command not found"), None);
        assert_eq!(parse_sw_vers(""), None);

        assert!(parse_translated(true, "1\n"));
        assert!(!parse_translated(true, "0\n"));
        // The key does not exist on an Intel Mac: `sysctl` fails.
        assert!(!parse_translated(false, ""));
        assert!(!parse_translated(false, "1"));

        assert_eq!(
            mac_text(Some("14.4.1"), Some("23E224"), "aarch64", false),
            "macOS 14.4.1 (23E224), arm64"
        );
        assert_eq!(
            mac_text(Some("14.4.1"), Some("23E224"), "x86_64", true),
            "macOS 14.4.1 (23E224), x86_64 build running under Rosetta"
        );
        assert_eq!(
            mac_text(Some("11.7"), None, "x86_64", false),
            "macOS 11.7, x86_64"
        );
        assert_eq!(
            mac_text(None, None, "aarch64", false),
            "macOS (version unknown), arm64"
        );
    }

    #[test]
    fn what_is_unknown_is_said_not_failed() {
        let unknown = SystemInfo::unknown();
        assert!(unknown.text.contains("version unknown"), "{}", unknown.text);
        assert!(unknown.text.ends_with(ARCH));
        assert_eq!(os_name("windows"), "Windows");
        assert_eq!(os_name("macos"), "macOS");
        assert_eq!(os_name("linux"), "Linux");
        assert_eq!(os_name("haiku"), "haiku");
    }

    // Starting a program is a Unix thing in a test (`sh` is there); the Windows and macOS
    // commands themselves were never run here.
    #[cfg(unix)]
    #[test]
    fn a_command_that_takes_too_long_is_killed_and_one_that_fails_is_told() {
        let start = Instant::now();
        let hung = run_within("sh", &["-c", "sleep 30"], &[], Duration::from_millis(200));
        assert!(hung.is_none());
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{:?}",
            start.elapsed()
        );

        let said = run_within(
            "sh",
            &["-c", "printf 'out\\n'; printf err >&2"],
            &[],
            COMMAND_LIMIT,
        )
        .expect("it ends");
        assert!(said.success);
        assert_eq!(said.stdout, "out\n");

        let failed = run_within("sh", &["-c", "exit 3"], &[], COMMAND_LIMIT).expect("it ends");
        assert!(!failed.success);

        // An environment variable reaches the command; a program that is not there is `None`.
        let with_env = run_within(
            "sh",
            &["-c", "printf %s \"$SOLIDIFY_PROBE\""],
            &[("SOLIDIFY_PROBE", "0")],
            COMMAND_LIMIT,
        )
        .expect("it ends");
        assert_eq!(with_env.stdout, "0");
        assert!(run_within("solidify-no-such-program", &[], &[], COMMAND_LIMIT).is_none());
    }

    // A command that prints more than a pipe holds (64 KiB) must not wait for a reader that
    // comes after it ends, and a grandchild that keeps the pipe open must not hold the
    // answer back.
    #[cfg(unix)]
    #[test]
    fn a_long_output_and_a_grandchild_holding_the_pipe_do_not_stall_a_command() {
        let start = Instant::now();
        let long = run_within(
            "sh",
            &["-c", "head -c 1000000 /dev/zero | tr '\\0' x"],
            &[],
            COMMAND_LIMIT,
        )
        .expect("it ends in time: its output is read while it runs");
        assert!(long.success);
        // What is kept is limited, and it is the start of what was said.
        assert_eq!(long.stdout.len(), OUTPUT_LIMIT);
        assert!(long.stdout.bytes().all(|byte| byte == b'x'));
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );

        // The command ends at once, a child of it sleeps with the pipe: the answer comes
        // after the grace, not after the sleep.
        let start = Instant::now();
        let held = run_within(
            "sh",
            &["-c", "sleep 5 & echo hi"],
            &[],
            Duration::from_millis(500),
        )
        .expect("the command itself has ended");
        assert!(held.success);
        assert_eq!(held.stdout, "hi\n");
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );

        // One that ignores a polite request is killed at the limit.
        let start = Instant::now();
        let stubborn = run_within(
            "sh",
            &["-c", "trap '' TERM; sleep 30"],
            &[],
            Duration::from_millis(300),
        );
        assert!(stubborn.is_none());
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn what_was_read_is_scrubbed_before_it_is_kept() {
        let info = SystemInfo {
            text: "Odd Linux 1.0 /home/jane/where, x86_64".to_string(),
            details: vec![
                "Kernel: 6.8.0-45-generic".to_string(),
                "Kernel: /home/jane/build/vmlinuz".to_string(),
                r"Version: C:\Users\jane\x".to_string(),
            ],
        }
        .scrubbed();
        assert_eq!(info.text, "Odd Linux 1.0 <path>");
        assert_eq!(
            info.details,
            [
                "Kernel: 6.8.0-45-generic",
                "Kernel: <path>",
                "Version: <path>"
            ]
        );
        // The usual lines are not touched.
        let usual = SystemInfo {
            text: "AlmaLinux 8.10 (Cerulean Leopard), x86_64".to_string(),
            details: vec!["Window system: the toolkit chooses, OpenGL level 0".to_string()],
        };
        assert_eq!(usual.clone().scrubbed(), usual);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn this_linux_reads_itself() {
        let info = detect();
        assert!(info.text.ends_with(ARCH), "{}", info.text);
        assert!(!info.details.is_empty());
        assert!(
            info.details
                .iter()
                .any(|line| line.starts_with("Window system:"))
        );
        // Nothing of the machine: no path in what was read.
        assert_eq!(crate::feedback::scrub::scrub(&info.text), info.text);
    }
}
