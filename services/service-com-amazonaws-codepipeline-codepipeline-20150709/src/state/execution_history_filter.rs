// SPDX-License-Identifier: CC0-1.0

//! WHICH pipeline execution an execution-history filter names, and how the refusal that
//! cannot resolve it states that execution.
//!
//! # The rule this module implements
//!
//! An execution-history listing takes the execution it filters on through one of two
//! members of its filter — the filter's own `pipelineExecutionId`, or the required
//! `pipelineExecutionId` of its `latestInPipelineExecution` member (both targeted at
//! `PipelineExecutionId`, `smithy_query query="shape" shape="ActionExecutionFilter"` and
//! `shape="RuleExecutionFilter"`, whose `latestInPipelineExecution` is the SAME
//! `LatestInPipelineExecutionFilter` shape for both listings). Either way the id has to
//! name an execution of the pipeline the request names, so both are resolved against the
//! store the same way.
//!
//! The two members are not STATED the same way, though: recorded behaviour, which the
//! model words no template for, resolves the id into
//! [`crate::state::pipeline_execution_not_found_message`]'s execution-id slot for the
//! filter's own member, and leaves that slot unresolved — the four characters
//! [`UNRESOLVED_EXECUTION_ID`] — for an id the nested member carried. So each id the
//! filter named travels with the text the refusal states it by, and one rule serves every
//! listing that takes such a filter rather than each handler wording its own.

/// What a refusal's execution-id slot carries for an id named through the NESTED
/// `latestInPipelineExecution` member: recorded behaviour leaves that id unresolved in the
/// sentence, which is these four characters.
///
/// Fixed text of the refusal for that member, not a value read from any request — an id
/// the caller sent reaches the sentence only through the filter's own
/// `pipelineExecutionId` member ([`FilteredExecutionId::reported`]).
pub const UNRESOLVED_EXECUTION_ID: &str = "null";

/// One pipeline execution id an execution-history filter named.
///
/// `id` is what the lookup resolves against the store, and `reported` is what the refusal
/// that cannot resolve it states in its execution-id slot: the two differ for the nested
/// member, which is why they are carried together rather than re-derived at the refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilteredExecutionId<'a> {
    /// The execution id itself, as the member carried it — what the store is asked for.
    pub id: &'a str,
    /// The text the refusal names this execution by, which is `id` for the filter's own
    /// member and [`UNRESOLVED_EXECUTION_ID`] for the nested one.
    pub reported: &'a str,
}

/// Every execution id an execution-history filter named, each with the text a refusal
/// states it by.
///
/// `pipeline_execution_id` is the filter's own member and `latest_in_pipeline_execution`
/// the required id of its `latestInPipelineExecution` member. A filter naming both names
/// two executions, so both are answered for — a caller that named two different ones
/// learns about the first that does not resolve rather than having one member silently
/// dropped.
pub fn filtered_execution_ids<'a>(
    pipeline_execution_id: Option<&'a str>,
    latest_in_pipeline_execution: Option<&'a str>,
) -> Vec<FilteredExecutionId<'a>> {
    pipeline_execution_id
        .map(|id| FilteredExecutionId { id, reported: id })
        .into_iter()
        .chain(
            latest_in_pipeline_execution.map(|id| FilteredExecutionId {
                id,
                reported: UNRESOLVED_EXECUTION_ID,
            }),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the table below: the case, the id each member carried, and the
    /// (looked up, reported) pairs the filter then names.
    type Row = (
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
        Vec<(&'static str, &'static str)>,
    );

    /// RULE: every id a filter names is resolved against the store, and the one the NESTED
    /// member carried is the one a refusal leaves unresolved in its sentence.
    ///
    /// The rows differ along what the rule generalises over: which of the two members
    /// carried an id, whether both did, and which id each carried.
    #[test]
    fn each_filter_member_states_the_execution_it_named_its_own_way() {
        let own = "6f9619ff-8b86-4011-b42d-00c04fc964ff";
        let nested = "00000000-0000-0000-0000-000000000000";
        let rows: [Row; 4] = [
            ("no filter at all", None, None, vec![]),
            (
                "the filter's own pipelineExecutionId",
                Some(own),
                None,
                vec![(own, own)],
            ),
            (
                "latestInPipelineExecution's pipelineExecutionId",
                None,
                Some(nested),
                vec![(nested, UNRESOLVED_EXECUTION_ID)],
            ),
            (
                "both members, naming two different executions",
                Some(own),
                Some(nested),
                vec![(own, own), (nested, UNRESOLVED_EXECUTION_ID)],
            ),
        ];
        for (case, direct, latest, expected) in rows {
            let named = filtered_execution_ids(direct, latest);
            let seen: Vec<(&str, &str)> = named
                .iter()
                .map(|filtered| (filtered.id, filtered.reported))
                .collect();
            assert_eq!(
                seen, expected,
                "case {case:?}: expected {expected:?} as (looked up, reported), got {seen:?}"
            );
        }
    }
}
