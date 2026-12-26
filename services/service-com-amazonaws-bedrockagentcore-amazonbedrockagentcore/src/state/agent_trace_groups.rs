// SPDX-License-Identifier: CC0-1.0

//! The log groups of AGENT TRACES this service reads, and the walk over the spans in them.
//!
//! WHY THIS EXISTS. Two planes of this service read the same thing out of CloudWatch Logs: a
//! batch evaluation reads the sessions it rates ([`super::batch_evaluation_run`]) and a dataset
//! generation reads the sessions it turns into examples ([`super::dataset_generation_run`]).
//! Resolving which groups a source names and walking the records in them is the same work for
//! both — only what each plane FOLDS out of a span differs — so the resolution and the walk live
//! here once and each plane states its own fold.
//!
//! Both halves are BOUNDED by the caller: it says how many groups it will read and how many
//! records of each, because a caller of the service chooses both how many groups it points a
//! job at and how much is in them.

use std::ops::ControlFlow;

use ::serde_json::Value;

use ::service_common::cloudwatch_logs::HeldLogEvent;

use super::SpanReading;

/// The groups a source names: the ones it NAMED, then the ones CloudWatch Logs holds under each
/// prefix it named, up to `most` of them and never the same group twice.
///
/// A prefix is resolved through CloudWatch Logs' own prefix match
/// ([`::service_common::cloudwatch_logs::log_group_names_under_over`]), so a source POINTED at a
/// set of groups by prefix resolves exactly the groups that service holds under it. Call it with
/// NO state guard held — it awaits.
pub async fn source_log_groups_over(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    named: &[String],
    prefixes: &[String],
    most: usize,
) -> Vec<String> {
    let mut groups: Vec<String> = Vec::new();
    for group in named.iter().filter(|group| !group.is_empty()) {
        if groups.len() >= most {
            break;
        }
        if !groups.contains(group) {
            groups.push(group.clone());
        }
    }
    for prefix in prefixes.iter().filter(|prefix| !prefix.is_empty()) {
        if groups.len() >= most {
            break;
        }
        let room = most - groups.len();
        for matched in ::service_common::cloudwatch_logs::log_group_names_under_over(
            callback, region, prefix, room,
        )
        .await
        {
            if !groups.contains(&matched) {
                groups.push(matched);
            }
        }
    }
    groups.truncate(most);
    groups
}

/// Walk the records `groups` hold, oldest first within each group, and hand each one that is an
/// agent span to `visit` — the group it was read from, the event itself, the record as the JSON
/// document it is, and what that document says about where the span belongs
/// ([`super::span_reading_of`]).
///
/// A record that is not a JSON document at all is no span and is passed over: a group of records
/// that are not agent traces yields nothing, rather than a session read out of arbitrary text.
/// Everything else a plane decides for itself — which service's spans are its own, which sessions
/// a filter admits, what an evaluation RESULT among the records means — because that is the part
/// the two planes do differently.
///
/// `visit` answers [`ControlFlow::Break`] to stop the walk, which is how a plane holds its own
/// ceiling on how much one read yields. At most `most_per_group` records of each group are read.
/// Call it with NO state guard held — it awaits.
pub async fn for_each_span<Visit>(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    groups: &[String],
    most_per_group: usize,
    mut visit: Visit,
) where
    Visit: FnMut(&str, &HeldLogEvent, &Value, &SpanReading) -> ControlFlow<()>,
{
    for group in groups {
        let held = ::service_common::cloudwatch_logs::held_events_over(
            callback,
            region,
            group,
            most_per_group,
        )
        .await;
        for event in held {
            let Ok(document) = ::serde_json::from_str::<Value>(&event.message) else {
                continue;
            };
            let span = super::span_reading_of(&document);
            if visit(group, &event, &document, &span).is_break() {
                return;
            }
        }
    }
}
