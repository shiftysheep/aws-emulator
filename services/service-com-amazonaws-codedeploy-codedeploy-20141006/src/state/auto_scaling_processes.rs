// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 Auto Scaling PROCESSES a deployment group asks CodeDeploy to
//! suspend while it deploys: the one place a process name is judged, and the one
//! place the group that has to own an Auto Scaling group for the request to mean
//! anything is asked about.
//!
//! `ec2DeploymentOptions.autoScalingGroupProcessesToSuspend` names "the Amazon EC2
//! Auto Scaling processes to suspend during the deployment"
//! (`smithy_query(query="shape",shape="EC2DeploymentOptions")`), over the four
//! processes `AutoScalingGroupProcess` carries
//! (`smithy_query(query="shape",shape="AutoScalingGroupProcess")`, the generated
//! [`crate::ops::types::AUTO_SCALING_GROUP_PROCESS_VALUES`]: AZRebalance,
//! InstanceRefresh, ScheduledActions, Terminate). Two things about such a request
//! are refused with the modelled `InvalidAutoScalingGroupProcessToSuspendException`
//! (HTTP 400):
//!
//! * a name that is not one of those four. The refusal distinguishes the two ways
//!   it can fail to be: a name that IS an Auto Scaling process but not one
//!   CodeDeploy suspends during a deployment ([`AUTO_SCALING_PROCESSES`]), and a
//!   name that is no Auto Scaling process at all — the case the suspendable name in
//!   the wrong case falls into, since the names are case sensitive.
//! * a list that names any process while the deployment group has no Auto Scaling
//!   group: the processes are suspended on the group's Auto Scaling groups, so a
//!   request naming processes for a group that has none asks for nothing that could
//!   happen ([`NO_AUTO_SCALING_GROUP`]).
//!
//! The reading is the same at both operations that write a deployment group, so one
//! request earns one refusal whichever of them it was sent to, and the name is
//! judged where the framework's own walk refuses it (`crate::service`) so the
//! refusal carries this service's error rather than a generic one.

use crate::ops::types::AUTO_SCALING_GROUP_PROCESS_VALUES;

/// Every process an Amazon EC2 Auto Scaling group can have suspended, as that
/// service names them (its `SuspendProcesses` action's `ScalingProcesses`:
/// Launch, Terminate, AddToLoadBalancer, AlarmNotification, AZRebalance,
/// HealthCheck, InstanceRefresh, ReplaceUnhealthy, ScheduledActions).
///
/// A name in this catalogue that CodeDeploy does not suspend during a deployment is
/// a process the caller could suspend themselves but not through a deployment,
/// which is what [`unsuspendable_process_message`] tells them apart for; a name
/// outside it is no process at all.
const AUTO_SCALING_PROCESSES: &[&str] = &[
    "AddToLoadBalancer",
    "AlarmNotification",
    "AZRebalance",
    "HealthCheck",
    "InstanceRefresh",
    "Launch",
    "ReplaceUnhealthy",
    "ScheduledActions",
    "Terminate",
];

/// `InvalidAutoScalingGroupProcessToSuspendException` (HTTP 400): the sentence a
/// request naming processes for a deployment group that has no Auto Scaling group
/// is refused with.
///
/// Fixed text: it names the member, what the member acts on, the two ways out of the
/// combination and the retry, so no process name, group name or application name
/// stands in it.
pub const NO_AUTO_SCALING_GROUP: &str =
    "autoScalingGroupProcessesToSuspend applies only to instances in an Auto Scaling group, and \
     the deployment group has no Auto Scaling groups. Add an Auto Scaling group to the deployment \
     group or remove autoScalingGroupProcessesToSuspend, and then try again.";

/// `InvalidAutoScalingGroupProcessToSuspendException` (HTTP 400): the sentence
/// `name` earns for not being a process CodeDeploy suspends during a deployment.
///
/// The variable part is the NAME the request sent, which is what the caller has to
/// change, and the fixed part states which failure it is: a process Auto Scaling
/// has but a deployment may not suspend, or no process name at all — the reading a
/// suspendable name sent in the wrong case gets, because the names are case
/// sensitive. Both sentences end with the processes that ARE suspendable, so the
/// caller is told what to send instead.
#[must_use]
pub fn unsuspendable_process_message(name: &str) -> String {
    let suspendable = AUTO_SCALING_GROUP_PROCESS_VALUES.join(", ");
    if AUTO_SCALING_PROCESSES.contains(&name) {
        return format!(
            "These Auto Scaling processes cannot be suspended during a deployment: '{name}'. \
             Valid values are: {suspendable}."
        );
    }
    format!(
        "Invalid Auto Scaling process names to suspend: '{name}'. Process names are case \
         sensitive. Valid values are: {suspendable}."
    )
}

/// Whether a request that names `processes` for a group whose Auto Scaling groups
/// are `auto_scaling_groups` is one that could suspend anything.
///
/// A list that names NO process asks for no suspension at all — "if the list is
/// empty … no processes are suspended" — so it is no refusal whatever the group
/// holds; a list that names one needs a group for the processes to be suspended on.
#[must_use]
pub fn no_group_to_suspend_on(processes: Option<&[String]>, auto_scaling_groups: &[String]) -> bool {
    processes.is_some_and(|processes| !processes.is_empty()) && auto_scaling_groups.is_empty()
}

#[cfg(test)]
mod tests {
    //! Which process names are refused and how each refusal is worded. The same
    //! rules are asserted end to end, through the operations a client calls, in
    //! `tests/all/input_refusals_before_any_write.rs`.

    use super::*;

    #[test]
    fn a_name_is_told_apart_from_a_process_a_deployment_may_not_suspend() {
        // Rows differ along WHAT the name is: a process Auto Scaling has but
        // CodeDeploy does not suspend (each of the five), a suspendable one in the
        // wrong case, and a name that is no process at all.
        let cases: &[(&str, &str, bool)] = &[
            ("a launch process", "Launch", true),
            ("a health check process", "HealthCheck", true),
            ("an alarm notification process", "AlarmNotification", true),
            ("a load balancer process", "AddToLoadBalancer", true),
            ("an unhealthy replacement process", "ReplaceUnhealthy", true),
            ("a suspendable name in the wrong case", "terminate", false),
            ("a suspendable name upper-cased", "TERMINATE", false),
            ("a name no Auto Scaling group has", "Reboot", false),
            ("an empty name", "", false),
        ];

        for (case, name, is_a_process) in cases {
            let answered = unsuspendable_process_message(name);
            let expected_opening = if *is_a_process {
                "These Auto Scaling processes cannot be suspended during a deployment:"
            } else {
                "Invalid Auto Scaling process names to suspend:"
            };
            assert!(
                answered.starts_with(expected_opening),
                "case {case:?}: expected a sentence opening {expected_opening:?}, got {answered:?}"
            );
            assert!(
                answered.contains(&format!("'{name}'")),
                "case {case:?}: expected the sentence to name {name:?}, got {answered:?}"
            );
            assert!(
                answered.ends_with("Valid values are: AZRebalance, InstanceRefresh, \
                                    ScheduledActions, Terminate."),
                "case {case:?}: expected the sentence to end with the suspendable processes, got \
                 {answered:?}"
            );
        }
    }

    #[test]
    fn processes_need_a_group_to_be_suspended_on() {
        let group = vec!["asg-web".to_string()];
        let processes = vec!["Terminate".to_string()];
        /// One row: the case, the processes the request names, the Auto Scaling
        /// groups the deployment group holds, and whether it is refused.
        type Row<'a> = (&'a str, Option<&'a [String]>, &'a [String], bool);
        // Rows differ along what the request names and what the group holds.
        let cases: &[Row] = &[
            (
                "processes for a group with an Auto Scaling group",
                Some(processes.as_slice()),
                group.as_slice(),
                false,
            ),
            (
                "processes for a group with none",
                Some(processes.as_slice()),
                &[],
                true,
            ),
            ("an empty process list", Some(&[]), &[], false),
            ("no process list at all", None, &[], false),
        ];

        for (case, named, groups, expected) in cases {
            let answered = no_group_to_suspend_on(*named, groups);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
