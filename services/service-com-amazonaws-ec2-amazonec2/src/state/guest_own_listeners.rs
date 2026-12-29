// SPDX-License-Identifier: CC0-1.0

//! What a PROGRAM INSIDE one instance's guest finds listening on a port OF THAT SAME MACHINE.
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
//! So this module is the answer side of the seam those components share
//! ([`::service_common::guest_machine_listeners`]): the service that runs the program opens the
//! connection and carries its bytes, and this service — which owns the machine — answers what is
//! listening on it and what such a server serves.
//!
//! # What is real here
//!
//! Every answer comes off the machine's own state, through the readings this crate already has:
//! which ports it is listening on and which server answers each
//! ([`ComAmazonawsEc2Amazonec2State::instance_guest_server_at`], which takes the server out of
//! the store together with the files it serves out of so the answer is computed with no guard of
//! this store held), and what such a server answers for one request
//! ([`super::guest_services::served_by`], the ONE reading of a guest's static server this crate
//! has). Nothing is invented for a port nothing of the machine listens on, which is a connection
//! that is refused, and nothing is reported for a machine whose guest is not up.
//!
//! WHICH INSTANT the machine is read at is this store's own: a script's session holds its
//! services and its tree while it runs and this store is given what that run left when it is over
//! ([`ComAmazonawsEc2Amazonec2State::prepare_instance_guest_run`]), so a program answered here is
//! answered out of the machine as it stood when the invocation it belongs to began — the servers
//! the invocations BEFORE it left running, which is what a program that starts a server in one
//! invocation and reads it back in the next reaches. A command of the SAME script reaches the
//! session's own live tree instead, through the client that machine's image ships
//! ([`super::guest_http_client`]), which is the reading that holds a session's own servers.
//!
//! A READ: answering a request moves nothing about the instance, exactly as it moves nothing
//! when a load balancer in front of it forwards one
//! ([`ComAmazonawsEc2Amazonec2State::serve_instance_guest_http`]).

use ::std::sync::Arc;

use ::service_common::guest_machine_listeners::{
    MachineHttpAnswer, MachineHttpRequest, MachineListeners,
};

use super::{ComAmazonawsEc2Amazonec2State, ReachedGuestServer};

/// What the machine the instance `instance_id` names IS is answered out of this store, for the
/// service that runs a program inside that machine's guest — `None` for an engine holding no
/// records of this service at all, whose instances have no servers anywhere.
///
/// An id this store holds no instance for is answered a handle all the same, and every question
/// put to it is a refusal: what is listening on a machine is read when the question is asked, so
/// an instance that does not exist is one nothing is listening on.
///
/// The handle is asked on every connection, so a program is answered out of what the machine
/// holds at that instant rather than out of a reading taken when the program started.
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

/// The servers of ONE machine, as a program inside its guest reaches them.
///
/// Holds this service's store and the machine's id rather than a reading of either: what is
/// listening on a machine changes while a program of it runs — a command of the same script
/// starts a server, another stops one — so each question is answered off the store.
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
    /// The server a connection to `host`:`port` reaches, taken out of this store with the files
    /// it serves out of — and `None` when `host` is not an address of this machine at all, or
    /// nothing of its guest is listening on that port.
    ///
    /// LOCK ORDER: takes this store's lock, holds no other while it does, and gives it up before
    /// the server is asked anything ([`ReachedGuestServer`]).
    fn reached(&self, host: &str, port: u16) -> Option<ReachedGuestServer> {
        let store = self.state.lock();
        if !addresses_this_machine(&store, &self.instance_id, host) {
            return None;
        }
        store.instance_guest_server_at(&self.instance_id, i32::from(port))
    }
}

impl MachineListeners for GuestMachineListeners {
    fn listening(&self, host: &str, port: u16) -> bool {
        self.reached(host, port).is_some()
    }

    fn answered(
        &self,
        host: &str,
        port: u16,
        request: &MachineHttpRequest,
    ) -> Option<MachineHttpAnswer> {
        let reached = self.reached(host, port)?;
        let answered = reached.answered(&request.method, &request.path);
        Some(MachineHttpAnswer {
            status: answered.status,
            content_type: answered.content_type,
            body: answered.body,
        })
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
/// Nothing else is this seam's either: an address of ANOTHER machine is a packet that leaves this
/// one, which the network between them decides ([`super::guest_network_paths`]).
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
