// SPDX-License-Identifier: CC0-1.0

//! What DURABILITY fixes about a function: the one property of it no update may introduce,
//! and the asynchronous-invocation setting such a function does not take.
//!
//! `DurableConfig` "Enables durable execution for the function"
//! (`smithy_query(query="shape",shape="DurableConfig")`), and what it enables is a HANDLE on
//! each invocation that outlives it — an execution with its own history, its own payload
//! encryption and its own terminal status ([`super::durable_execution_record`]). That makes
//! durability a property of the function's whole invocation path rather than one more
//! configuration value, and two consequences follow, each of them a refusal AWS answers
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
//! Both sentences are AWS's own fixed text for their error class, carried by the modelled
//! `InvalidParameterValueException` (400, "One of the parameters in the request is not
//! valid"): neither has a variable part, because what each one refuses is the function being
//! durable at all rather than any value the request carries, so nothing of the request is
//! quoted into either.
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
