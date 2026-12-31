// SPDX-License-Identifier: CC0-1.0

//! Registering a LOAD BALANCER as a target: the listener the target group's traffic arrives
//! on.
//!
//! `TargetTypeEnum` gives what such a registration names — `alb`, "a single Application Load
//! Balancer as a target" — and the port a registration receives traffic on is where that
//! target is reached: "if the target type is `alb`, the targeted Application Load Balancer
//! must have at least one listener whose port matches the target group port"
//! (`TargetDescription$Port`). A load balancer is reached only at a port one of its listeners
//! holds, so a target group whose port no listener of the target serves is a group the load
//! balancer in front of it could never deliver a connection through — which is why the
//! registration is refused rather than stored.
//!
//! The rule is read against the TARGET GROUP's port, as the member states it, and against the
//! per-target `Port` the request may state instead — "by default, the load balancer routes
//! requests to registered targets using the protocol and port for the target group.
//! Alternatively, you can override the port for a target when you register it"
//! (`RegisterTargets`) — which is why the refusal names "the target group port or any
//! specified port overrides": a registration is reachable at either, so a listener on either
//! satisfies it. The listeners are the ones the target holds at the instant the registration
//! is asked for, and both sides are this service's own records, so no other service is asked.
//! It is a clause about the TARGETED APPLICATION LOAD BALANCER, as the sentence says, so a
//! registration naming a load balancer of another family is not judged by it. A target id this
//! store holds no load balancer for names no load balancer of this account at all, which is a
//! different refusal and the one the operation's own resolution answers
//! ([`super::check_target_forms`]).

use super::{
    ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State as ElbState, LoadBalancerFamily,
    LoadBalancerRecord, Refusal,
};

/// The message a registration of a load balancer no listener of which is reached by the ports
/// the registration names is refused with.
///
/// Fixed text, with no variable part: what the caller has to act on is the listener it has to
/// create (or the group's port, or the per-target port override the trailing clause names),
/// and the sentence states the rule rather than the values the request carried.
pub const LOAD_BALANCER_TARGET_LISTENER_MESSAGE: &str = "If the target type is ALB, the target \
     must have at least one listener that matches the target group port or any specified port \
     overrides";

/// The message a delete of a load balancer some target group still holds a registration of is
/// refused with.
///
/// The ARN is the one the request named — the resource the caller has to act on — and the rest
/// of the sentence is fixed text stating what has to be done first.
#[must_use]
pub fn registered_as_a_target_message(load_balancer_arn: &str) -> String {
    format!(
        "You cannot delete '{load_balancer_arn}' since it is registered as a target of one or \
         more target groups. To delete this target, you must first deregister it from all target \
         groups."
    )
}

/// Whether any target group of this store holds `load_balancer_arn` as a registered target.
///
/// A load balancer registered in an `alb` target group is a resource that group's own traffic is
/// forwarded to, so it cannot be torn down while the registration stands: the delete is refused
/// until the registration is taken away, which is the safety interlock a client depends on.
///
/// A registration the caller has already DEREGISTERED does not count: it is "in the process of
/// being deregistered" (`TargetHealth$Reason` `Target.DeregistrationInProgress`) and is no target
/// of the group any more, so the delete the caller makes straight after deregistering succeeds
/// rather than waiting out the drain.
#[must_use]
pub fn registered_as_a_target(store: &ElbState, load_balancer_arn: &str) -> bool {
    store.target_groups.values().any(|group| {
        group
            .targets
            .values()
            .any(|target| target.id == load_balancer_arn && target.draining_until.is_none())
    })
}

/// Whether `load_balancer` holds a listener on `port`.
///
/// Read through the load balancer's OWN list of listeners, which is how every other reader of
/// "the listeners of this load balancer" reaches them, so one target costs a lookup per
/// listener it holds rather than a walk of every listener the account has.
#[must_use]
pub fn has_listener_on_port(store: &ElbState, load_balancer: &LoadBalancerRecord, port: i32) -> bool {
    load_balancer.listener_arns.iter().any(|arn| {
        store
            .listeners
            .get(arn)
            .is_some_and(|listener| listener.port == Some(port))
    })
}

/// Hold every target of a registration into an `alb` target group to the rule above, before
/// anything is stored.
///
/// `group_port` is the port the target group receives traffic on, and each target carries the
/// `Port` the request stated for it, if any. A registration names the group's port and its own
/// override, so a listener on either satisfies it; one that names no port at all — a group
/// carrying none, asked for with no override — names no port a listener could match, so
/// nothing is judged for it. A target this store holds no load balancer for, and one naming a
/// load balancer of another family, are left to the operation's own resolution of what the id
/// names: the clause is about the targeted Application Load Balancer.
pub fn check_load_balancer_targets<'a>(
    store: &ElbState,
    group_port: Option<i32>,
    targets: impl IntoIterator<Item = (&'a str, Option<i32>)>,
) -> Result<(), Refusal> {
    for (id, target_port) in targets {
        let ports = [group_port, target_port];
        let mut named = ports.into_iter().flatten().peekable();
        if named.peek().is_none() {
            continue;
        }
        let Some(targeted) = store
            .load_balancers
            .get(id)
            .filter(|record| record.family() == LoadBalancerFamily::Application)
        else {
            continue;
        };
        if !named.any(|port| has_listener_on_port(store, targeted, port)) {
            return Err(Refusal::Validation(
                LOAD_BALANCER_TARGET_LISTENER_MESSAGE.to_string(),
            ));
        }
    }
    Ok(())
}
