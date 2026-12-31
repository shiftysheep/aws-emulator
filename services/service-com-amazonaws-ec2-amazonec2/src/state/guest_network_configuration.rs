// SPDX-License-Identifier: CC0-1.0

//! How a program inside one instance's guest CONFIGURES the addresses of its own network devices
//! and reads them back — the `ip` utility every Linux guest of this emulator's images ships.
//!
//! # Why a guest needs it
//!
//! A secondary private IPv4 address the control plane assigns a network interface is delivered to
//! the instance, but the guest's own kernel answers for it only once the address is CONFIGURED on
//! the device: "after you assign a secondary private IPv4 address to an instance, you must
//! configure the operating system on the instance to recognize the secondary private IPv4
//! address" (Amazon EC2 User Guide, "Assign a secondary private IPv4 address"). The documented
//! way to do that is `ip addr add <address>/<prefix> dev <device>`, and the way to confirm it is
//! `ip addr show`. A guest with no such program leaves every one of those bootstrap scripts —
//! multi-address services, failover addresses, CNI plugins — with nothing to run.
//!
//! # What is real here
//!
//! The DEVICES are the network interfaces the control plane holds attached to the instance
//! ([`super::guest_network_devices`], which is also what the kernel publishes under
//! `/sys/class/net`), so a device this utility names is an interface the account really has and a
//! device it does not hold is reported as one the machine has not got. The addresses it reports
//! are the interface's own, out of the same records `DescribeNetworkInterfaces` serialises, plus
//! the ones programs of THIS boot configured ([`GuestRuntime::configured_addresses`], kept on the
//! instance until its machine comes up again — a kernel's addresses are a fact of the boot).
//! Nothing here opens a socket, reaches a host interface or invents an address: an invocation in
//! a form this emulator performs nothing of answers as a command that could not be run.

use ::service_common::posix_shell_session::{
    EnvironmentPrograms, ProgramFiles, ProgramInvocation, ProgramOutcome, ProgramStreams,
};

use super::cidr_block_contains_address;
use super::guest_console::GuestMachine;
use super::guest_network_devices::GuestNetworkDevice;
use super::guest_services::GuestServices;

/// The program a guest configures and reports its own addresses and links with.
pub const GUEST_IP_PROGRAM: &str = "ip";

/// The status it exits with when it did what it was asked.
const SUCCESS: i32 = 0;

/// The status `ip` exits with when the invocation named a device the machine has not got — the
/// utility's own argument failure — and the one it exits with when the kernel refused the change
/// ("RTNETLINK answers: …"), which is a request the machine understood and would not perform.
const BAD_ARGUMENT: i32 = 1;
const KERNEL_REFUSED: i32 = 2;

/// How many addresses one program of a guest may configure on ONE of its devices.
///
/// THIS NUMBER IS THE EMULATOR'S: the addresses are a caller's own words, so what one run can make
/// this store retain is bounded here. Far above the private addresses any instance type permits on
/// one interface (`NetworkInfo$Ipv4AddressesPerInterface`, at most 50) and far below what keeping
/// them costs this process.
pub const MAX_CONFIGURED_ADDRESSES_PER_DEVICE: usize = 64;

/// The prefix length an address configured without one carries: a single host, which is what
/// `ip addr add <address> dev <device>` configures when the invocation states no prefix.
const HOST_PREFIX_LENGTH: u32 = 32;

/// The destination a guest's DEFAULT route carries, as `ip` writes it and as an invocation
/// narrows a report of the table to it.
const DEFAULT_ROUTE: &str = "default";

/// The metric the routes a guest's own network configuration leaves carry, which is the one
/// `dhclient` of these images installs them with.
const ROUTE_METRIC: u32 = 512;

/// The second line `ip route get` writes, which says the answer came out of the ROUTE CACHE
/// rather than from a lookup of the table.
const CACHED: &str = "    cache";

/// The on-link route of one device: the range of its own subnet, reached over that device
/// without a gateway — "proto kernel scope link", as the kernel installs it with the address.
fn on_link_route(device: &str, subnet: &str, address: &str) -> String {
    format!("{subnet} dev {device} proto kernel scope link src {address} metric {ROUTE_METRIC}")
}

/// The flags the kernel reports for a device that is up, as `ip` writes them, and the queueing
/// discipline and group every device of these machines reports.
const DEVICE_FLAGS: &str = "<BROADCAST,MULTICAST,UP,LOWER_UP>";
const LOOPBACK_FLAGS: &str = "<LOOPBACK,UP,LOWER_UP>";
const DEVICE_STATE: &str = "state UP group default";
const LOOPBACK_STATE: &str = "state UNKNOWN group default";

/// The broadcast address `ip` writes for an Ethernet link, and the one it writes for a loopback.
const ETHERNET_BROADCAST: &str = "ff:ff:ff:ff:ff:ff";
const LOOPBACK_BROADCAST: &str = "00:00:00:00:00:00";

/// The programs a guest configures its own network with, for a session that runs a program of
/// that guest.
///
/// `None` for a machine this store holds no network device of at all: such a guest has no device
/// to configure, which is the same answer a shell gives for a utility it has not got.
#[must_use]
pub fn network_configuration_programs(
    machine: &GuestMachine,
    services: &GuestServices,
) -> Option<Box<dyn EnvironmentPrograms>> {
    (!machine.network_devices.is_empty()).then(|| {
        Box::new(NetworkConfigurationPrograms {
            devices: machine.network_devices.clone(),
            services: services.clone(),
        }) as Box<dyn EnvironmentPrograms>
    })
}

/// The network-configuration programs of one machine's guest.
///
/// Holds that machine's devices and the runtime its own programs change — no store guard, no
/// engine and no host handle is reachable from a program.
#[derive(Debug)]
struct NetworkConfigurationPrograms {
    /// The devices these programs configure and report, read once when they were installed.
    devices: Vec<GuestNetworkDevice>,
    /// Where an address this guest configures is recorded, and where one it reports was read
    /// from.
    services: GuestServices,
}

impl EnvironmentPrograms for NetworkConfigurationPrograms {
    /// What `ip` answers on STANDARD OUTPUT alone, for a caller that reads one stream.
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

    /// The form the session asks, which carries the DIAGNOSTIC `ip` writes for a request it could
    /// not perform: "the standard error … shall be used only for diagnostic messages" (POSIX.1
    /// Shell & Utilities, STDERR), so a script's `>/dev/null` does not take it with it.
    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        let _ = files;
        self.performed(invocation.name, invocation.arguments)
    }

    /// The program this guest HAS, answered without performing anything (see
    /// [`::service_common::posix_shell_session::EnvironmentPrograms::provides`]): a program
    /// running inside the guest starts it as a child of its own, and a child is a command SEARCH
    /// before it is a run.
    fn provides(&self, name: &str) -> bool {
        ::service_common::posix_shell_session::command_base_name(name) == GUEST_IP_PROGRAM
    }
}

impl NetworkConfigurationPrograms {
    /// Perform one invocation of `ip`, or answer `None` for another program's name and for a form
    /// this emulator performs nothing of.
    ///
    /// A program named by its absolute path is the same program, as a shell resolving a name on
    /// `PATH` finds.
    fn performed(&self, name: &str, arguments: &[String]) -> Option<ProgramStreams> {
        let name = name.rsplit('/').next().unwrap_or(name);
        if name != GUEST_IP_PROGRAM {
            return None;
        }
        let asked = match Invocation::read(arguments)? {
            // A word the utility's own grammar names no command of is NOT an operand: "Command
            // … is unknown" is what `ip` answers for it, and reading it as the device or the
            // address a command carries would report a request the machine never performed as
            // one it did.
            Read::UnknownCommand { object, word } => {
                return Some(Self::unknown_command(object, &word))
            }
            Read::Asked(asked) => asked,
        };
        match asked.what {
            Object::Address => match asked.action {
                Action::Show => Some(self.shown_addresses(&asked)),
                Action::Add => Some(self.configured(&asked, Change::Add)),
                Action::Replace => Some(self.configured(&asked, Change::Replace)),
                Action::Delete => Some(self.configured(&asked, Change::Delete)),
                Action::Flush => Some(self.flushed(&asked)),
                // A route is what a `get` asks for, and a link is what a `set` is about; no
                // address of a device is either.
                Action::Get | Action::Set => None,
            },
            Object::Link => match asked.action {
                Action::Show => Some(self.shown_links(&asked)),
                Action::Set => self.link_state(&asked),
                // A virtual link is one the machine's own driver has none of, so adding or
                // removing one is an invocation that did not run.
                Action::Add | Action::Replace | Action::Delete | Action::Flush | Action::Get => {
                    None
                }
            },
            Object::Route => match asked.action {
                Action::Show => Some(self.shown_routes(&asked)),
                Action::Get => Some(self.route_to(&asked)),
                // A route a program of this guest adds is a route of the kernel's own table,
                // which this emulator holds nothing of: the table a guest routes by is the one
                // its network configures ([`Self::shown_routes`]).
                Action::Add | Action::Replace | Action::Delete | Action::Flush | Action::Set => {
                    None
                }
            },
        }
    }

    /// The diagnostic `ip` writes for a command word its own grammar names nothing of, as its
    /// own failure: the object's help is what it points the caller at.
    fn unknown_command(object: &'static str, word: &str) -> ProgramStreams {
        ProgramStreams {
            status: BAD_ARGUMENT,
            output: Vec::new(),
            errors: vec![format!(
                "Command \"{word}\" is unknown, try \"ip {object} help\"."
            )],
        }
    }

    /// Whether the invocation's device is one the machine HAS, as the state a `link set` asks
    /// for: every device of these machines is up from the moment its driver brought it up, so
    /// asking for that state is a change the kernel has already made.
    ///
    /// Taking a device DOWN is a change this emulator holds nothing of — what a machine whose
    /// interface is down reaches is a fact of the account's network, which this guest's own
    /// records do not carry — so that form, and a form naming an attribute of the link, is
    /// answered the way every other form this emulator performs nothing of is (`ip route add`,
    /// `ip link add`): as a command that did not run.
    fn link_state(&self, asked: &Invocation) -> Option<ProgramStreams> {
        let named = asked.device.as_deref()?;
        let state = asked.link_state.as_deref()?;
        if self.device(named).is_none() {
            return Some(Self::no_such_device(named));
        }
        (state == LINK_STATE_UP).then(|| ProgramStreams {
            status: SUCCESS,
            output: Vec::new(),
            errors: Vec::new(),
        })
    }

    /// Take EVERY address a program of this boot configured off the device the invocation names
    /// (`ip addr flush dev <device>`), which is what a script that re-arms a machine runs first.
    ///
    /// The addresses it takes off are the ones a program CONFIGURED, for the same reason a
    /// `delete` only reaches those ([`Self::configured`]): the address the interface record
    /// holds is the machine's own configuration rather than something a program of its guest
    /// put there.
    fn flushed(&self, asked: &Invocation) -> ProgramStreams {
        let Some(named) = asked.device.as_deref() else {
            return ProgramStreams {
                status: BAD_ARGUMENT,
                output: Vec::new(),
                errors: vec!["Not enough information: \"dev\" argument is required.".to_string()],
            };
        };
        if self.device(named).is_none() {
            return Self::no_such_device(named);
        }
        for written in self.services.configured_addresses_of(named) {
            if let Some(address) = written.split('/').next() {
                self.services.unconfigure_address(named, address);
            }
        }
        ProgramStreams {
            status: SUCCESS,
            output: Vec::new(),
            errors: Vec::new(),
        }
    }

    /// The device `named` names, or `None` for one this machine has not got.
    fn device(&self, named: &str) -> Option<&GuestNetworkDevice> {
        self.devices.iter().find(|device| device.name == named)
    }

    /// The diagnostic `ip` writes for a device the machine has not got, as its own failure.
    fn no_such_device(named: &str) -> ProgramStreams {
        ProgramStreams {
            status: BAD_ARGUMENT,
            output: Vec::new(),
            errors: vec![format!("Cannot find device \"{named}\"")],
        }
    }

    /// CONFIGURE `asked`'s address on its device (`add`, `replace`), or take it off again
    /// (`delete`).
    ///
    /// The kernel refuses an ADD of an address the device already holds and the removal of one it
    /// does not ("RTNETLINK answers: …"), which is what a script that configures an address twice
    /// reads; a REPLACE is "the same as add, except that if the address already exists it is
    /// replaced" (`ip-address(8)`), so the script that re-arms a machine is answered the change
    /// rather than the refusal.
    fn configured(&self, asked: &Invocation, change: Change) -> ProgramStreams {
        let Some(named) = asked.device.as_deref() else {
            // "Device" is a required argument of both forms, so an invocation naming none is one
            // this utility performs nothing of.
            return ProgramStreams {
                status: BAD_ARGUMENT,
                output: Vec::new(),
                errors: vec!["Not enough information: \"dev\" argument is required.".to_string()],
            };
        };
        let Some(device) = self.device(named) else {
            return Self::no_such_device(named);
        };
        let Some(address) = asked.address.clone() else {
            return ProgramStreams {
                status: BAD_ARGUMENT,
                output: Vec::new(),
                errors: vec!["Not enough information: \"address\" argument is required."
                    .to_string()],
            };
        };
        // The addresses the DEVICE already answers at: the interface's own, which its guest is
        // configured with when the machine comes up, and the ones a program of this boot added.
        // A DELETE is asked of the ones a program CONFIGURED: the address the interface record
        // holds is the machine's own configuration, which no program of this guest takes off it,
        // so a request to remove one is answered the way the kernel answers a request for an
        // address it holds no configuration record of.
        let held_by_machine = self
            .addresses_of(device)
            .iter()
            .any(|configured| configured.address == address.address);
        let configured_now = self
            .services
            .configured_addresses_of(&device.name)
            .iter()
            .filter_map(|written| written.split('/').next())
            .any(|configured| configured == address.address);
        let recorded = match change {
            Change::Add if held_by_machine => {
                return ProgramStreams {
                    status: KERNEL_REFUSED,
                    output: Vec::new(),
                    errors: vec!["RTNETLINK answers: File exists".to_string()],
                };
            }
            Change::Add => self.services.configure_address(
                named,
                &address.written(),
                MAX_CONFIGURED_ADDRESSES_PER_DEVICE,
            ),
            // The address of the INTERFACE itself is the machine's own configuration rather than
            // something a program of its guest put there, so a replace of it is answered the way
            // the kernel answers a replace that found the address already exactly as asked: the
            // device holds it, and there is nothing of this boot's own to record.
            Change::Replace if held_by_machine && !configured_now => true,
            Change::Replace => {
                // What this boot configured for that address is REPLACED, so the prefix the
                // invocation states is the one the device holds from now on.
                if configured_now {
                    self.services.unconfigure_address(named, &address.address);
                }
                self.services.configure_address(
                    named,
                    &address.written(),
                    MAX_CONFIGURED_ADDRESSES_PER_DEVICE,
                )
            }
            Change::Delete if !configured_now => {
                return ProgramStreams {
                    status: KERNEL_REFUSED,
                    output: Vec::new(),
                    errors: vec!["RTNETLINK answers: Cannot assign requested address".to_string()],
                };
            }
            Change::Delete => self.services.unconfigure_address(named, &address.address),
        };
        if !recorded {
            // The machine has no record left to keep this address in, which is a change the
            // kernel did not make.
            return ProgramStreams {
                status: KERNEL_REFUSED,
                output: Vec::new(),
                errors: vec!["RTNETLINK answers: No buffer space available".to_string()],
            };
        }
        ProgramStreams {
            status: SUCCESS,
            output: Vec::new(),
            errors: Vec::new(),
        }
    }

    /// What `ip route show` writes: the routes the machine's own kernel holds, which are the ones
    /// its network configured it with.
    ///
    /// A guest of a VPC is configured by DHCP, and what that leaves in the table is the same
    /// three routes per interface: the DEFAULT route through the VPC router of its subnet — "the
    /// second IP address of the subnet's CIDR block is reserved by AWS for the VPC router"
    /// (Amazon VPC User Guide, "Subnet CIDR blocks"), which is the gateway every packet leaving
    /// the subnet goes to — the on-link route for the subnet's own range, and the host route to
    /// that router. The VPC's own route table is NOT in it: a route table of the account decides
    /// what the network does with a packet the machine has already sent, and nothing of it
    /// reaches the guest's kernel.
    ///
    /// An invocation narrowed to `default` is answered with the default route alone, which is
    /// what the documented line asking which interface carries the machine's traffic reads.
    fn shown_routes(&self, asked: &Invocation) -> ProgramStreams {
        let narrowed = asked.destination.as_deref();
        if narrowed.is_some_and(|narrowed| narrowed != DEFAULT_ROUTE) {
            // A prefix other than the default route: the table holds the on-link route of each
            // subnet, so anything else selects nothing rather than being invented.
            let selected: Vec<String> = self
                .routed_devices()
                .into_iter()
                .filter_map(|device| {
                    let (_, subnet, address) = self.routing_of(&device)?;
                    (Some(subnet.as_str()) == narrowed).then(|| on_link_route(&device, &subnet, &address))
                })
                .collect();
            return ProgramStreams {
                status: SUCCESS,
                output: selected,
                errors: Vec::new(),
            };
        }
        let mut output: Vec<String> = Vec::new();
        for device in self.routed_devices() {
            let Some((router, subnet, address)) = self.routing_of(&device) else {
                continue;
            };
            output.push(format!(
                "{DEFAULT_ROUTE} via {router} dev {device} proto dhcp src {address} metric \
                 {ROUTE_METRIC}"
            ));
            if narrowed.is_some() {
                continue;
            }
            output.push(on_link_route(&device, &subnet, &address));
            output.push(format!(
                "{router} dev {device} proto dhcp scope link src {address} metric {ROUTE_METRIC}"
            ));
        }
        ProgramStreams {
            status: SUCCESS,
            output,
            errors: Vec::new(),
        }
    }

    /// What `ip route get <address>` writes: the ONE route the kernel would send a packet to that
    /// address by — the device it leaves on, the gateway it goes to where the address is off-link,
    /// and the address it is sent FROM.
    ///
    /// "Get a single route to a destination and print its contents" (`ip-route(8)`): the answer
    /// is the route of the device whose own subnet holds the address, and otherwise the default
    /// route's device, since every address outside the machine's own subnets is carried by it.
    /// An address of the machine itself is a LOCAL route, which never leaves the loopback.
    fn route_to(&self, asked: &Invocation) -> ProgramStreams {
        let Some(destination) = asked.destination.as_deref() else {
            return ProgramStreams {
                status: BAD_ARGUMENT,
                output: Vec::new(),
                errors: vec!["Error: either \"to\" is duplicate, or \"\" is a garbage."
                    .to_string()],
            };
        };
        if destination.parse::<::std::net::Ipv4Addr>().is_err() {
            return ProgramStreams {
                status: BAD_ARGUMENT,
                output: Vec::new(),
                errors: vec![format!(
                    "Error: any valid prefix is expected rather than \"{destination}\"."
                )],
            };
        }
        let devices = self.routed_devices();
        // An address of the machine ITSELF never leaves it: the kernel answers such a route as a
        // local one on the loopback.
        let own = devices.iter().any(|device| {
            self.addresses_of_named(device)
                .iter()
                .any(|held| held == destination)
        });
        if own || destination.starts_with("127.") {
            return ProgramStreams {
                status: SUCCESS,
                output: vec![
                    format!("local {destination} dev lo src {destination} uid 0"),
                    CACHED.to_string(),
                ],
                errors: Vec::new(),
            };
        }
        // The device whose own subnet HOLDS the address answers for it on-link; every other
        // address is carried by the default route's device, which is the machine's first.
        let on_link = devices.iter().find(|device| {
            self.routing_of(device)
                .is_some_and(|(_, subnet, _)| cidr_block_contains_address(&subnet, destination))
        });
        let selected = on_link.or_else(|| devices.first());
        let Some((router, _, address)) = selected.and_then(|device| self.routing_of(device)) else {
            // A machine with no address of its own carries nothing to any destination, which is
            // what the kernel answers for a route it has none of.
            return ProgramStreams {
                status: KERNEL_REFUSED,
                output: Vec::new(),
                errors: vec!["RTNETLINK answers: Network is unreachable".to_string()],
            };
        };
        let device = selected.cloned().unwrap_or_default();
        let line = if on_link.is_some() {
            format!("{destination} dev {device} src {address} uid 0")
        } else {
            format!("{destination} via {router} dev {device} src {address} uid 0")
        };
        // What the CACHE holds for that destination: the MTU a program of this boot discovered
        // for the path, where one did — "path MTU discovery" leaves exactly that in the route
        // cache, and `ip route get` reports it on the cache line
        // ([`super::guest_services::GuestRuntime::discovered_path_mtu`]).
        let cached = match self.services.discovered_path_mtu(destination) {
            Some(mtu) => format!("{CACHED} mtu {mtu}"),
            None => CACHED.to_string(),
        };
        ProgramStreams {
            status: SUCCESS,
            output: vec![line, cached],
            errors: Vec::new(),
        }
    }

    /// The names of the devices that CARRY traffic, in the order the kernel enumerated them: the
    /// machine's network interfaces, which is every device of it but the loopback.
    fn routed_devices(&self) -> Vec<String> {
        self.devices
            .iter()
            .filter(|device| device.is_network_interface())
            .map(|device| device.name.clone())
            .collect()
    }

    /// What ROUTES the device `named` carries, as `(the VPC router of its subnet, that subnet's
    /// range, the address it sends from)` — `None` for a device this store holds no subnet range
    /// or no address of, which the kernel has no route through.
    fn routing_of(&self, named: &str) -> Option<(String, String, String)> {
        let device = self.device(named)?;
        let subnet = device.subnet_ipv4_cidr_block.clone()?;
        let router = super::guest_network_paths::vpc_router_address(&subnet)?;
        let address = device.addresses.first().cloned()?;
        Some((router, subnet, address))
    }

    /// The addresses the device `named` answers at, for a reader that has only its name.
    fn addresses_of_named(&self, named: &str) -> Vec<String> {
        self.device(named)
            .map(|device| {
                self.addresses_of(device)
                    .into_iter()
                    .map(|held| held.address)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// What `ip addr show` writes: the devices the invocation named, each with its link and the
    /// addresses it answers at.
    fn shown_addresses(&self, asked: &Invocation) -> ProgramStreams {
        let selected = match asked.device.as_deref() {
            Some(named) => match self.device(named) {
                Some(device) => vec![device],
                None => return Self::no_such_device(named),
            },
            None => self.devices.iter().collect(),
        };
        let mut output: Vec<String> = Vec::new();
        for (index, device) in selected.iter().enumerate() {
            let number = self.device_number(device, index);
            let addresses = self.addresses_of(device);
            if asked.one_line {
                // "-o, --oneline — output each record on a single line": one line per ADDRESS,
                // opening with the device it is on.
                output.extend(addresses.iter().map(|held| {
                    format!(
                        "{number}: {name}    inet {written} scope {scope} {name}",
                        name = device.name,
                        written = held.written(),
                        scope = held.scope,
                    )
                }));
                continue;
            }
            output.extend(self.link_lines(device, number));
            output.extend(addresses.iter().map(|held| {
                format!(
                    "    inet {written} scope {scope} {name}",
                    name = device.name,
                    written = held.written(),
                    scope = held.scope,
                )
            }));
        }
        ProgramStreams {
            status: SUCCESS,
            output,
            errors: Vec::new(),
        }
    }

    /// What `ip link show` writes: the device line of each device the invocation named, and the
    /// link line under it.
    fn shown_links(&self, asked: &Invocation) -> ProgramStreams {
        let selected = match asked.device.as_deref() {
            Some(named) => match self.device(named) {
                Some(device) => vec![device],
                None => return Self::no_such_device(named),
            },
            None => self.devices.iter().collect(),
        };
        let mut output: Vec<String> = Vec::new();
        for (index, device) in selected.iter().enumerate() {
            let number = self.device_number(device, index);
            if asked.one_line {
                let lines = self.link_lines(device, number);
                output.push(lines.join("\\"));
                continue;
            }
            output.extend(self.link_lines(device, number));
        }
        ProgramStreams {
            status: SUCCESS,
            output,
            errors: Vec::new(),
        }
    }

    /// The two lines `ip` writes about a device itself: its number, name, flags and MTU, and the
    /// link layer under them.
    fn link_lines(&self, device: &GuestNetworkDevice, number: usize) -> Vec<String> {
        let loopback = !device.is_network_interface();
        let (flags, state, mtu) = if loopback {
            (
                LOOPBACK_FLAGS,
                LOOPBACK_STATE,
                super::guest_network_devices::GUEST_LOOPBACK_MTU,
            )
        } else {
            (
                DEVICE_FLAGS,
                DEVICE_STATE,
                super::guest_network_devices::GUEST_INTERFACE_MTU,
            )
        };
        let (kind, broadcast) = if loopback {
            ("link/loopback", LOOPBACK_BROADCAST)
        } else {
            ("link/ether", ETHERNET_BROADCAST)
        };
        vec![
            format!(
                "{number}: {name}: {flags} mtu {mtu} qdisc mq {state}",
                name = device.name
            ),
            format!("    {kind} {mac} brd {broadcast}", mac = device.mac_address),
        ]
    }

    /// The number the kernel enumerated `device` at, which is its position among the machine's
    /// devices counted from one — `index` being its position in a SELECTION of them.
    fn device_number(&self, device: &GuestNetworkDevice, index: usize) -> usize {
        self.devices
            .iter()
            .position(|held| held.name == device.name)
            .unwrap_or(index)
            .saturating_add(1)
    }

    /// Every address `device` answers at: the ones its interface record holds — which its guest is
    /// configured with when the machine comes up — and the ones a program of this boot configured
    /// on it.
    fn addresses_of(&self, device: &GuestNetworkDevice) -> Vec<ConfiguredAddress> {
        let prefix = device
            .subnet_ipv4_cidr_block
            .as_deref()
            .and_then(|block| block.rsplit('/').next())
            .and_then(|length| length.parse::<u32>().ok());
        let loopback = !device.is_network_interface();
        let mut held: Vec<ConfiguredAddress> = device
            .addresses
            .iter()
            .take(1)
            .map(|address| ConfiguredAddress {
                address: address.clone(),
                // The loopback carries the whole of its own network, and an interface's address
                // carries the prefix of the subnet it was taken out of.
                prefix: if loopback {
                    LOOPBACK_PREFIX_LENGTH
                } else {
                    prefix.unwrap_or(HOST_PREFIX_LENGTH)
                },
                scope: if loopback { "host" } else { "global" },
            })
            .collect();
        // What a program of this boot configured, in the order it configured them: a SECONDARY
        // address of the interface is one of these until something configures it.
        for written in self.services.configured_addresses_of(&device.name) {
            let Some(address) = ConfiguredAddress::read(&written) else {
                continue;
            };
            if held.iter().any(|entry| entry.address == address.address) {
                continue;
            }
            held.push(address);
        }
        held
    }
}

/// The prefix length the loopback address of a guest carries, as its kernel configures it.
const LOOPBACK_PREFIX_LENGTH: u32 = 8;

/// One address a device answers at: the address itself, the prefix of the network it is on and the
/// scope `ip` reports it in.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ConfiguredAddress {
    address: String,
    prefix: u32,
    scope: &'static str,
}

impl ConfiguredAddress {
    /// The address as `ip` writes it and as an invocation states it: `ADDRESS/PREFIX`.
    fn written(&self) -> String {
        format!("{}/{}", self.address, self.prefix)
    }

    /// The address `written` states, or `None` when it is not an IPv4 address with an optional
    /// prefix length — `ip addr add` takes "the address of the interface", so a word that is no
    /// address configures nothing.
    fn read(written: &str) -> Option<Self> {
        let (address, prefix) = match written.split_once('/') {
            Some((address, length)) => (address, length.parse::<u32>().ok()?),
            None => (written, HOST_PREFIX_LENGTH),
        };
        if prefix > HOST_PREFIX_LENGTH || address.parse::<::std::net::Ipv4Addr>().is_err() {
            return None;
        }
        Some(Self {
            address: address.to_string(),
            prefix,
            // An address a program configures on a device of the VPC is one of that machine's own
            // global addresses, which is the scope the kernel gives it.
            scope: "global",
        })
    }
}

/// WHAT one `ip` invocation is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Object {
    /// `address`, `addr`, `a`: the addresses of a device.
    Address,
    /// `link`, `l`: the devices themselves.
    Link,
    /// `route`, `r`: the ROUTES the machine's own kernel holds, which is what decides WHICH
    /// device a packet to an address leaves on.
    Route,
}

impl Object {
    /// The name `ip` calls this object by in the help it points a caller at for a command it
    /// does not know.
    fn help_name(self) -> &'static str {
        match self {
            Self::Address => "address",
            Self::Link => "link",
            Self::Route => "route",
        }
    }
}

/// WHAT it asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    /// `show`, `list`, `ls`, and the action an invocation naming none asks for.
    Show,
    /// `add`.
    Add,
    /// `replace`, `change`: "the same as add, except that if the address already exists it is
    /// replaced" (`ip-address(8)`) — the form an idempotent arming script configures an address
    /// with.
    Replace,
    /// `del`, `delete`.
    Delete,
    /// `flush`: take the addresses a selection names off the device.
    Flush,
    /// `get`: "get a single route to a destination and print its contents" (`ip-route(8)`),
    /// which is how every documented line that asks WHICH interface reaches an address is
    /// written.
    Get,
    /// `set`: the attributes of a LINK — the state its driver holds it in.
    Set,
}

/// What one invocation of `ip` asks this guest to do with an address: configure it, replace
/// whatever the device holds for it, or take it off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    /// `add`: configure it, which the kernel refuses for an address the device already holds.
    Add,
    /// `replace`, `change`: configure it whether or not the device already holds it.
    Replace,
    /// `del`, `delete`: take it off again.
    Delete,
}

/// The state a `link set` asks a device to be in, as that invocation states it.
const LINK_STATE_UP: &str = "up";
const LINK_STATE_DOWN: &str = "down";

/// What reading one invocation's arguments came to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Read {
    /// The invocation the arguments state.
    Asked(Invocation),
    /// A word the grammar of that object names no command of, which is the utility's own
    /// unknown-command failure rather than an operand of a command.
    UnknownCommand {
        /// The object's help name ([`Object::help_name`]).
        object: &'static str,
        /// The word itself, which the diagnostic quotes.
        word: String,
    },
}

/// One invocation of `ip`, as its arguments state it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Invocation {
    /// The object it is about.
    what: Object,
    /// The action it asks for.
    action: Action,
    /// The device it names (`dev DEVICE`, and the bare operand of a `show`), or `None` for an
    /// invocation about every device of the machine.
    device: Option<String>,
    /// The DESTINATION a `route get` asks about, and the selector a `route show` was narrowed
    /// with (`default`, a prefix) — the operands those two forms carry.
    destination: Option<String>,
    /// The address it states, for the forms that carry one.
    address: Option<ConfiguredAddress>,
    /// The state a `link set` asks the device to be in ([`LINK_STATE_UP`], [`LINK_STATE_DOWN`]),
    /// or `None` for a form that states none.
    link_state: Option<String>,
    /// `-o`/`-oneline`: "output each record on a single line, replacing line feeds with the '\'
    /// character".
    one_line: bool,
}

impl Invocation {
    /// What `arguments` ask for, or `None` for a form this emulator performs nothing of.
    ///
    /// The option forms are `ip`'s own: an option may be abbreviated to any unambiguous prefix and
    /// may be written with one or two leading dashes, and the protocol options (`-4`, `-6`) select
    /// the family an invocation is about. Only the IPv4 family is reported here, so an invocation
    /// asking for another one is one this utility performs nothing of.
    fn read(arguments: &[String]) -> Option<Read> {
        let mut one_line = false;
        let mut words: Vec<&str> = Vec::new();
        for argument in arguments {
            let word = argument.as_str();
            let Some(option) = word.strip_prefix('-') else {
                words.push(word);
                continue;
            };
            match option.trim_start_matches('-') {
                "o" | "oneline" => one_line = true,
                // The family the invocation is about: IPv4 is the one this utility reports.
                "4" => {}
                // `-br`/`-brief` writes another table altogether, `-6` asks for a family this
                // utility reports none of, and every other option selects something this emulator
                // holds nothing of: such an invocation did not run.
                _ => return None,
            }
        }
        let mut words = words.into_iter();
        let what = match words.next()? {
            "address" | "addr" | "ad" | "a" => Object::Address,
            "link" | "lin" | "li" | "l" => Object::Link,
            "route" | "rout" | "rou" | "ro" | "r" => Object::Route,
            _ => return None,
        };
        let mut device: Option<String> = None;
        let mut destination: Option<String> = None;
        let mut address: Option<ConfiguredAddress> = None;
        let mut link_state: Option<String> = None;
        // The FIRST word after the object is the COMMAND, and a word that names none of this
        // object's commands is the utility's own unknown-command failure rather than an operand
        // — an invocation naming no word at all asks for the listing.
        let action = match words.next() {
            None => Action::Show,
            Some(word) => match command_of(what, word) {
                Some(action) => action,
                None => {
                    return Some(Read::UnknownCommand {
                        object: what.help_name(),
                        word: word.to_string(),
                    })
                }
            },
        };
        while let Some(word) = words.next() {
            match word {
                "dev" => device = Some(words.next()?.to_string()),
                // The words a configuring invocation may carry beside the address: each names a
                // property of the address the kernel derives itself here, so the value is read and
                // nothing is answered for it.
                "brd" | "broadcast" | "scope" | "label" | "metric" | "peer" => {
                    words.next()?;
                }
                // The state a `link set` asks the device to be in, which is what that form is
                // about.
                LINK_STATE_UP | LINK_STATE_DOWN if action == Action::Set => {
                    link_state = Some(word.to_string());
                }
                // An operand of a ROUTE invocation is the destination it is about: the address a
                // `get` asks the route for, and the prefix a `show` is narrowed to.
                other if what == Object::Route => destination = Some(other.to_string()),
                // An operand of a `show`, a `flush` or a `link set` is the device it is about
                // ("ip addr show eth0"), and one of an `add`, a `replace` or a `del` is the
                // address to configure.
                other => match action {
                    Action::Show | Action::Get | Action::Flush | Action::Set => {
                        device = Some(other.to_string());
                    }
                    Action::Add | Action::Replace | Action::Delete => {
                        address = Some(ConfiguredAddress::read(other)?);
                    }
                },
            }
        }
        Some(Read::Asked(Self {
            what,
            action,
            device,
            destination,
            address,
            link_state,
            one_line,
        }))
    }
}

/// The command `word` names of `what`'s own grammar, or `None` for a word that names none of
/// them — which is the utility's own unknown-command failure.
///
/// Every command of an object is here whether or not this emulator performs it: a form it
/// performs nothing of is answered as a command that did not run ([`EnvironmentPrograms::run`]'s
/// `None`), which is not the same answer as a command the utility has never heard of.
fn command_of(what: Object, word: &str) -> Option<Action> {
    match (what, word) {
        (_, "show" | "list" | "lst" | "ls" | "sh") => Some(Action::Show),
        (_, "add") => Some(Action::Add),
        (Object::Address | Object::Route, "a") => Some(Action::Add),
        (Object::Address | Object::Route, "replace" | "change" | "chg") => Some(Action::Replace),
        (_, "del" | "delete") => Some(Action::Delete),
        (Object::Address | Object::Route, "d") => Some(Action::Delete),
        (Object::Address, "flush" | "f") => Some(Action::Flush),
        (Object::Route, "get" | "g") => Some(Action::Get),
        (Object::Link, "set") => Some(Action::Set),
        _ => None,
    }
}

impl GuestServices {
    /// The addresses a program of this boot configured on the device `device` names, in the order
    /// they were configured.
    #[must_use]
    pub fn configured_addresses_of(&self, device: &str) -> Vec<String> {
        self.held()
            .configured_addresses
            .get(device)
            .cloned()
            .unwrap_or_default()
    }

    /// Record that a program configured `address` — written as `ADDRESS/PREFIX` — on the device
    /// `device` names, answering whether the machine now holds it.
    ///
    /// A device already holding `most` of them takes no further one: that is a change the kernel
    /// did not make, which the caller reports as one it refused.
    pub fn configure_address(&self, device: &str, address: &str, most: usize) -> bool {
        let mut held = self.held();
        let configured = held
            .configured_addresses
            .entry(device.to_string())
            .or_default();
        if configured.len() >= most {
            return false;
        }
        configured.push(address.to_string());
        true
    }

    /// Take `address` — stated without its prefix — off the device `device` names, answering
    /// whether it held it.
    pub fn unconfigure_address(&self, device: &str, address: &str) -> bool {
        let mut held = self.held();
        let Some(configured) = held.configured_addresses.get_mut(device) else {
            return false;
        };
        let before = configured.len();
        configured.retain(|written| written.split('/').next() != Some(address));
        let removed = configured.len() < before;
        if configured.is_empty() {
            held.configured_addresses.remove(device);
        }
        removed
    }
}
