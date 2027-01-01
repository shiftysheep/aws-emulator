// SPDX-License-Identifier: CC0-1.0

//! The service-level rule about the NAME of the entity a create or an update carries, and
//! the sentence a request breaking it is refused with.
//!
//! # The rule
//!
//! A component, a form and a theme are the ENTITIES of this control plane — the model names
//! them so itself: a list reports them under `entities` and bounds its page with
//! `ListEntityLimit`
//! (`smithy_query(query="operation",operation="ListComponents,ListForms,ListThemes",model_path="services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json")`)
//! — and each is named by the `name` member of the payload its create or update carries.
//!
//! An entity name submitted EMPTY is refused by the service's own entity rule, with the one
//! fixed sentence [`EMPTY_ENTITY_NAME`] and nothing of the request in it, rather than by the
//! generic minimum-length constraint the model declares for each of those name shapes
//! (`ComponentName`, `FormName` and `ThemeName` are each `@length` 1..255). The business
//! rule has its own sentence, so it is stated ahead of the constraint document: a client
//! asserting on or displaying it must not be handed an unrelated constraint report.
//!
//! Every OTHER way a name can fail — a name past the declared maximum, a `@required` name
//! left out of the payload altogether — is not this rule: it keeps the refusal this service
//! answers every invalid input value with ([`super::EmulatedService::override_refusal`]).
//! An empty name BESIDE another broken rule is left there too, so no refusal is stated half
//! in one voice and half in the other.

use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::service_common::validation::SubmittedEcho;

/// The sentence an empty entity name is refused with: fixed text in full, naming neither
/// the member nor the value. Recorded behaviour.
pub const EMPTY_ENTITY_NAME: &str = "Entity name cannot be empty";

/// The member of a create or update payload that names the entity, as a violation spells
/// one.
const NAME_MEMBER: &str = "name";

/// Whether `refused` is the empty-entity-name refusal and nothing else: every violation it
/// carries is an empty `name` on the member the request's BODY is bound to.
///
/// `input_schema` decides which member that is, so the model places the payload rather than
/// a list of member names: a `name` nested deeper inside the payload is some other shape's
/// member, and a `name` the request carries outside its body is not the entity's name at
/// all.
pub fn refuses_an_empty_entity_name(
    refused: &[(Violation, SubmittedEcho)],
    input_schema: &Schema,
) -> bool {
    !refused.is_empty()
        && refused
            .iter()
            .all(|(violation, echo)| is_an_empty_entity_name(violation, echo, input_schema))
}

/// Whether one violation is that refusal: a `@length` MINIMUM broken by the `name` member of
/// the body's own shape, with the empty value the caller submitted.
///
/// The minimum is the only class an empty name can break — a name past a maximum is not
/// empty, and an absent one submits no value at all — so the echo is what tells the two
/// apart: a clause about an empty value quotes the empty string.
fn is_an_empty_entity_name(
    violation: &Violation,
    echo: &SubmittedEcho,
    input_schema: &Schema,
) -> bool {
    names_the_entity(violation, input_schema)
        && matches!(violation.kind, ViolationKind::MinLength(_))
        && matches!(echo, SubmittedEcho::Rendered(sent) if sent.is_empty())
}

/// Whether `violation` sits on the member that NAMES the entity: the `name` member of the
/// payload the request's BODY is bound to, and nothing else.
///
/// `input_schema` decides which member the payload is, so the model places it rather than a
/// list of member names: a `name` nested deeper inside the payload is some other shape's
/// member, and a `name` the request carries outside its body is not the entity's name at all.
///
/// Read by the rule above and by the layer that serves a request past the bounds this endpoint
/// does not apply ([`super::unapplied_value_bounds`]), which leaves this member's minimum
/// applied so that an empty name keeps the sentence above.
pub(super) fn names_the_entity(violation: &Violation, input_schema: &Schema) -> bool {
    let mut segments = violation.path.split('.');
    let Some(bound) = segments.next() else {
        return false;
    };
    if segments.next() != Some(NAME_MEMBER) || segments.next().is_some() {
        return false;
    }
    super::request_validation::is_the_whole_body(input_schema, bound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::smithy_server_runtime::Operation;

    /// A violation of `kind` at `path`, paired with `echo`.
    fn violation(path: &str, kind: ViolationKind, echo: SubmittedEcho) -> (Violation, SubmittedEcho) {
        (
            Violation {
                path: path.to_string(),
                kind,
                value: match &echo {
                    SubmittedEcho::Rendered(sent) => Some(sent.clone()),
                    _ => None,
                },
                sensitive: false,
            },
            echo,
        )
    }

    /// An empty `name` at `path`.
    fn empty_name(path: &str) -> (Violation, SubmittedEcho) {
        violation(
            path,
            ViolationKind::MinLength(1),
            SubmittedEcho::Rendered(String::new()),
        )
    }

    /// The input schema of one create and one update of this service, which bind their
    /// payloads to differently named members.
    fn create_theme() -> &'static Schema {
        <crate::ops::create_theme::CreateTheme<engine::InMemoryEngine> as Operation>::INPUT_SCHEMA
    }

    fn update_form() -> &'static Schema {
        <crate::ops::update_form::UpdateForm<engine::InMemoryEngine> as Operation>::INPUT_SCHEMA
    }

    /// One row of the table below: the case, the input schema the violations were found
    /// against, those violations, and whether this rule states them.
    type Row = (
        &'static str,
        &'static Schema,
        Vec<(Violation, SubmittedEcho)>,
        bool,
    );

    /// RULE: an empty entity name on the member the body is bound to is this refusal, and
    /// nothing else is.
    ///
    /// The rows differ along what the rule generalises over: which operation (and so which
    /// payload member) carried it, the DEPTH of the member, the constraint CLASS, whether
    /// the value was empty at all, and a refusal carrying another violation beside it.
    #[test]
    fn only_an_empty_name_on_the_payload_is_the_entity_name_refusal() {
        // (case, the input schema, the violations, whether this rule states them)
        let rows: Vec<Row> = vec![
            (
                "a create's empty entity name",
                create_theme(),
                vec![empty_name("themeToCreate.name")],
                true,
            ),
            (
                "an update's empty entity name",
                update_form(),
                vec![empty_name("updatedForm.name")],
                true,
            ),
            (
                "a name past the declared maximum",
                create_theme(),
                vec![violation(
                    "themeToCreate.name",
                    ViolationKind::MaxLength(255),
                    SubmittedEcho::Rendered("n".repeat(256)),
                )],
                false,
            ),
            (
                "a required name left out of the payload",
                create_theme(),
                vec![violation(
                    "themeToCreate.name",
                    ViolationKind::MissingRequiredMember,
                    SubmittedEcho::Absent,
                )],
                false,
            ),
            (
                "a name nested deeper inside the payload",
                create_theme(),
                vec![empty_name("themeToCreate.values.member.key.name")],
                false,
            ),
            (
                "another empty member of the payload",
                create_theme(),
                vec![empty_name("themeToCreate.values")],
                false,
            ),
            (
                "an empty name on a member the body is not bound to",
                create_theme(),
                vec![empty_name("appId.name")],
                false,
            ),
            (
                "an empty name beside another broken rule",
                create_theme(),
                vec![
                    empty_name("themeToCreate.name"),
                    violation(
                        "appId",
                        ViolationKind::Pattern("^d[a-z0-9]+$".to_string()),
                        SubmittedEcho::Rendered("NotAnAppId".to_string()),
                    ),
                ],
                false,
            ),
            ("no violation at all", create_theme(), Vec::new(), false),
        ];

        for (case, schema, refused, expected) in rows {
            let actual = refuses_an_empty_entity_name(&refused, schema);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the entity-name refusal={expected}, got {actual}"
            );
        }
    }
}
