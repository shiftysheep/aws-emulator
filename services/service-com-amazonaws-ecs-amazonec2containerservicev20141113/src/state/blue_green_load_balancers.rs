// SPDX-License-Identifier: CC0-1.0

//! The `advancedConfiguration` a `loadBalancers` entry carries for a blue/green traffic
//! shift, and how many such configurations ONE Amazon ECS service may hold.
//!
//! `AdvancedConfiguration` is "The advanced settings for a load balancer used in blue/green
//! deployments. Specify the alternate target group, listener rules, and IAM role required
//! for traffic shifting during blue/green deployments"
//! (`smithy_query(query="shape",shape="AdvancedConfiguration")`), and its members are:
//! `alternateTargetGroupArn`, "the alternate target group for Amazon ECS blue/green
//! deployments"; `productionListenerRule` and `testListenerRule`, the rules traffic is
//! routed by; and `roleArn`, "the IAM role that grants Amazon ECS permission to call the
//! Elastic Load Balancing APIs for you". None of them is `@required` in the model, so every
//! rule here is stated about the request rather than enforced by the shape.
//!
//! Two requirements follow from what a traffic shift IS, and both are decided from the
//! request alone — before anything the request names is looked up:
//!
//! * The shift moves production traffic from ONE target group to ANOTHER, so the alternate
//!   group has to be a group the request does not otherwise name: a configuration that
//!   names one group for both colours could never shift anything.
//! * Amazon ECS performs the shift by calling Elastic Load Balancing on the caller's
//!   behalf, which it can only do under the role `roleArn` grants it — so a configuration
//!   that states no role configures a shift that could never be made.
//!
//! The third rule here is the CARDINALITY of the list itself: the number of load-balancer
//! configurations one service may hold ([`super::MAX_LOAD_BALANCERS`]), refused in the
//! words Amazon ECS states that limit in rather than in the generic words of a bounded list
//! ([`super::at_most_items_message`]) — the subject of the limit and the count the request
//! carried are what a caller acts on.
//!
//! Read here ONCE, so the create that first stores a list and the update that replaces it
//! refuse the same requests with the same sentence.

use super::*;

/// `ClientException$message` for a request naming more load-balancer configurations than one
/// Amazon ECS service may hold: the limit, its subject, and the number of configurations the
/// request carried, in Amazon ECS's own two sentences — the second naming the count rather
/// than any of the configurations themselves.
///
/// The spacing is Amazon ECS's: two spaces separate the sentences.
pub fn load_balancer_configuration_count_message(max: usize, count: usize) -> String {
    format!(
        "Maximum {max} load balancer configurations allowed per ECS service.  Currently \
         {count} load balancer configurations in request."
    )
}

/// `ClientException$message` for an `advancedConfiguration` whose `alternateTargetGroupArn`
/// names a target group the request already names: the member that repeats it and the ARN
/// that was repeated, which is the one thing the caller has to change.
pub fn duplicate_alternate_target_group_message(arn: &str) -> String {
    format!("Duplicate alternateTargetGroupArn found: {arn}")
}

/// `ClientException$message` for an `advancedConfiguration` that states no `roleArn`: the
/// member that is missing and the primary target group of the entry it is missing from —
/// which is how a caller tells WHICH of a list's configurations was refused.
pub fn blank_advanced_configuration_member_message(member: &str, target_group_arn: &str) -> String {
    format!("{member} is required but was blank for {target_group_arn}")
}

/// How the refusal names the member that grants Amazon ECS the permission to shift traffic.
pub const ADVANCED_CONFIGURATION_ROLE_MEMBER: &str = "roleArn";

/// The refusal a `loadBalancers` list earns under a deployment strategy that SHIFTS traffic
/// while an entry of it carries no `advancedConfiguration`, or `None` when every entry that
/// attaches a target group carries one.
///
/// `AdvancedConfiguration` holds "the alternate target group, listener rules, and IAM role
/// required for traffic shifting during blue/green deployments", and the three strategies
/// beside the rolling one deploy by shifting production traffic from one target group to
/// another ([`shifts_traffic`]) — so an entry that carries no such configuration states
/// neither the group the traffic would move to nor the role it would move under, and the
/// rollout the strategy asks for could never be performed. A `ROLLING` deployment replaces
/// the service's tasks in place behind the one group each entry names, and needs none of it.
///
/// An entry attaching a CLASSIC load balancer names no target group and shifts no traffic
/// between two of them, exactly as in [`advanced_configuration_violation`], so it is left to
/// the rule that decides which kind of resource it attaches.
///
/// Decided from the REQUEST alone, so no store is read for it.
pub fn missing_advanced_configuration_violation(
    configuration: &DeploymentConfiguration,
    load_balancers: &[LoadBalancer],
) -> Option<String> {
    if !shifts_traffic(configuration) {
        return None;
    }
    load_balancers
        .iter()
        .filter(|entry| entry.advanced_configuration.is_none())
        .find_map(|entry| stated(&entry.target_group_arn))
        .map(|_| {
            advanced_configuration_required_message(deployment_strategy_wording(
                configuration.strategy.as_deref(),
            ))
        })
}

/// `ClientException$message` for that condition: the member, the list member it is required
/// across as the wire spells that member, and the deployment STRATEGY that imposes the
/// requirement — nothing of the request's own values.
///
/// A caller reading this refusal has to be able to tell WHICH strategy asked for the
/// settings, because the same `loadBalancers` list is accepted under the rolling one; the
/// strategy is therefore named in the words its own documentation gives it
/// ([`deployment_strategy_wording`]).
pub fn advanced_configuration_required_message(strategy: &str) -> String {
    format!(
        "advancedConfiguration field is required for all loadBalancers when using the \
         {strategy} deployment strategy"
    )
}

/// How a refusal WORDS the deployment strategy a request named: the words
/// `DeploymentConfiguration$strategy` itself gives each of its values — "`ROLLING` - ... the
/// rolling update (`ROLLING`) deployment strategy", "`BLUE_GREEN` - A blue/green deployment
/// strategy", "`LINEAR` - A *linear* deployment strategy", "`CANARY` - A *canary* deployment
/// strategy".
///
/// A configuration naming no strategy has already been defaulted to the rolling one
/// ([`super::deployment_configuration`]), so that is what an unnamed strategy is worded as;
/// a value outside the modelled set has been refused before any rule here is reached, and is
/// worded as it was carried rather than as something it is not.
pub fn deployment_strategy_wording(strategy: Option<&str>) -> &str {
    match strategy {
        Some(DEPLOYMENT_STRATEGY_BLUE_GREEN) => "blue/green",
        Some(DEPLOYMENT_STRATEGY_LINEAR) => "linear",
        Some(DEPLOYMENT_STRATEGY_CANARY) => "canary",
        Some(DEPLOYMENT_STRATEGY_ROLLING) | None => "rolling update",
        Some(named) => named,
    }
}

/// The refusal a `loadBalancers` list earns for the blue/green settings its entries carry,
/// or `None` when every `advancedConfiguration` in it configures a shift that could be
/// performed — and for a list that carries none at all, which configures no shift.
///
/// The two conditions are weighed in the order Amazon ECS weighs them: a configuration
/// naming ONE group for both colours is refused for the duplicate whatever else it states,
/// and only a configuration naming two groups is then held to naming the role the shift is
/// made under.
///
/// Decided from the REQUEST alone, so the answer cannot depend on what the account holds,
/// and no store is read for it. The walk is linear in a list a handler has already bounded
/// by [`MAX_LOAD_BALANCERS`], and the duplicate check is a hash-set lookup.
pub fn advanced_configuration_violation(load_balancers: &[LoadBalancer]) -> Option<String> {
    // Every target group the request names as a PRIMARY — the group each entry's tasks are
    // registered into while it carries production traffic.
    let mut named: HashSet<&str> = load_balancers
        .iter()
        .filter_map(|entry| stated(&entry.target_group_arn))
        .collect();
    for entry in load_balancers {
        let Some(advanced) = entry.advanced_configuration.as_ref() else {
            continue;
        };
        if let Some(alternate) = stated(&advanced.alternate_target_group_arn) {
            // `insert` answers false for a group already named, whether as the primary of
            // this entry, as the primary of another, or as another entry's alternate.
            if !named.insert(alternate) {
                return Some(duplicate_alternate_target_group_message(alternate));
            }
        }
    }
    for entry in load_balancers {
        let Some(advanced) = entry.advanced_configuration.as_ref() else {
            continue;
        };
        // An entry attaching a CLASSIC load balancer names no target group and shifts no
        // traffic between two of them, so there is no group for the refusal to name and
        // the entry is left to the rule that decides which kind of resource it attaches
        // ([`load_balancer_member_violation`]).
        let Some(target_group_arn) = stated(&entry.target_group_arn) else {
            continue;
        };
        if stated(&advanced.role_arn).is_none() {
            return Some(blank_advanced_configuration_member_message(
                ADVANCED_CONFIGURATION_ROLE_MEMBER,
                target_group_arn,
            ));
        }
    }
    None
}

/// Whether a member of the request STATES an identifier at all: a member left out, or left
/// blank, states none — which is what the refusal for a role "required but was blank" names.
///
/// `pub(super)` because the TRAFFIC SHIFT reads the same members this module decides the
/// refusals for ([`super::traffic_shift`]): the two groups and the two listener rules an
/// `advancedConfiguration` names are stated or not stated by this one reading, so the shift
/// cannot come to a different answer about a blank member than the refusal did.
pub(super) fn stated(value: &Option<String>) -> Option<&str> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::AdvancedConfiguration;

    /// One `loadBalancers` entry naming `target_group`, with the advanced settings
    /// `advanced` states.
    fn entry(target_group: Option<&str>, advanced: Option<AdvancedConfiguration>) -> LoadBalancer {
        LoadBalancer {
            target_group_arn: target_group.map(str::to_string),
            load_balancer_name: target_group.is_none().then(|| "classic-lb".to_string()),
            container_name: Some("web".to_string()),
            container_port: Some(80),
            advanced_configuration: advanced,
        }
    }

    /// The advanced settings naming `alternate` and `role`.
    fn advanced(alternate: Option<&str>, role: Option<&str>) -> AdvancedConfiguration {
        AdvancedConfiguration {
            alternate_target_group_arn: alternate.map(str::to_string),
            production_listener_rule: Some("arn:aws:elasticloadbalancing:::rule/prod".to_string()),
            test_listener_rule: None,
            role_arn: role.map(str::to_string),
        }
    }

    const BLUE: &str = "arn:aws:elasticloadbalancing:us-west-2:000000000000:targetgroup/blue/1";
    const GREEN: &str = "arn:aws:elasticloadbalancing:us-west-2:000000000000:targetgroup/green/2";
    const ROLE: &str = "arn:aws:iam::000000000000:role/ecsInfrastructureRole";

    /// RULE: a blue/green configuration names a second target group and the role the shift
    /// is made under; one that repeats a group the request already names, or states no
    /// role, is refused.
    ///
    /// The rows span what the rule generalises over: no configuration at all, a complete
    /// one, each member missing, the repeat in each of the three places it can appear (the
    /// entry's own primary, another entry's primary, another entry's alternate), a blank
    /// role, and an entry attaching the other kind of load balancer.
    #[test]
    fn a_blue_green_configuration_names_two_groups_and_a_role() {
        let rows: &[(&str, Vec<LoadBalancer>, Option<String>)] = &[
            (
                "an entry carrying no advanced settings at all",
                vec![entry(Some(BLUE), None)],
                None,
            ),
            (
                "a complete configuration",
                vec![entry(Some(BLUE), Some(advanced(Some(GREEN), Some(ROLE))))],
                None,
            ),
            (
                "a configuration whose alternate group is its own primary",
                vec![entry(Some(BLUE), Some(advanced(Some(BLUE), Some(ROLE))))],
                Some(duplicate_alternate_target_group_message(BLUE)),
            ),
            (
                "a configuration whose alternate group is another entry's primary",
                vec![
                    entry(Some(BLUE), Some(advanced(Some(GREEN), Some(ROLE)))),
                    entry(Some(GREEN), None),
                ],
                Some(duplicate_alternate_target_group_message(GREEN)),
            ),
            (
                "two configurations sharing one alternate group",
                vec![
                    entry(Some(BLUE), Some(advanced(Some(GREEN), Some(ROLE)))),
                    entry(
                        Some("arn:aws:elasticloadbalancing:us-west-2:000000000000:targetgroup/third/3"),
                        Some(advanced(Some(GREEN), Some(ROLE))),
                    ),
                ],
                Some(duplicate_alternate_target_group_message(GREEN)),
            ),
            (
                "a configuration stating no role",
                vec![entry(Some(BLUE), Some(advanced(Some(GREEN), None)))],
                Some(blank_advanced_configuration_member_message(
                    ADVANCED_CONFIGURATION_ROLE_MEMBER,
                    BLUE,
                )),
            ),
            (
                "a configuration whose role is blank",
                vec![entry(Some(BLUE), Some(advanced(Some(GREEN), Some("  "))))],
                Some(blank_advanced_configuration_member_message(
                    ADVANCED_CONFIGURATION_ROLE_MEMBER,
                    BLUE,
                )),
            ),
            (
                "a configuration stating neither the second group nor the role",
                vec![entry(Some(BLUE), Some(advanced(None, None)))],
                Some(blank_advanced_configuration_member_message(
                    ADVANCED_CONFIGURATION_ROLE_MEMBER,
                    BLUE,
                )),
            ),
            (
                "the duplicate decided before the missing role",
                vec![entry(Some(BLUE), Some(advanced(Some(BLUE), None)))],
                Some(duplicate_alternate_target_group_message(BLUE)),
            ),
            (
                "an entry attaching a classic load balancer",
                vec![entry(None, Some(advanced(None, None)))],
                None,
            ),
            ("an empty list", Vec::new(), None),
        ];
        for (case, load_balancers, expected) in rows {
            let answer = advanced_configuration_violation(load_balancers);
            assert_eq!(
                answer, *expected,
                "case {case:?}: expected {expected:?}, got {answer:?}"
            );
        }
    }

    /// RULE: a `loadBalancers` entry carrying no blue/green settings is refused under a
    /// strategy that shifts traffic, in a sentence naming the member, the list member as the
    /// wire spells it, and the strategy that imposed the requirement.
    ///
    /// The rows span what the rule generalises over: every value of the model's
    /// `DeploymentStrategy` enum
    /// (`smithy_query(query="shape",shape="DeploymentStrategy")` — `ROLLING`, `BLUE_GREEN`,
    /// `LINEAR`, `CANARY`), a configuration naming no strategy at all, an entry that carries
    /// the settings, and an entry attaching the other kind of load balancer.
    #[test]
    fn the_missing_configuration_refusal_names_the_strategy_that_asked_for_it() {
        let configured = |strategy: Option<&str>| DeploymentConfiguration {
            strategy: strategy.map(str::to_string),
            ..DeploymentConfiguration::default()
        };
        // (case, the strategy named, whether the entry carries the settings, the refusal)
        let rows: &[(&str, Option<&str>, bool, Option<&str>)] = &[
            (
                "a blue/green rollout over an entry carrying none",
                Some(DEPLOYMENT_STRATEGY_BLUE_GREEN),
                false,
                Some(
                    "advancedConfiguration field is required for all loadBalancers when \
                     using the blue/green deployment strategy",
                ),
            ),
            (
                "a linear rollout over an entry carrying none",
                Some(DEPLOYMENT_STRATEGY_LINEAR),
                false,
                Some(
                    "advancedConfiguration field is required for all loadBalancers when \
                     using the linear deployment strategy",
                ),
            ),
            (
                "a canary rollout over an entry carrying none",
                Some(DEPLOYMENT_STRATEGY_CANARY),
                false,
                Some(
                    "advancedConfiguration field is required for all loadBalancers when \
                     using the canary deployment strategy",
                ),
            ),
            (
                "a rolling update over an entry carrying none",
                Some(DEPLOYMENT_STRATEGY_ROLLING),
                false,
                None,
            ),
            ("a configuration naming no strategy", None, false, None),
            (
                "a linear rollout over an entry carrying them",
                Some(DEPLOYMENT_STRATEGY_LINEAR),
                true,
                None,
            ),
        ];
        for (case, strategy, carries, expected) in rows {
            let entries = vec![entry(
                Some(BLUE),
                carries.then(|| advanced(Some(GREEN), Some(ROLE))),
            )];
            let answer =
                missing_advanced_configuration_violation(&configured(*strategy), &entries);
            assert_eq!(
                answer.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {answer:?}"
            );
        }
        // An entry attaching a CLASSIC load balancer names no target group and shifts no
        // traffic between two of them, so it is not held to carrying the settings.
        let classic = vec![entry(None, None)];
        let answer = missing_advanced_configuration_violation(
            &configured(Some(DEPLOYMENT_STRATEGY_LINEAR)),
            &classic,
        );
        assert!(
            answer.is_none(),
            "case \"a classic load balancer under a linear rollout\": expected no refusal, \
             got {answer:?}"
        );
    }

    /// RULE: the cardinality refusal states the limit, its subject and the count the
    /// request carried.
    #[test]
    fn the_cardinality_refusal_states_the_limit_and_the_count() {
        let rows: &[(usize, usize, &str)] = &[
            (
                MAX_LOAD_BALANCERS,
                MAX_LOAD_BALANCERS + 1,
                "Maximum 5 load balancer configurations allowed per ECS service.  Currently 6 \
                 load balancer configurations in request.",
            ),
            (
                MAX_LOAD_BALANCERS,
                MAX_LOAD_BALANCERS + 7,
                "Maximum 5 load balancer configurations allowed per ECS service.  Currently 12 \
                 load balancer configurations in request.",
            ),
        ];
        for (max, count, expected) in rows {
            let stated = load_balancer_configuration_count_message(*max, *count);
            assert_eq!(
                stated, *expected,
                "case {count:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
