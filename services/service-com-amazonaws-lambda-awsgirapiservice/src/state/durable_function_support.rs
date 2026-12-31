// SPDX-License-Identifier: CC0-1.0

//! What DURABILITY fixes about a function: the one property of it no update may introduce, the
//! asynchronous-invocation setting such a function does not take, the invocation mode a version
//! whose execution outlasts one invocation serves, and the deprecated entry point such a
//! function is not invoked through.
//!
//! `DurableConfig` "Enables durable execution for the function"
//! (`smithy_query(query="shape",shape="DurableConfig")`), and what it enables is a HANDLE on
//! each invocation that outlives it — an execution with its own history, its own payload
//! encryption and its own terminal status ([`super::durable_execution_record`]). That makes
//! durability a property of the function's whole invocation path rather than one more
//! configuration value, and several consequences follow, each of them a refusal AWS answers
//! rather than a setting it applies.
//!
//! # Durability is settled when the function is created
//!
//! A function is durable, or it is not, from the moment it exists: everything an invocation
//! of a durable function does is recorded against an execution, and a function that has been
//! invoked without that machinery holds none of it. So `UpdateFunctionConfiguration` — which
//! "modifies the version-specific settings of a Lambda Event Function" and carries a
//! `DurableConfig` member — may only CHANGE the durable configuration of a function that
//! already has one: a request that would give one to a function created with none is refused,
//! with the function left exactly as it stands
//! ([`durable_config_addition_refusal`]). A request carrying the member for a function that
//! already holds a durable configuration changes the members it names and nothing else
//! ([`super::effective_durable_config`]).
//!
//! # A durable function takes no asynchronous-invocation destination
//!
//! `DestinationConfig` is "a destination for events after they have been sent to a function
//! for processing"
//! (`smithy_query(query="doc",shape="FunctionEventInvokeConfig",member="DestinationConfig")`),
//! which is the record Lambda writes once an ASYNCHRONOUS invocation of a function has
//! finished. A durable function reports what its work came to through the execution instead —
//! its checkpoints, its result and the status the clock moved it to, every one of them
//! readable through the durable-execution operations — so there is no invocation record for
//! such a destination to be given, and a request that would configure one is refused rather
//! than stored as a delivery path nothing is ever written to
//! ([`durable_destination_refusal`]). The refusal belongs to the WRITES on that resource,
//! `PutFunctionEventInvokeConfig` and `UpdateFunctionEventInvokeConfig`, so neither of them
//! leaves a configuration behind that the reads would then report.
//!
//! Both of those sentences are AWS's own fixed text for their error class, carried by the
//! modelled `InvalidParameterValueException` (400, "One of the parameters in the request is not
//! valid"): neither has a variable part, because what each one refuses is the function being
//! durable at all rather than any value the request carries, so nothing of the request is
//! quoted into either.
//!
//! # A durable version whose execution outlasts one invocation is invoked asynchronously
//!
//! `ExecutionTimeout` bounds "the entire durable execution, not individual function
//! invocations", so a durable configuration may let an execution run far longer than any one
//! invocation of a function may ([`MAX_SINGLE_INVOCATION_SECONDS`]). A caller that asks such a
//! version for a RESULT asks for an outcome no single invocation can deliver, so the
//! synchronous mode is refused with the modelled `ModeNotSupportedException` (400, "the Lambda
//! function doesn't support the invocation mode requested. For example, calling `Invoke` with
//! `InvocationType=RequestResponse` on a function configured for asynchronous-only
//! invocation") and only an asynchronous start is served
//! ([`durable_invocation_mode_refusal`]). That sentence NAMES the version the invocation
//! resolved to and the execution timeout that version holds, because the configuration which
//! cannot serve the mode is that version's own.
//!
//! # A durable function is not invoked through `InvokeAsync`
//!
//! `InvokeAsync` is the `@deprecated` entry point whose own documentation says "for
//! asynchronous function invocation, use `Invoke`"
//! (`smithy_query(query="operation",operation="InvokeAsync")`), and it carries nothing a
//! durable invocation is made with: no `InvocationType`, no `DurableExecutionName` to name the
//! execution it would start, and no header for the `DurableExecutionArn` the start answers. So
//! a durable function does not support being invoked that way at all, which is the modelled
//! `ModeNotSupportedException` (400, "the Lambda function doesn't support the invocation mode
//! requested") rather than a parameter's fault
//! ([`durable_invoke_async_refusal`]). An invocation Lambda refuses queues nothing and starts
//! no execution.

use super::*;

use crate::ops::types::DestinationConfig;

/// AWS's sentence for an update that would make a function durable: that durability is not
/// something a function created without it can be given.
///
/// Fixed text throughout, with no terminating period — as AWS words this refusal.
pub const DURABLE_CONFIG_NOT_ADDABLE_MESSAGE: &str =
    "You cannot add a durable configuration to a function that was originally created with \
     no durable configuration";

/// AWS's sentence for an asynchronous-invocation destination configured on a durable
/// function: that such a function takes none.
///
/// Fixed text throughout, as AWS words this refusal.
pub const DURABLE_DESTINATION_UNSUPPORTED_MESSAGE: &str =
    "You cannot add a destination configuration for a durable function.";

/// The invocation type a SYNCHRONOUS invocation carries, as the model spells it
/// (`smithy_query(query="shape",shape="InvocationType")`: `RequestResponse` is the default,
/// "Lambda invokes your function synchronously").
pub const SYNCHRONOUS_INVOCATION_TYPE: &str = "RequestResponse";

/// The longest a SINGLE invocation of a function may run, in seconds: Lambda's published
/// per-invocation quota, which is the one this service holds every `Timeout` to
/// ([`super::MAX_TIMEOUT_SECONDS`], "Function timeout: 900 seconds (15 minutes)").
///
/// It is the span a caller waiting on a RESULT can be served inside, so it is the span a
/// durable execution's own is weighed against ([`durable_async_only`]).
pub const MAX_SINGLE_INVOCATION_SECONDS: i32 = super::MAX_TIMEOUT_SECONDS;

/// Whether `durable_config` — the durable configuration of the VERSION an invocation resolved
/// to — admits only ASYNCHRONOUS execution.
///
/// `ExecutionTimeout` is "the maximum time (in seconds) that a durable execution can run
/// before timing out. This timeout applies to the entire durable execution, not individual
/// function invocations" (`smithy_query(query="shape",shape="DurableConfig")`,
/// `@range(min: 1, max: 31622400)`), so a durable configuration states how long the execution
/// may run as a whole. An execution allowed to run longer than any single invocation of a
/// function may ([`MAX_SINGLE_INVOCATION_SECONDS`]) cannot deliver its outcome inside one
/// invocation's response at all: such a version runs its work ACROSS invocations, which is
/// what an asynchronous start is for. A configuration naming no execution timeout runs under
/// the longest the member admits ([`super::MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS`], the span
/// `created_timeout_seconds` reads it as), so it is asynchronous-only as well, and a version
/// configured for nothing durable is not.
#[must_use]
pub fn durable_async_only(durable_config: Option<&DurableConfig>) -> bool {
    durable_config.is_some_and(|config| {
        config
            .execution_timeout
            .unwrap_or(super::MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS)
            > MAX_SINGLE_INVOCATION_SECONDS
    })
}

/// The refusal an invocation owes for the mode it asked for, and `None` for every invocation
/// the resolved version serves in the mode it named.
///
/// `durable_config` is the durable configuration of the version the invocation RESOLVED,
/// `invocation_type` the mode the call asked for, and `version_arn` that resolved version — the
/// one the refusal NAMES, because which version admits only asynchronous execution is a property
/// of that version's own configuration and an alias may resolve to either kind.
///
/// Only the SYNCHRONOUS mode is weighed: an asynchronous start hands the work on rather than
/// waiting for it, and the validating dry run runs nothing at all, so neither asks the
/// resolved version for a result it cannot produce inside one invocation.
///
/// A READ of both: it decides, and changes neither.
#[must_use]
pub fn durable_invocation_mode_refusal(
    durable_config: Option<&DurableConfig>,
    invocation_type: &str,
    version_arn: &str,
) -> Option<String> {
    let durable_config = durable_config?;
    (invocation_type == SYNCHRONOUS_INVOCATION_TYPE && durable_async_only(Some(durable_config)))
        .then(|| {
            durable_async_only_message(
                version_arn,
                durable_config
                    .execution_timeout
                    .unwrap_or(super::MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS),
            )
        })
}

/// The WHOLE sentence a synchronous invocation of a version whose durable execution may run
/// longer than one invocation of a function may is refused with: the version that cannot serve
/// the mode, the span its configuration allows an execution, the span one invocation may run,
/// and the mode a caller has to use instead.
///
/// Its variable parts are read from the resolved version and the emulator's state — the version
/// the invocation resolved to and the execution timeout that version's own `DurableConfig`
/// holds (the span [`super::MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS`] stands in for where the
/// configuration names none, which is what `created_timeout_seconds` reads it as) — and never
/// from any value the request carried.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, unit
/// `lambda.durable-async-only-version-refuses-sync-invoke-rejected`, which records that the
/// call is REFUSED — `400 ModeNotSupportedException` rather than the result of a run — and whose
/// issue report states that the refusal NAMES THE VERSION; the replay harness discloses the
/// emulator's own answer alone, so the whole sentence AWS words it with is not recorded
/// anywhere this emulator can read. The STATUS, the CODE and the variable part are therefore the
/// recording's, and the fixed text around them is this emulator's own, stated in the form the two
/// refusals of a durable function this API date IS recorded wording use
/// ([`DURABLE_CONFIG_NOT_ADDABLE_MESSAGE`] and [`DURABLE_DESTINATION_UNSUPPORTED_MESSAGE`]: what
/// the caller cannot do, then the property of the function that rules it out). Whoever reads
/// AWS's own fixed text for this refusal should replace it here.
#[must_use]
pub fn durable_async_only_message(version_arn: &str, execution_timeout: i32) -> String {
    format!(
        "You cannot invoke {version_arn} synchronously: its durable execution timeout of \
         {execution_timeout} seconds is greater than the {MAX_SINGLE_INVOCATION_SECONDS} \
         seconds a single invocation may run. Invoke it with InvocationType Event."
    )
}

/// The sentence a durable function invoked through the deprecated `InvokeAsync` entry point is
/// refused with: AWS's own fixed text for this error class, which the modelled exception's own
/// documentation states — `smithy_query(query="shape",shape="ModeNotSupportedException")`: "The
/// Lambda function doesn't support the invocation mode requested." It carries nothing of the
/// request, because what it refuses is the function being durable at all rather than any value
/// the request names, and it names no operation, because the sentence is the class's.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, trace
/// `lambda.invoke-async-of-durable-function-rejected`, where the call is REFUSED rather than
/// answered the deprecated operation's own `202`. The recording's own assertion does not
/// disclose the sentence it expects, so the text here is the model's.
pub const DURABLE_INVOKE_ASYNC_UNSUPPORTED_MESSAGE: &str =
    "The Lambda function doesn't support the invocation mode requested.";

/// The refusal an `InvokeAsync` owes for the function it addresses, and `None` when the
/// invocation may be queued.
///
/// `durable_config` is the durable configuration of the version the invocation RESOLVED: a
/// durable function is invoked through `Invoke`, which carries the members a durable invocation
/// is made with and answers the handle the execution is addressed by, so the deprecated entry
/// point supports no invocation of one at all
/// ([`DURABLE_INVOKE_ASYNC_UNSUPPORTED_MESSAGE`]). Every other function takes the event as it
/// always did.
///
/// A READ of the configuration: it decides, and changes nothing.
#[must_use]
pub fn durable_invoke_async_refusal(durable_config: Option<&DurableConfig>) -> Option<String> {
    durable_config
        .is_some()
        .then(|| DURABLE_INVOKE_ASYNC_UNSUPPORTED_MESSAGE.to_string())
}

/// The refusal an update owes for the `DurableConfig` it carries, and `None` when the update
/// may be applied.
///
/// `stored` is the durable configuration the addressed function HOLDS and `requested` the one
/// the request carries: a request that states the member for a function holding none would
/// make a plain function durable, which is settled at creation
/// ([`DURABLE_CONFIG_NOT_ADDABLE_MESSAGE`]). A request that states no `DurableConfig` asks
/// nothing about durability, whatever the function holds.
///
/// A READ of both: it decides, and changes neither.
#[must_use]
pub fn durable_config_addition_refusal(
    stored: Option<&DurableConfig>,
    requested: Option<&DurableConfig>,
) -> Option<String> {
    (requested.is_some() && stored.is_none())
        .then(|| DURABLE_CONFIG_NOT_ADDABLE_MESSAGE.to_string())
}

/// The refusal a write on an asynchronous-invocation configuration owes for the
/// `DestinationConfig` it carries, and `None` when the write may be applied.
///
/// `durable_config` is the durable configuration of the function, version or alias the write
/// ADDRESSED — the one whose asynchronous invocations the configuration would govern — and
/// `destination_config` what the request carries. A destination is configured only by a
/// request that NAMES one ([`super::requested_destinations`], which reads the empty string the
/// member's pattern admits as no destination at all), so a request that names none — taking a
/// destination away, or setting one of the other settings of the resource — adds no
/// destination configuration and is not refused by this rule.
///
/// A READ of both: it decides, and changes neither.
#[must_use]
pub fn durable_destination_refusal(
    durable_config: Option<&DurableConfig>,
    destination_config: Option<&DestinationConfig>,
) -> Option<String> {
    let names_a_destination = !requested_destinations(destination_config).is_empty();
    (durable_config.is_some() && names_a_destination)
        .then(|| DURABLE_DESTINATION_UNSUPPORTED_MESSAGE.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::{OnFailure, OnSuccess};

    /// One durable configuration, as a function configured for durable execution holds one.
    fn durable(retention_period_in_days: Option<i32>) -> DurableConfig {
        DurableConfig {
            retention_period_in_days,
            ..DurableConfig::default()
        }
    }

    /// A `DestinationConfig` naming `on_success` and `on_failure`, each slot stated only
    /// where a value is given for it.
    fn destinations(on_success: Option<&str>, on_failure: Option<&str>) -> DestinationConfig {
        DestinationConfig {
            on_success: on_success.map(|destination| OnSuccess {
                destination: Some(destination.to_string()),
            }),
            on_failure: on_failure.map(|destination| OnFailure {
                destination: Some(destination.to_string()),
            }),
        }
    }

    /// RULE: an update may change the durable configuration of a function that has one, and
    /// may not give one to a function created without one.
    ///
    /// The rows differ along what the rule generalises over: whether the function holds a
    /// durable configuration, whether the request states one, and which members either of
    /// them carries.
    #[test]
    fn a_durable_configuration_is_changed_by_an_update_and_never_added_by_one() {
        // (case, what the function holds, what the request states, whether it is refused)
        let rows: &[(&str, Option<DurableConfig>, Option<DurableConfig>, bool)] = &[
            (
                "a durable function, updated with a retention period",
                Some(durable(Some(1))),
                Some(durable(Some(30))),
                false,
            ),
            (
                "a durable function, updated with an empty durable configuration",
                Some(durable(None)),
                Some(DurableConfig::default()),
                false,
            ),
            (
                "a durable function, updated with nothing about durability",
                Some(durable(Some(90))),
                None,
                false,
            ),
            (
                "a function created with no durable configuration, left alone",
                None,
                None,
                false,
            ),
            (
                "a function created with no durable configuration, given one",
                None,
                Some(durable(Some(1))),
                true,
            ),
            (
                "a function created with no durable configuration, given an empty one",
                None,
                Some(DurableConfig::default()),
                true,
            ),
        ];
        for (case, stored, requested, refused) in rows {
            let stated = durable_config_addition_refusal(stored.as_ref(), requested.as_ref());
            assert_eq!(
                stated.is_some(),
                *refused,
                "case {case:?}: expected refused {refused}, got {stated:?}"
            );
            if *refused {
                assert_eq!(
                    stated.as_deref(),
                    Some(DURABLE_CONFIG_NOT_ADDABLE_MESSAGE),
                    "case {case:?}: expected AWS's own sentence, got {stated:?}"
                );
            }
        }
    }

    /// RULE: a write that names an asynchronous-invocation destination is refused for a
    /// durable function and served for every other function.
    ///
    /// The rows differ along what the rule generalises over: whether the addressed
    /// configuration is durable, which slot the request names, and whether it names a
    /// destination at all.
    #[test]
    fn a_durable_function_takes_no_asynchronous_invocation_destination() {
        let queue = "arn:aws:sqs:us-west-2:000000000000:records";
        let topic = "arn:aws:sns:us-west-2:000000000000:records";
        // (case, what the function holds, what the request states, whether it is refused)
        let rows: &[(&str, Option<DurableConfig>, Option<DestinationConfig>, bool)] = &[
            (
                "a durable function, given an on-success destination",
                Some(durable(Some(1))),
                Some(destinations(Some(topic), None)),
                true,
            ),
            (
                "a durable function, given an on-failure destination",
                Some(durable(None)),
                Some(destinations(None, Some(queue))),
                true,
            ),
            (
                "a durable function, given both slots",
                Some(durable(Some(90))),
                Some(destinations(Some(topic), Some(queue))),
                true,
            ),
            (
                "a durable function, given a configuration naming no destination",
                Some(durable(Some(1))),
                Some(destinations(None, None)),
                false,
            ),
            (
                "a durable function, given slots that clear their destinations",
                Some(durable(Some(1))),
                Some(destinations(Some(""), Some(""))),
                false,
            ),
            (
                "a durable function, given no destination configuration at all",
                Some(durable(Some(1))),
                None,
                false,
            ),
            (
                "a function that is not durable, given both slots",
                None,
                Some(destinations(Some(topic), Some(queue))),
                false,
            ),
            (
                "a function that is not durable, given no destination configuration",
                None,
                None,
                false,
            ),
        ];
        for (case, durable_config, destination_config, refused) in rows {
            let stated =
                durable_destination_refusal(durable_config.as_ref(), destination_config.as_ref());
            assert_eq!(
                stated.is_some(),
                *refused,
                "case {case:?}: expected refused {refused}, got {stated:?}"
            );
            if *refused {
                assert_eq!(
                    stated.as_deref(),
                    Some(DURABLE_DESTINATION_UNSUPPORTED_MESSAGE),
                    "case {case:?}: expected AWS's own sentence, got {stated:?}"
                );
            }
        }
    }

    /// RULE: the deprecated `InvokeAsync` entry point supports no invocation of a durable
    /// function, and every other function's event is queued through it as before.
    ///
    /// The rows differ along what the rule generalises over: whether the resolved version is
    /// durable, and which members its durable configuration carries.
    #[test]
    fn a_durable_function_is_not_invoked_through_the_deprecated_entry_point() {
        // (case, the durable configuration of the resolved version, whether it is refused)
        let rows: &[(&str, Option<DurableConfig>, bool)] = &[
            (
                "a durable function with a retention period",
                Some(durable(Some(30))),
                true,
            ),
            (
                "a durable function whose configuration carries nothing",
                Some(DurableConfig::default()),
                true,
            ),
            ("a function that is not durable", None, false),
        ];
        for (case, durable_config, refused) in rows {
            let stated = durable_invoke_async_refusal(durable_config.as_ref());
            assert_eq!(
                stated.is_some(),
                *refused,
                "case {case:?}: expected refused {refused}, got {stated:?}"
            );
            if *refused {
                assert_eq!(
                    stated.as_deref(),
                    Some(DURABLE_INVOKE_ASYNC_UNSUPPORTED_MESSAGE),
                    "case {case:?}: expected the service's own sentence, got {stated:?}"
                );
            }
        }
    }
}
