// SPDX-License-Identifier: CC0-1.0

//! How this service states a request BODY it refused for a rule its request schema
//! declares.
//!
//! # The rule
//!
//! IAM Access Analyzer validates a request's JSON body against the operation's modelled
//! input as a SCHEMA, at a layer AHEAD of the code that owns this service's modelled
//! errors, and reports what that validation found as the validator's own bracketed list of
//! findings, each naming the rule the value failed and the value that failed it, with no
//! member path and no error count — rather than in the AWS-wide `N validation error(s)
//! detected: Value '…' at '…' failed to satisfy constraint: …` sentence the layers BEHIND
//! that door state.
//!
//! What is RECORDED of that shape is the refusal of a value outside the set an ENUMERATED
//! member admits, which that layer states as `[instance value ("<submitted>") not found in
//! enum (possible values: ["<v1>","<v2>"])]`, the refusal of a value outside the regular
//! expression a member's `@pattern` declares, stated as
//! `[ECMA 262 regex "<the member's expression>" does not match input string "<submitted>"]`,
//! and the refusal of a body that LACKS a property the operation requires, stated about the
//! OBJECT rather than about one member. In each the value, the property names and the rule
//! come from the request and the model — for the enumerated class, the whole set this service
//! publishes ([`PUBLISHED_ENUM_VALUE_SETS`]). Those are therefore the classes stated here.
//! Every other class keeps the framework's own clause, which names the member a client has to
//! correct, because no recording of this service shows that layer's words for one and a
//! sentence is not invented for it; a recording that shows otherwise is what should add a
//! class, and the sentence it would add is already written beside the ones above.
//!
//! The sentence and the bracketed list are the shared ones
//! ([`::service_common::validation_message`]), so this service cannot word a finding
//! differently from another service handed the same violation, and every variable part comes
//! from the request and from the model.
//!
//! The status (400) and the code (`ValidationException`, which every operation of this model
//! declares for an input it will not accept) are the ones that layer answers with, and the
//! BODY is the MODELLED shape: `message` plus the `@required` `reason`, which the framework's
//! code-and-message refusal channel cannot carry — an SDK deserialising a
//! `ValidationException` without it sees a structurally invalid error, and a client that
//! branches on `reason` cannot classify the failure at all. So this layer answers the whole
//! response ([`answer`]) rather than choosing words inside the framework's envelope. A client
//! branching on the code reads the same code as before.
//!
//! The `x-amzn-errortype` header names that shape the way this service's protocol names one:
//! the error shape's own name alone, which is the token a restJson1 client resolves the shape
//! from, so a client reading the header sees the same token whichever layer refused the call.
//!
//! # What this does NOT word
//!
//! A value the request carries OUTSIDE its body — an `@httpLabel` path segment, an
//! `@httpQuery` parameter — is not a body finding: it is refused behind the door, in the
//! framework's own clause naming the member, which `crate::service`'s refusal seam keeps.
//! WHICH half a member travels in is a property of each operation's input schema (`type` is
//! a body member of `CreateAnalyzer` and a query parameter of `ListAnalyzers`), so the split
//! cannot be made from that seam, which is handed the violations alone with no operation. It
//! is made by the shared front door ([`::service_common::front_door`]), which reads each
//! violated member's HTTP binding off the operation it refused; this module is the one thing
//! that layer leaves to the service: the words.
//!
//! A refusal a HANDLER words — an analyzer name nothing is stored under, a `jobId` this
//! service never minted, a member whose constraints an operation enforces itself so the
//! refusal can carry the modelled `reason` — is not a schema finding either: the request
//! satisfied every rule the schema declares and was refused on this service's own state.
//!
//! ALL OR NOTHING. A refusal carrying one violation this layer states no finding for keeps
//! the framework's whole envelope rather than being reported half in one voice and half in
//! the other, which is why [`answer`] answers `None` for it.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_types::body::SdkBody;
use ::service_common::validation::SubmittedEcho;
use ::service_common::validation_message as message;
use ::smithy_server_runtime::{Violation, ViolationKind};

/// The wire error code of `com.amazonaws.accessanalyzer#ValidationException` — the shape
/// name, which is what an SDK matches a restJson1 error on, and the code the framework's own
/// refusal already names, so the chosen message travels with the code a client was already
/// branching on.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The status `ValidationException` carries (`@httpError 400`).
const REFUSED_STATUS: u16 = 400;

/// The media type this layer writes its own answer in.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The analyzer kinds this service PUBLISHES as the admissible set of `Type`, which is a
/// WIDER set than the shipped model's enum declares (`smithy_query(query="shape",
/// shape="Type")` lists the first six of them): the two internal-access kinds of the second
/// generation are admitted by the live API and enumerated by the resource schema of the
/// CloudFormation type that declares an analyzer, and the refusal of a value outside the set
/// is where this service states the whole of it.
///
/// Listed in the order the refusal states them: the order the model declares its own six in,
/// with the two it does not declare after them.
pub const PUBLISHED_ANALYZER_TYPES: &[&str] = &[
    "ACCOUNT",
    "ORGANIZATION",
    "ACCOUNT_UNUSED_ACCESS",
    "ORGANIZATION_UNUSED_ACCESS",
    "ACCOUNT_INTERNAL_ACCESS",
    "ORGANIZATION_INTERNAL_ACCESS",
    "ACCOUNT_INTERNAL_ACCESS_V2",
    "ORGANIZATION_INTERNAL_ACCESS_V2",
];

/// The enumerated types whose admissible set this service publishes other than the shipped
/// model declares it: one row per type, the model's declared values beside the service's.
///
/// Matched as a SET, so every member targeting the type is stated alike wherever it is
/// carried. Which values a member ADMITS is never decided here: that is the enum the member
/// targets, so a value the shipped enum does not declare is still refused by the validating
/// walk, and this table only decides what the refusal SAYS the service accepts. An
/// enumerated type with no row is stated as the model declares it.
const PUBLISHED_ENUM_VALUE_SETS: &message::StatedEnumValueSets<'static> =
    &[(crate::ops::types::TYPE_VALUES, PUBLISHED_ANALYZER_TYPES)];

/// The findings this layer states for `refused`, the violations of one request's BODY, or
/// `None` when any one of them is a class it states no finding for.
///
/// The list is in the order the validating walk found them, which is the order the
/// operation's input declares its members in — except that the properties ONE object lacks
/// are reported as a single finding, stated where the walk reached the first of them, which
/// is how a JSON Schema reports an object rather than a member
/// ([`message::absent_properties_finding`], over the property names as `input_schema` spells
/// them on the wire).
fn body_findings(
    refused: &[(Violation, SubmittedEcho)],
    input_schema: &Schema,
) -> Option<String> {
    if refused.is_empty() {
        return None;
    }
    let violations: Vec<Violation> = refused
        .iter()
        .map(|(violation, _)| violation.clone())
        .collect();
    let mut findings: Vec<String> = Vec::with_capacity(refused.len());
    let mut stated_objects: Vec<&str> = Vec::new();
    for (violation, echo) in refused {
        if matches!(violation.kind, ViolationKind::MissingRequiredMember) {
            let object = message::enclosing_object_path(&violation.path);
            if stated_objects.contains(&object) {
                continue;
            }
            findings.push(message::absent_properties_finding(
                &violations,
                input_schema,
                object,
            ));
            stated_objects.push(object);
            continue;
        }
        findings.push(finding(violation, echo)?);
    }
    Some(message::bracketed_findings(&findings))
}

/// How this layer answers a body it refused
/// ([`::service_common::front_door::BodyAnswer`]): the status and the error shape that layer
/// answers with, and the MODELLED `ValidationException` as the body — its `message` the
/// findings above, and its `@required` `reason` the field-validation discriminator every
/// member refusal of this service carries.
///
/// `None` leaves the request to the layers behind the door, which refuse it in the
/// framework's own clause.
///
/// The request itself is not read: a finding states the rule the value broke and the value
/// the request carried, and both travel with the violation. `input_schema` is what names an
/// ABSENT property as the body would have carried it.
pub fn answer(
    refused: &[(Violation, SubmittedEcho)],
    _req: &RtRequest,
    input_schema: &'static Schema,
) -> Option<RtResponse> {
    let stated = body_findings(refused, input_schema)?;
    let body = ::serde_json::json!({
        "message": stated,
        "reason": crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED,
    });
    let mut response = RtResponse::new(
        StatusCode::try_from(REFUSED_STATUS).expect("the status is a valid constant"),
        SdkBody::from(::serde_json::to_vec(&body).ok()?),
    );
    response
        .headers_mut()
        .insert("content-type", JSON_MEDIA_TYPE);
    // The shape a restJson1 client resolves the error from: the error shape's own name, the
    // whole of the header's value.
    response.headers_mut().insert(
        ::service_common::error_type_locator::ERROR_TYPE_HEADER,
        VALIDATION_EXCEPTION,
    );
    Some(response)
}

/// The one finding this layer states about `violation`, or `None` for a class it states
/// none about.
///
/// The ENUMERATED and the `@pattern` classes alone, for the reason the module docs give: they
/// are the classes a recording of this service shows that layer's words for. The sentence
/// itself comes from the shared dispatch ([`message::schema_finding`]), so the words are the
/// ones every service's front door states for the same violation — and a value that walk did
/// not render (a member the model marks `@sensitive`) has no finding there either, since a
/// finding quotes the value the request carried.
fn finding(violation: &Violation, echo: &SubmittedEcho) -> Option<String> {
    let published = published(violation);
    if !matches!(
        published.kind,
        ViolationKind::EnumValue(_) | ViolationKind::Pattern(_)
    ) {
        return None;
    }
    message::schema_finding(&published, echo)
}

/// `violation` with its enumerated value set stated as this service publishes one
/// ([`PUBLISHED_ENUM_VALUE_SETS`]).
///
/// Only the values move: the rule the finding reports and the value it quotes keep coming
/// from the one place that writes them, and a violation of any other class comes back
/// untouched.
fn published(violation: &Violation) -> Violation {
    message::in_stated_enum_order(violation, PUBLISHED_ENUM_VALUE_SETS)
}

#[cfg(test)]
mod tests {
    //! The halves of the rule no request can drive through the wire: which classes this
    //! layer answers for at all, that the set this service publishes is the model's own plus
    //! the values it adds — so a published set cannot drift into a list unrelated to the
    //! enum it states — and that only a published set is restated. Every finding a request
    //! CAN reach is pinned over the router in `tests/all/aws_worded_messages.rs`.

    use super::*;

    /// One row of the wording rules below: what it varies, the violations of one body, and
    /// what the answer has to state about them.
    type WordingRow = (&'static str, Vec<(Violation, SubmittedEcho)>, String);

    /// RULE: only the enumerated, the `@pattern` and the absent-required-property classes
    /// are stated in this layer's voice — a refusal carrying a violation of any other class,
    /// and one carrying none at all, keeps the framework's whole envelope rather than being
    /// reported half in each voice.
    #[test]
    fn what_this_layer_has_no_finding_for_is_left_to_the_framework() {
        let kinds = values_of(crate::ops::types::TYPE_VALUES);
        let too_long = Violation {
            kind: ViolationKind::MaxLength(64),
            ..enum_violation("analyzerName", &kinds)
        };
        let unique = Violation {
            kind: ViolationKind::UniqueItems,
            ..enum_violation("archiveRules", &kinds)
        };
        let submitted = SubmittedEcho::Rendered("NOT_A_REAL_TYPE".to_string());
        // (case, the violations of one body)
        let rows: Vec<(&str, Vec<(Violation, SubmittedEcho)>)> = vec![
            ("a body that broke no rule", Vec::new()),
            (
                "a value past a member's length maximum",
                vec![(too_long, SubmittedEcho::Rendered("nope".to_string()))],
            ),
            (
                "an enumerated value beside a violation of another class",
                vec![
                    (enum_violation("type", &kinds), submitted),
                    (unique, SubmittedEcho::Unrendered),
                ],
            ),
        ];

        for (case, refused) in rows {
            let worded = body_findings(&refused, input_schema());
            assert!(
                worded.is_none(),
                "case {case:?}: expected no report, got {worded:?}"
            );
        }
    }

    /// The input schema the absent-property finding names a property off: `CreateAnalyzer`'s,
    /// whose body carries the two members the rows below leave out.
    fn input_schema() -> &'static Schema {
        crate::ops::types::CREATE_ANALYZER_INPUT_SCHEMA
    }

    /// RULE: the classes this layer DOES state are reported as the shared sentence for each,
    /// inside the one bracketed list — the value the request carried, the property names the
    /// body would have carried, and the rule the model declares.
    #[test]
    fn the_classes_this_layer_states_are_reported_in_its_own_words() {
        let kinds = values_of(crate::ops::types::TYPE_VALUES);
        let pattern_expression = "^[^:]*:[^:]*:[^:]*:[^:]*:[^:]*:analyzer/.{1,255}$";
        let pattern = Violation {
            kind: ViolationKind::Pattern(pattern_expression.to_string()),
            ..enum_violation("analyzerArn", &kinds)
        };
        let absent = |member: &str| Violation {
            kind: ViolationKind::MissingRequiredMember,
            ..enum_violation(member, &kinds)
        };
        // (case, the violations of one body, the message the answer has to state)
        let rows: Vec<WordingRow> = vec![
            (
                "a value outside a member's pattern",
                vec![(pattern, SubmittedEcho::Rendered("not-an-arn".to_string()))],
                format!(
                    "[ECMA 262 regex \"{pattern_expression}\" does not match input string \
                     \"not-an-arn\"]"
                ),
            ),
            (
                "a value outside an enumerated member's set",
                vec![(
                    enum_violation("type", &kinds),
                    SubmittedEcho::Rendered("NOT_A_REAL_TYPE".to_string()),
                )],
                message::bracketed_findings(&[message::enum_value_not_found(
                    "NOT_A_REAL_TYPE",
                    PUBLISHED_ANALYZER_TYPES,
                )]),
            ),
            (
                "a body lacking one property the operation requires",
                vec![(absent("type"), SubmittedEcho::Absent)],
                message::bracketed_findings(&[message::missing_required_properties(&["type"])]),
            ),
            (
                "a body lacking two, reported as ONE finding about the object",
                vec![
                    (absent("analyzerName"), SubmittedEcho::Absent),
                    (absent("type"), SubmittedEcho::Absent),
                ],
                message::bracketed_findings(&[message::missing_required_properties(&[
                    "analyzerName",
                    "type",
                ])]),
            ),
        ];

        for (case, refused, expected) in rows {
            let stated = body_findings(&refused, input_schema());
            assert_eq!(
                stated.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// One row of the published-set rule: an enumerated type, the values the model declares
    /// for it, the values this service admits beyond them, and the set it publishes.
    struct PublishedRow {
        case: &'static str,
        declared: &'static [&'static str],
        added: &'static [&'static str],
        published: &'static [&'static str],
    }

    /// RULE: a published value set holds every value the model declares for that type, plus
    /// the ones this service admits beyond the shipped enum — never fewer, and nothing
    /// unrelated.
    #[test]
    fn a_published_value_set_holds_the_values_the_model_declares() {
        let rows = [PublishedRow {
            case: "the analyzer kinds",
            declared: crate::ops::types::TYPE_VALUES,
            added: &[
                "ACCOUNT_INTERNAL_ACCESS_V2",
                "ORGANIZATION_INTERNAL_ACCESS_V2",
            ],
            published: PUBLISHED_ANALYZER_TYPES,
        }];

        for PublishedRow {
            case,
            declared,
            added,
            published,
        } in rows
        {
            for value in declared.iter().chain(added) {
                assert!(
                    published.contains(value),
                    "case {case:?}: expected the published set to hold {value:?}, got \
                     {published:?}"
                );
            }
            let expected = declared.len() + added.len();
            assert_eq!(
                published.len(),
                expected,
                "case {case:?}: expected {expected} published values, got {published:?}"
            );
        }
    }

    /// RULE: the table is reached by the value SET the violation carries, so a refusal of
    /// `Type` is restated as the published set however the schema presented it — and a
    /// violation of an enumerated type this service publishes no other set of is returned
    /// untouched.
    #[test]
    fn only_a_published_set_is_restated() {
        let orders: Vec<String> = values_of(crate::ops::types::ORDER_BY_VALUES);
        // (case, the violation handed over, the value set the finding has to state)
        let rows: Vec<(&str, Violation, Vec<String>)> = vec![
            (
                "a kind outside the set `Type` admits",
                enum_violation("type", &values_of(crate::ops::types::TYPE_VALUES)),
                values_of(PUBLISHED_ANALYZER_TYPES),
            ),
            (
                "an enumerated type this service publishes no other set of",
                enum_violation("sort.orderBy", &orders),
                orders.clone(),
            ),
        ];

        for (case, violation, expected) in rows {
            let restated = published(&violation);
            let ViolationKind::EnumValue(stated) = &restated.kind else {
                panic!("case {case:?}: expected an enum violation, got {restated:?}");
            };
            assert_eq!(
                stated, &expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// One modelled value set as the validating walk carries it.
    fn values_of(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    /// One violation of the enumerated set `permitted` at `path`, as that walk reports one.
    fn enum_violation(path: &str, permitted: &[String]) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::EnumValue(permitted.to_vec()),
            value: None,
            sensitive: false,
        }
    }
}
