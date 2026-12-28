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
//! listeners the target holds at the instant the registration is asked for: both are this
//! service's own records, so no other service is asked. It is a clause about the TARGETED
//! APPLICATION LOAD BALANCER, as the sentence says, so a registration naming a load balancer
//! of another family is not judged by it. A target id this store holds no load balancer for
//! names no load balancer of this account at all, which is a different refusal and the one
//! the operation's own resolution answers ([`super::check_target_forms`]).

use super::{
    ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State as ElbState, LoadBalancerFamily,
    LoadBalancerRecord, Refusal,
};

/// The message a registration of a load balancer the target group's port reaches no listener
/// of is refused with.
///
/// Fixed text, with no variable part: what the caller has to act on is the listener it has to
/// create (or the group's port), and the sentence states the rule rather than the values the
/// request carried.
pub const LOAD_BALANCER_TARGET_LISTENER_MESSAGE: &str = "If the target type is ALB, the target \
     must have at least one listener that matches the target group port";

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
/// `group_port` is the port the target group receives traffic on; a group carrying none names
/// no port a listener could match, so nothing is judged for it. A target this store holds no
/// load balancer for, and one naming a load balancer of another family, are left to the
/// operation's own resolution of what the id names: the clause is about the targeted
/// Application Load Balancer.
pub fn check_load_balancer_targets<'a>(
    store: &ElbState,
    group_port: Option<i32>,
    target_ids: impl IntoIterator<Item = &'a str>,
) -> Result<(), Refusal> {
    let Some(port) = group_port else {
        return Ok(());
    };
    for id in target_ids {
        let Some(targeted) = store
            .load_balancers
            .get(id)
            .filter(|record| record.family() == LoadBalancerFamily::Application)
        else {
            continue;
        };
        if !has_listener_on_port(store, targeted, port) {
            return Err(Refusal::Validation(
                LOAD_BALANCER_TARGET_LISTENER_MESSAGE.to_string(),
            ));
        }
    }
    Ok(())
}
