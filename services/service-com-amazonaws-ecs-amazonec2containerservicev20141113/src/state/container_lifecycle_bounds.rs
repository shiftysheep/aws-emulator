// SPDX-License-Identifier: CC0-1.0

//! The BOUNDED numbers and lists a container definition's lifecycle members carry: the waits
//! Amazon ECS holds a container's start and stop for, and the restart policy it runs the
//! container under.
//!
//! # The rules this module implements
//!
//! Each member publishes its own range or cap, and the agent is driven by the value, so a
//! value outside one names a wait or a restart Amazon ECS would run for no container:
//!
//! * `ContainerDefinition$startTimeout` ("Time duration (in seconds) to wait before giving up
//!   on resolving dependencies for a container") and `ContainerDefinition$stopTimeout` ("Time
//!   duration (in seconds) to wait before the container is forcefully killed if it doesn't
//!   exit normally on its own") each close with the same sentence: "The valid values for
//!   Fargate are 2-120 seconds" ([`MIN_FARGATE_CONTAINER_TIMEOUT_SECONDS`],
//!   [`MAX_FARGATE_CONTAINER_TIMEOUT_SECONDS`]). The range is the one those docs publish for
//!   the capacity Amazon ECS owns, so it is weighed for a registration that REQUIRES Fargate;
//!   on capacity of the caller's own the wait is the container agent's
//!   (`ECS_CONTAINER_STOP_TIMEOUT`, which "is used" when the member names nothing), and the
//!   members' docs publish no range for it.
//! * `ContainerRestartPolicy$restartAttemptPeriod`: "You can set a minimum
//!   `restartAttemptPeriod` of 60 seconds and a maximum `restartAttemptPeriod` of 1800
//!   seconds" ([`MIN_RESTART_ATTEMPT_PERIOD_SECONDS`], [`MAX_RESTART_ATTEMPT_PERIOD_SECONDS`])
//!   — the period is how long the container has to run before a restart may be attempted, so
//!   a value outside it names no cadence the agent can restart on, whatever launch type the
//!   task runs on.
//! * `ContainerRestartPolicy$ignoredExitCodes`: "You can specify a maximum of 50 container
//!   exit codes" ([`MAX_IGNORED_EXIT_CODES`]) — the list the agent compares each exit against
//!   is bounded, whatever launch type the task runs on.
//!
//! Each refusal names the offending MEMBER and the container the request gave it on; a value
//! outside a published RANGE is refused with both of that range's bounds
//! ([`container_setting_range_message`]), and a list longer than a published CAP with that cap
//! ([`container_setting_cap_message`]). Weighed
//! before any revision is allocated, so
//! a registration Amazon ECS refuses advances the family's revision counter by nothing, and
//! read off either container shape this API declares — the plain `ContainerDefinition` and
//! the daemon one, whose members for these rules are the same.

use crate::ops::types::ContainerRestartPolicy;

/// The smallest `startTimeout`/`stopTimeout` a container of a Fargate task may declare: the
/// members' own "The valid values for Fargate are 2-120 seconds".
pub const MIN_FARGATE_CONTAINER_TIMEOUT_SECONDS: i32 = 2;

/// The largest one, from the same sentence — and the one `stopTimeout`'s own Fargate note
/// repeats ("the max stop timeout value is 120 seconds").
pub const MAX_FARGATE_CONTAINER_TIMEOUT_SECONDS: i32 = 120;

/// The smallest `restartAttemptPeriod` a container's restart policy may declare: the
/// member's own "You can set a minimum `restartAttemptPeriod` of 60 seconds".
pub const MIN_RESTART_ATTEMPT_PERIOD_SECONDS: i32 = 60;

/// The largest one: "a maximum `restartAttemptPeriod` of 1800 seconds".
pub const MAX_RESTART_ATTEMPT_PERIOD_SECONDS: i32 = 1_800;

/// How many exit codes one restart policy may ignore: `ignoredExitCodes`' own "You can
/// specify a maximum of 50 container exit codes".
pub const MAX_IGNORED_EXIT_CODES: usize = 50;

/// `ClientException$message` for a wait a FARGATE task would hold a container at that is
/// longer than the capacity Amazon ECS owns will wait.
///
/// RECORDED behaviour: Amazon ECS states the LAUNCH TYPE the range belongs to, the wait it
/// read ("stop"/"start", as the member names it) and the bound that wait is held to, and
/// carries neither the value the member held nor the container it was declared on.
pub fn fargate_timeout_above_maximum_message(wait: &str) -> String {
    format!(
        "Tasks using the Fargate launch type must have a container {wait} timeout of less \
         than {MAX_FARGATE_CONTAINER_TIMEOUT_SECONDS} seconds."
    )
}

/// `ClientException$message` for a wait a FARGATE task would hold a container at that is
/// SHORTER than the smallest the capacity Amazon ECS owns will hold it for.
///
/// RECORDED behaviour: this end of the range is stated per CONTAINER — Amazon ECS names the
/// wait it read ("stop"/"start", as the member names it), the container the request declared
/// it on and the smallest value that wait takes, and carries neither the value the member
/// held nor the launch type (which the other end of the range states instead,
/// [`fargate_timeout_above_maximum_message`]).
pub fn fargate_timeout_below_minimum_message(wait: &str, container_name: &str) -> String {
    format!(
        "Granular {wait} timeout on container '{container_name}' must be at least \
         {MIN_FARGATE_CONTAINER_TIMEOUT_SECONDS} seconds."
    )
}

/// The refusal ONE container earns when a wait a FARGATE task would hold it at falls outside
/// the range those members publish for that capacity, or `None` when both are in range.
///
/// The members are weighed in the order the shape declares them, `startTimeout` before
/// `stopTimeout`, so the refusal a definition earns never depends on anything but its values.
/// A member the definition left out carries the default its own doc states, which is inside
/// the range, so nothing is refused for it.
pub fn fargate_container_timeout_violation(
    container_name: &str,
    start_timeout: Option<i32>,
    stop_timeout: Option<i32>,
) -> Option<String> {
    // (the wait as the refusal names it, the seconds the member carries)
    for (wait, declared) in [("start", start_timeout), ("stop", stop_timeout)] {
        let Some(seconds) = declared else {
            continue;
        };
        if seconds < MIN_FARGATE_CONTAINER_TIMEOUT_SECONDS {
            return Some(fargate_timeout_below_minimum_message(wait, container_name));
        }
        if seconds > MAX_FARGATE_CONTAINER_TIMEOUT_SECONDS {
            return Some(fargate_timeout_above_maximum_message(wait));
        }
    }
    None
}

/// `ClientException$message` for a container setting that carries more entries than the CAP
/// its own member publishes.
///
/// RECORDED behaviour: Amazon ECS names the member, the container the request declared it on
/// and the cap the member publishes, counted in entries of the list, and carries neither how
/// many the request gave nor a closing full stop.
pub fn container_setting_cap_message(member: &str, container_name: &str, cap: usize) -> String {
    format!("'{member}' for container '{container_name}' exceeds the maximum limit of {cap} values")
}

/// `ClientException$message` for a container setting whose value falls outside the RANGE its
/// own member publishes.
///
/// RECORDED behaviour: Amazon ECS names the member, the container the request declared it on
/// and BOTH bounds of the range the member publishes, and carries neither the value the
/// member held nor which end of the range it crossed — so the one sentence states a value
/// below the range and a value above it.
pub fn container_setting_range_message(
    member: &str,
    container_name: &str,
    minimum: i32,
    maximum: i32,
) -> String {
    format!(
        "The '{member}' setting for container '{container_name}' must be between {minimum} \
         and {maximum}."
    )
}

/// The refusal ONE container earns when its `restartPolicy` carries a period outside the
/// range the member publishes or ignores more exit codes than it may, or `None` when the
/// policy is within both — and for a container that declares no policy at all.
///
/// The members are weighed in the order the shape declares them, `ignoredExitCodes` before
/// `restartAttemptPeriod`. Neither is read as turned OFF by `enabled`: a policy's values are
/// part of the stored revision whether or not it restarts anything, so a value no policy may
/// carry is refused wherever it is declared.
pub fn restart_policy_violation(
    container_name: &str,
    policy: Option<&ContainerRestartPolicy>,
) -> Option<String> {
    let policy = policy?;
    if policy
        .ignored_exit_codes
        .as_ref()
        .is_some_and(|codes| codes.len() > MAX_IGNORED_EXIT_CODES)
    {
        return Some(container_setting_cap_message(
            "ignoredExitCodes",
            container_name,
            MAX_IGNORED_EXIT_CODES,
        ));
    }
    if policy.restart_attempt_period.is_some_and(|seconds| {
        !(MIN_RESTART_ATTEMPT_PERIOD_SECONDS..=MAX_RESTART_ATTEMPT_PERIOD_SECONDS)
            .contains(&seconds)
    }) {
        return Some(container_setting_range_message(
            "restartAttemptPeriod",
            container_name,
            MIN_RESTART_ATTEMPT_PERIOD_SECONDS,
            MAX_RESTART_ATTEMPT_PERIOD_SECONDS,
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A restart policy carrying `period` and `codes`.
    fn policy(period: Option<i32>, codes: Option<Vec<i32>>) -> ContainerRestartPolicy {
        ContainerRestartPolicy {
            enabled: true,
            ignored_exit_codes: codes,
            restart_attempt_period: period,
        }
    }

    /// RULE: each published bound is accepted and the value one past it is refused, for both
    /// waits a Fargate container declares.
    #[test]
    fn a_fargate_wait_is_held_to_the_published_range() {
        // (the seconds declared, the end of the range it falls outside, if any)
        let rows: &[(i32, Option<&str>)] = &[
            (MIN_FARGATE_CONTAINER_TIMEOUT_SECONDS - 1, Some("below")),
            (MIN_FARGATE_CONTAINER_TIMEOUT_SECONDS, None),
            (30, None),
            (MAX_FARGATE_CONTAINER_TIMEOUT_SECONDS, None),
            (MAX_FARGATE_CONTAINER_TIMEOUT_SECONDS + 1, Some("above")),
            (0, Some("below")),
        ];
        for (seconds, outside) in rows {
            // (the member, the wait as the refusal names it)
            for (member, wait) in [("startTimeout", "start"), ("stopTimeout", "stop")] {
                let (start, stop) = if member == "startTimeout" {
                    (Some(*seconds), None)
                } else {
                    (None, Some(*seconds))
                };
                let answer = fargate_container_timeout_violation("app", start, stop);
                let expected = outside.map(|end| {
                    if end == "below" {
                        fargate_timeout_below_minimum_message(wait, "app")
                    } else {
                        fargate_timeout_above_maximum_message(wait)
                    }
                });
                assert_eq!(
                    answer.as_deref(),
                    expected.as_deref(),
                    "case {member:?} at {seconds}: expected {expected:?}, got {answer:?}"
                );
            }
        }
        let none = fargate_container_timeout_violation("app", None, None);
        assert!(
            none.is_none(),
            "case \"neither wait declared\": expected no refusal, got {none:?}"
        );
    }

    /// RULE: the restart policy's period keeps to the range its member publishes and its
    /// ignored exit codes to the cap, whatever `enabled` says.
    #[test]
    fn a_restart_policy_is_held_to_its_published_bounds() {
        // (case, the period, whether it is refused)
        let periods: &[(&str, i32, bool)] = &[
            ("one below the minimum", MIN_RESTART_ATTEMPT_PERIOD_SECONDS - 1, true),
            ("the minimum", MIN_RESTART_ATTEMPT_PERIOD_SECONDS, false),
            ("the documented default", 300, false),
            ("the maximum", MAX_RESTART_ATTEMPT_PERIOD_SECONDS, false),
            ("one above the maximum", MAX_RESTART_ATTEMPT_PERIOD_SECONDS + 1, true),
        ];
        for (case, period, refused) in periods {
            let answer = restart_policy_violation("app", Some(&policy(Some(*period), None)));
            assert_eq!(
                answer.is_some(),
                *refused,
                "case {case:?}: expected refused == {refused}, got {answer:?}"
            );
            if *refused {
                assert_eq!(
                    answer.as_deref(),
                    Some(
                        container_setting_range_message(
                            "restartAttemptPeriod",
                            "app",
                            MIN_RESTART_ATTEMPT_PERIOD_SECONDS,
                            MAX_RESTART_ATTEMPT_PERIOD_SECONDS,
                        )
                        .as_str()
                    ),
                    "case {case:?}: expected the member's own sentence, got {answer:?}"
                );
                assert_eq!(
                    answer.as_deref(),
                    Some(
                        "The 'restartAttemptPeriod' setting for container 'app' must be \
                         between 60 and 1800."
                    ),
                    "case {case:?}: expected Amazon ECS's whole sentence, got {answer:?}"
                );
            }
        }
        // (case, how many exit codes the policy ignores, whether it is refused)
        let counts: &[(&str, usize, bool)] = &[
            ("none", 0, false),
            ("one", 1, false),
            ("the cap", MAX_IGNORED_EXIT_CODES, false),
            ("one past the cap", MAX_IGNORED_EXIT_CODES + 1, true),
        ];
        for (case, count, refused) in counts {
            let codes: Vec<i32> = (0..*count as i32).collect();
            let answer = restart_policy_violation("app", Some(&policy(None, Some(codes))));
            assert_eq!(
                answer.is_some(),
                *refused,
                "case {case:?}: expected refused == {refused}, got {answer:?}"
            );
            if *refused {
                assert_eq!(
                    answer.as_deref(),
                    Some(
                        container_setting_cap_message(
                            "ignoredExitCodes",
                            "app",
                            MAX_IGNORED_EXIT_CODES
                        )
                        .as_str()
                    ),
                    "case {case:?}: expected the member's own sentence, got {answer:?}"
                );
                assert_eq!(
                    answer.as_deref(),
                    Some(
                        "'ignoredExitCodes' for container 'app' exceeds the maximum limit of \
                         50 values"
                    ),
                    "case {case:?}: expected Amazon ECS's whole sentence, got {answer:?}"
                );
            }
        }
        let disabled = ContainerRestartPolicy {
            enabled: false,
            ..policy(Some(MIN_RESTART_ATTEMPT_PERIOD_SECONDS - 1), None)
        };
        let answer = restart_policy_violation("app", Some(&disabled));
        assert!(
            answer.is_some(),
            "case \"a disabled policy\": its values are still the revision's, got {answer:?}"
        );
        let absent = restart_policy_violation("app", None);
        assert!(
            absent.is_none(),
            "case \"no policy at all\": expected no refusal, got {absent:?}"
        );
    }
}
