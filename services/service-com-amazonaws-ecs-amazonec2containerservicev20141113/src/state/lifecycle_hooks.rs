// SPDX-License-Identifier: CC0-1.0

//! What ONE entry of `deploymentConfiguration.lifecycleHooks` configures: the kind of hook
//! it is, the stages it may be configured for, and the custom parameters it carries.
//!
//! # The rule this module implements
//!
//! `DeploymentLifecycleHook$targetType` names what the hook DOES at the stages it is
//! configured for: "`AWS_LAMBDA` - Invokes a Lambda function at the specified lifecycle
//! stage. This is the default value" and "`PAUSE` - Pauses the deployment at the specified
//! lifecycle stage until you call `ContinueServiceDeployment` to continue or roll back". The
//! member is optional, and "if not specified, the default value is `AWS_LAMBDA`"
//! (`smithy_query(query="shape",shape="DeploymentLifecycleHook")`), so a hook that names no
//! target type is a hook that invokes a function.
//!
//! Which stages each kind may be configured for is not the same list. The eight members of
//! `DeploymentLifecycleHookStage` are open to a hook, with one exception the member's own
//! documentation states:
//!
//! > `PAUSE` hooks cannot be configured at `TEST_TRAFFIC_SHIFT` or
//! > `PRODUCTION_TRAFFIC_SHIFT` stages. These stages are only valid for `AWS_LAMBDA` hooks.
//! > (`smithy_query(query="doc",shape="DeploymentLifecycleHook",member="lifecycleStages")`)
//!
//! RULE: a hook is refused where it could not RUN as it is configured, with nothing created or
//! updated — so a configuration that reads back off a service is one the deployment controller
//! could really carry out. Two conditions, each from the member that states it: a
//! `deploymentConfiguration` whose `lifecycleHooks` configure a `PAUSE` hook at one of the
//! stages that admit only a function hook ([`LAMBDA_ONLY_LIFECYCLE_STAGES`]) is refused `400`
//! `InvalidParameterException` ([`PAUSE_HOOK_STAGE_MESSAGE`]), and so is one whose
//! `AWS_LAMBDA` hook leaves out either of the two members an invocation needs
//! ([`LAMBDA_HOOK_ARNS_REQUIRED_MESSAGE`]): `hookTargetArn` is "the Amazon Resource Name (ARN)
//! of the hook target. For `AWS_LAMBDA` hooks, this is the Lambda function ARN", so the hook
//! has nothing to invoke without it, and `roleArn` is "the ARN of the IAM role that grants
//! Amazon ECS permission to call Lambda functions on your behalf", so it has no permission to
//! invoke with.
//!
//! Read ONCE for every operation that takes a deployment configuration
//! ([`super::deployment_configuration_violation`]), so a configuration one of them refuses
//! cannot be written by another.

use super::*;

use crate::ops::types::DeploymentLifecycleHook;

/// The `DeploymentLifecycleHookTargetType` of a hook that RUNS custom logic: "`AWS_LAMBDA` -
/// Invokes a Lambda function at the specified lifecycle stage."
///
/// Also the target type of a hook that names none: "This field is optional. If not
/// specified, the default value is `AWS_LAMBDA`."
pub const LIFECYCLE_HOOK_TARGET_LAMBDA: &str = "AWS_LAMBDA";

/// `DeploymentLifecycleHookDetail$status` of an `AWS_LAMBDA` hook whose function has been
/// invoked and has not reported a terminal status yet — one of
/// `DeploymentLifecycleHookStatus`, and the state the rollout is held at that stage in.
pub const LIFECYCLE_HOOK_IN_PROGRESS: &str = "IN_PROGRESS";

/// The `ServiceDeploymentLifecycleStage` a rollout shifts its PRODUCTION traffic at, the
/// second of the two stages a `PAUSE` hook may not be configured for: "Production traffic is
/// shifting to the green service revision."
pub const LIFECYCLE_STAGE_PRODUCTION_TRAFFIC_SHIFT: &str = "PRODUCTION_TRAFFIC_SHIFT";

/// The stages only an `AWS_LAMBDA` hook may be configured for, from
/// `DeploymentLifecycleHook$lifecycleStages`: "`PAUSE` hooks cannot be configured at
/// `TEST_TRAFFIC_SHIFT` or `PRODUCTION_TRAFFIC_SHIFT` stages. These stages are only valid
/// for `AWS_LAMBDA` hooks."
pub const LAMBDA_ONLY_LIFECYCLE_STAGES: [&str; 2] = [
    LIFECYCLE_STAGE_TEST_TRAFFIC_SHIFT,
    LIFECYCLE_STAGE_PRODUCTION_TRAFFIC_SHIFT,
];

/// How long this service waits before asking an `AWS_LAMBDA` hook's function AGAIN after it
/// reported that it has not finished.
///
/// A function that answers `IN_PROGRESS` has not reached a verdict, and the hook's own
/// timeout is what bounds the whole wait
/// (`DeploymentLifecycleHookTimeoutConfiguration$timeoutInMinutes`), so this is only the
/// cadence between one question and the next: the same span every other transition of this
/// store is settled over ([`TRANSITION_SPAN`]), stored as the instant the next invocation
/// falls due rather than slept on.
pub const LIFECYCLE_HOOK_POLL_SPAN: Duration = TRANSITION_SPAN;

/// The `DeploymentLifecycleHookTargetType` `hook` configures, defaulted to the one the model
/// documents for a hook that names none ([`LIFECYCLE_HOOK_TARGET_LAMBDA`]).
pub fn hook_target_type(hook: &DeploymentLifecycleHook) -> &str {
    match hook.target_type.as_deref() {
        Some(target_type) if !target_type.is_empty() => target_type,
        _ => LIFECYCLE_HOOK_TARGET_LAMBDA,
    }
}

/// Whether a `DeploymentLifecycleHookStatus` is one the rollout is still HELD at: a `PAUSE`
/// hook waiting for its action and an `AWS_LAMBDA` hook whose function is running.
///
/// The other three members of that enum are terminal — the hook succeeded, failed, or timed
/// out — and a rollout holding only such hooks stands at none of them.
pub fn is_unresolved_hook_status(status: &str) -> bool {
    status == LIFECYCLE_HOOK_AWAITING_ACTION || status == LIFECYCLE_HOOK_IN_PROGRESS
}

/// The hook stops of the ONE stage a rollout reaches next, taken off `pending` together.
///
/// RULE: reaching a lifecycle stage reaches EVERY hook configured at it. "`PAUSE` - Pauses
/// the deployment at the specified lifecycle stage until you call
/// `ContinueServiceDeployment` to continue or roll back"
/// (`smithy_query(query="shape",shape="DeploymentLifecycleHook")`) is stated of each hook, so
/// a stage carrying several of them holds the rollout at all of them at once — two `PAUSE`
/// hooks there are two outstanding `hookId`s, each waiting for its own action — rather than
/// offering one and keeping the next back until the first is resolved. The rollout leaves the
/// stage only once every hook of it has been resolved
/// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::act_on_lifecycle_hook`]).
///
/// `pending` is ordered by the stage order a rollout travels in
/// ([`super::lifecycle_hook_stops`]), so the stops of one stage are the leading run of
/// entries that name it.
pub(super) fn take_next_stage_hook_stops(
    pending: &mut Vec<LifecycleHookStop>,
) -> Vec<LifecycleHookStop> {
    let Some(stage) = pending.first().map(|stop| stop.stage.clone()) else {
        return Vec::new();
    };
    let reached = pending
        .iter()
        .take_while(|stop| stop.stage == stage)
        .count();
    pending.drain(..reached).collect()
}

/// `InvalidParameterException$message` for a `PAUSE` hook configured at a stage that admits
/// only a function hook.
///
/// RECORDED wording: one fixed sentence naming the member that is wrong and the kind of hook
/// the rule is about, echoing neither the stage nor anything else of the request.
pub const PAUSE_HOOK_STAGE_MESSAGE: &str = "Invalid lifecycle stage provided for Pause Hook";

/// `InvalidParameterException$message` for an `AWS_LAMBDA` hook that names no hook target or no
/// role to invoke it under.
///
/// RECORDED wording: ONE sentence covering BOTH members an invocation needs, stated of the
/// configuration as a whole rather than per hook — it names neither which of the two is missing
/// nor which hook is missing it, and interpolates nothing from the request. A hook missing both
/// earns the same sentence, which is what tells the caller to check the pair.
pub const LAMBDA_HOOK_ARNS_REQUIRED_MESSAGE: &str =
    "Role arn or Hook Target arn is missing for one or more deployment lifecycle hooks";

/// Whether one hook NAMES both ARNs an invocation needs: `hookTargetArn` is "the Amazon Resource
/// Name (ARN) of the hook target" and `roleArn` "the ARN of the IAM role that grants Amazon ECS
/// permission to call Lambda functions on your behalf", so a member the request left out and one
/// that spells nothing but whitespace name the same nothing.
fn names_the_hook_arns(hook: &DeploymentLifecycleHook) -> bool {
    [hook.hook_target_arn.as_deref(), hook.role_arn.as_deref()]
        .into_iter()
        .all(|arn| arn.is_some_and(|arn| !arn.trim().is_empty()))
}

/// The refusal a requested `deploymentConfiguration` earns for a lifecycle hook that cannot run
/// as it is configured, or `None` when every hook it carries can.
///
/// Two conditions, one per kind of hook, each from the member that states it: a `PAUSE` hook at
/// a stage reserved for a function hook ([`PAUSE_HOOK_STAGE_MESSAGE`]), and an `AWS_LAMBDA` hook
/// that could not be invoked as configured ([`LAMBDA_HOOK_ARNS_REQUIRED_MESSAGE`]). The stage is
/// weighed first, since a hook configured where it may not run is refused for that whatever it
/// targets.
pub fn lifecycle_hooks_violation(configuration: &DeploymentConfiguration) -> Option<String> {
    let hooks = || configuration.lifecycle_hooks.iter().flatten();
    let misplaced_pause = hooks()
        .filter(|hook| hook_target_type(hook) == LIFECYCLE_HOOK_TARGET_PAUSE)
        .flat_map(|hook| hook.lifecycle_stages.iter().flatten())
        .any(|stage| LAMBDA_ONLY_LIFECYCLE_STAGES.contains(&stage.as_str()));
    if misplaced_pause {
        return Some(PAUSE_HOOK_STAGE_MESSAGE.to_string());
    }
    hooks()
        .filter(|hook| hook_target_type(hook) == LIFECYCLE_HOOK_TARGET_LAMBDA)
        .any(|hook| !names_the_hook_arns(hook))
        .then(|| LAMBDA_HOOK_ARNS_REQUIRED_MESSAGE.to_string())
}

/// The custom parameters one hook carries, as JSON: `DeploymentLifecycleHook$hookDetails` is
/// a document, and what is passed to a function is the JSON that document IS.
///
/// The walk is BOUNDED by [`MAX_HOOK_DETAILS_DEPTH`]: the member is a free-form document, so
/// its nesting is the REQUEST's, and a walk whose depth a request chooses would exhaust the
/// thread's stack — which ends the process rather than the request. A document nested deeper
/// than the bound carries no value past it ([`::serde_json::Value::Null`], the absence of one),
/// so the parameters a function is handed are always the ones a depth this service can carry.
pub fn hook_details_json(details: &::aws_smithy_types::Document) -> ::serde_json::Value {
    hook_details_json_within(details, MAX_HOOK_DETAILS_DEPTH)
}

/// How deep the custom parameters of one hook are read.
///
/// This emulator's own figure, far above the nesting of any configuration a caller writes by
/// hand and far below what the thread serving a request can walk.
const MAX_HOOK_DETAILS_DEPTH: u32 = 64;

/// [`hook_details_json`] with the levels it may still descend.
fn hook_details_json_within(
    details: &::aws_smithy_types::Document,
    left: u32,
) -> ::serde_json::Value {
    use ::aws_smithy_types::{Document, Number};

    let Some(left) = left.checked_sub(1) else {
        return ::serde_json::Value::Null;
    };
    match details {
        Document::Null => ::serde_json::Value::Null,
        Document::Bool(held) => ::serde_json::Value::Bool(*held),
        Document::String(held) => ::serde_json::Value::String(held.clone()),
        Document::Number(Number::PosInt(held)) => ::serde_json::Value::from(*held),
        Document::Number(Number::NegInt(held)) => ::serde_json::Value::from(*held),
        // A float JSON cannot hold (an infinity, a NaN) is no JSON number at all, and is
        // carried as the absence of one rather than as some other number.
        Document::Number(Number::Float(held)) => ::serde_json::Number::from_f64(*held)
            .map_or(::serde_json::Value::Null, ::serde_json::Value::Number),
        Document::Array(held) => ::serde_json::Value::Array(
            held.iter()
                .map(|entry| hook_details_json_within(entry, left))
                .collect(),
        ),
        Document::Object(held) => ::serde_json::Value::Object(
            held.iter()
                .map(|(name, value)| (name.clone(), hook_details_json_within(value, left)))
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::DEPLOYMENT_LIFECYCLE_HOOK_STAGE_VALUES;

    /// A configuration carrying one hook of `target_type` at `stages`, naming both ARNs an
    /// invocation needs so the stage is the only thing these rows vary.
    fn configuration(target_type: Option<&str>, stages: &[&str]) -> DeploymentConfiguration {
        DeploymentConfiguration {
            strategy: Some(DEPLOYMENT_STRATEGY_BLUE_GREEN.to_string()),
            lifecycle_hooks: Some(vec![DeploymentLifecycleHook {
                target_type: target_type.map(str::to_string),
                hook_target_arn: Some("arn:aws:lambda:us-east-1:000000000000:function:hook".to_string()),
                role_arn: Some("arn:aws:iam::000000000000:role/hook".to_string()),
                lifecycle_stages: Some(stages.iter().map(|stage| (*stage).to_string()).collect()),
                ..DeploymentLifecycleHook::default()
            }]),
            ..DeploymentConfiguration::default()
        }
    }

    /// RULE: a PAUSE hook is refused at exactly the two stages the model reserves for
    /// `AWS_LAMBDA` hooks, and a hook of the other target type runs at every stage.
    ///
    /// The rows span every value `DeploymentLifecycleHookStage` declares (the catalogue the
    /// generated `DEPLOYMENT_LIFECYCLE_HOOK_STAGE_VALUES` holds) against both target types and
    /// against a hook that names none, which is a function hook.
    #[test]
    fn a_pause_hook_is_refused_at_the_stages_reserved_for_function_hooks() {
        for stage in DEPLOYMENT_LIFECYCLE_HOOK_STAGE_VALUES {
            let reserved = LAMBDA_ONLY_LIFECYCLE_STAGES.contains(stage);
            let expected = reserved.then(|| PAUSE_HOOK_STAGE_MESSAGE.to_string());
            let answer = lifecycle_hooks_violation(&configuration(
                Some(LIFECYCLE_HOOK_TARGET_PAUSE),
                &[stage],
            ));
            assert_eq!(
                answer, expected,
                "case PAUSE at {stage}: expected {expected:?}, got {answer:?}"
            );
            for named in [Some(LIFECYCLE_HOOK_TARGET_LAMBDA), None] {
                let answer = lifecycle_hooks_violation(&configuration(named, &[stage]));
                assert_eq!(
                    answer, None,
                    "case {named:?} at {stage}: expected no refusal, got {answer:?}"
                );
            }
        }
    }

    /// RULE: a configuration is refused for ANY of its hooks that names a reserved stage,
    /// whatever else it asks for, and the refusal is the one fixed sentence.
    #[test]
    fn the_refusal_covers_every_reserved_stage_a_request_carries() {
        let rows: &[(&str, Vec<&str>, bool)] = &[
            (
                "a hook holding only stages that admit it",
                vec!["PRE_SCALE_UP", "POST_SCALE_UP"],
                false,
            ),
            (
                "the test shift behind two stages that admit the hook",
                vec!["PRE_SCALE_UP", "POST_SCALE_UP", "TEST_TRAFFIC_SHIFT"],
                true,
            ),
            (
                "both reserved stages, the production shift listed first",
                vec!["PRODUCTION_TRAFFIC_SHIFT", "TEST_TRAFFIC_SHIFT"],
                true,
            ),
            ("a hook holding no stage at all", vec![], false),
        ];
        for (case, stages, refused) in rows {
            let answer =
                lifecycle_hooks_violation(&configuration(Some(LIFECYCLE_HOOK_TARGET_PAUSE), stages));
            let expected = refused.then(|| PAUSE_HOOK_STAGE_MESSAGE.to_string());
            assert_eq!(
                answer, expected,
                "case {case:?}: expected {expected:?}, got {answer:?}"
            );
        }
    }

    /// RULE: a hook that INVOKES a function has to name BOTH the function it invokes and the
    /// role it invokes under, and a hook that pauses the deployment needs neither.
    ///
    /// The rows span both target types and the hook that names none (which is a function hook),
    /// against each of the two ARNs stated, left out, and spelling nothing — and the one
    /// sentence names neither member, so every way of leaving the pair short reads alike.
    #[test]
    fn a_function_hook_without_the_arns_it_needs_is_refused() {
        /// A configuration carrying one hook of `target_type` whose `hookTargetArn` is `target`
        /// and whose `roleArn` is `role`.
        fn targeting(
            target_type: Option<&str>,
            target: Option<&str>,
            role: Option<&str>,
        ) -> DeploymentConfiguration {
            DeploymentConfiguration {
                lifecycle_hooks: Some(vec![DeploymentLifecycleHook {
                    target_type: target_type.map(str::to_string),
                    hook_target_arn: target.map(str::to_string),
                    role_arn: role.map(str::to_string),
                    lifecycle_stages: Some(vec!["PRE_SCALE_UP".to_string()]),
                    ..DeploymentLifecycleHook::default()
                }]),
                ..DeploymentConfiguration::default()
            }
        }

        let function = Some("arn:aws:lambda:us-east-1:000000000000:function:hook");
        let role = Some("arn:aws:iam::000000000000:role/hook");
        let blank = Some("   ");
        // (case, the hook target, the role, refused for a hook that invokes a function)
        let pairs: &[(&str, Option<&str>, Option<&str>, bool)] = &[
            ("both ARNs named", function, role, false),
            ("no hook target", None, role, true),
            ("a hook target spelling nothing", blank, role, true),
            ("no role", function, None, true),
            ("a role spelling nothing", function, blank, true),
            ("neither ARN named", None, None, true),
        ];
        for (case, target, role, refused) in pairs {
            // A hook that names no target type invokes a function too ("if not specified, the
            // default value is AWS_LAMBDA"), so it is held to the same pair.
            for target_type in [Some(LIFECYCLE_HOOK_TARGET_LAMBDA), None] {
                let answer = lifecycle_hooks_violation(&targeting(target_type, *target, *role));
                let expected = refused.then(|| LAMBDA_HOOK_ARNS_REQUIRED_MESSAGE.to_string());
                assert_eq!(
                    answer, expected,
                    "case {case:?} of {target_type:?}: expected {expected:?}, got {answer:?}"
                );
            }
            // A PAUSE hook invokes nothing, so neither ARN is owed whatever it carries.
            let answer = lifecycle_hooks_violation(&targeting(
                Some(LIFECYCLE_HOOK_TARGET_PAUSE),
                *target,
                *role,
            ));
            assert_eq!(
                answer, None,
                "case {case:?} of PAUSE: expected no refusal, got {answer:?}"
            );
        }
        let answer = lifecycle_hooks_violation(&DeploymentConfiguration::default());
        assert_eq!(
            answer, None,
            "case a configuration with no hooks: expected no refusal, got {answer:?}"
        );
    }

    /// RULE: the custom parameters a hook carries travel as the JSON the document IS, member
    /// for member and entry for entry.
    #[test]
    fn the_hook_details_travel_as_the_json_they_are() {
        use ::aws_smithy_types::Document;

        let details = Document::Object(
            [
                ("text".to_string(), Document::String("green".to_string())),
                (
                    "count".to_string(),
                    Document::Number(::aws_smithy_types::Number::PosInt(7)),
                ),
                ("on".to_string(), Document::Bool(true)),
                ("missing".to_string(), Document::Null),
                (
                    "entries".to_string(),
                    Document::Array(vec![
                        Document::String("one".to_string()),
                        Document::Object(
                            [(
                                "nested".to_string(),
                                Document::Number(::aws_smithy_types::Number::NegInt(-1)),
                            )]
                            .into_iter()
                            .collect(),
                        ),
                    ]),
                ),
            ]
            .into_iter()
            .collect(),
        );
        let rendered = hook_details_json(&details);
        let expected = ::serde_json::json!({
            "text": "green",
            "count": 7,
            "on": true,
            "missing": null,
            "entries": ["one", { "nested": -1 }],
        });
        assert_eq!(
            rendered, expected,
            "case hook details: expected {expected:?}, got {rendered:?}"
        );
    }

    /// RULE: the walk of those parameters is BOUNDED, so a document nested as deeply as a
    /// request cares to nest it is read to the bound and carries nothing past it — the depth
    /// comes from the request, and a walk it could choose the depth of would end the process
    /// rather than the request.
    ///
    /// The rows walk a document one level inside the bound, one at it, and far past it.
    #[test]
    fn the_hook_details_are_read_to_a_bounded_depth() {
        use ::aws_smithy_types::Document;

        /// A document of `depth` nested one-entry arrays around a string.
        fn nested(depth: u32) -> Document {
            let mut held = Document::String("leaf".to_string());
            for _ in 0..depth {
                held = Document::Array(vec![held]);
            }
            held
        }

        /// How deep the rendered JSON goes before it holds no array any more.
        fn rendered_depth(value: &::serde_json::Value) -> u32 {
            let mut depth = 0;
            let mut held = value;
            while let Some(entry) = held.as_array().and_then(|entries| entries.first()) {
                depth += 1;
                held = entry;
            }
            depth
        }

        let rows: &[(&str, u32, u32)] = &[
            (
                "two levels inside the bound",
                MAX_HOOK_DETAILS_DEPTH - 2,
                MAX_HOOK_DETAILS_DEPTH - 2,
            ),
            (
                "the deepest document read in full",
                MAX_HOOK_DETAILS_DEPTH,
                MAX_HOOK_DETAILS_DEPTH,
            ),
            (
                "one level past the bound",
                MAX_HOOK_DETAILS_DEPTH + 1,
                MAX_HOOK_DETAILS_DEPTH,
            ),
            (
                "far past the bound",
                MAX_HOOK_DETAILS_DEPTH * 2,
                MAX_HOOK_DETAILS_DEPTH,
            ),
        ];
        for (case, depth, expected) in rows {
            let rendered = hook_details_json(&nested(*depth));
            let read = rendered_depth(&rendered);
            assert_eq!(
                read, *expected,
                "case {case:?}: expected {expected} levels read of {depth}, got {read}"
            );
        }
    }
}
