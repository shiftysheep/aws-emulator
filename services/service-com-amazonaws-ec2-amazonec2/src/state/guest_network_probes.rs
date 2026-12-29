// SPDX-License-Identifier: CC0-1.0

//! The programs a guest MEASURES THE NETWORK with: `ping`, which asks an address to answer and
//! reports whether a payload of a stated size crossed unbroken, and `tracepath`, which reports
//! the MTU it discovered on the way there.
//!
//! # Why a guest needs them
//!
//! A client that uses an instance as its observation point into the VPC asks two questions of
//! the path to another address, and each has its own program:
//!
//! * "does anything answer at that address, and what does the network do with a packet of this
//!   size" — `ping -M do -s <size>`, where "`-M do` prohibits fragmentation, even local one"
//!   (`ping(8)`), so a payload larger than the path carries is DROPPED rather than broken up and
//!   the sender is told the MTU that stopped it;
//! * "how large may a packet be" — `tracepath`, which "traces path to a network host discovering
//!   MTU along this path" (`tracepath(8)`) and resumes with the MTU it found.
//!
//! Both answer from the same two facts of the emulator's own records: the MTU of the path
//! ([`super::guest_path_mtu`]) and whether an ECHO is carried and admitted at all
//! ([`super::guest_network_paths::GuestNetworkView::echo`]) — the routes of the two subnets and
//! the security groups on the two interfaces, asked for the protocol an echo carries. So a
//! client that writes a rule admitting only its application's port sees its own ping time out,
//! and one whose packet crosses a gateway to the internet sees the 1500-byte limit that gateway
//! imposes.
//!
//! # What is real here
//!
//! Nothing here opens a socket, resolves a name against this host or waits on anything outside
//! this process: each packet is decided against the store's own records, and what the program
//! reports — the sizes, the MTU, the statistics and the status it exits with — follows from
//! that decision. The ROUND-TRIP TIME each reply carries is the time this emulator really took
//! to decide that packet, measured on the clock of the run it happened in and stated at the
//! finest resolution the programs' own output carries ([`reported_round_trip`]); nothing is
//! reported for a packet that was not sent.

use ::std::time::Instant;

use ::service_common::posix_shell_session::{
    command_base_name, program_option_value, EnvironmentPrograms, ProgramFiles, ProgramOutcome,
    ProgramStreams,
};

use super::guest_network_devices::GUEST_INTERFACE_MTU;
use super::guest_network_paths::{GuestEcho, GuestEchoPath, GuestNetworkView};
use super::guest_services::GuestServices;

/// The program that asks an address to ANSWER.
pub const ECHO_PROGRAM: &str = "ping";

/// The program that reports the MTU of the path to an address.
pub const PATH_MTU_PROGRAM: &str = "tracepath";

/// The status `ping` exits with when something answered it: "if `ping` does not receive any
/// reply packets at all it will exit with code 1" and "otherwise it exits with code 0"
/// (`ping(8)`).
const ANSWERED: i32 = 0;
const UNANSWERED: i32 = 1;

/// The status it exits with for an invocation it could not perform at all: "if an error occurred
/// it exits with code 2" (`ping(8)`), which is what a destination it cannot read as an address
/// comes to.
const PING_ERROR: i32 = 2;

/// What an echo request carries BESIDE its payload: the 8-byte ICMP header, and the 20-byte IPv4
/// header under it — which is why `ping -s 8972` fills a 9000-byte packet and crosses a
/// 9001-byte link, and `ping -s 1472` fills a 1500-byte one.
const ICMP_HEADER_BYTES: u32 = 8;
const IPV4_HEADER_BYTES: u32 = 20;

/// The payload `ping` sends when the invocation states no size: "the default is 56, which
/// translates into 64 ICMP data bytes when combined with the 8 bytes of ICMP header data"
/// (`ping(8)`).
const DEFAULT_PAYLOAD_BYTES: u32 = 56;

/// The largest payload one echo request may carry, which is what the invocation's `-s` is held
/// to: an IPv4 packet is at most 65535 bytes, so the payload is that less the two headers above.
const MAX_PAYLOAD_BYTES: u32 = 65_535 - ICMP_HEADER_BYTES - IPV4_HEADER_BYTES;

/// How many packets one invocation of either program may send, whatever it asked for.
///
/// THE EMULATOR'S OWN BOUND: the count is a caller's own word, so this is what keeps the work one
/// command can make this process do independent of what the script wrote. Far above the handful
/// of packets a measurement sends and far below what writing a line each would cost.
const MAX_PACKETS: u32 = 64;

/// The TTL a reply carries: the one the answering machine's own kernel sends with
/// (`net.ipv4.ip_default_ttl`, "the default value for the time-to-live field", 64 on these
/// images), undecremented because the VPC delivers between two of its own interfaces without a
/// router of the guest's own appearing in the path.
const REPLY_TTL: u32 = 64;

/// How many hops `tracepath` reports for an address of the account's own network: one. The VPC
/// "is a virtual network dedicated to your AWS account" whose fabric delivers between two of its
/// interfaces — a peering connection and a transit-gateway attachment included — without
/// presenting a hop of its own to the guest, so the far end answers at the first.
const HOPS_TO_THE_ACCOUNTS_NETWORK: u32 = 1;

/// How many hops `tracepath` probes when the invocation states no maximum: "`-m max_hops`
/// specifies maximum number of hops ... default is 30" (`tracepath(8)`).
const DEFAULT_MAX_HOPS: u32 = 30;

/// The fragmentation POLICY an invocation asked for: "`-M pmtudisc_opt` — select Path MTU
/// Discovery strategy ... `do` prohibits fragmentation, even local one, `want` does PMTU
/// discovery, fragmenting locally when packet size is large, `dont` does not set DF flag"
/// (`ping(8)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fragmentation {
    /// `do`: the packet is sent with DF set, so a link that cannot carry it drops it.
    Prohibited,
    /// `want` and `dont`, and the strategy an invocation naming none takes: a packet larger than
    /// the path is broken up rather than dropped, so it still arrives.
    Allowed,
}

/// The programs a guest of `view`'s machine measures the network with, over the services of that
/// guest — where what one of them DISCOVERS about a path is remembered
/// ([`GuestServices::discover_path_mtu`]).
#[must_use]
pub fn probe_programs(
    view: &GuestNetworkView,
    services: &GuestServices,
) -> Box<dyn EnvironmentPrograms> {
    Box::new(NetworkProbes {
        view: view.clone(),
        services: services.clone(),
    })
}

/// The measuring programs of one machine's guest, over what that machine can reach.
#[derive(Debug)]
struct NetworkProbes {
    /// What this machine can reach over the account's own network, read out of the store before
    /// the program ran.
    view: GuestNetworkView,
    /// The services of this guest, which is where the MTU one of these programs discovers for a
    /// path is kept — the route cache the machine's own `ip route get` then reports.
    services: GuestServices,
}

impl EnvironmentPrograms for NetworkProbes {
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let _ = files;
        let streams = self.performed(name, arguments)?;
        Some(ProgramOutcome {
            status: streams.status,
            output: streams.output,
        })
    }

    /// The form the session asks, which carries the DIAGNOSTICS these programs write: "the
    /// standard error … shall be used only for diagnostic messages" (POSIX.1 Shell & Utilities,
    /// STDERR), so the line `ping` writes about a packet it could not send is not part of what a
    /// script collects off standard output.
    fn run_invocation(
        &self,
        invocation: &::service_common::posix_shell_session::ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        let _ = files;
        self.performed(invocation.name, invocation.arguments)
    }

    /// Whether this invocation RUNS ON: a `ping` given neither a count nor a deadline "will
    /// operate until interrupted" (`ping(8)`), so it holds the shell that started it.
    fn runs_on(&self, name: &str, arguments: &[String]) -> bool {
        command_base_name(name) == ECHO_PROGRAM
            && Echo::read(arguments).is_some_and(|asked| asked.until_interrupted)
    }

    /// The programs this guest HAS, answered without performing anything: a program of the guest
    /// starts them as children of its own, and a child is a command SEARCH before it is a run.
    fn provides(&self, name: &str) -> bool {
        matches!(command_base_name(name), ECHO_PROGRAM | PATH_MTU_PROGRAM)
    }
}

impl NetworkProbes {
    /// Perform one invocation of either program, or answer `None` for another program's name and
    /// for a form this emulator performs nothing of.
    fn performed(&self, name: &str, arguments: &[String]) -> Option<ProgramStreams> {
        match command_base_name(name) {
            ECHO_PROGRAM => {
                let asked = Echo::read(arguments)?;
                let path = self.view.echo(&asked.destination);
                Some(match unresolved(ECHO_PROGRAM, &asked.destination, &path) {
                    Some(streams) => streams,
                    None => self.pinged(&asked, &path),
                })
            }
            PATH_MTU_PROGRAM => {
                let asked = PathTrace::read(arguments)?;
                let path = self.view.echo(&asked.destination);
                Some(match unresolved(PATH_MTU_PROGRAM, &asked.destination, &path) {
                    Some(streams) => streams,
                    None => self.traced(&asked, &path),
                })
            }
            _ => None,
        }
    }

    /// What `ping` writes for one invocation: the opening line naming the payload and the packet
    /// it fills, a line per packet, and the statistics after them.
    fn pinged(&self, asked: &Echo, path: &GuestEchoPath) -> ProgramStreams {
        let packet_bytes = asked.payload_bytes + ICMP_HEADER_BYTES + IPV4_HEADER_BYTES;
        let mut output = vec![format!(
            "PING {destination} ({address}) {payload}({packet}) bytes of data.",
            destination = asked.destination,
            address = path.address,
            payload = asked.payload_bytes,
            packet = packet_bytes,
        )];
        let mut errors: Vec<String> = Vec::new();
        let mut received = 0_u32;
        let mut failed = 0_u32;
        let mut times: Vec<f64> = Vec::new();
        let began = Instant::now();
        for sequence in 1..=asked.count {
            let sent = Instant::now();
            match self.answered(asked, path, packet_bytes, sequence) {
                Answer::Replied => {
                    received = received.saturating_add(1);
                    let took = reported_round_trip(sent.elapsed());
                    times.push(took);
                    // "`-q` — quiet output. Nothing is displayed except the summary lines at
                    // startup time and when finished" (`ping(8)`), so the line per reply is the
                    // one such an invocation leaves out.
                    if !asked.quiet {
                        output.push(format!(
                            "{bytes} bytes from {address}: icmp_seq={sequence} ttl={REPLY_TTL} \
                             time={took:.3} ms",
                            bytes = asked.payload_bytes + ICMP_HEADER_BYTES,
                            address = path.address,
                        ));
                    }
                }
                Answer::NothingCameBack => {}
                Answer::TooLarge { line, diagnostic } => {
                    failed = failed.saturating_add(1);
                    if let Some(line) = line.filter(|_| !asked.quiet) {
                        output.push(line);
                    }
                    if let Some(diagnostic) = diagnostic {
                        errors.push(diagnostic);
                    }
                }
            }
        }
        let elapsed = began.elapsed().as_millis();
        let transmitted = asked.count;
        let lost = transmitted.saturating_sub(received);
        let loss = lost
            .saturating_mul(100)
            .checked_div(transmitted)
            .unwrap_or_default();
        output.push(String::new());
        output.push(format!(
            "--- {destination} ping statistics ---",
            destination = asked.destination
        ));
        // "+N errors" is written only where a packet failed to go out at all, which is what a
        // payload the path cannot carry comes to.
        let errored = if failed > 0 {
            format!(", +{failed} errors")
        } else {
            String::new()
        };
        output.push(format!(
            "{transmitted} packets transmitted, {received} received{errored}, \
             {loss}% packet loss, time {elapsed}ms"
        ));
        if !times.is_empty() {
            let count = times.len() as f64;
            let min = times.iter().copied().fold(f64::INFINITY, f64::min);
            let max = times.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let average = times.iter().sum::<f64>() / count;
            let deviation = times
                .iter()
                .map(|took| (took - average).abs())
                .sum::<f64>()
                / count;
            output.push(format!(
                "rtt min/avg/max/mdev = {min:.3}/{average:.3}/{max:.3}/{deviation:.3} ms"
            ));
        }
        ProgramStreams {
            status: if received > 0 { ANSWERED } else { UNANSWERED },
            output,
            errors,
        }
    }

    /// What ONE echo request of `asked` came to.
    ///
    /// The size is decided before the path is: a packet larger than the link it would leave on
    /// never goes out at all, which the sender reports as its own local error, and one the
    /// FURTHER path cannot carry is dropped by the hop that cannot forward it — which reports
    /// the MTU that stopped it, and is why the next packet of the same run fails locally against
    /// the MTU the sender has now learned.
    fn answered(
        &self,
        asked: &Echo,
        path: &GuestEchoPath,
        packet_bytes: u32,
        sequence: u32,
    ) -> Answer {
        if asked.fragmentation == Fragmentation::Prohibited {
            if packet_bytes > GUEST_INTERFACE_MTU {
                return Answer::TooLarge {
                    line: None,
                    diagnostic: Some(local_error(GUEST_INTERFACE_MTU)),
                };
            }
            if let Some(path_mtu) = path.path_mtu.filter(|mtu| packet_bytes > *mtu) {
                // The hop that could not forward it answered with the MTU it can carry, and the
                // sender REMEMBERS that for the destination: "path MTU discovery" is exactly
                // this, which is why the next packet of the same run fails before it goes out.
                self.services.discover_path_mtu(&path.address, path_mtu);
                // The FIRST packet is answered by the hop that could not forward it; the sender
                // has learned the MTU by the next one, which then fails before it goes out.
                if sequence > 1 {
                    return Answer::TooLarge {
                        line: None,
                        diagnostic: Some(local_error(path_mtu)),
                    };
                }
                return Answer::TooLarge {
                    line: Some(format!(
                        "From {router} icmp_seq={sequence} Frag needed and DF set (mtu = \
                         {path_mtu})",
                        router = path.router.as_deref().unwrap_or(&path.address),
                    )),
                    diagnostic: None,
                };
            }
        }
        match path.answer {
            GuestEcho::Replied => Answer::Replied,
            // Nothing carried the packet, or no group of the two interfaces admits an echo
            // between them: nothing came back, which is what the loss the summary reports is.
            GuestEcho::Dropped | GuestEcho::Unreachable => Answer::NothingCameBack,
        }
    }

    /// What `tracepath` writes for one invocation: the local MTU it starts from, the MTU it
    /// discovered where that is smaller, the hop that answered, and the resume line after them.
    fn traced(&self, asked: &PathTrace, path: &GuestEchoPath) -> ProgramStreams {
        let local_mtu = GUEST_INTERFACE_MTU;
        // "`-l pktlen` sets the initial packet length": what it probes with, held to the payload
        // one packet may carry.
        let mut output = vec![format!(" 1?: [LOCALHOST]                      pmtu {local_mtu}")];
        let Some(path_mtu) = path.path_mtu.filter(|_| path.answer == GuestEcho::Replied) else {
            // Nothing answers on this path: every probe goes unanswered until the hop limit, and
            // the resume line carries the MTU the sender knows of its own link alone.
            for hop in 1..=asked.max_hops.min(MAX_PACKETS) {
                output.push(format!("{hop:2}:  no reply"));
            }
            output.push(format!("     Too many hops: pmtu {local_mtu}"));
            output.push(format!("     Resume: pmtu {local_mtu}"));
            return ProgramStreams {
                status: UNANSWERED,
                output,
                errors: Vec::new(),
            };
        };
        if path_mtu < local_mtu {
            // The hop that could not forward a packet of the local MTU reported the one it can,
            // which is the discovery this program exists to make — and which the sender
            // remembers for that destination.
            self.services.discover_path_mtu(&path.address, path_mtu);
            let sent = Instant::now();
            output.push(format!(
                " 1:  {router}{spacing}{took:.3}ms pmtu {path_mtu}",
                router = path.router.as_deref().unwrap_or(&path.address),
                spacing = "                                        ",
                took = reported_round_trip(sent.elapsed()),
            ));
        }
        for _ in 0..2 {
            let sent = Instant::now();
            output.push(format!(
                "{hop:2}:  {address}{spacing}{took:.3}ms reached",
                hop = HOPS_TO_THE_ACCOUNTS_NETWORK,
                address = path.address,
                spacing = "                                        ",
                took = reported_round_trip(sent.elapsed()),
            ));
        }
        output.push(format!(
            "     Resume: pmtu {path_mtu} hops {HOPS_TO_THE_ACCOUNTS_NETWORK} back \
             {HOPS_TO_THE_ACCOUNTS_NETWORK}"
        ));
        ProgramStreams {
            status: ANSWERED,
            output,
            errors: Vec::new(),
        }
    }
}

/// The finest round-trip time either program can STATE: both write the time a reply took in
/// milliseconds to three decimal places (`64 bytes from 10.0.0.1: icmp_seq=1 ttl=64 time=0.214
/// ms`), so one microsecond is the smallest figure that format carries.
const FINEST_REPORTED_MILLISECONDS: f64 = 0.001;

/// The round trip a reply that CAME BACK is reported as having taken, in the milliseconds the
/// programs above write.
///
/// `took` is measured on the clock of the run it happened in — the time this process really spent
/// deciding that packet against the records of the account's own network. Deciding one is faster
/// than the finest time the output format can state ([`FINEST_REPORTED_MILLISECONDS`]), and a
/// reply that arrived took a time greater than zero however small it was, so a measurement below
/// that resolution is stated AT it rather than as no time at all: `ping` writes a round trip for
/// every reply it got, and a reader of its statistics takes a zero as the reply never having been
/// timed. Nothing is reported through here for a packet that was not answered.
fn reported_round_trip(took: ::std::time::Duration) -> f64 {
    (took.as_secs_f64() * 1_000.0).max(FINEST_REPORTED_MILLISECONDS)
}

/// The diagnostic `ping` writes for a packet that never left the machine, naming the MTU that
/// stopped it: "local error: Message too long" is the stack's own answer (`EMSGSIZE`) to a packet
/// larger than the link it would go out on.
fn local_error(mtu: u32) -> String {
    format!("{ECHO_PROGRAM}: local error: Message too long, mtu={mtu}")
}

/// What ONE echo request came to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Answer {
    /// The machine at that address answered it.
    Replied,
    /// It was sent and nothing came back.
    NothingCameBack,
    /// It was too large for a link on the way, so it was never carried: the line the sender
    /// writes about the hop that told it so, and the diagnostic it writes when the packet failed
    /// before leaving at all.
    TooLarge {
        line: Option<String>,
        diagnostic: Option<String>,
    },
}

/// One invocation of `ping`, as its arguments state it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Echo {
    /// The address or name it was asked to reach.
    destination: String,
    /// How many packets it sends ("`-c count` — stop after sending count ECHO_REQUEST
    /// packets"), held to [`MAX_PACKETS`].
    count: u32,
    /// Whether it was given neither a count nor a deadline, which leaves it sending until it is
    /// interrupted.
    until_interrupted: bool,
    /// The payload each carries ("`-s packetsize` — specifies the number of data bytes to be
    /// sent").
    payload_bytes: u32,
    /// What it does with a packet larger than the path ([`Fragmentation`]).
    fragmentation: Fragmentation,
    /// Whether only the summary is written (`-q`).
    quiet: bool,
}

/// The options of `ping` whose VALUE is the next word, and which this emulator reads nothing
/// else off: how long between packets, how long it waits for a reply, how long the whole run
/// lasts, the TTL it sends with, the interface and address it sends from, the pattern it fills
/// the payload with, the type of service, the preload and the socket buffer.
const ECHO_VALUE_OPTIONS: &[&str] = &[
    "-i", "-W", "-w", "-t", "-I", "-p", "-Q", "-l", "-S", "-F", "-N",
];

/// The options of `ping` that carry no value at all and change nothing this emulator reports:
/// numeric output, the family it is asked for, a timestamp per line, the audible and flood
/// forms, the adaptive form, the broadcast forms, the "don't route" form and the verbose one.
const ECHO_FLAGS: &[&str] = &[
    "-n", "-4", "-D", "-a", "-A", "-b", "-B", "-d", "-r", "-v", "-U", "-f", "-O", "-R",
];

impl Echo {
    /// What `arguments` ask for, or `None` for a form this emulator performs nothing of: an
    /// invocation naming no destination, one naming a size or a count that is no number, one
    /// asking for a family this emulator holds no addresses of, and one carrying an option this
    /// program's own usage does not have.
    fn read(arguments: &[String]) -> Option<Self> {
        let mut count: Option<u32> = None;
        let mut deadline = false;
        let mut payload_bytes = DEFAULT_PAYLOAD_BYTES;
        let mut fragmentation = Fragmentation::Allowed;
        let mut quiet = false;
        let mut destination: Option<String> = None;
        let mut words = arguments.iter();
        while let Some(word) = words.next() {
            if !word.starts_with('-') {
                destination = Some(word.clone());
                continue;
            }
            if let Some(stated) = program_option_value(word, &mut words, &["-c"]) {
                count = Some(stated?.parse().ok()?);
                continue;
            }
            if let Some(stated) = program_option_value(word, &mut words, &["-s"]) {
                payload_bytes = stated?.parse().ok()?;
                if payload_bytes > MAX_PAYLOAD_BYTES {
                    return None;
                }
                continue;
            }
            if let Some(stated) = program_option_value(word, &mut words, &["-M"]) {
                fragmentation = match stated?.as_str() {
                    "do" | "pmtudisc_do" => Fragmentation::Prohibited,
                    "want" | "dont" | "pmtudisc_want" | "pmtudisc_dont" => Fragmentation::Allowed,
                    // A strategy this program's own usage does not have.
                    _ => return None,
                };
                continue;
            }
            if word == "-q" {
                quiet = true;
                continue;
            }
            if let Some(stated) = program_option_value(word, &mut words, ECHO_VALUE_OPTIONS) {
                // A deadline makes a run that was given no count end on its own.
                if word.starts_with("-w") {
                    deadline = true;
                }
                let _ = stated?;
                continue;
            }
            if ECHO_FLAGS.contains(&word.as_str()) {
                continue;
            }
            // Every other option asks for something this emulator performs nothing of — the IPv6
            // family above all, which no interface of this emulator answers at.
            return None;
        }
        Some(Self {
            destination: destination?,
            count: count.unwrap_or(1).clamp(1, MAX_PACKETS),
            until_interrupted: count.is_none() && !deadline,
            payload_bytes,
            fragmentation,
            quiet,
        })
    }
}

/// One invocation of `tracepath`, as its arguments state it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PathTrace {
    /// The address or name it was asked to trace the path to.
    destination: String,
    /// How many hops it probes ("`-m max_hops`").
    max_hops: u32,
}

impl PathTrace {
    /// What `arguments` ask for, or `None` for a form this emulator performs nothing of.
    ///
    /// The options are the program's own: the maximum hops, the initial packet length, the port
    /// it probes, and the flags that only change how it writes what it found.
    fn read(arguments: &[String]) -> Option<Self> {
        let mut max_hops = DEFAULT_MAX_HOPS;
        let mut destination: Option<String> = None;
        let mut words = arguments.iter();
        while let Some(word) = words.next() {
            if !word.starts_with('-') {
                // The destination is the first operand; the second, where a port stands as one,
                // is the port it probes and changes nothing reported here.
                if destination.is_none() {
                    destination = Some(word.clone());
                }
                continue;
            }
            if let Some(stated) = program_option_value(word, &mut words, &["-m"]) {
                max_hops = stated?.parse().ok()?;
                continue;
            }
            if let Some(stated) = program_option_value(word, &mut words, &["-l", "-p"]) {
                let _ = stated?;
                continue;
            }
            // "`-n` print primitive IP addresses", "`-b` print both", "`-4` use IPv4".
            if matches!(word.as_str(), "-n" | "-b" | "-4") {
                continue;
            }
            return None;
        }
        Some(Self {
            destination: destination?,
            max_hops: max_hops.clamp(1, MAX_PACKETS),
        })
    }
}

/// What either program answers for a destination it could not resolve AT ALL: a name no resolver
/// of this account answers for is a name error rather than a measurement, which is what the
/// program exits with ([`PING_ERROR`]).
///
/// `None` for every destination that IS an address: a packet to an address nothing of the
/// account answers at was still sent, which the statistics report as loss rather than as a name
/// nothing resolved.
fn unresolved(program: &str, destination: &str, path: &GuestEchoPath) -> Option<ProgramStreams> {
    let resolved = path.answer != GuestEcho::Unreachable
        || destination.trim().parse::<::std::net::IpAddr>().is_ok();
    (!resolved).then(|| ProgramStreams {
        status: PING_ERROR,
        output: Vec::new(),
        errors: vec![format!("{program}: {destination}: Name or service not known")],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the invocation is read off the options `ping`'s own usage has, and an invocation
    /// carrying anything else is one this emulator performs nothing of.
    ///
    /// The rows span what the rule generalises over: each option that carries a value, the
    /// flags, the three fragmentation strategies, the spelling with the value joined to the
    /// option, and the forms that name nothing to reach.
    #[test]
    fn the_echo_invocation_is_read_off_the_programs_own_options() {
        let words = |line: &str| -> Vec<String> {
            line.split_whitespace().map(str::to_string).collect()
        };
        for (case, line, expected) in [
            (
                "the form a jumbo-frame measurement is written with",
                "-M do -s 8972 -c 3 10.0.2.10",
                Some((8_972_u32, 3_u32, Fragmentation::Prohibited)),
            ),
            (
                "the same with the values joined to their options",
                "-Mdo -s8972 -c3 10.0.2.10",
                Some((8_972, 3, Fragmentation::Prohibited)),
            ),
            (
                "a plain reachability check",
                "-c 2 10.0.2.10",
                Some((DEFAULT_PAYLOAD_BYTES, 2, Fragmentation::Allowed)),
            ),
            (
                "a run that may fragment locally",
                "-M want -s 8972 -c 1 10.0.2.10",
                Some((8_972, 1, Fragmentation::Allowed)),
            ),
            (
                "a run that sets no DF flag",
                "-M dont -c 1 10.0.2.10",
                Some((DEFAULT_PAYLOAD_BYTES, 1, Fragmentation::Allowed)),
            ),
            (
                "the flags and value options it may carry beside them",
                "-n -D -q -i 0.2 -W 2 -w 5 -t 64 -c 4 10.0.2.10",
                Some((DEFAULT_PAYLOAD_BYTES, 4, Fragmentation::Allowed)),
            ),
            (
                "a count past what one invocation may send, held to the bound",
                "-c 100000 10.0.2.10",
                Some((DEFAULT_PAYLOAD_BYTES, MAX_PACKETS, Fragmentation::Allowed)),
            ),
            ("no destination at all", "-c 1", None),
            ("a count that is no number", "-c three 10.0.2.10", None),
            ("a size past what one packet may carry", "-s 70000 10.0.2.10", None),
            ("a strategy the usage does not have", "-M maybe 10.0.2.10", None),
            ("the family this emulator holds no addresses of", "-6 -c 1 ::1", None),
        ] {
            let read = Echo::read(&words(line));
            match expected {
                Some((payload, count, fragmentation)) => {
                    let asked = read.unwrap_or_else(|| {
                        panic!("case {case:?}: expected {line:?} to be performed")
                    });
                    assert_eq!(
                        (asked.payload_bytes, asked.count, asked.fragmentation),
                        (payload, count, fragmentation),
                        "case {case:?}: expected {payload}/{count}/{fragmentation:?}, got \
                         {asked:?}"
                    );
                }
                None => assert!(
                    read.is_none(),
                    "case {case:?}: expected {line:?} to be performed by nothing, got {read:?}"
                ),
            }
        }
    }

    /// RULE: a `ping` given neither a count nor a deadline operates until it is interrupted, so
    /// it holds the shell that started it; one given either ends on its own.
    #[test]
    fn a_ping_without_a_count_or_a_deadline_runs_on() {
        let programs = probe_programs(&GuestNetworkView::default(), &GuestServices::default());
        for (case, line, runs_on) in [
            ("neither a count nor a deadline", vec!["10.0.2.10"], true),
            ("a count", vec!["-c", "3", "10.0.2.10"], false),
            ("a deadline", vec!["-w", "5", "10.0.2.10"], false),
        ] {
            let arguments: Vec<String> = line.iter().map(|word| (*word).to_string()).collect();
            let answered = programs.runs_on(ECHO_PROGRAM, &arguments);
            assert_eq!(
                answered, runs_on,
                "case {case:?}: expected runs_on={runs_on}, got {answered}"
            );
        }
    }

    /// RULE: both programs are programs the guest HAS, under their own names and through an
    /// absolute path, and no other name resolves to them.
    #[test]
    fn the_guest_has_both_programs_under_their_own_names() {
        let programs = probe_programs(&GuestNetworkView::default(), &GuestServices::default());
        for (case, name, provided) in [
            ("the echo program", ECHO_PROGRAM, true),
            ("the path program", PATH_MTU_PROGRAM, true),
            ("the echo program by absolute path", "/usr/bin/ping", true),
            ("the path program by absolute path", "/usr/bin/tracepath", true),
            ("another program of the machine", "curl", false),
            ("a name nothing provides", "ping6", false),
        ] {
            let answered = programs.provides(name);
            assert_eq!(
                answered, provided,
                "case {case:?}: expected provides({name})={provided}, got {answered}"
            );
        }
    }

    /// RULE: a machine with no network of its own answers no echo, and the statistics report
    /// every packet lost — the status being the one `ping` exits with when nothing replied.
    #[test]
    fn an_echo_nothing_answers_reports_every_packet_lost() {
        let programs = probe_programs(&GuestNetworkView::default(), &GuestServices::default());
        let arguments: Vec<String> = ["-c", "3", "10.0.2.10"]
            .iter()
            .map(|word| (*word).to_string())
            .collect();
        let streams = programs
            .run_invocation(
                &::service_common::posix_shell_session::ProgramInvocation {
                    name: ECHO_PROGRAM,
                    arguments: &arguments,
                    standard_input: None,
                    working_directory: "/",
                    environment: &::std::collections::BTreeMap::new(),
                    error_stream_file: None,
                },
                &mut NoFiles,
            )
            .expect("the guest has the echo program");
        assert_eq!(
            streams.status, UNANSWERED,
            "case an unanswered echo: expected status {UNANSWERED}, got {streams:?}"
        );
        assert!(
            streams
                .output
                .iter()
                .any(|line| line.contains("3 packets transmitted, 0 received")
                    && line.contains("100% packet loss")),
            "case an unanswered echo: expected every packet lost, got {:?}",
            streams.output
        );
    }

    /// RULE: a reply that CAME BACK is reported as having taken the time it was measured to take,
    /// stated in the milliseconds the programs write and never as no time at all — so a reader of
    /// the statistics can tell a timed reply from a packet that was never answered.
    ///
    /// The rows span what the rule generalises over: a measurement below the finest figure the
    /// output format carries, one exactly at it, and ones above it by three orders of magnitude.
    #[test]
    fn a_measured_round_trip_is_reported_at_the_resolution_the_output_carries() {
        for (case, took, expected) in [
            ("a decision faster than the output's resolution", 120_u64, FINEST_REPORTED_MILLISECONDS),
            ("a decision of exactly that resolution", 1_000, FINEST_REPORTED_MILLISECONDS),
            ("a decision of ten microseconds", 10_000, 0.010),
            ("a decision of a quarter millisecond", 250_000, 0.250),
            ("a decision of two milliseconds", 2_000_000, 2.0),
        ] {
            let reported = reported_round_trip(::std::time::Duration::from_nanos(took));
            assert!(
                (reported - expected).abs() <= expected * 1e-12,
                "case {case:?}: expected {took} ns to be reported as {expected} ms, got {reported}"
            );
            assert!(
                reported > 0.0 && format!("{reported:.3}") != "0.000",
                "case {case:?}: a reply that came back is never written as no time at all, got \
                 {reported:.3}"
            );
        }
    }

    /// A tree with nothing in it, for a program that touches no file.
    #[derive(Debug)]
    struct NoFiles;

    impl ProgramFiles for NoFiles {
        fn read(&self, _path: &str) -> Option<String> {
            None
        }

        fn write(&mut self, _path: &str, _contents: &str) -> bool {
            false
        }

        fn remove(&mut self, _path: &str) -> bool {
            false
        }
    }
}
