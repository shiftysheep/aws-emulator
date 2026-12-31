// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran.
//!
//! The centralized walk enforces the modelled input constraints and hands [`Refusal`] to
//! `service.rs` STRUCTURALLY — one [`Violation`] per offending member, carrying the dotted
//! path it sits at, what it failed and what it held — because no model records the sentence
//! a service says. This module is the ONE choice this service makes about that sentence, and
//! it makes it for the whole REPORT rather than for an operation or a member:
//!
//! * a clause of this service's validation report states NO VALUE at all —
//!   `Value at '<member path>' failed to satisfy constraint: <requirement>` — whichever
//!   member broke a constraint and whichever class it broke. Neither half the framework
//!   would write there is stated: not the value a present member submitted, and not the
//!   `null` it writes for a member that was absent. What the report tells a caller is the
//!   POSITION in the request and the requirement that position has to satisfy, which is
//!   what a caller fixes the request from; the value is already in the caller's hand, and
//!   stating it back would put request content — any member's, including one carrying
//!   someone's identifiers — into an error string.
//!
//! Two halves of a clause are this service's as well, and both are about what goes INTO the
//! requirement rather than about how the sentence reads:
//!
//! * a `@range` bound is stated in the numeric type the MODEL gives the member it bounds —
//!   a `double` member's bound carries its fractional part (`100.0`), an integral member's
//!   does not (`100`) — because the framework holds every bound as one widened number and
//!   renders it without a fractional part wherever it has none. Which members are floating
//!   point is read off this model's own shapes ([`floating_point_member_paths`]), and the
//!   rendering is the one function that writes a floating-point number into a clause;
//! * an enumerated type's value set is listed in LEXICOGRAPHIC order, not in the order the
//!   model happens to declare it in, so a set reads the same whatever order a model revision
//!   writes it in.
//!
//! The envelope, the clause, the member paths, the `@pattern` rendering and every
//! constraint class's requirement belong to [`service_common::validation_message`] — the
//! shared home for this wording — and to the framework behind it. None of them is spelled
//! here, so this service cannot word a constraint differently from the services that state
//! the same sentence.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use service_common::validation_message::aws_validation_refusal_withholding_violations;
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// How this service states `refusal`, or `None` to keep the framework's wording.
///
/// `None` for anything that is not an input-constraint refusal: an authentication refusal is
/// a different failure with its own code and status, and nothing about it is this service's
/// to word. The code travels with the message and stays the modelled `ValidationException`
/// (HTTP 400) a client branches on.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    match refusal {
        Refusal::Invalid(violations) => {
            let stated = Refusal::Invalid(violations.iter().map(as_stated).collect());
            aws_validation_refusal_withholding_violations(&stated, states_no_value)
        }
        other => aws_validation_refusal_withholding_violations(other, states_no_value),
    }
}

/// `violation` with the two things this service states differently inside a requirement
/// restated: the ORDER an enumerated type's admissible values are listed in, and a `@range`
/// bound on a FLOATING-POINT member.
///
/// Every other requirement class — an absent member, a length, a pattern, a uniqueness
/// demand — and every INTEGRAL member's bound is handed back untouched, so the clause, the
/// member path and the requirement's wording keep coming from the one place that writes
/// them.
fn as_stated(violation: &Violation) -> Violation {
    // The value SET of an enumerated type first: it only re-orders what the clause lists.
    let stated = service_common::validation_message::in_sorted_enum_order(violation);
    let restated = match &stated.kind {
        ViolationKind::MinValue(bound) if is_floating_point_member(&stated.path) => {
            Some(ViolationKind::MinValue(decimal_bound(bound)))
        }
        ViolationKind::MaxValue(bound) if is_floating_point_member(&stated.path) => {
            Some(ViolationKind::MaxValue(decimal_bound(bound)))
        }
        _ => None,
    };
    match restated {
        Some(kind) => Violation { kind, ..stated },
        None => stated,
    }
}

/// Whether the member a clause names at `path` is a floating-point one.
fn is_floating_point_member(path: &str) -> bool {
    floating_point_member_paths().contains(path)
}

/// The validation paths of this model's floating-point INPUT members, read off the model's
/// own shapes rather than named by hand
/// (`service_common::validation_message::floating_point_member_paths`, the fleet's one home
/// for that read).
///
/// Every `double` an operation of this service takes IN sits inside the privacy
/// configuration a configured model algorithm association carries, one per policy, so each
/// is passed as the shape that declares it under the member path that binds it: codegen
/// emits a member schema without its target's own members, so a nested shape cannot be
/// reached from the operation input's schema alone. The set is built once per process.
fn floating_point_member_paths() -> &'static BTreeSet<String> {
    /// Where a privacy configuration's policies sit in a request, which is the prefix the
    /// walk reports every member below them under.
    const POLICIES: &str = "privacyConfiguration.policies";

    static PATHS: OnceLock<BTreeSet<String>> = OnceLock::new();
    PATHS.get_or_init(|| {
        service_common::validation_message::floating_point_member_paths(&[
            (
                &format!("{POLICIES}.trainedModels.maxArtifactSize"),
                &crate::ops::types::TrainedModelArtifactMaxSize::SCHEMA,
            ),
            (
                &format!("{POLICIES}.trainedModelExports.maxSize"),
                &crate::ops::types::TrainedModelExportsMaxSize::SCHEMA,
            ),
            (
                &format!("{POLICIES}.trainedModelInferenceJobs.maxOutputSize"),
                &crate::ops::types::TrainedModelInferenceMaxOutputSize::SCHEMA,
            ),
        ])
    })
}

/// A `@range` bound as a FLOATING-POINT member's clause states it: the decimal text a
/// floating-point number is written with.
///
/// The framework renders a bound with no fractional part without one (`100`, not `100.0`),
/// which is what an INTEGRAL member's bound reads as; a floating-point member's bound is a
/// floating-point number and is written as one, through the one function that writes such a
/// number into a clause. A bound that is not a number at all is left as the framework
/// rendered it.
fn decimal_bound(bound: &str) -> String {
    match bound.parse::<f64>() {
        Ok(value) => service_common::validation_message::float_value_text(value),
        Err(_) => bound.to_string(),
    }
}

/// Whether the clause for `violation` states no value — true for every violation this
/// service reports, because the value half is not part of any clause it states.
///
/// The shared rendering asks this per VIOLATION rather than per member path, which is what
/// lets a service withhold for one constraint class alone; this service withholds for all of
/// them, so the violation itself decides nothing here.
fn states_no_value(_violation: &Violation) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithy_server_runtime::ViolationKind;

    /// One violation of `kind` at `path`, for a value the request carried.
    fn supplied(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: Some("submitted".to_owned()),
            sensitive: false,
        }
    }

    /// One violation at `path` for a member that was not in the request at all.
    fn absent(path: &str) -> Violation {
        Violation {
            path: path.to_owned(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        }
    }

    /// The clause `kind` states, with no value token in it. The rows span the constraint
    /// classes this model's members declare — both `@length` bounds, both `@range` bounds, a
    /// `@pattern`, an enumerated value set — and the member paths they sit at: a top-level
    /// member, a member of a nested structure, and a member inside a list element.
    #[test]
    fn every_constraint_class_is_stated_with_no_value() {
        for (kind, requirement) in [
            (
                ViolationKind::MinLength(1),
                "Member must have length greater than or equal to 1",
            ),
            (
                ViolationKind::MaxLength(63),
                "Member must have length less than or equal to 63",
            ),
            (
                ViolationKind::MinValue("1".to_owned()),
                "Member must have value greater than or equal to 1",
            ),
            (
                ViolationKind::MaxValue("10".to_owned()),
                "Member must have value less than or equal to 10",
            ),
            (
                ViolationKind::Pattern("^[a-z]+$".to_owned()),
                "Member must satisfy regular expression pattern: [a-z]+",
            ),
            (
                ViolationKind::EnumValue(vec!["ABSOLUTE".to_owned(), "PERCENTAGE".to_owned()]),
                "Member must satisfy enum value set: [ABSOLUTE, PERCENTAGE]",
            ),
        ] {
            for path in [
                "name",
                "audienceSize.value",
                "trainingData.1.member.inputConfig.dataSource.glueDataSource.tableName",
            ] {
                let case = format!("{kind:?} at {path:?}");
                let stated = refused(&Refusal::Invalid(vec![supplied(path, kind.clone())]))
                    .expect("an input-constraint refusal is this service's to state");
                let expected = format!(
                    "1 validation error detected: Value at '{path}' failed to satisfy \
                     constraint: {requirement}"
                );
                assert_eq!(
                    stated.message, expected,
                    "case {case:?}: expected {expected:?}, got {:?}",
                    stated.message
                );
                assert_eq!(
                    stated.code, "ValidationException",
                    "case {case:?}: the code stays the modelled one, got {:?}",
                    stated.code
                );
            }
        }
    }

    /// A member ABSENT from the request reads like every other clause: there was no value to
    /// state, and the `null` the framework writes in its place is not stated either.
    #[test]
    fn an_absent_required_member_is_stated_with_no_value() {
        for path in [
            "name",
            "roleArn",
            "trainingData",
            "trainingData.1.member.inputConfig",
        ] {
            let stated = refused(&Refusal::Invalid(vec![absent(path)]))
                .expect("an absent required member is a constraint refusal");
            let expected = format!(
                "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
                 Member must not be null"
            );
            assert_eq!(
                stated.message, expected,
                "case {path:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// A request breaking several constraints at once is one report: the envelope counts the
    /// clauses, and each of them states no value — whether the member was absent or carried
    /// something outside its bounds.
    #[test]
    fn every_clause_of_one_report_states_no_value() {
        let stated = refused(&Refusal::Invalid(vec![
            supplied("name", ViolationKind::MaxLength(63)),
            absent("audienceGenerationJobArn"),
        ]))
        .expect("an input-constraint refusal is this service's to state");
        let expected = "2 validation errors detected: Value at 'name' failed to satisfy \
                        constraint: Member must have length less than or equal to 63; Value at \
                        'audienceGenerationJobArn' failed to satisfy constraint: Member must \
                        not be null";
        assert_eq!(
            stated.message, expected,
            "case \"two clauses\": expected {expected:?}, got {:?}",
            stated.message
        );
    }

    /// A `@range` bound on a DOUBLE member is stated as a double — its fractional part and
    /// all — while the same bound on an integral member keeps the framework's rendering.
    ///
    /// The rows span every floating-point member this model takes in (one per privacy
    /// policy), both bounds of each, a bound that has a fractional part already and one that
    /// has none, and — as the control — an integral member at each of the two bounds. The
    /// bounds are the model's own (`smithy_query(query="shape",
    /// shape="TrainedModelArtifactMaxSize,TrainedModelExportsMaxSize,\
    /// TrainedModelInferenceMaxOutputSize")`: `@range(min: 0.01)` with maxima 100.0, 50.0 and
    /// 100.0), spelled out here so a wrong rendering fails.
    #[test]
    fn a_double_members_range_bound_is_stated_as_a_double() {
        let artifact = "privacyConfiguration.policies.trainedModels.maxArtifactSize.value";
        let exports = "privacyConfiguration.policies.trainedModelExports.maxSize.value";
        let output =
            "privacyConfiguration.policies.trainedModelInferenceJobs.maxOutputSize.value";
        // (case, the member path, the violation the walk reports, the requirement stated)
        for (case, path, kind, requirement) in [
            (
                "the artifact ceiling, whose bound is whole",
                artifact,
                ViolationKind::MaxValue("100".to_owned()),
                "Member must have value less than or equal to 100.0",
            ),
            (
                "the artifact floor, whose bound has decimals already",
                artifact,
                ViolationKind::MinValue("0.01".to_owned()),
                "Member must have value greater than or equal to 0.01",
            ),
            (
                "the export ceiling",
                exports,
                ViolationKind::MaxValue("50".to_owned()),
                "Member must have value less than or equal to 50.0",
            ),
            (
                "the export floor",
                exports,
                ViolationKind::MinValue("0.01".to_owned()),
                "Member must have value greater than or equal to 0.01",
            ),
            (
                "the inference output ceiling",
                output,
                ViolationKind::MaxValue("100".to_owned()),
                "Member must have value less than or equal to 100.0",
            ),
            (
                "the inference output floor",
                output,
                ViolationKind::MinValue("0.01".to_owned()),
                "Member must have value greater than or equal to 0.01",
            ),
            (
                "an integral member's ceiling stays integral",
                "maxResults",
                ViolationKind::MaxValue("100".to_owned()),
                "Member must have value less than or equal to 100",
            ),
            (
                "an integral member's floor stays integral",
                "audienceSize.value",
                ViolationKind::MinValue("1".to_owned()),
                "Member must have value greater than or equal to 1",
            ),
        ] {
            let stated = refused(&Refusal::Invalid(vec![supplied(path, kind)]))
                .expect("an input-constraint refusal is this service's to state");
            let expected = format!(
                "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
                 {requirement}"
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// An enumerated type's admissible values are listed in lexicographic order, whatever
    /// order the model declares them in.
    ///
    /// The rows are this model's own enumerated types as it declares them
    /// (`smithy_query(query="shape", shape="NoiseLevelType,LogType,\
    /// TrainedModelExportFileType,AudienceSizeType")`), one declared out of order and the
    /// others already sorted, so the sorted listing is asserted over both.
    #[test]
    fn an_enum_value_set_is_listed_in_sorted_order() {
        // (case, the values the model declares, the set the clause lists)
        for (case, declared, listed) in [
            (
                "NoiseLevelType, declared out of order",
                vec!["HIGH", "MEDIUM", "LOW", "NONE"],
                "[HIGH, LOW, MEDIUM, NONE]",
            ),
            (
                "LogType, declared in order",
                vec!["ALL", "ERROR_SUMMARY"],
                "[ALL, ERROR_SUMMARY]",
            ),
            (
                "TrainedModelExportFileType, declared in order",
                vec!["MODEL", "OUTPUT"],
                "[MODEL, OUTPUT]",
            ),
            (
                "AudienceSizeType, declared in order",
                vec!["ABSOLUTE", "PERCENTAGE"],
                "[ABSOLUTE, PERCENTAGE]",
            ),
        ] {
            let path = "privacyConfiguration.policies.trainedModels.containerMetrics.noiseLevel";
            let kind =
                ViolationKind::EnumValue(declared.iter().map(|value| (*value).to_owned()).collect());
            let stated = refused(&Refusal::Invalid(vec![supplied(path, kind)]))
                .expect("an input-constraint refusal is this service's to state");
            let expected = format!(
                "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
                 Member must satisfy enum value set: {listed}"
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// An authentication refusal keeps the framework's wording: it is a different failure,
    /// with its own code and status.
    #[test]
    fn only_an_input_constraint_refusal_is_reworded() {
        assert_eq!(
            refused(&Refusal::Unauthenticated),
            None,
            "an authentication refusal is not this service's to word"
        );
    }
}
