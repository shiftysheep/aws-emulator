// SPDX-License-Identifier: CC0-1.0

//! The `detail.additional-information` of a build state change: the build ITSELF, as the
//! event describes it.
//!
//! # The rule this module implements
//!
//! A build state change does not only name which build moved and where to: beside the members
//! that identify the transition, its `detail` carries an `additional-information` object
//! DESCRIBING the build — whether it has finished (`build-complete`), who started it
//! (`initiator`), when it started (`build-start-time`), how long it may take
//! (`timeout-in-minutes`), the environment it runs in, the source it builds, the artifact it
//! produced, where its log went and the phases it walked. That object is what a notification
//! subscriber reads to report a build without calling CodeBuild back, so an event whose
//! `detail` stops at the transition describes no build at all.
//!
//! Every member here is READ OFF THE STORED BUILD, the same record `BatchGetBuilds` reports,
//! and a member the record does not hold is left out rather than invented: the event describes
//! the build of that instant and never a second, made-up copy of it.
//!
//! # How the members are spelled
//!
//! The event is published in the hyphenated, lower-case spelling this `detail` uses
//! (`build-complete`, `privileged-mode`, `duration-in-seconds`) rather than in the API's
//! camel case, and an instant is written on the civil calendar in the medium form the event
//! carries ([`EVENT_INSTANT`]) rather than as the epoch seconds the API answers — so the two
//! renderings of one build agree on their values and differ only in form.

use ::serde_json::{Map, Value};

use crate::ops::types::{
    Build, BuildArtifacts, BuildPhase, LogsLocation, PhaseContext, ProjectEnvironment,
    ProjectSource,
};

/// How an instant is written in this event: the abbreviated month, the day of the month, the
/// year and the time of day in the 12-hour clock with its meridiem, all on UTC — the medium
/// civil form the build's own notification carries, rather than the epoch value the API
/// reports the same instant as.
///
/// The day and the hour are written UNPADDED (`%-d`, `%-I`), which is what that form spells.
const EVENT_INSTANT: &str = "%b %-d, %Y %-I:%M:%S %p";

/// The `additional-information` of the state change of `build`: the build as the event
/// describes it.
///
/// Members the record does not hold are left out, so the object reports what the build really
/// carries. `build-complete` is always stated, because every build either has finished or has
/// not.
pub(super) fn additional_information(build: &Build) -> Value {
    let mut information = Map::new();
    information.insert(
        "build-complete".to_string(),
        Value::Bool(build.build_complete),
    );
    if let Some(initiator) = build.initiator.as_ref() {
        information.insert("initiator".to_string(), Value::String(initiator.clone()));
    }
    if let Some(started) = build.start_time.as_ref().and_then(civil_instant) {
        information.insert("build-start-time".to_string(), Value::String(started));
    }
    if let Some(timeout) = build.timeout_in_minutes {
        information.insert("timeout-in-minutes".to_string(), Value::from(timeout));
    }
    if let Some(timeout) = build.queued_timeout_in_minutes {
        information.insert("queued-timeout-in-minutes".to_string(), Value::from(timeout));
    }
    if let Some(number) = build.build_number {
        information.insert("build-number".to_string(), Value::from(number));
    }
    if let Some(artifacts) = build.artifacts.as_ref() {
        information.insert("artifact".to_string(), artifact(artifacts));
    }
    if let Some(environment) = build.environment.as_ref() {
        information.insert("environment".to_string(), self::environment(environment));
    }
    if let Some(source) = build.source.as_ref() {
        information.insert("source".to_string(), self::source(source));
    }
    if let Some(logs) = build.logs.as_ref() {
        information.insert("logs".to_string(), self::logs(logs));
    }
    if let Some(walked) = build.phases.as_ref() {
        information.insert("phases".to_string(), phases(walked));
    }
    Value::Object(information)
}

/// The `artifact` the build produced: where its output went and the checksums of what was
/// put there, each only where the record holds one — a build whose destination produced no
/// object reports its destination without them.
fn artifact(artifacts: &BuildArtifacts) -> Value {
    let mut rendered = Map::new();
    for (member, value) in [
        ("location", artifacts.location.as_ref()),
        ("md5sum", artifacts.md5sum.as_ref()),
        ("sha256sum", artifacts.sha256sum.as_ref()),
    ] {
        if let Some(value) = value {
            rendered.insert(member.to_string(), Value::String(value.clone()));
        }
    }
    Value::Object(rendered)
}

/// The `environment` the build runs in: the image, the compute it runs on, the environment's
/// type, whether the container is privileged and the variables the build was given.
///
/// Three members are stated for every environment rather than only where the record holds
/// them, because each of them is an answer the environment always has: the variable list is
/// empty for an environment that declares none (the member reports WHICH variables the build
/// has), and `privileged-mode` is false for one that did not ask for a privileged container —
/// a container either is privileged or is not.
fn environment(environment: &ProjectEnvironment) -> Value {
    let variables: Vec<Value> = environment
        .environment_variables
        .iter()
        .flatten()
        .map(|variable| {
            let mut rendered = Map::new();
            rendered.insert("name".to_string(), Value::String(variable.name.clone()));
            rendered.insert("value".to_string(), Value::String(variable.value.clone()));
            if let Some(kind) = variable.r#type.as_ref() {
                rendered.insert("type".to_string(), Value::String(kind.clone()));
            }
            Value::Object(rendered)
        })
        .collect();
    let mut rendered = Map::new();
    rendered.insert("image".to_string(), Value::String(environment.image.clone()));
    rendered.insert(
        "privileged-mode".to_string(),
        Value::Bool(environment.privileged_mode.unwrap_or(false)),
    );
    rendered.insert(
        "compute-type".to_string(),
        Value::String(environment.compute_type.clone()),
    );
    rendered.insert("type".to_string(), Value::String(environment.r#type.clone()));
    rendered.insert("environment-variables".to_string(), Value::Array(variables));
    Value::Object(rendered)
}

/// The `source` the build builds: its type, and the location it is taken from where the
/// record holds one — a source that is taken from nowhere (`NO_SOURCE`) states none.
fn source(source: &ProjectSource) -> Value {
    let mut rendered = Map::new();
    if let Some(location) = source.location.as_ref() {
        rendered.insert("location".to_string(), Value::String(location.clone()));
    }
    rendered.insert("type".to_string(), Value::String(source.r#type.clone()));
    Value::Object(rendered)
}

/// Where the build's log went: the group and stream it was delivered to and the link that
/// opens them, each only where the record holds one — a build whose log delivery is disabled
/// reports no group or stream.
fn logs(logs: &LogsLocation) -> Value {
    let mut rendered = Map::new();
    for (member, value) in [
        ("group-name", logs.group_name.as_ref()),
        ("stream-name", logs.stream_name.as_ref()),
        ("deep-link", logs.deep_link.as_ref()),
    ] {
        if let Some(value) = value {
            rendered.insert(member.to_string(), Value::String(value.clone()));
        }
    }
    Value::Object(rendered)
}

/// The `phases` the build walked, in the order the record holds them: each one's type, the
/// status it ended in, when it started and ended, how long it took and the contexts it
/// carries.
///
/// A phase the build is still IN has neither ended nor lasted anything yet, so those members
/// are left out of it rather than stated as zero.
fn phases(phases: &[BuildPhase]) -> Value {
    Value::Array(phases.iter().map(phase).collect())
}

/// One walked phase, as the event describes it ([`phases`]).
fn phase(phase: &BuildPhase) -> Value {
    let mut rendered = Map::new();
    if let Some(contexts) = phase.contexts.as_ref() {
        rendered.insert("phase-context".to_string(), phase_context(contexts));
    }
    if let Some(started) = phase.start_time.as_ref().and_then(civil_instant) {
        rendered.insert("start-time".to_string(), Value::String(started));
    }
    if let Some(ended) = phase.end_time.as_ref().and_then(civil_instant) {
        rendered.insert("end-time".to_string(), Value::String(ended));
    }
    if let Some(duration) = phase.duration_in_seconds {
        rendered.insert("duration-in-seconds".to_string(), Value::from(duration));
    }
    if let Some(kind) = phase.phase_type.as_ref() {
        rendered.insert("phase-type".to_string(), Value::String(kind.clone()));
    }
    if let Some(status) = phase.phase_status.as_ref() {
        rendered.insert("phase-status".to_string(), Value::String(status.clone()));
    }
    Value::Object(rendered)
}

/// The contexts a phase carries, as the LIST this member is: one entry per context that says
/// anything ([`context_entries`]).
///
/// A phase whose record holds no context list at all carries no member, which is the module's
/// rule for a member the record does not hold; a phase that holds an EMPTY list carries the
/// empty list, because it has one.
fn phase_context(contexts: &[PhaseContext]) -> Value {
    Value::Array(
        context_entries(contexts)
            .into_iter()
            .map(Value::String)
            .collect(),
    )
}

/// What each of `contexts` says: its `statusCode` and its `message` (`PhaseContext`), in the
/// order the phase records them.
///
/// A context that states neither says nothing, so it contributes no entry rather than an
/// empty one. This is the ONE reading of a phase's contexts: the `current-phase-context`
/// member joins these entries into its bracketed list and `additional-information.phases`
/// carries them as the list they are.
pub(super) fn context_entries(contexts: &[PhaseContext]) -> Vec<String> {
    contexts
        .iter()
        .filter_map(|context| {
            let status_code = context.status_code.clone().unwrap_or_default();
            let message = context.message.clone().unwrap_or_default();
            match (status_code.is_empty(), message.is_empty()) {
                (true, true) => None,
                (true, false) => Some(message),
                (false, true) => Some(status_code),
                (false, false) => Some(format!("{status_code}: {message}")),
            }
        })
        .collect()
}

/// `at` on the civil calendar, in the form this event writes an instant in
/// ([`EVENT_INSTANT`]).
///
/// An instant outside the civil calendar is not reachable from a build's clock, which is
/// derived from the store's own; such a stamp contributes no member rather than a wrong one.
fn civil_instant(at: &::aws_smithy_types::DateTime) -> Option<String> {
    let millis = at.to_millis().ok()?;
    ::chrono::DateTime::from_timestamp_millis(millis)
        .map(|at| at.format(EVENT_INSTANT).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::EnvironmentVariable;

    /// The instant every row below reads: 2017-09-01T16:12:29Z, in epoch milliseconds.
    const AT_MILLIS: i64 = 1_504_282_349_000;

    /// RULE: an instant is written on the civil calendar, with an unpadded day and hour and
    /// the meridiem of the 12-hour clock.
    ///
    /// The rows differ along what the rendering generalises over: the half of the day, a
    /// padded and an unpadded hour and day, and midnight and noon, which are the two the
    /// 12-hour clock spells as 12.
    #[test]
    fn an_instant_is_written_on_the_civil_calendar() {
        // (case, the instant in epoch milliseconds, the rendering)
        let rows: [(&str, i64, &str); 5] = [
            ("the afternoon", AT_MILLIS, "Sep 1, 2017 4:12:29 PM"),
            // 2017-09-01T09:05:07Z, whose hour and day are both single digits.
            ("the morning", 1_504_256_707_000, "Sep 1, 2017 9:05:07 AM"),
            // 2017-12-31T23:59:59Z, whose day and hour are both two digits.
            (
                "the last second of a year",
                1_514_764_799_000,
                "Dec 31, 2017 11:59:59 PM",
            ),
            // 2018-01-01T00:00:00Z, the midnight the 12-hour clock spells 12 AM.
            ("midnight", 1_514_764_800_000, "Jan 1, 2018 12:00:00 AM"),
            // 2018-01-01T12:00:00Z, the noon it spells 12 PM.
            ("noon", 1_514_808_000_000, "Jan 1, 2018 12:00:00 PM"),
        ];
        for (case, millis, expected) in rows {
            let at = ::aws_smithy_types::DateTime::from_millis(millis);
            let actual = civil_instant(&at);
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the object describes the build it is published for — read off that build's own
    /// record, with nothing the record does not hold.
    #[test]
    fn the_object_describes_the_build_it_is_published_for() {
        let build = Build {
            build_complete: true,
            initiator: Some("a-principal".to_string()),
            start_time: Some(::aws_smithy_types::DateTime::from_millis(AT_MILLIS)),
            timeout_in_minutes: Some(45),
            queued_timeout_in_minutes: Some(480),
            build_number: Some(7),
            environment: Some(ProjectEnvironment {
                r#type: "LINUX_CONTAINER".to_string(),
                image: "an-image".to_string(),
                compute_type: "BUILD_GENERAL1_SMALL".to_string(),
                environment_variables: Some(vec![EnvironmentVariable {
                    name: "ONE".to_string(),
                    value: "1".to_string(),
                    r#type: Some("PLAINTEXT".to_string()),
                }]),
                ..ProjectEnvironment::default()
            }),
            source: Some(ProjectSource {
                r#type: "NO_SOURCE".to_string(),
                ..ProjectSource::default()
            }),
            logs: Some(LogsLocation {
                group_name: Some("/aws/codebuild/a-project".to_string()),
                stream_name: Some("a-stream".to_string()),
                ..LogsLocation::default()
            }),
            phases: Some(vec![
                BuildPhase {
                    phase_type: Some("SUBMITTED".to_string()),
                    phase_status: Some("SUCCEEDED".to_string()),
                    start_time: Some(::aws_smithy_types::DateTime::from_millis(AT_MILLIS)),
                    end_time: Some(::aws_smithy_types::DateTime::from_millis(AT_MILLIS)),
                    duration_in_seconds: Some(0),
                    contexts: Some(Vec::new()),
                },
                BuildPhase {
                    phase_type: Some("COMPLETED".to_string()),
                    start_time: Some(::aws_smithy_types::DateTime::from_millis(AT_MILLIS)),
                    ..BuildPhase::default()
                },
            ]),
            ..Build::default()
        };
        let information = additional_information(&build);
        for (member, expected) in [
            ("build-complete", ::serde_json::json!(true)),
            ("initiator", ::serde_json::json!("a-principal")),
            (
                "build-start-time",
                ::serde_json::json!("Sep 1, 2017 4:12:29 PM"),
            ),
            ("timeout-in-minutes", ::serde_json::json!(45)),
            ("queued-timeout-in-minutes", ::serde_json::json!(480)),
            ("build-number", ::serde_json::json!(7)),
            (
                "environment",
                ::serde_json::json!({
                    "image": "an-image",
                    "privileged-mode": false,
                    "compute-type": "BUILD_GENERAL1_SMALL",
                    "type": "LINUX_CONTAINER",
                    "environment-variables": [{"name": "ONE", "value": "1", "type": "PLAINTEXT"}],
                }),
            ),
            ("source", ::serde_json::json!({"type": "NO_SOURCE"})),
            (
                "logs",
                ::serde_json::json!({
                    "group-name": "/aws/codebuild/a-project",
                    "stream-name": "a-stream",
                }),
            ),
            (
                "phases",
                ::serde_json::json!([
                    {
                        "phase-context": [],
                        "start-time": "Sep 1, 2017 4:12:29 PM",
                        "end-time": "Sep 1, 2017 4:12:29 PM",
                        "duration-in-seconds": 0,
                        "phase-type": "SUBMITTED",
                        "phase-status": "SUCCEEDED",
                    },
                    {"start-time": "Sep 1, 2017 4:12:29 PM", "phase-type": "COMPLETED"},
                ]),
            ),
        ] {
            assert_eq!(
                information[member], expected,
                "expected additional-information.{member} {expected}, got {information}"
            );
        }
        assert!(
            information.get("artifact").is_none(),
            "a build whose record holds no artifacts reports none, got {information}"
        );
    }

    /// RULE: a build that has not finished says so, and states nothing it has not reached.
    #[test]
    fn a_build_that_has_not_finished_states_what_it_holds() {
        let information = additional_information(&Build::default());
        assert_eq!(
            information["build-complete"],
            ::serde_json::json!(false),
            "a build in flight is not complete, got {information}"
        );
        for member in [
            "initiator",
            "build-start-time",
            "timeout-in-minutes",
            "artifact",
            "environment",
            "source",
            "logs",
            "phases",
        ] {
            assert!(
                information.get(member).is_none(),
                "a record holding no {member} reports none, got {information}"
            );
        }
    }

    /// RULE: a phase's contexts are read ONCE — the entries a phase carries, in the order it
    /// records them, with a context that says nothing contributing none.
    #[test]
    fn a_phases_contexts_are_the_entries_it_carries() {
        let contexts = vec![
            PhaseContext {
                status_code: Some("CLIENT_ERROR".to_string()),
                message: Some("the build failed".to_string()),
            },
            PhaseContext {
                status_code: Some("CLIENT_ERROR".to_string()),
                message: None,
            },
            PhaseContext {
                status_code: None,
                message: Some("only a message".to_string()),
            },
            PhaseContext {
                status_code: None,
                message: None,
            },
        ];
        assert_eq!(
            phase_context(&contexts),
            ::serde_json::json!([
                "CLIENT_ERROR: the build failed",
                "CLIENT_ERROR",
                "only a message",
            ]),
            "expected one entry per context that says anything"
        );
    }
}
