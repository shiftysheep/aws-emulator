// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran.
//!
//! The centralized walk enforces the modelled input constraints and hands [`Refusal`] to
//! `service.rs` STRUCTURALLY — one [`Violation`] per offending member, carrying the dotted
//! path it sits at, what it failed and what it held — because no model records the sentence
//! a service says. This module is the choices this service makes about that sentence, and it
//! makes each of them for a CLASS of members, for one of this API's PLANES or for an
//! enumerated TYPE rather than for a single operation or a single member:
//!
//! * the clause of a parameter refused by an operation of this API's RUN AND WORKFLOW PLANE
//!   quotes the value the request carried — `Value '<value>' at '<member path>' failed to
//!   satisfy constraint: …`, the half a caller fixes the request from — while every OTHER
//!   plane of this API names the offending member and the requirement it broke and NOTHING of
//!   the value. This model is served on five endpoints, one per plane, as each operation's
//!   `@endpoint` host prefix states, and the planes word that clause differently; which plane
//!   is serving the request is a fact about the OPERATION rather than about the constraint,
//!   and a member path is all a refusal carries, so it is read from the operation the serving
//!   layer put in scope ([`super::planes`]). A member the request OMITTED is stated the same
//!   way its plane states a value it carried: the plane that quotes a value states the `null`
//!   the request's shape had, and a plane that states none names the member and `Member must
//!   not be null` alone;
//! * an enumerated type's value SET is listed in the order this front door walks its own
//!   table of the admissible values — a table keyed on each value's own text, read bucket by
//!   bucket ([`in_hashed_enum_order`]) — and not in the order the model declares them. The
//!   order is derived from the values themselves, so it belongs to the enumerated TYPE: one
//!   type is listed alike wherever it is carried, at whatever depth and in whatever
//!   operation, and a type the model gains needs nothing added here;
//! * one enumerated type admits a value the shipped model does not yet declare, and the
//!   clause names the set the SERVICE publishes rather than the set the schema carries
//!   ([`PUBLISHED_ENUM_VALUE_SETS`]). That is reference data about the type, keyed by the
//!   declared set, so it holds for every member targeting it;
//! * a COLLECTION member's `@length` clause states the collection the request carried where
//!   that collection is determined by its size alone — an empty list is `[]` and an empty map
//!   `{}` — rather than the `<n> items` / `<n> entries` summary the validating walk writes in
//!   place of a value it has no text for. That is a rendering of the collection CLASS and not
//!   of one member, so it holds wherever a length bound reaches a collection of this model.
//!
//! The envelope, the clause, the member paths, the `@pattern` rendering (the expression
//! without the whole-value anchors the model wraps it in) and every constraint class's
//! requirement belong to [`service_common::validation_message`] — the shared home for this
//! wording — and to the framework behind it. None of them is spelled here, so this service
//! cannot word a constraint differently from the services that state the same sentence.

use service_common::validation_message::{
    aws_validation_refusal_withholding_violations, in_hashed_enum_order, in_stated_enum_order,
    quoting_an_empty_submitted_collection, StatedEnumValueSets,
};
use smithy_server_runtime::{Refusal, Refused, Violation};

/// How this service states `refusal`, or `None` to keep the framework's wording.
///
/// `None` for anything that is not an input-constraint refusal: an authentication refusal is
/// a different failure with its own code and status, and nothing about it is this service's
/// to word. The code travels with the message and stays the modelled `ValidationException`
/// (HTTP 400) a client branches on.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // An enumerated type's set is restated BEFORE the envelope words it — first the values
    // the service publishes for that type, then the order its table of them is walked — so
    // only the values and their order move and every other violation class comes back
    // untouched. Doing it on the one refusal this service states is what makes the listing
    // hold for every enum of this model. A collection's own `@length` clause is restated here
    // for the same reason: the collection AWS quotes is this service's rendering of every
    // collection of this model, whether the violation came from the validating walk or from a
    // constraint that walk cannot reach ([`super::union_member_constraints`]).
    let stated = Refusal::Invalid(
        violations
            .iter()
            .map(|violation| in_stated_enum_order(violation, PUBLISHED_ENUM_VALUE_SETS))
            .map(|violation| in_hashed_enum_order(&violation))
            .map(quoting_an_empty_submitted_collection)
            .collect(),
    );
    aws_validation_refusal_withholding_violations(&stated, states_no_value)
}

/// Whether the clause for `violation` states no value: every plane of this API but the run and
/// workflow plane states the requirement alone ([`super::planes`]).
///
/// The decision is the PLANE's and nothing else's — not the constraint class's, not the
/// member's, and not whether the request carried a value for it at all: a member the request
/// omitted is stated `Value at '<member path>' failed to satisfy constraint: Member must not
/// be null` by a plane that withholds, and with the `null` the request's shape had by the one
/// that quotes.
///
/// A `@sensitive` member needs no entry here: the validating walk never stores such a
/// value, and the clause it hands over already names the member alone, so this decision
/// cannot put one back.
fn states_no_value(_violation: &Violation) -> bool {
    !super::planes::the_served_plane_quotes_the_refused_value()
}

/// The value sets this service publishes for an enumerated type whose published set is not
/// the one the shipped schema carries, keyed by the DECLARED set.
///
/// `StorageType` is modelled with two values and the service admits a third: a refusal of a
/// value outside it names all three. Keyed by the declared set rather than by a member, so
/// every member targeting the type — in any operation, at any depth — names the same set;
/// the ORDER a clause lists it in is still the table walk's, applied after this.
///
/// Source: the `storageType` member of `StartRunRequest` and of `DefaultRunSetting` targets
/// `com.amazonaws.omics#StorageType`, declared `["STATIC", "DYNAMIC"]`
/// (`smithy_query(query="shape", shape="StorageType")`).
static PUBLISHED_ENUM_VALUE_SETS: &StatedEnumValueSets<'static> =
    &[(&["STATIC", "DYNAMIC"], &["S3", "STATIC", "DYNAMIC"])];

#[cfg(test)]
mod tests {
    use super::*;
    use service_common::restated_refusal::serving;
    use smithy_server_runtime::ViolationKind;

    /// One violation of `kind` at `path`, for the value a request sent.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: Some("submitted".to_owned()),
            sensitive: false,
        }
    }

    /// The whole message this service states for one violation of a request `operation` is
    /// serving — the scope the serving layer opens around every one of this service's runs.
    async fn stated(operation: &str, violation: Violation) -> String {
        serving(operation, async {
            refused(&Refusal::Invalid(vec![violation]))
                .expect("an input-constraint refusal is this service's to state")
                .message
        })
        .await
    }

    /// A parameter refused by the run and workflow plane states the value the request
    /// carried, whatever class it broke and whatever binding carried it; the `@pattern` class
    /// states the expression without the whole-value anchors the model wraps it in.
    #[tokio::test]
    async fn a_run_and_workflow_plane_clause_states_the_submitted_value() {
        for (kind, expected) in [
            (
                ViolationKind::MinLength(1),
                "Member must have length greater than or equal to 1",
            ),
            (
                ViolationKind::MinValue("0".to_owned()),
                "Member must have value greater than or equal to 0",
            ),
            (
                ViolationKind::MaxValue("100000".to_owned()),
                "Member must have value less than or equal to 100000",
            ),
            (
                ViolationKind::Pattern("^[0-9]+$".to_owned()),
                "Member must satisfy regular expression pattern: [0-9]+",
            ),
            (ViolationKind::UniqueItems, "Member must have unique values"),
        ] {
            let message = stated("StartRun", violation("priority", kind.clone())).await;
            let expected = format!(
                "1 validation error detected: Value 'submitted' at 'priority' failed to satisfy \
                 constraint: {expected}"
            );
            assert_eq!(
                message, expected,
                "case {kind:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// A parameter refused by any OTHER plane of this API states the requirement alone,
    /// whatever class it broke and wherever the value sat: the decision is the plane's and not
    /// the constraint class's or the member's.
    #[tokio::test]
    async fn every_other_planes_clause_states_no_value() {
        for (operation, path, kind, expected) in [
            (
                "GetReadSet",
                "partNumber",
                ViolationKind::MinValue("1".to_owned()),
                "Member must have value greater than or equal to 1",
            ),
            (
                "UploadReadSetPart",
                "partSource",
                ViolationKind::EnumValue(vec!["SOURCE1".to_owned(), "SOURCE2".to_owned()]),
                "Member must satisfy enum value set: [SOURCE1, SOURCE2]",
            ),
            (
                "ListReferenceStores",
                "maxResults",
                ViolationKind::MaxValue("100".to_owned()),
                "Member must have value less than or equal to 100",
            ),
            (
                "ListShares",
                "resourceOwner",
                ViolationKind::EnumValue(vec!["SELF".to_owned(), "OTHER".to_owned()]),
                "Member must satisfy enum value set: [SELF, OTHER]",
            ),
            (
                "TagResource",
                "tags",
                ViolationKind::MaxLength(50),
                "Member must have length less than or equal to 50",
            ),
        ] {
            let message = stated(operation, violation(path, kind.clone())).await;
            let expected = format!(
                "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
                 {expected}"
            );
            assert_eq!(
                message, expected,
                "case {operation:?}/{path:?}/{kind:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// An absent required member is stated the way its plane states any other value: the run
    /// and workflow plane keeps the `null` the request's shape had, every other plane names
    /// the member and the requirement alone.
    #[tokio::test]
    async fn an_absent_member_is_stated_the_serving_planes_way() {
        for (operation, path, clause) in [
            (
                "StartRunBatch",
                "defaultRunSetting",
                "Value null at 'defaultRunSetting'",
            ),
            ("UploadReadSetPart", "partNumber", "Value at 'partNumber'"),
            ("ListShares", "resourceOwner", "Value at 'resourceOwner'"),
            ("TagResource", "tags", "Value at 'tags'"),
        ] {
            let message = stated(
                operation,
                Violation {
                    path: path.to_owned(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
            )
            .await;
            let expected = format!(
                "1 validation error detected: {clause} failed to satisfy constraint: Member \
                 must not be null"
            );
            assert_eq!(
                message, expected,
                "case {operation:?}/{path:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// The published value set is named for the type whose schema lags it, and the listing
    /// order is the table walk's for every enum — however the schema presented the values.
    #[tokio::test]
    async fn an_enum_value_set_is_the_published_one_in_the_order_the_table_is_walked() {
        for (label, declared, listed) in [
            (
                "a type whose published set the schema carries",
                vec!["OFF", "FATAL", "ERROR", "ALL"],
                "[ALL, FATAL, ERROR, OFF]",
            ),
            (
                "the same type presented in another order",
                vec!["ALL", "ERROR", "FATAL", "OFF"],
                "[ALL, FATAL, ERROR, OFF]",
            ),
            (
                "a type the service publishes a further value for",
                vec!["STATIC", "DYNAMIC"],
                "[S3, STATIC, DYNAMIC]",
            ),
        ] {
            let message = stated(
                "StartRun",
                violation(
                    "logLevel",
                    ViolationKind::EnumValue(declared.iter().map(|v| (*v).to_owned()).collect()),
                ),
            )
            .await;
            let expected = format!(
                "1 validation error detected: Value 'submitted' at 'logLevel' failed to satisfy \
                 constraint: Member must satisfy enum value set: {listed}"
            );
            assert_eq!(
                message, expected,
                "case {label:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// A COLLECTION member's `@length` clause states the collection the request carried where
    /// its size determines what that collection was — an empty list and an empty map — and
    /// names the member and the requirement alone where it does not, because a collection of
    /// any other size has no rendering the walk's own summary of it supplies. The rule holds
    /// over whatever found the violation: the summary is the one interchange form both the
    /// walk and a handler state a collection by.
    #[tokio::test]
    async fn an_empty_collections_length_clause_states_the_collection() {
        // (what the collection was summarised as, the value half of the clause stated for it)
        for (summarised, value) in [
            ("0 items", "Value '[]'"),
            ("0 entries", "Value '{}'"),
            ("101 items", "Value"),
            ("51 entries", "Value"),
        ] {
            let message = stated(
                "StartRunBatch",
                Violation {
                    path: "batchRunSettings.inlineSettings".to_owned(),
                    kind: ViolationKind::MinLength(1),
                    value: Some(summarised.to_owned()),
                    sensitive: false,
                },
            )
            .await;
            let expected = format!(
                "1 validation error detected: {value} at 'batchRunSettings.inlineSettings' \
                 failed to satisfy constraint: Member must have length greater than or equal \
                 to 1"
            );
            assert_eq!(
                message, expected,
                "case {summarised:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// An authentication refusal keeps the framework's wording, and the code a constraint
    /// refusal travels with stays the modelled one.
    #[test]
    fn only_an_input_constraint_refusal_is_reworded() {
        assert_eq!(
            refused(&Refusal::Unauthenticated),
            None,
            "an authentication refusal is not this service's to word"
        );
        let chosen = refused(&Refusal::Invalid(vec![violation(
            "partNumber",
            ViolationKind::MinValue("1".to_owned()),
        )]))
        .expect("an input-constraint refusal is reworded");
        assert_eq!(
            chosen.code, "ValidationException",
            "the code stays the modelled one, got {:?}",
            chosen.code
        );
    }
}
