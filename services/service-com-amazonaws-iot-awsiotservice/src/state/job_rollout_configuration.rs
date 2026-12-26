// SPDX-License-Identifier: CC0-1.0

//! A job's CONFIGURATION — its `jobExecutionsRolloutConfig` and its `presignedUrlConfig` —
//! between the shapes this model declares and the record the shared job store holds.
//!
//! A configuration structure a create or an update ACCEPTS is part of the job: the writer
//! stated it, so the record keeps it and every reader of the job reports it back unchanged.
//! Nothing here stages a rollout — every target is given its execution at once, which is
//! the end state of a completed one — but what the rollout was configured to be is the
//! caller's own value and is answered as stated, not dropped.
//!
//! This module is the one place the two forms meet, so a job created with a configuration,
//! one updated with it and one read back cannot disagree about what the job carries. The
//! OTA plane's own structures (`AwsJobExecutionsRolloutConfig`,
//! `AwsJobPresignedUrlConfig`) describe the same thing for the job an OTA update deploys
//! (`smithy_query(query="shape",shape="AwsJobExecutionsRolloutConfig")`), so they are read
//! into the same record here and the job behind an update reports what the update
//! configured.
//!
//! Each structure's members are every one of them optional, so each HAS an empty form and
//! a reader reports the structure whether or not anything configured it
//! ([`super::reported_configuration`]).

use ::service_common::iot_jobs::{ExponentialJobRolloutRate, JobPresignedUrlSettings, JobRolloutRate};

use crate::ops::types::{
    AwsJobExecutionsRolloutConfig, AwsJobPresignedUrlConfig, ExponentialRolloutRate,
    JobExecutionsRolloutConfig, PresignedUrlConfig, RateIncreaseCriteria,
};

/// The rollout rate to store for a request that carried `config`: the values exactly as
/// supplied, and no rate at all for a request that named no `jobExecutionsRolloutConfig`.
///
/// `maximumPerMinute` is held to `range min 1` and the exponential rate's own members to
/// their ranges by the framework's constraint walk before this runs, so each value is taken
/// as supplied.
pub fn stored_rollout_rate(config: Option<&JobExecutionsRolloutConfig>) -> Option<JobRolloutRate> {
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

/// The rollout rate to store for the job an OTA UPDATE deploys, read from that plane's own
/// structure — the same configuration of the same job, so it is kept in the same record.
pub fn stored_aws_job_rollout_rate(
    config: Option<&AwsJobExecutionsRolloutConfig>,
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

/// The `jobExecutionsRolloutConfig` a reader reports for a job holding `stored`.
pub fn reported_rollout_config(
    stored: Option<&JobRolloutRate>,
) -> Option<JobExecutionsRolloutConfig> {
    stored.map(|rate| JobExecutionsRolloutConfig {
        maximum_per_minute: rate.maximum_per_minute,
        exponential_rate: rate
            .exponential
            .as_ref()
            .map(|exponential| ExponentialRolloutRate {
                base_rate_per_minute: exponential.base_rate_per_minute,
                increment_factor: exponential.increment_factor,
                rate_increase_criteria: RateIncreaseCriteria {
                    number_of_notified_things: exponential.number_of_notified_things,
                    number_of_succeeded_things: exponential.number_of_succeeded_things,
                },
            }),
    })
}

/// The pre-signed URL configuration to store for a request that carried `config`.
pub fn stored_presigned_url(config: Option<&PresignedUrlConfig>) -> Option<JobPresignedUrlSettings> {
    config.map(|config| JobPresignedUrlSettings {
        role_arn: config.role_arn.clone(),
        expires_in_sec: config.expires_in_sec,
    })
}

/// The pre-signed URL configuration to store for the job an OTA UPDATE deploys.
///
/// That plane's structure states the span alone — `AwsJobPresignedUrlConfig` declares
/// `expiresInSec` and no role — so the job behind an update carries the span its creator
/// stated and no role of its own.
pub fn stored_aws_job_presigned_url(
    config: Option<&AwsJobPresignedUrlConfig>,
) -> Option<JobPresignedUrlSettings> {
    config.map(|config| JobPresignedUrlSettings {
        role_arn: None,
        expires_in_sec: config.expires_in_sec,
    })
}

/// The `presignedUrlConfig` a reader reports for a job holding `stored`.
pub fn reported_presigned_url_config(
    stored: Option<&JobPresignedUrlSettings>,
) -> Option<PresignedUrlConfig> {
    stored.map(|settings| PresignedUrlConfig {
        role_arn: settings.role_arn.clone(),
        expires_in_sec: settings.expires_in_sec,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{AwsJobExponentialRolloutRate, AwsJobRateIncreaseCriteria};

    /// RULE: the configuration a request carries is the configuration a reader reports,
    /// member for member; a request that carries none leaves the job with none.
    #[test]
    fn the_configuration_a_request_carries_round_trips_through_the_stored_record() {
        // The rows span what the round trip generalises over: a rate stated as a ceiling
        // alone, one stated as a growing rate alone, one stating both, and a structure
        // stating neither member — plus, for the exponential rate, each of the two
        // alternative `RateIncreaseCriteria` members
        // (`smithy_query(query="shape",shape="RateIncreaseCriteria")`).
        let cases: Vec<(&str, JobExecutionsRolloutConfig)> = vec![
            (
                "a ceiling alone",
                JobExecutionsRolloutConfig {
                    maximum_per_minute: Some(7),
                    exponential_rate: None,
                },
            ),
            (
                "the smallest ceiling the range admits",
                JobExecutionsRolloutConfig {
                    maximum_per_minute: Some(1),
                    exponential_rate: None,
                },
            ),
            (
                "a growing rate alone",
                JobExecutionsRolloutConfig {
                    maximum_per_minute: None,
                    exponential_rate: Some(ExponentialRolloutRate {
                        base_rate_per_minute: 20,
                        increment_factor: 2.0,
                        rate_increase_criteria: RateIncreaseCriteria {
                            number_of_notified_things: Some(5),
                            number_of_succeeded_things: None,
                        },
                    }),
                },
            ),
            (
                "both, grown on succeeded things",
                JobExecutionsRolloutConfig {
                    maximum_per_minute: Some(250),
                    exponential_rate: Some(ExponentialRolloutRate {
                        base_rate_per_minute: 1,
                        increment_factor: 1.1,
                        rate_increase_criteria: RateIncreaseCriteria {
                            number_of_notified_things: None,
                            number_of_succeeded_things: Some(3),
                        },
                    }),
                },
            ),
            ("neither member", JobExecutionsRolloutConfig::default()),
        ];
        for (case, carried) in cases {
            let stored = stored_rollout_rate(Some(&carried));
            let read = reported_rollout_config(stored.as_ref())
                .unwrap_or_else(|| panic!("case {case:?}: a job holding a rate reports it"));
            assert_eq!(
                read.maximum_per_minute, carried.maximum_per_minute,
                "case {case:?}: expected maximumPerMinute {:?}, got {read:?}",
                carried.maximum_per_minute
            );
            let read_exponential = read.exponential_rate.as_ref().map(|rate| {
                (
                    rate.base_rate_per_minute,
                    rate.increment_factor,
                    rate.rate_increase_criteria.number_of_notified_things,
                    rate.rate_increase_criteria.number_of_succeeded_things,
                )
            });
            let carried_exponential = carried.exponential_rate.as_ref().map(|rate| {
                (
                    rate.base_rate_per_minute,
                    rate.increment_factor,
                    rate.rate_increase_criteria.number_of_notified_things,
                    rate.rate_increase_criteria.number_of_succeeded_things,
                )
            });
            assert_eq!(
                read_exponential, carried_exponential,
                "case {case:?}: expected the growing rate as carried, got {read_exponential:?}"
            );
        }

        assert!(
            stored_rollout_rate(None).is_none() && stored_presigned_url(None).is_none(),
            "case \"a request carrying neither structure\": expected a job holding neither"
        );
        assert!(
            reported_rollout_config(None).is_none()
                && reported_presigned_url_config(None).is_none(),
            "case \"a job holding neither\": expected no structure reported from the record"
        );
    }

    /// RULE: the OTA plane's own structures describe the same job configuration, so the
    /// job an update deploys reports what the update configured.
    #[test]
    fn an_ota_updates_configuration_reaches_the_job_it_deploys() {
        let cases: Vec<(&str, AwsJobExecutionsRolloutConfig, Option<i64>)> = vec![
            (
                "a ceiling and a URL span",
                AwsJobExecutionsRolloutConfig {
                    maximum_per_minute: Some(7),
                    exponential_rate: None,
                },
                Some(900),
            ),
            (
                "a growing rate and no span",
                AwsJobExecutionsRolloutConfig {
                    maximum_per_minute: None,
                    exponential_rate: Some(AwsJobExponentialRolloutRate {
                        base_rate_per_minute: 2,
                        increment_factor: 3.0,
                        rate_increase_criteria: AwsJobRateIncreaseCriteria {
                            number_of_notified_things: Some(4),
                            number_of_succeeded_things: Some(6),
                        },
                    }),
                },
                None,
            ),
        ];
        for (case, carried, expires_in_sec) in cases {
            let stored = stored_aws_job_rollout_rate(Some(&carried));
            let read = reported_rollout_config(stored.as_ref())
                .unwrap_or_else(|| panic!("case {case:?}: a job holding a rate reports it"));
            assert_eq!(
                read.maximum_per_minute, carried.maximum_per_minute,
                "case {case:?}: expected maximumPerMinute {:?}, got {read:?}",
                carried.maximum_per_minute
            );
            assert_eq!(
                read.exponential_rate
                    .as_ref()
                    .map(|rate| rate.base_rate_per_minute),
                carried
                    .exponential_rate
                    .as_ref()
                    .map(|rate| rate.base_rate_per_minute),
                "case {case:?}: expected the growing rate as carried, got {read:?}"
            );

            let url = stored_aws_job_presigned_url(Some(&AwsJobPresignedUrlConfig {
                expires_in_sec,
            }));
            let reported = reported_presigned_url_config(url.as_ref())
                .unwrap_or_else(|| panic!("case {case:?}: a job holding a span reports it"));
            assert_eq!(
                (reported.expires_in_sec, reported.role_arn),
                (expires_in_sec, None),
                "case {case:?}: expected the span the update stated and no role of its own"
            );
        }
    }
}
