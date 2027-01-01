// SPDX-License-Identifier: CC0-1.0

//! What a `Map` state's `Label` is judged against: the name a Map Run is identified by,
//! for [`super`].
//!
//! The label is not decoration: this service derives a Map Run's own ARN from it
//! (`mapRun:<stateMachineName>/<label>:<id>`, [`crate::state::map_run_arn`]) and the
//! LABELED state machine ARN a child workflow execution runs under
//! ([`crate::state::map_run_identity`]), so a label two states of one definition share
//! names two Map Runs nothing can tell apart, and one longer than the service admits
//! names a run no ARN can carry. Both are defects of the submitted definition, reported
//! under the codes the model documents for a label
//! (`smithy_query(query="doc",shape="ValidateStateMachineDefinitionDiagnostic")`:
//! `DUPLICATE_LABEL_NAME`, "A label name appears more than once", and
//! `INVALID_LABEL_NAME`, "You have provided an invalid label name") rather than left to
//! fail every execution of the state machine that would have been created.
//!
//! Both are located at the STATE that declares the label rather than at the member:
//! RECORDED, and the same place a repeated state NAME is reported at — what is wrong is
//! which Map Run the state would start, which is about the state. The sentence each
//! diagnostic states says where it comes from on its own construction: two are recorded as
//! written, the third is this service's own reading of the family around them.

use super::*;

/// `DUPLICATE_LABEL_NAME`: "A label name appears more than once" — two `Map` states of
/// one definition carry the same `Label`, so the Map Runs they start cannot be told
/// apart by the ARNs this service derives from that label.
pub const DUPLICATE_LABEL_NAME: &str = "DUPLICATE_LABEL_NAME";

/// `INVALID_LABEL_NAME`: "You have provided an invalid label name" — the value is no
/// name a Map Run can be identified by: it is longer than [`MAX_LABEL_CHARS`], or it
/// carries a character a name of this service may not carry
/// ([`crate::state::is_valid_name`]).
pub const INVALID_LABEL_NAME: &str = "INVALID_LABEL_NAME";

/// The member a `Map` state identifies its Map Runs by.
pub const LABEL_MEMBER: &str = "Label";

/// The most characters a `Map` state's `Label` may carry.
///
/// From the member's own documentation: a label "must not exceed 40 characters in
/// length", must be unique within the definition and must not carry the characters a
/// name of this service may not carry. A longer one is refused where the definition is
/// submitted, which is also what keeps the ARNs derived from it bounded: the label lands
/// in every Map Run ARN, in the labeled state machine ARN of every child workflow
/// execution the run dispatched, and in the `label` member a read of that ARN reports.
pub const MAX_LABEL_CHARS: usize = 40;

/// What a diagnostic says about a `Label` a second `Map` state of the definition
/// declares: the label, as the definition declares it.
///
/// RECORDED text, down to the place it is reported at. The label is the only variable part
/// of it; WHICH of the declarations is reported is what `location` says — the second and
/// every one after it, since the first declaration of a label is a duplicate of nothing. It
/// is stated exactly as the one sentence about a repeated state NAME is
/// ([`duplicate_state_name_message`]), because it is the same rule about the other name a
/// definition declares.
pub fn duplicate_label_name_message(label: &str) -> String {
    format!("Duplicate Label name: {label}")
}

/// What a diagnostic says about a `Label` longer than the service admits: the offending
/// label, the state that declares it, and the limit the label is past.
///
/// RECORDED text, down to the place it is reported at. The label and the state's name are
/// its variable parts, both taken from the submitted definition, and the label is quoted as
/// the definition DECLARES it rather than shortened — the diagnostic is ABOUT that label,
/// so a sentence that cut it short would not name its own subject — bounded like the
/// pointer reported beside it ([`MAX_LOCATION_CHARS`]), exactly as the sentence about a
/// state name past ITS limit is ([`state_name_too_long_message`], which closes on the same
/// clause).
pub fn label_too_long_message(label: &str, state: &str) -> String {
    format!(
        "Invalid Label name: Label '{}' for State '{state}' exceeds the \
         {MAX_LABEL_CHARS}-character limit allowed by the service",
        clipped(label, MAX_LOCATION_CHARS)
    )
}

/// What a diagnostic says about a `Label` carrying a character a name of this service may
/// not carry: the label, and the state that declares it.
///
/// This service's own reading of the family rather than a recorded sentence of its own:
/// what IS recorded is the sentence for a label past the length bound
/// ([`label_too_long_message`], whose subject and clause this one keeps) and the clause the
/// service closes a NAME it could not read with ([`invalid_variable_name_message`]), so the
/// two are stated together here — what a caller has to correct is the characters of the
/// name. The label is the caller's own, so it is clipped by [`echoed`].
pub fn invalid_label_name_message(label: &str, state: &str) -> String {
    format!(
        "Invalid Label name: Label '{}' for State '{state}' contains invalid characters",
        echoed(label)
    )
}

/// The `Label` rules of one state: the label a `Map` state identifies its Map Runs by is
/// a NAME of this service, no longer than [`MAX_LABEL_CHARS`], and one no other state of
/// the definition declares.
///
/// Judged only where the state's own type declares the member, exactly as a bounded
/// figure and a named value are ([`state_fields`]), so a `Label` written at a state that
/// cannot carry one is reported as the unsupported field it is rather than twice. A state
/// that declares none is identified by the label this service generates for where it sits
/// ([`crate::state::map_run_identity::map_state_label`]), which carries no caller text
/// and so breaks none of these rules; a value that is not a string carries no label text
/// at all, and what is wrong with it is its type, which the schema reports.
///
/// Uniqueness is a property of the WALK rather than of one machine
/// ([`Diagnosis::declare_label`]): the state machines nested in a definition are one
/// workflow, and the ARNs a Map Run's label is derived from carry the name of the state
/// machine the definition created, so a label a nested machine declares collides with the
/// same label declared anywhere else in it.
pub(super) fn diagnose_map_label(
    state: &Map<String, Value>,
    state_type: &str,
    name: &str,
    here: &str,
    into: &mut Diagnosis,
) {
    if !state_fields(state_type).contains(&LABEL_MEMBER) {
        return;
    }
    let Some(label) = state.get(LABEL_MEMBER).and_then(Value::as_str) else {
        return;
    };
    // The length bound and the character rule are ONE verdict about the label itself, so
    // the label earns one diagnostic: what a caller has to do is write a label the
    // service admits.
    if label.chars().count() > MAX_LABEL_CHARS {
        into.push(error(
            INVALID_LABEL_NAME,
            at(here, ""),
            label_too_long_message(label, name),
        ));
        return;
    }
    if label.is_empty() || !crate::state::is_valid_name(label) {
        into.push(error(
            INVALID_LABEL_NAME,
            at(here, ""),
            invalid_label_name_message(label, name),
        ));
        return;
    }
    // And that no other state of the definition is identified by it.
    if !into.declare_label(label) {
        into.push(error(
            DUPLICATE_LABEL_NAME,
            at(here, ""),
            duplicate_label_name_message(label),
        ));
    }
}
