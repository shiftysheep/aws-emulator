// SPDX-License-Identifier: CC0-1.0

//! The `iotJobConfiguration` a deployment carries, between this model's shapes and the
//! record the shared IoT jobs store holds.
//!
//! `CreateDeployment$iotJobConfiguration` "specifies the rollout, timeout, and stop
//! configurations for the deployment configuration", and those three configure the IoT JOB
//! that rolls the deployment out — the job whose `iotJobId` the response reports — so each
//! one is part of that job's record and `iot:DescribeJob` answers it back. Nothing here
//! stages a rollout; what the rollout was configured to be is the caller's own value and is
//! answered as stated rather than dropped.
//!
//! The job record is the shared one ([`::service_common::iot_jobs::IotJob`]), so the
//! structures are read into the very fields the IoT jobs plane already reports from
//! (`job_rollout_configuration` / `job_failure_criteria` of that service): a job Greengrass
//! created and a job `iot:CreateJob` created carry their configuration in one shape.
//!
//! One member is a value the service CHECKS rather than merely keeps: the timeout interval
//! "must be between 1 minute and 7 days (10080 minutes)"
//! (`IoTJobTimeoutConfig$inProgressTimeoutInMinutes`), a rule the model states in prose and
//! declares no `@range` for, so the framework's constraint walk passes a value outside it
//! and this module refuses it ([`unsupported_timeout_minutes`]).

use ::service_common::iot_job_rollout::AbortCriterion;
use ::service_common::iot_jobs::{ExponentialJobRolloutRate, JobRolloutRate};

use crate::ops::types::{IoTJobAbortConfig, IoTJobExecutionsRolloutConfig, ValidationException};

/// The shortest in-progress timeout a deployment's job may run under: "the timeout interval
/// must be between 1 minute and 7 days (10080 minutes)"
/// (`IoTJobTimeoutConfig$inProgressTimeoutInMinutes`).
pub const MIN_IN_PROGRESS_TIMEOUT_MINUTES: i64 = 1;

/// The longest one may run under — seven days — from the same sentence.
pub const MAX_IN_PROGRESS_TIMEOUT_MINUTES: i64 = 10_080;

/// Whether `minutes` is an in-progress timeout the IoT jobs plane accepts, which is the
/// documented interval and nothing wider.
#[must_use]
pub fn is_supported_timeout_minutes(minutes: i64) -> bool {
    (MIN_IN_PROGRESS_TIMEOUT_MINUTES..=MAX_IN_PROGRESS_TIMEOUT_MINUTES).contains(&minutes)
}

/// The name the SDK layer that relays the call reports the IoT jobs plane under, which is
/// neither that service's endpoint prefix nor the casing of its `sdkId`.
const IOT_SDK_SERVICE_NAME: &str = "AWSIot";

/// The error code the IoT jobs plane refuses an unusable timeout value under, as the relayed
/// envelope names it.
const IOT_REFUSAL_CODE: &str = "InvalidRequestException";

/// The HTTP status that plane answers that refusal with.
const IOT_REFUSAL_STATUS: u16 = 400;

/// What `CreateDeployment` reports for an `inProgressTimeoutInMinutes` outside the interval
/// the jobs plane accepts.
///
/// Greengrass does not word this one itself: the timeout is the JOB's, so the refusal is the
/// IoT jobs plane's own, relayed inside the envelope the SDK layer states around a failed
/// call — which names the service that refused, the status it answered with, the code it
/// answered under and that call's own request id
/// ([`::service_common::relayed_refusal::caught_exception_message`], the workspace's one
/// rendering of it). Greengrass answers it as its own modelled `ValidationException`
/// (HTTP 400), so a client sees the Greengrass error class with the downstream reason inside
/// it. The only part taken from the request is the rejected value; the request id belongs to
/// the relayed CALL and is minted per call, never derived from the request.
#[must_use]
pub fn unsupported_timeout_minutes(minutes: i64) -> ValidationException {
    ValidationException {
        message: ::service_common::relayed_refusal::caught_exception_message(
            "",
            "",
            &format!(
                "Provide valid timeout value, inProgressTimeoutInMinutes cannot be {minutes}."
            ),
            ::service_common::relayed_refusal::CaughtCall {
                service: IOT_SDK_SERVICE_NAME,
                status: IOT_REFUSAL_STATUS,
                code: IOT_REFUSAL_CODE,
                request_id: &::service_common::query_error_envelope::new_request_id(),
            },
        ),
        reason: None,
        fields: None,
    }
}

/// What `CreateDeployment` reports for an `abortConfig` carrying more criteria than one job
/// may hold.
///
/// `IoTJobAbortCriteriaList` is modelled `@length` minimum 1 with no maximum, and every
/// criterion a job carries is weighed on each terminal failure of that job, so how much work
/// one stored job imposes on each later device report is bounded at the write by the ceiling
/// the shared jobs store publishes ([`::service_common::iot_jobs::MAX_ABORT_CRITERIA`]) —
/// the same ceiling `iot:CreateJob` holds its own `abortConfig` to, because both writes
/// record into the one store. The refusal names the member and the ceiling, so a caller can
/// fix the request from the sentence alone.
#[must_use]
pub fn too_many_abort_criteria(submitted: usize) -> ValidationException {
    ValidationException {
        message: format!(
            "iotJobConfiguration.abortConfig.criteriaList may carry at most {} criteria, got \
             {submitted}",
            ::service_common::iot_jobs::MAX_ABORT_CRITERIA
        ),
        reason: None,
        fields: None,
    }
}

/// The rollout rate the deployment's job is recorded with: the values exactly as supplied,
/// and no rate at all for a deployment that named no `jobExecutionsRolloutConfig`.
///
/// `maximumPerMinute` is held to `@range(1, 1000)` and the exponential rate's own members to
/// their ranges by the framework's constraint walk before this runs, so each value is taken
/// as supplied.
#[must_use]
pub fn stored_rollout_rate(
    config: Option<&IoTJobExecutionsRolloutConfig>,
) -> Option<JobRolloutRate> {
    config.map(|config| JobRolloutRate {
        maximum_per_minute: config.maximum_per_minute,
        exponential: config
            .exponential_rate
            .as_ref()
            .map(|rate| ExponentialJobRolloutRate {
                base_rate_per_minute: rate.base_rate_per_minute,
                increment_factor: rate.increment_factor,
                number_of_notified_things: rate.rate_increase_criteria.number_of_notified_things,
                number_of_succeeded_things: rate.rate_increase_criteria.number_of_succeeded_things,
            }),
    })
}

/// The abort criteria the deployment's job is recorded with, in the order the request listed
/// them, and none at all for a deployment that named no `abortConfig`.
#[must_use]
pub fn stored_abort_criteria(config: Option<&IoTJobAbortConfig>) -> Vec<AbortCriterion> {
    config
        .map(|config| {
            config
                .criteria_list
                .iter()
                .map(|criteria| AbortCriterion {
                    failure_type: criteria.failure_type.clone(),
                    action: criteria.action.clone(),
                    threshold_percentage: criteria.threshold_percentage,
                    min_number_of_executed_things: i64::from(
                        criteria.min_number_of_executed_things,
                    ),
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        IoTJobAbortCriteria, IoTJobExponentialRolloutRate, IoTJobRateIncreaseCriteria,
    };

    /// RULE: the rollout configuration a deployment carries is the configuration its job
    /// holds, member for member; one that carries none leaves the job with none.
    ///
    /// The rows span what the mapping generalises over: a ceiling alone, a growing rate
    /// alone, both together, each of the two alternative `RateIncreaseCriteria` members, and
    /// a structure stating neither member
    /// (`smithy_query(query="shape",shape="IoTJobExecutionsRolloutConfig,\
    /// IoTJobExponentialRolloutRate,IoTJobRateIncreaseCriteria")`).
    #[test]
    fn the_rollout_configuration_reaches_the_job_record() {
        let exponential = |base: i32, factor: f64, notified, succeeded| {
            Some(IoTJobExponentialRolloutRate {
                base_rate_per_minute: base,
                increment_factor: factor,
                rate_increase_criteria: IoTJobRateIncreaseCriteria {
                    number_of_notified_things: notified,
                    number_of_succeeded_things: succeeded,
                },
            })
        };
        let cases: Vec<(&str, IoTJobExecutionsRolloutConfig)> = vec![
            (
                "a ceiling alone",
                IoTJobExecutionsRolloutConfig {
                    exponential_rate: None,
                    maximum_per_minute: Some(35),
                },
            ),
            (
                "the largest ceiling the range admits",
                IoTJobExecutionsRolloutConfig {
                    exponential_rate: None,
                    maximum_per_minute: Some(1000),
                },
            ),
            (
                "a growing rate alone, on notified things",
                IoTJobExecutionsRolloutConfig {
                    exponential_rate: exponential(6, 1.7, Some(4), None),
                    maximum_per_minute: None,
                },
            ),
            (
                "both, grown on succeeded things",
                IoTJobExecutionsRolloutConfig {
                    exponential_rate: exponential(1, 5.0, None, Some(3)),
                    maximum_per_minute: Some(1),
                },
            ),
            ("neither member", IoTJobExecutionsRolloutConfig::default()),
        ];
        for (case, carried) in cases {
            let stored = stored_rollout_rate(Some(&carried))
                .unwrap_or_else(|| panic!("case {case:?}: a carried configuration is stored"));
            assert_eq!(
                stored.maximum_per_minute, carried.maximum_per_minute,
                "case {case:?}: expected maximumPerMinute {:?}, got {:?}",
                carried.maximum_per_minute, stored.maximum_per_minute
            );
            let stored_rate = stored.exponential.as_ref().map(|rate| {
                (
                    rate.base_rate_per_minute,
                    rate.increment_factor,
                    rate.number_of_notified_things,
                    rate.number_of_succeeded_things,
                )
            });
            let carried_rate = carried.exponential_rate.as_ref().map(|rate| {
                (
                    rate.base_rate_per_minute,
                    rate.increment_factor,
                    rate.rate_increase_criteria.number_of_notified_things,
                    rate.rate_increase_criteria.number_of_succeeded_things,
                )
            });
            assert_eq!(
                stored_rate, carried_rate,
                "case {case:?}: expected the growing rate as carried, got {stored_rate:?}"
            );
        }
        assert!(
            stored_rollout_rate(None).is_none(),
            "case \"a deployment carrying no rollout configuration\": expected no rate stored"
        );
    }

    /// RULE: the abort criteria a deployment carries are the criteria its job holds, in the
    /// submitted order, and none at all for a deployment that carries no `abortConfig`.
    #[test]
    fn the_abort_criteria_reach_the_job_record_in_order() {
        // The failure types are the enum's own
        // (`smithy_query(query="shape",shape="IoTJobExecutionFailureType")`), and the rows
        // differ along the criterion count and the threshold's form — whole and fractional.
        let criterion = |failure_type: &str, threshold: f64, minimum: i32| IoTJobAbortCriteria {
            failure_type: failure_type.to_string(),
            action: "CANCEL".to_string(),
            threshold_percentage: threshold,
            min_number_of_executed_things: minimum,
        };
        let cases: Vec<(&str, Vec<IoTJobAbortCriteria>)> = vec![
            ("one criterion", vec![criterion("FAILED", 10.0, 1)]),
            (
                "several criteria, each a different failure type",
                vec![
                    criterion("REJECTED", 0.5, 2),
                    criterion("TIMED_OUT", 99.99, 7),
                    criterion("ALL", 100.0, 1),
                ],
            ),
        ];
        for (case, criteria_list) in cases {
            let stored = stored_abort_criteria(Some(&IoTJobAbortConfig {
                criteria_list: criteria_list.clone(),
            }));
            let expected: Vec<(String, String, f64, i64)> = criteria_list
                .iter()
                .map(|criteria| {
                    (
                        criteria.failure_type.clone(),
                        criteria.action.clone(),
                        criteria.threshold_percentage,
                        i64::from(criteria.min_number_of_executed_things),
                    )
                })
                .collect();
            let actual: Vec<(String, String, f64, i64)> = stored
                .iter()
                .map(|criterion| {
                    (
                        criterion.failure_type.clone(),
                        criterion.action.clone(),
                        criterion.threshold_percentage,
                        criterion.min_number_of_executed_things,
                    )
                })
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the criteria as carried, got {actual:?}"
            );
        }
        assert!(
            stored_abort_criteria(None).is_empty(),
            "case \"a deployment carrying no abortConfig\": expected no criteria stored"
        );
    }

    /// RULE: the in-progress timeout the jobs plane accepts is the documented interval — at
    /// least a minute, at most seven days — and nothing outside it.
    ///
    /// The rows are each published bound and one step past it, plus the middle of the
    /// interval and the values a caller computing a window lands on below it.
    #[test]
    fn the_accepted_timeout_is_the_documented_interval() {
        let cases: [(&str, i64, bool); 7] = [
            ("one minute below the minimum", 0, false),
            ("a negative window", -1, false),
            ("the published minimum", MIN_IN_PROGRESS_TIMEOUT_MINUTES, true),
            ("a window inside the interval", 45, true),
            (
                "the published maximum, seven days",
                MAX_IN_PROGRESS_TIMEOUT_MINUTES,
                true,
            ),
            (
                "one minute past the maximum",
                MAX_IN_PROGRESS_TIMEOUT_MINUTES + 1,
                false,
            ),
            ("the largest value the member can carry", i64::MAX, false),
        ];
        for (case, minutes, expected) in cases {
            let actual = is_supported_timeout_minutes(minutes);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected is_supported_timeout_minutes({minutes}) to be \
                 {expected}, got {actual}"
            );
        }
    }

    /// RULE: the refusal of an unusable timeout states the jobs plane's own sentence with the
    /// rejected value from the request, then the envelope naming the relayed call — and the
    /// request id in it belongs to that call, so two refusals of the same value do not share
    /// one.
    #[test]
    fn the_timeout_refusal_relays_the_jobs_planes_sentence() {
        for (case, minutes) in [
            (
                "one minute past the maximum",
                MAX_IN_PROGRESS_TIMEOUT_MINUTES + 1,
            ),
            ("a window of days", 20_160),
            ("no window at all", 0),
        ] {
            let message = unsupported_timeout_minutes(minutes).message;
            let head = format!(
                "Provide valid timeout value, inProgressTimeoutInMinutes cannot be {minutes}. \
                 (Service: {IOT_SDK_SERVICE_NAME}; Status Code: {IOT_REFUSAL_STATUS}; Error \
                 Code: {IOT_REFUSAL_CODE}; Request ID: "
            );
            assert!(
                message.starts_with(&head),
                "case {case:?}: expected the message to open {head:?}, got {message:?}"
            );
            assert!(
                message.ends_with("; Proxy: null)"),
                "case {case:?}: expected the relayed envelope to close the message, got \
                 {message:?}"
            );
            let other = unsupported_timeout_minutes(minutes).message;
            assert_ne!(
                message, other,
                "case {case:?}: expected each relayed call to carry its own request id"
            );
        }
    }
}
