// SPDX-License-Identifier: CC0-1.0

//! Which combinations of a container-log policy's own members Clean Rooms ML admits.
//!
//! ## The rule this module implements
//!
//! A `LogsConfigurationPolicy` entry carries a log TYPE beside two things that are read
//! against a log: a filter pattern, which selects lines out of the whole log, and a redaction
//! configuration, which hides entities inside a line. The model declares the three members
//! independently, but the service admits each of them with ONE log type only, and refuses a
//! policy that pairs it with the other — with the modelled `ValidationException` (HTTP 400),
//! before anything is persisted:
//!
//! * a filter pattern selects lines, which there is something to select from only in the
//!   whole log, so it goes with the log type that asks for the whole log and not with the one
//!   that asks for a summary of the errors;
//! * a redaction configuration hides entities inside the lines it is given, which the service
//!   does for the error summary alone, so it goes with that log type and not with the whole
//!   log.
//!
//! The rule is a property of the ENTRY, not of the policy that carries it: every
//! `LogsConfigurationPolicy` of a request is judged by it, whichever policy list it sits in —
//! a trained model's container logs or a trained model inference job's — and at whatever
//! position in that list.
//!
//! Both sentences are wholly fixed text: what the caller has to change is the combination,
//! which the sentence names as a class, so no value of the request appears in either.

use crate::ops::types::{LogsConfigurationPolicy, PrivacyConfiguration, ValidationException};

/// The log type a policy applies to the WHOLE log under, as `LogType` spells it
/// (`smithy_query(query="shape", shape="LogType")`: `ALL`, `ERROR_SUMMARY`). It is also the
/// value `LogsConfigurationPolicy$logType` DEFAULTS to, so an entry that names no log type
/// is judged as this one.
pub const LOG_TYPE_ALL: &str = "ALL";

/// The log type a policy applies to a summary of the errors under.
pub const LOG_TYPE_ERROR_SUMMARY: &str = "ERROR_SUMMARY";

/// The sentence a filter pattern paired with the error-summary log type is refused with.
pub const FILTER_PATTERN_WITH_ERROR_SUMMARY: &str =
    "You provided a filter pattern for an ERROR_SUMMARY log type. Provide a filter pattern \
     with a log type:ALL or provide a log type:ERROR_SUMMARY without a filter pattern and try \
     again.";

/// The sentence a redaction configuration paired with the whole-log type is refused with.
pub const LOG_REDACTION_WITH_ALL: &str =
    "You provided a log redaction configuration with a log type: ALL. Provide a log redaction \
     configuration with log type: ERROR_SUMMARY and try again.";

/// What `privacy` states that this service does not admit, as the modelled
/// `ValidationException` it is refused with, or `None` when every container-log policy it
/// carries is a combination the service admits.
///
/// Every container-log list of the configuration is judged, in the order the request wrote
/// them, so a request carrying several entries is refused for the first combination it names
/// — one call reports one refusal, as it does for a modelled constraint.
#[must_use]
pub fn unadmitted_combination(privacy: Option<&PrivacyConfiguration>) -> Option<ValidationException>
{
    let policies = &privacy?.policies;
    let trained_models = policies
        .trained_models
        .as_ref()
        .and_then(|policy| policy.container_logs.as_deref());
    let inference_jobs = policies
        .trained_model_inference_jobs
        .as_ref()
        .and_then(|policy| policy.container_logs.as_deref());
    trained_models
        .into_iter()
        .chain(inference_jobs)
        .flatten()
        .find_map(unadmitted_log_policy)
        .map(|message| ValidationException {
            message: message.to_string(),
        })
}

/// What ONE container-log policy pairs that this service does not admit, or `None` for a
/// combination it admits.
///
/// A log type the model's enum does not declare is not judged here: which values a member
/// admits is the enum the member targets, and the request boundary refuses a value outside it
/// before a handler sees the entry.
#[must_use]
fn unadmitted_log_policy(policy: &LogsConfigurationPolicy) -> Option<&'static str> {
    // An entry that names no log type carries the one the model defaults it to.
    let log_type = if policy.log_type.is_empty() {
        LOG_TYPE_ALL
    } else {
        policy.log_type.as_str()
    };
    // A filter pattern the request sent as the empty string selects every line, which is
    // what no filter pattern at all does, so it is not a filter pattern this rule is about.
    let filters = policy
        .filter_pattern
        .as_deref()
        .is_some_and(|pattern| !pattern.is_empty());
    if log_type == LOG_TYPE_ERROR_SUMMARY && filters {
        return Some(FILTER_PATTERN_WITH_ERROR_SUMMARY);
    }
    if log_type == LOG_TYPE_ALL && policy.log_redaction_configuration.is_some() {
        return Some(LOG_REDACTION_WITH_ALL);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        LogRedactionConfiguration, PrivacyConfigurationPolicies, TrainedModelInferenceJobsConfigurationPolicy,
        TrainedModelsConfigurationPolicy,
    };

    /// One container-log policy, as a request writes one.
    fn policy(
        log_type: &str,
        filter_pattern: Option<&str>,
        redacts: bool,
    ) -> LogsConfigurationPolicy {
        LogsConfigurationPolicy {
            allowed_account_ids: vec![::engine::emulator_account_id().to_string()],
            filter_pattern: filter_pattern.map(str::to_string),
            log_type: log_type.to_string(),
            log_redaction_configuration: redacts.then(|| LogRedactionConfiguration {
                entities_to_redact: vec!["NUMBERS".to_string()],
                custom_entity_config: None,
            }),
        }
    }

    /// A privacy configuration carrying `entries` as the trained models' container logs.
    fn under_trained_models(entries: Vec<LogsConfigurationPolicy>) -> PrivacyConfiguration {
        PrivacyConfiguration {
            policies: PrivacyConfigurationPolicies {
                trained_models: Some(TrainedModelsConfigurationPolicy {
                    container_logs: Some(entries),
                    container_metrics: None,
                    max_artifact_size: None,
                }),
                trained_model_exports: None,
                trained_model_inference_jobs: None,
            },
        }
    }

    /// The same list carried as the inference jobs' container logs instead.
    fn under_inference_jobs(entries: Vec<LogsConfigurationPolicy>) -> PrivacyConfiguration {
        PrivacyConfiguration {
            policies: PrivacyConfigurationPolicies {
                trained_models: None,
                trained_model_exports: None,
                trained_model_inference_jobs: Some(TrainedModelInferenceJobsConfigurationPolicy {
                    container_logs: Some(entries),
                    max_output_size: None,
                }),
            },
        }
    }

    /// Which combinations of one entry's own members are admitted, and what each refused one
    /// is refused with. The rows span the two log types the model declares, a filter pattern
    /// present and absent, a redaction configuration present and absent, and an entry that
    /// names no log type at all (which carries the model's default).
    #[test]
    fn each_log_type_admits_one_of_the_two_readings() {
        // (case, the entry, the sentence it is refused with)
        for (case, entry, refusal) in [
            (
                "the whole log, with a filter pattern",
                policy(LOG_TYPE_ALL, Some("Traceback"), false),
                None,
            ),
            (
                "the whole log, with nothing else",
                policy(LOG_TYPE_ALL, None, false),
                None,
            ),
            (
                "the whole log, with a redaction configuration",
                policy(LOG_TYPE_ALL, None, true),
                Some(LOG_REDACTION_WITH_ALL),
            ),
            (
                "no log type at all, with a redaction configuration",
                policy("", None, true),
                Some(LOG_REDACTION_WITH_ALL),
            ),
            (
                "no log type at all, with a filter pattern",
                policy("", Some("Traceback"), false),
                None,
            ),
            (
                "the error summary, with a filter pattern",
                policy(LOG_TYPE_ERROR_SUMMARY, Some("Traceback"), false),
                Some(FILTER_PATTERN_WITH_ERROR_SUMMARY),
            ),
            (
                "the error summary, with an empty filter pattern",
                policy(LOG_TYPE_ERROR_SUMMARY, Some(""), false),
                None,
            ),
            (
                "the error summary, with a redaction configuration",
                policy(LOG_TYPE_ERROR_SUMMARY, None, true),
                None,
            ),
            (
                "the error summary, with both",
                policy(LOG_TYPE_ERROR_SUMMARY, Some("Traceback"), true),
                Some(FILTER_PATTERN_WITH_ERROR_SUMMARY),
            ),
        ] {
            // The same entry is judged alike wherever a request carries it.
            for (carrier, privacy) in [
                ("the trained models' logs", under_trained_models(vec![entry.clone()])),
                (
                    "the inference jobs' logs",
                    under_inference_jobs(vec![entry.clone()]),
                ),
            ] {
                let stated = unadmitted_combination(Some(&privacy)).map(|refused| refused.message);
                let expected = refusal.map(str::to_string);
                assert_eq!(
                    stated, expected,
                    "case {case:?} under {carrier:?}: expected {expected:?}, got {stated:?}"
                );
            }
        }
    }

    /// Both log types this rule keys on are values the model's own enum declares, so a
    /// model revision that renames one fails here rather than quietly admitting every
    /// combination.
    #[test]
    fn the_log_types_are_the_models_own() {
        for value in [LOG_TYPE_ALL, LOG_TYPE_ERROR_SUMMARY] {
            assert!(
                crate::ops::types::LOG_TYPE_VALUES.contains(&value),
                "case {value:?}: expected a value of the model's own LogType, which declares \
                 {:?}",
                crate::ops::types::LOG_TYPE_VALUES
            );
        }
    }

    /// A configuration carrying several entries is refused for the first unadmitted
    /// combination it names, and a configuration carrying none — or no privacy configuration
    /// at all — is admitted.
    #[test]
    fn every_entry_of_a_list_is_judged() {
        let admitted = policy(LOG_TYPE_ALL, Some("Traceback"), false);
        let refused = policy(LOG_TYPE_ERROR_SUMMARY, Some("Traceback"), false);
        // (case, the configuration, the sentence it is refused with)
        for (case, privacy, expected) in [
            ("no privacy configuration at all", None, None),
            (
                "an empty container-log list",
                Some(under_trained_models(Vec::new())),
                None,
            ),
            (
                "two admitted entries",
                Some(under_trained_models(vec![
                    admitted.clone(),
                    policy(LOG_TYPE_ERROR_SUMMARY, None, true),
                ])),
                None,
            ),
            (
                "an unadmitted entry after an admitted one",
                Some(under_trained_models(vec![
                    admitted.clone(),
                    refused.clone(),
                ])),
                Some(FILTER_PATTERN_WITH_ERROR_SUMMARY),
            ),
            (
                "an unadmitted entry in the inference jobs' list",
                Some(under_inference_jobs(vec![admitted, refused])),
                Some(FILTER_PATTERN_WITH_ERROR_SUMMARY),
            ),
        ] {
            let stated =
                unadmitted_combination(privacy.as_ref()).map(|refused| refused.message);
            let expected = expected.map(str::to_string);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
