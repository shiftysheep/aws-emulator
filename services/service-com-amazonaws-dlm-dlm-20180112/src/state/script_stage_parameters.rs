// SPDX-License-Identifier: CC0-1.0

//! Which of a script set's own parameters the stages it runs at admit.
//!
//! `Script$ExecuteOperationOnScriptFailure` — "Indicates whether Amazon Data
//! Lifecycle Manager should default to crash-consistent snapshots if the pre
//! script fails" — closes with the sentence that bounds it by the sibling member
//! beside it: "This parameter is supported only if you run a pre script. If you
//! run a post script only, omit this parameter."
//! (`smithy_query(query="doc", shape="Script",
//! member="ExecuteOperationOnScriptFailure")`). The parameter says what to do
//! when the PRE script fails, so a script set that runs no pre script has
//! nothing for it to answer, and a request stating it there states a setting
//! that cannot apply.
//!
//! Which scripts a set runs is the sibling member `Script$Stages`, and it
//! decides the question completely:
//!
//! * "To run a pre script only, specify `PRE`"; "To run a post script only,
//!   specify `POST`"; "To run both pre and post scripts, specify both `PRE` and
//!   `POST`" (`smithy_query(query="doc", shape="Script", member="Stages")`), and
//!   `StageValues` offers those two members alone
//!   (`smithy_query(query="shape", shape="StageValues")`), so a stated set runs
//!   a post script ONLY when none of the stages it names is the pre one.
//! * A set that states no stages at all runs a pre script by the member's own
//!   default — "Default: PRE and POST" — so it is not held to the sentence.
//!
//! Nothing in the model expresses it: `ExecuteOperationOnScriptFailure` is a
//! plain boolean and `Stages` a list of the enum
//! (`smithy_query(query="shape", shape="Script,StagesList")`), so the relation
//! between the two members is enforced here, on EVERY element of `Schedules`
//! (`@length(min: 1, max: 4)`) and on every script set a schedule's creation rule
//! carries (`ScriptsList`, `@length(min: 0, max: 1)`), so a policy is refused for
//! whichever script set carries the fault.
//!
//! WHICH policies may state the script set at all is a different sentence —
//! `CreateRule$Scripts` is "[Custom snapshot policies that target instances
//! only]" — and is judged where the member-admission tables live
//! ([`super::target_resource_type`], [`super::policy_type`]), against the target
//! and the type of the policy being written. This rule runs AFTER them, as the
//! sibling sentence read off another admitted member does
//! ([`super::cross_region_copy_location`]): a policy that may not state `Scripts`
//! at all is refused for `Scripts` — the parameter the caller has to remove — and
//! only a policy that may carry a script set has one for this sentence to be
//! asked about.

use super::*;
use crate::ops::types::Script;

/// The stage a script set names to run a script BEFORE Amazon Data Lifecycle
/// Manager initiates snapshot creation: "To run a pre script only, specify
/// `PRE`" (`smithy_query(query="doc", shape="Script", member="Stages")`), one of
/// the two members of `StageValues`.
const PRE_STAGE: &str = "PRE";

/// How a refusal names the member that carries the script sets, relative to the
/// schedule carrying it, as every other schedule refusal names a nested member.
///
/// Read by [`super::execution_handler_document`] too, which refuses a script set
/// for the document its handler names: both refusals point a caller at the same
/// member, so both spell it from these.
pub(super) const CREATE_RULE: &str = "CreateRule";
pub(super) const SCRIPTS: &str = "Scripts";

/// The script-set member the documented sentence supports for a pre script
/// alone.
const EXECUTE_OPERATION_ON_SCRIPT_FAILURE: &str = "ExecuteOperationOnScriptFailure";

/// Why Amazon Data Lifecycle Manager refuses a script set one of `details`'
/// schedules carries, or `None` when every script set it carries either runs a
/// pre script or states none of the parameters supported for a pre script alone.
///
/// Both write paths run it, after the rules that judge WHICH configuration
/// members the policy they write may state at all
/// ([`WrittenConfiguration::violation`]), and before the first write, so no
/// stored policy carries a script configuration the member's own documentation
/// rules out and no read reports one.
pub fn script_stage_parameter_violation(
    details: Option<&PolicyDetails>,
) -> Option<InvalidRequestException> {
    for (position, schedule) in details?.schedules.as_ref()?.iter().enumerate() {
        let Some(scripts) = schedule
            .create_rule
            .as_ref()
            .and_then(|rule| rule.scripts.as_ref())
        else {
            continue;
        };
        for (index, script) in scripts.iter().enumerate() {
            if !runs_a_post_script_only(script) {
                continue;
            }
            if let Some(stated) = script.execute_operation_on_script_failure {
                let label = schedule_label(position, schedule);
                return Some(pre_script_parameter_refused(&label, index, stated));
            }
        }
    }
    None
}

/// Whether `script` runs a POST script only — the condition the sentence is
/// keyed on.
///
/// The stages a request STATED are what is judged: a set that states none runs a
/// pre script by the member's documented default ("Default: PRE and POST"), and
/// one that names the pre stage beside the post stage runs both, so only a
/// stated set naming no pre stage runs a post script alone. A set whose list is
/// empty names no stage at all and never reaches a handler — `StagesList` is
/// `@length(min: 1, max: 2)`, which the request boundary walks — so it states no
/// post-script-only set either.
fn runs_a_post_script_only(script: &Script) -> bool {
    script.stages.as_deref().is_some_and(|stages| {
        !stages.is_empty() && !stages.iter().any(|stage| stage == PRE_STAGE)
    })
}

/// The `InvalidRequestException` for a parameter supported for a pre script
/// alone, stated on a script set that runs a post script only. The message is
/// built from the request: it names the parameter down to the script set that
/// carries it, the schedule carrying that, and the value the request stated,
/// then the sentence that rules the combination out.
fn pre_script_parameter_refused(
    label: &str,
    index: usize,
    stated: bool,
) -> InvalidRequestException {
    let parameter = member_path(
        &collection_element(
            &member_path(CREATE_RULE, SCRIPTS),
            &element_key(index),
        ),
        EXECUTE_OPERATION_ON_SCRIPT_FAILURE,
    );
    invalid_request(format!(
        "The parameter {parameter} in schedule {{{label}}} was {stated}. This parameter is \
         supported only if you run a pre script. If you run a post script only, omit this \
         parameter."
    ))
}
