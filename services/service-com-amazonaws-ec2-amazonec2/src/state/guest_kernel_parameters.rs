// SPDX-License-Identifier: CC0-1.0

//! The TUNABLE PARAMETERS of one instance's guest kernel — the values published under
//! `/proc/sys` and the `sysctl` utility every Linux guest of this emulator's images reads and
//! sets them with.
//!
//! # Why a guest needs it
//!
//! A machine that is to pass traffic on for other machines has to be told to: "Enable IP
//! forwarding with a boolean flag" (`ip(7)`, `ip_forward`), which is the first line of every
//! documented procedure for an instance that forwards — the appliance a route table sends a
//! prefix to, and the NAT instance whose own procedure opens with
//! `sysctl -w net.ipv4.ip_forward=1` and goes on to turn the ICMP redirects of its interface
//! off (Amazon VPC User Guide, "NAT instances"). A guest with no such program leaves every one
//! of those scripts with nothing to run: the line fails as a command the machine has not got,
//! and a script written the usual way (`set -e`) ends there — so the lines after it, which are
//! what configure the machine and report what it computed, never run at all.
//!
//! # What is real here
//!
//! The parameters are a fact of the BOOT, kept on the instance
//! ([`super::guest_services::GuestRuntime::kernel_parameters`]) and published as the files the
//! kernel publishes them at, so a program that reads one with `cat` and a program that reads it
//! with `sysctl` read ONE value, and the value a later command of the same machine reads is the
//! one an earlier command set. Which parameters a machine HAS is derived from the machine: the
//! per-interface ones exist once per network device the control plane holds attached to it
//! ([`super::guest_network_devices`]), beside the `all` and `default` scopes every Linux kernel
//! publishes. A name the machine publishes no file for is answered the way the utility answers
//! one the kernel has not got, and a name it publishes a file it does not let a guest write is
//! answered the way the kernel answers a parameter that cannot be set from inside the machine —
//! nothing here reaches a host's own `/proc`, and no parameter is invented.

use ::service_common::posix_shell_session::{
    EnvironmentPrograms, ProgramFiles, ProgramInvocation, ProgramOutcome, ProgramStreams,
};

use super::guest_console::GuestMachine;
use super::guest_services::{GuestRuntime, GuestServices};

/// The program a guest reads and sets its kernel's tunable parameters with.
pub const GUEST_SYSCTL_PROGRAM: &str = "sysctl";

/// The directory the kernel publishes those parameters under: a parameter's dotted name is its
/// path below it, with each `.` written as a `/` — "sysctl … variables are available under
/// `/proc/sys`" (`sysctl(8)`).
pub const GUEST_SYSCTL_DIRECTORY: &str = "/proc/sys";

/// The status it exits with when it did what it was asked, and the one it exits with for a
/// parameter it could not read or set (`sysctl(8)`'s own failure status).
const SUCCESS: i32 = 0;
const FAILED: i32 = 255;

/// The file `sysctl -p` reads when the invocation names none: "the default … is
/// `/etc/sysctl.conf`" (`sysctl(8)`).
const DEFAULT_CONFIGURATION_FILE: &str = "/etc/sysctl.conf";

/// How many assignments one `sysctl -p` of this guest performs.
///
/// THE EMULATOR'S OWN BOUND: the file is a caller's own text, so what one invocation of it can
/// make this store do is bounded here. Far above the parameters any machine of this emulator
/// publishes and far below what reading an unbounded file would cost this process.
const MAX_CONFIGURATION_LINES: usize = 64;

/// How many parameters one machine's boot may hold values for.
///
/// The same kind of bound: the names a program may set are the ones the machine publishes, so
/// this only guards against a store that grew past what the catalog can name.
const MAX_KERNEL_PARAMETERS: usize = 256;

/// The scope every Linux kernel publishes the per-interface parameters of ALL its interfaces
/// under, and the one it publishes the values a NEW interface starts with under.
const ALL_INTERFACES_SCOPE: &str = "all";
const DEFAULT_INTERFACE_SCOPE: &str = "default";

/// The name the IPv4 FORWARDING flag is published under: "ip_forward … Enable IP forwarding
/// with a boolean flag" (`ip(7)`).
pub const IP_FORWARD_PARAMETER: &str = "net.ipv4.ip_forward";

/// The prefix the per-interface IPv4 parameters are published under.
const INTERFACE_PARAMETER_PREFIX: &str = "net.ipv4.conf";

/// The per-interface name of that same flag: the global one "also sets the forwarding flag on
/// all interfaces" (`ip(7)`, `ip_forward`), so the two are one flag under two names and are
/// answered as one here.
const INTERFACE_FORWARDING: &str = "forwarding";

/// Whether the interface sends ICMP redirects, the other parameter a forwarding instance's own
/// procedure sets (`net.ipv4.conf.<interface>.send_redirects`).
const SEND_REDIRECTS: &str = "send_redirects";

/// The value the forwarding flag starts at: forwarding is "disabled" by default (`ip(7)`), so a
/// machine nothing has told to forward does not.
const IP_FORWARD_DEFAULT: &str = "0";

/// The value `send_redirects` starts at: the kernel sends redirects unless it is told not to
/// (`ip-sysctl`, `send_redirects` — "Default: TRUE").
const SEND_REDIRECTS_DEFAULT: &str = "1";

/// The path the kernel publishes the parameter `name` at: its dotted name below
/// [`GUEST_SYSCTL_DIRECTORY`], each `.` written as a `/`.
#[must_use]
pub fn kernel_parameter_path(name: &str) -> String {
    format!("{GUEST_SYSCTL_DIRECTORY}/{}", name.replace('.', "/"))
}

/// One tunable parameter of a guest, as the names an invocation may state it under resolve to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Parameter {
    /// The machine's GLOBAL IPv4 forwarding flag: `net.ipv4.ip_forward`, which is the same knob
    /// the `all` scope publishes (`net.ipv4.conf.all.forwarding`).
    GlobalForwarding,
    /// ONE interface scope's own forwarding flag, which the global one sets as well — "it also
    /// sets the forwarding flag on all interfaces" (`ip(7)`, `ip_forward`) — and which a write of
    /// its own leaves the global flag and the other scopes where they were.
    InterfaceForwarding(String),
    /// One interface scope's `send_redirects`.
    SendRedirects(String),
}

impl Parameter {
    /// The name this parameter is KEPT under on the boot, which is the name the kernel
    /// publishes the flag itself at.
    fn stored_name(&self) -> String {
        match self {
            Self::GlobalForwarding => IP_FORWARD_PARAMETER.to_string(),
            Self::InterfaceForwarding(scope) => {
                format!("{INTERFACE_PARAMETER_PREFIX}.{scope}.{INTERFACE_FORWARDING}")
            }
            Self::SendRedirects(scope) => {
                format!("{INTERFACE_PARAMETER_PREFIX}.{scope}.{SEND_REDIRECTS}")
            }
        }
    }

    /// The value it holds on a machine no program of this boot has set it on.
    fn default_value(&self) -> &'static str {
        match self {
            Self::GlobalForwarding | Self::InterfaceForwarding(_) => IP_FORWARD_DEFAULT,
            Self::SendRedirects(_) => SEND_REDIRECTS_DEFAULT,
        }
    }
}

/// The interface scopes a machine publishes per-interface parameters under: the two every
/// kernel publishes, then one per network device the machine presents, in the order its kernel
/// enumerated them.
fn interface_scopes(machine: &GuestMachine) -> Vec<String> {
    let mut scopes = vec![
        ALL_INTERFACES_SCOPE.to_string(),
        DEFAULT_INTERFACE_SCOPE.to_string(),
    ];
    for device in &machine.network_devices {
        if !scopes.contains(&device.name) {
            scopes.push(device.name.clone());
        }
    }
    scopes
}

/// Every name a machine with those `scopes` publishes a tunable parameter under, in the order
/// the kernel publishes them: the global flag, then each scope's own parameters.
fn parameter_names(scopes: &[String]) -> Vec<String> {
    let mut names = vec![IP_FORWARD_PARAMETER.to_string()];
    for scope in scopes {
        names.push(format!(
            "{INTERFACE_PARAMETER_PREFIX}.{scope}.{INTERFACE_FORWARDING}"
        ));
        names.push(format!(
            "{INTERFACE_PARAMETER_PREFIX}.{scope}.{SEND_REDIRECTS}"
        ));
    }
    names
}

/// The parameter `name` states on a machine with those `scopes`, or `None` for a name no
/// parameter of such a machine is published under.
fn parameter_of(name: &str, scopes: &[String]) -> Option<Parameter> {
    if name == IP_FORWARD_PARAMETER {
        return Some(Parameter::GlobalForwarding);
    }
    let rest = name.strip_prefix(INTERFACE_PARAMETER_PREFIX)?;
    let rest = rest.strip_prefix('.')?;
    let (scope, leaf) = rest.rsplit_once('.')?;
    if !scopes.iter().any(|held| held == scope) {
        return None;
    }
    match leaf {
        // The `all` scope's forwarding flag IS the global one — `net.ipv4.ip_forward` is the
        // name the kernel publishes that same knob at — so the two resolve to one parameter,
        // while every other scope's is its own.
        INTERFACE_FORWARDING if scope == ALL_INTERFACES_SCOPE => Some(Parameter::GlobalForwarding),
        INTERFACE_FORWARDING => Some(Parameter::InterfaceForwarding(scope.to_string())),
        SEND_REDIRECTS => Some(Parameter::SendRedirects(scope.to_string())),
        _ => None,
    }
}

/// What the kernel of `machine` publishes its tunable parameters as, for a guest whose boot is
/// in `runtime`: one file per published name, holding the value that boot holds.
///
/// Published as the machine's own rather than sealed by the service: `sysctl` SETS these, so
/// what it wrote is what the file holds from then on — the same reading the socket tables the
/// kernel publishes take of a value a program of the guest changes.
#[must_use]
pub fn published_kernel_parameter_files(
    machine: &GuestMachine,
    runtime: &GuestRuntime,
) -> Vec<(String, String)> {
    let scopes = interface_scopes(machine);
    parameter_names(&scopes)
        .into_iter()
        .filter_map(|name| {
            let parameter = parameter_of(&name, &scopes)?;
            let value = runtime
                .kernel_parameters
                .get(&parameter.stored_name())
                .cloned()
                .unwrap_or_else(|| parameter.default_value().to_string());
            Some((kernel_parameter_path(&name), format!("{value}\n")))
        })
        .collect()
}

/// The program a guest reads and sets those parameters with, for a session that runs a program
/// of that guest.
#[must_use]
pub fn kernel_parameter_programs(
    machine: &GuestMachine,
    services: &GuestServices,
) -> Box<dyn EnvironmentPrograms> {
    Box::new(KernelParameterPrograms {
        scopes: interface_scopes(machine),
        services: services.clone(),
    })
}

/// The tunable-parameter program of one machine's guest.
///
/// Holds the scopes that machine publishes parameters under and the runtime its own programs
/// change — no store guard, no engine and no host handle is reachable from a program.
#[derive(Debug)]
struct KernelParameterPrograms {
    /// The interface scopes this machine publishes per-interface parameters under.
    scopes: Vec<String>,
    /// Where a value this guest sets is recorded, and where one it reports was read from.
    services: GuestServices,
}

impl EnvironmentPrograms for KernelParameterPrograms {
    /// What `sysctl` answers on STANDARD OUTPUT alone, for a caller that reads one stream.
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let streams = self.performed(name, arguments, files)?;
        Some(ProgramOutcome {
            status: streams.status,
            output: streams.output,
        })
    }

    /// The form the session asks, which carries the DIAGNOSTIC the utility writes for a
    /// parameter it could not read or set: "the standard error … shall be used only for
    /// diagnostic messages" (POSIX.1 Shell & Utilities, STDERR), so a script's `>/dev/null`
    /// does not take it with it.
    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        self.performed(invocation.name, invocation.arguments, files)
    }

    /// The program this guest HAS, answered without performing anything: a program running
    /// inside the guest starts it as a child of its own, and a child is a command SEARCH before
    /// it is a run.
    fn provides(&self, name: &str) -> bool {
        ::service_common::posix_shell_session::command_base_name(name) == GUEST_SYSCTL_PROGRAM
    }
}

impl KernelParameterPrograms {
    /// Perform one invocation of `sysctl`, or answer `None` for another program's name and for
    /// a form this emulator performs nothing of.
    ///
    /// A program named by its absolute path is the same program, as a shell resolving a name on
    /// `PATH` finds — which is how the documented procedures write it (`/sbin/sysctl`).
    fn performed(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        if ::service_common::posix_shell_session::command_base_name(name) != GUEST_SYSCTL_PROGRAM {
            return None;
        }
        let asked = Invocation::read(arguments)?;
        let mut streams = ProgramStreams {
            status: SUCCESS,
            output: Vec::new(),
            errors: Vec::new(),
        };
        if let Some(path) = asked.load.as_deref() {
            self.loaded(path, &asked, files, &mut streams);
            return Some(streams);
        }
        if asked.show_all {
            for name in parameter_names(&self.scopes) {
                self.report(&name, &asked, files, &mut streams);
            }
            return Some(streams);
        }
        if asked.operands.is_empty() {
            return Some(ProgramStreams {
                status: 1,
                output: Vec::new(),
                errors: vec!["sysctl: no variables specified".to_string()],
            });
        }
        for operand in &asked.operands {
            match operand.split_once('=') {
                Some((name, value)) => {
                    self.assign(name.trim(), value.trim(), &asked, files, &mut streams);
                }
                None => self.report(operand.trim(), &asked, files, &mut streams),
            }
        }
        Some(streams)
    }

    /// Perform the assignments the configuration file at `path` carries, which is what
    /// `sysctl -p` is for: one `name=value` per line, with blank lines and comments passed
    /// over.
    fn loaded(
        &self,
        path: &str,
        asked: &Invocation,
        files: &mut dyn ProgramFiles,
        streams: &mut ProgramStreams,
    ) {
        let Some(contents) = files.read(path) else {
            streams.status = FAILED;
            streams
                .errors
                .push(format!("sysctl: cannot open \"{path}\": No such file or directory"));
            return;
        };
        for line in contents.lines().take(MAX_CONFIGURATION_LINES) {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            self.assign(name.trim(), value.trim(), asked, files, streams);
        }
    }

    /// Report what the parameter `name` holds, as a read of one states it.
    fn report(
        &self,
        name: &str,
        asked: &Invocation,
        files: &mut dyn ProgramFiles,
        streams: &mut ProgramStreams,
    ) {
        let Some(value) = self.value_of(name, files) else {
            self.unknown(name, asked, streams);
            return;
        };
        asked.write_reported(name, &value, streams);
    }

    /// SET the parameter `name` to `value`, recording it on the boot and publishing it at the
    /// path the kernel publishes that parameter at.
    fn assign(
        &self,
        name: &str,
        value: &str,
        asked: &Invocation,
        files: &mut dyn ProgramFiles,
        streams: &mut ProgramStreams,
    ) {
        let Some(parameter) = parameter_of(name, &self.scopes) else {
            // A parameter the machine publishes a file for and does not let a guest write is a
            // request the kernel understood and would not perform; one it publishes no file for
            // at all is a parameter it has not got.
            if files.read(&kernel_parameter_path(name)).is_some() {
                streams.status = FAILED;
                streams.errors.push(format!(
                    "sysctl: setting key \"{name}\": Read-only file system"
                ));
                return;
            }
            self.unknown(name, asked, streams);
            return;
        };
        // These parameters are the kernel's own integers, so a word that is not one is the
        // argument failure the kernel answers a write of it with.
        if value.parse::<i64>().is_err() {
            streams.status = FAILED;
            streams
                .errors
                .push(format!("sysctl: setting key \"{name}\": Invalid argument"));
            return;
        }
        // Every parameter this one write SETS, which for the global forwarding flag is the
        // per-interface flag of each scope beside it: the global one "also sets the forwarding
        // flag on all interfaces" (`ip(7)`, `ip_forward`), and a write of one interface's own
        // leaves the global flag and the other interfaces where they were.
        for set in self.set_by(&parameter) {
            if !self
                .services
                .set_kernel_parameter(&set, value, MAX_KERNEL_PARAMETERS)
            {
                streams.status = FAILED;
                streams.errors.push(format!(
                    "sysctl: setting key \"{name}\": No space left on device"
                ));
                return;
            }
            // ... and the file the kernel publishes each at holds it from now on, so a program
            // that reads one with `cat` reads what this write set.
            files.write(&kernel_parameter_path(&set), &format!("{value}\n"));
        }
        asked.write_reported(name, value, streams);
    }

    /// The parameters one write of `parameter` sets, by the name each is kept and published
    /// under ([`Parameter::stored_name`]).
    fn set_by(&self, parameter: &Parameter) -> Vec<String> {
        match parameter {
            Parameter::GlobalForwarding => {
                let mut names = vec![IP_FORWARD_PARAMETER.to_string()];
                names.extend(
                    self.scopes
                        .iter()
                        .filter(|scope| scope.as_str() != ALL_INTERFACES_SCOPE)
                        .map(|scope| {
                            Parameter::InterfaceForwarding(scope.clone()).stored_name()
                        }),
                );
                names
            }
            Parameter::InterfaceForwarding(_) | Parameter::SendRedirects(_) => {
                vec![parameter.stored_name()]
            }
        }
    }

    /// What the parameter `name` holds: the value this boot holds for a parameter of the
    /// machine, and otherwise whatever the kernel publishes at that parameter's own path —
    /// which is what makes a parameter published by another module of this guest readable here
    /// rather than reported as one the machine has not got.
    fn value_of(&self, name: &str, files: &dyn ProgramFiles) -> Option<String> {
        if let Some(parameter) = parameter_of(name, &self.scopes) {
            return Some(
                self.services
                    .kernel_parameter(&parameter.stored_name())
                    .unwrap_or_else(|| parameter.default_value().to_string()),
            );
        }
        let held = files.read(&kernel_parameter_path(name))?;
        Some(held.trim_end_matches('\n').to_string())
    }

    /// The diagnostic the utility writes for a parameter the kernel has not got — passed over
    /// altogether for an invocation that asked for errors about unknown keys to be ignored.
    fn unknown(&self, name: &str, asked: &Invocation, streams: &mut ProgramStreams) {
        if asked.ignore_unknown {
            return;
        }
        streams.status = FAILED;
        streams.errors.push(format!(
            "sysctl: cannot stat {}: No such file or directory",
            kernel_parameter_path(name)
        ));
    }
}

/// One invocation of `sysctl`, as its arguments state it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Invocation {
    /// `-a`, `-A`, `--all`: report every parameter the machine publishes.
    show_all: bool,
    /// `-N`, `--names`: report the NAMES alone.
    names_only: bool,
    /// `-n`, `--values`: report the VALUES alone.
    values_only: bool,
    /// `-q`, `--quiet`: report nothing on standard output.
    quiet: bool,
    /// `-e`, `--ignore`: pass over a parameter the kernel has not got instead of reporting it.
    ignore_unknown: bool,
    /// `-p`, `--load`: the configuration file whose assignments the invocation performs.
    load: Option<String>,
    /// The parameters it names: a name to report, or a `name=value` to set.
    operands: Vec<String>,
}

impl Invocation {
    /// What `arguments` ask for, or `None` for a form this emulator performs nothing of.
    ///
    /// The option forms are the utility's own: a short option may be written on its own or run
    /// together with the ones before it (`-qw`), and every option has a long spelling.
    fn read(arguments: &[String]) -> Option<Self> {
        let mut asked = Self::default();
        let mut loading = false;
        for argument in arguments {
            let word = argument.as_str();
            if let Some(long) = word.strip_prefix("--") {
                match long {
                    "all" => asked.show_all = true,
                    "names" => asked.names_only = true,
                    "values" => asked.values_only = true,
                    "quiet" => asked.quiet = true,
                    "ignore" => asked.ignore_unknown = true,
                    "write" => {}
                    "load" => loading = true,
                    // Every other option selects something this emulator holds nothing of:
                    // such an invocation did not run.
                    _ => return None,
                }
                continue;
            }
            if let Some(short) = word.strip_prefix('-').filter(|rest| !rest.is_empty()) {
                for letter in short.chars() {
                    match letter {
                        'a' | 'A' => asked.show_all = true,
                        'N' => asked.names_only = true,
                        'n' => asked.values_only = true,
                        'q' => asked.quiet = true,
                        'e' => asked.ignore_unknown = true,
                        'w' => {}
                        'p' => loading = true,
                        _ => return None,
                    }
                }
                continue;
            }
            if loading {
                asked.load = Some(word.to_string());
                loading = false;
                continue;
            }
            asked.operands.push(word.to_string());
        }
        if loading && asked.load.is_none() {
            asked.load = Some(DEFAULT_CONFIGURATION_FILE.to_string());
        }
        // The operands of a load are the files it reads, and this emulator performs the one it
        // was given; an invocation naming several names more than one run of the utility.
        if asked.load.is_some() && !asked.operands.is_empty() {
            return None;
        }
        Some(asked)
    }

    /// Write what one parameter came to on standard output, in the form this invocation asked
    /// for it: `name = value`, the name alone, the value alone, or nothing at all.
    fn write_reported(&self, name: &str, value: &str, streams: &mut ProgramStreams) {
        if self.quiet {
            return;
        }
        let line = match (self.names_only, self.values_only) {
            (true, _) => name.to_string(),
            (false, true) => value.to_string(),
            (false, false) => format!("{name} = {value}"),
        };
        streams.output.push(line);
    }
}

impl GuestServices {
    /// The value this boot holds for the kernel parameter `name`, or `None` for one no program
    /// of it has set.
    #[must_use]
    pub fn kernel_parameter(&self, name: &str) -> Option<String> {
        self.held().kernel_parameters.get(name).cloned()
    }

    /// Record that a program of this guest set the kernel parameter `name` to `value`,
    /// answering whether the boot now holds it.
    ///
    /// A boot already holding `most` other parameters takes no further one: that is a change
    /// the kernel did not make, which the caller reports as one it refused.
    pub fn set_kernel_parameter(&self, name: &str, value: &str, most: usize) -> bool {
        let mut held = self.held();
        if !held.kernel_parameters.contains_key(name) && held.kernel_parameters.len() >= most {
            return false;
        }
        held.kernel_parameters
            .insert(name.to_string(), value.to_string());
        true
    }
}
