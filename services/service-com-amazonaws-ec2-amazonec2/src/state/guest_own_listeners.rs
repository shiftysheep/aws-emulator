// SPDX-License-Identifier: CC0-1.0

//! What a PROGRAM INSIDE one instance's guest reaches when it OPENS A CONNECTION ITSELF: a port
//! of that same machine, or a port of another machine of the account's own network.
//!
//! # Why a guest needs this
//!
//! A program inside a machine reaches a server of that machine without a packet leaving it: the
//! address is the machine's own — its loopback interface, or the address its own network
//! interface answers at — so no route and no security group decides the connection, and what
//! decides it is whether a server of the machine is listening on the port. The machine's own
//! HTTP client already reads it that way ([`super::guest_http_client`]); a program that writes
//! the request on a socket ITSELF reaches the same servers, because they are servers of the same
//! machine, and the component that runs such a program is not this one.
//!
//! A connection to ANOTHER machine of the account is the same question with the network between
//! the two in front of it, and that network is what this crate decides in one place
//! ([`super::guest_network_paths`]): the routes of the two subnets, the security groups on the
//! two interfaces, the network ACLs of the two subnets and any firewall endpoint the route sends
//! the packets through. Where they carry the packets, the machine at that address decides the
//! rest — a server listening there answers, and a port nothing listens on is refused — and where
//! they do not, nothing comes back at all and only the program's own wait ends the attempt. A
//! probe that cannot tell those two apart cannot tell a closed port from a filter that is
//! dropping its packets, which is the whole question an in-guest reachability probe asks.
//!
//! # What is real here
//!
//! Every answer comes off the machines' own state, through the readings this crate already has:
//! which ports the program's own machine is listening on and which server answers each
//! ([`ComAmazonawsEc2Amazonec2State::instance_guest_server_at`], which takes the server out of
//! the store together with the files it serves out of so the answer is computed with no guard of
//! this store held), what the network between two machines does with a packet and what the
//! machine at the far end serves for one request
//! ([`super::guest_network_paths::GuestNetworkView::connect`] and
//! [`super::guest_network_paths::GuestNetworkView::served`], the one reading of each this crate
//! has), and what a static server of a guest answers ([`super::guest_services::served_by`]).
//! Nothing is invented for a port nothing of a machine listens on, and nothing is reported for a
//! machine whose guest is not up.
//!
//! WHICH INSTANT the machines are read at is this store's own: a script's session holds its
//! services and its tree while it runs and this store is given what that run left when it is over
//! ([`ComAmazonawsEc2Amazonec2State::prepare_instance_guest_run`]), so a program answered here is
//! answered out of the machines as they stood when the question was asked — the servers the
//! invocations BEFORE it left running, which is what a program that starts a server in one
//! invocation and reads it back in the next reaches. A command of the SAME script reaches the
//! session's own live tree instead, through the client that machine's image ships
//! ([`super::guest_http_client`]), which is the reading that holds a session's own servers.
//!
//! WHAT IT WRITES: deciding whether a connection is carried moves nothing — no instance, group or
//! route table, and no record of the attempt either. The ONE write is the line the machine that
//! ANSWERED a request logged for it, written into that machine's own storage
//! ([`super::guest_services::request_logged`]): a server logs a request as it answers it, so a
//! client counting what a listener served reads the requests that really reached it.

use ::std::sync::Arc;

use ::service_common::guest_machine_listeners::{
    MachineHttpAnswer, MachineHttpRequest, MachineListeners, MachineReach,
};

use super::guest_network_paths::{GuestConnection, GuestFetch, GuestHttpRequest, GuestNetworkView};
use super::{ComAmazonawsEc2Amazonec2State, ReachedGuestServer};

/// What the machine the instance `instance_id` names reaches on the account's own network is
/// answered out of this store, for the service that runs a program inside that machine's guest —
/// `None` for an engine holding no records of this service at all, whose instances have no
/// servers anywhere.
///
/// An id this store holds no instance for is answered a handle all the same, and every question
/// put to it is a refusal: what is listening on a machine is read when the question is asked, so
/// an instance that does not exist is one nothing is listening on.
///
/// The handle is asked on every connection, so a program is answered out of what the machines
/// hold at that instant rather than out of a reading taken when the program started.
#[must_use]
pub fn guest_machine_listeners<Eng: Send + Sync + 'static>(
    engine: &Eng,
    instance_id: &str,
) -> Option<Arc<dyn MachineListeners>> {
    let state = super::service_state(engine)?;
    Some(Arc::new(GuestMachineListeners {
        state,
        instance_id: instance_id.to_string(),
    }))
}

/// The servers a program inside ONE machine's guest reaches, as it reaches them.
///
/// Holds this service's store and the machine's id rather than a reading of either: what is
/// listening on a machine changes while a program of it runs — a command of the same script
/// starts a server, another stops one — and so does what the network between two of them carries,
/// so each question is answered off the store.
struct GuestMachineListeners {
    /// This service's own store in the shared engine.
    state: ::engine::ServiceState<ComAmazonawsEc2Amazonec2State>,
    /// The instance whose guest the program is running in.
    instance_id: String,
}

/// Written by hand rather than derived: the store behind the handle carries no useful `Debug`,
/// and what is diagnosable here is which machine the handle answers for.
impl ::std::fmt::Debug for GuestMachineListeners {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("GuestMachineListeners")
            .field("instance_id", &self.instance_id)
            .finish_non_exhaustive()
    }
}

impl GuestMachineListeners {
    /// Whether `host` is an address the program's OWN machine answers at, read off this store.
    fn is_own_machine(&self, host: &str) -> bool {
        let store = self.state.lock();
        addresses_this_machine(&store, &self.instance_id, host)
    }

    /// The server a connection to `host`:`port` of the program's OWN machine reaches, taken out
    /// of this store with the files it serves out of — and `None` when nothing of its guest is
    /// listening on that port.
    ///
    /// LOCK ORDER: takes this store's lock, holds no other while it does, and gives it up before
    /// the server is asked anything ([`ReachedGuestServer`]).
    fn reached(&self, port: u16) -> Option<ReachedGuestServer> {
        let store = self.state.lock();
        store.instance_guest_server_at(&self.instance_id, i32::from(port))
    }

    /// What the program's machine can reach over the account's own network, as of now.
    ///
    /// Taken as a reading and the store's guard given up with it, because what is asked of the
    /// view may run a server that is one of the far machine's own programs
    /// ([`super::guest_services::GuestServer`]) — which must not happen with this store held.
    fn network(&self) -> GuestNetworkView {
        let store = self.state.lock();
        store.guest_network_view(&self.instance_id)
    }

    /// Write the line the machine that ANSWERED a request logged for it into that machine's own
    /// storage, which is where a server puts the line it logs
    /// ([`super::guest_services::request_logged`]).
    ///
    /// A server logs a request as it answers it, so a client counting what a listener served
    /// reads the requests that really reached it and nothing else. It is the ONE write this seam
    /// makes, and it is the answering machine's own act rather than anything the question moved:
    /// deciding whether a connection is carried is a READ, so neither [`Self::reach`] nor
    /// [`Self::listening`] writes anything at all.
    fn log_requests(&self, view: &GuestNetworkView) {
        let logged = view.taken_request_logs();
        if logged.is_empty() {
            return;
        }
        let mut store = self.state.lock();
        store.apply_guest_request_logs(&logged);
    }
}

/// What a connection the account's own network decided comes to, as the component running the
/// program reports it.
///
/// An address NO machine of this account answers at is one this seam decides nothing about: the
/// component running the program has planes and endpoints of its own to try, and its own stack
/// answers what is left.
fn carried(connection: GuestConnection) -> MachineReach {
    match connection {
        GuestConnection::Opened => MachineReach::Listening,
        GuestConnection::Refused => MachineReach::Refused,
        GuestConnection::Dropped => MachineReach::Dropped,
        GuestConnection::Unreachable => MachineReach::Elsewhere,
    }
}

impl MachineListeners for GuestMachineListeners {
    fn listening(&self, host: &str, port: u16) -> bool {
        self.reach(host, port) == MachineReach::Listening
    }

    fn reach(&self, host: &str, port: u16) -> MachineReach {
        if self.is_own_machine(host) {
            // Nothing of the network decides a connection a machine makes to itself: the port
            // alone does, and one nothing is listening on is refused by the machine.
            return if self.reached(port).is_some() {
                MachineReach::Listening
            } else {
                MachineReach::Refused
            };
        }
        carried(self.network().connect(host, port))
    }

    fn answered(
        &self,
        host: &str,
        port: u16,
        request: &MachineHttpRequest,
    ) -> Option<MachineHttpAnswer> {
        if self.is_own_machine(host) {
            let reached = self.reached(port)?;
            let answered = reached.answered(&request.method, &request.path);
            return Some(MachineHttpAnswer {
                status: answered.status,
                content_type: answered.content_type,
                body: answered.body,
            });
        }
        let asked = GuestHttpRequest {
            method: &request.method,
            path: &request.path,
            // The request carries no `Host` header of its own here: what the program wrote on the
            // connection is read by the server that answers it, and the host such a request
            // states is the ADDRESS it was made to.
            host_header: None,
        };
        let view = self.network();
        let fetch = view.served(host, port, &asked);
        self.log_requests(&view);
        match fetch {
            GuestFetch::Served(answered) => Some(MachineHttpAnswer {
                status: answered.status,
                content_type: answered.content_type,
                body: answered.body,
            }),
            // The network stopped the packets, or nothing is listening there any more: no server
            // answered, so nothing is written on the connection.
            GuestFetch::NotServed(_) => None,
        }
    }
}

/// Whether `host` is an address the machine `instance_id` names REACHES ITSELF BY: one of the
/// loopback addresses or names every machine reaches itself by ([`super::guest_http_client`], the
/// one reading of that this crate has), or the private address of its own interface — the same
/// two a request the machine's own HTTP client makes is answered from
/// ([`super::guest_network_paths::GuestNetworkView::is_own_machine`]).
///
/// The machine's PUBLIC address is not one of them: traffic a guest sends to it is carried toward
/// the gateway of its subnet, which brings nothing back to the instance, so a program dialling it
/// is not answered by its own listener.
///
/// Nothing else is this reading's either: an address of ANOTHER machine is a packet that leaves
/// this one, which the network between them decides ([`super::guest_network_paths`]).
fn addresses_this_machine(
    store: &ComAmazonawsEc2Amazonec2State,
    instance_id: &str,
    host: &str,
) -> bool {
    let host = host.trim().trim_end_matches('.');
    if super::guest_http_client::is_own_machine(host) {
        return true;
    }
    store
        .instances
        .get(instance_id)
        .is_some_and(|instance| instance.private_ip == host)
}
