// SPDX-License-Identifier: CC0-1.0

//! How the Extension's local interface refuses a request whose MEMBERS are outside the bounds
//! the model declares.
//!
//! This service models `ValidationException` with three members — `message`, `reason` and
//! `errors`, the first two `@required`
//! (`smithy_query(query="shape",shape="ValidationException")`) — and documents the last two as
//! what a client acts on: "The message describes every failure and may change; read reason and
//! errors to act on them". The framework's pre-dispatch renderer gets the status and the error
//! code right, but writes the prose into a `message` key and nothing else, because
//! [`smithy_server_runtime::Refused`] is a code and a message: it cannot carry `reason` or
//! `errors` at all, so a client reading the two members the service tells it to read would find
//! neither.
//!
//! [`FieldConstraints`] closes that gap. Both modelled operations are served through it, and a
//! request whose members break a bound the model declares is answered in the modelled
//! `ValidationException` — `reason` `FIELD_VALIDATION_FAILED`, one `fieldConstraint` entry per
//! member at fault naming the constraint it broke, and a message stating every one of them —
//! before the walk behind it refuses the same request with less.
//!
//! The bounds are the model's own ([`fields_of`]), restated here because a runtime member
//! schema carries the constraint traits of the member rather than the declared RANGE a refusal
//! reports: `errors` reports the whole declared length range beside the length tested, which
//! the framework's own violation does not carry.

use ::regex::Regex;
use ::serde_json::Value;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, Service};

use crate::ops::types::{
    Constraint, FieldConstraint, LengthConstraint, PatternConstraint, TypeConstraint,
    ValidationError, ValidationException, REASON_FIELD_VALIDATION_FAILED,
};

/// The HTTP status a `ValidationException` carries: the `@httpError 400` the model declares on
/// it, restated here because this front serializes the error itself rather than returning it
/// through an operation's error channel.
const VALIDATION_STATUS: u16 = 400;

/// The wire error code of that shape, which is what a client of this interface branches on.
const VALIDATION_CODE: &str = "ValidationException";

/// WHAT a request member is held to, as the model declares it.
#[derive(Debug, Clone, Copy)]
enum Declared {
    /// A string member: the length range its target declares, and the expression it has to
    /// match where the target declares one.
    Text {
        min: i64,
        max: i64,
        pattern: Option<&'static str>,
    },
    /// A map member whose values are bounded strings: how many entries it may carry, and the
    /// length each VALUE is held to. A key's own length is not enforced; see [`fields_of`].
    Entries { max: i64, max_value: i64 },
}

/// ONE member of a request: the name it is addressed by, whether the model requires it, and
/// what it is held to.
#[derive(Debug, Clone, Copy)]
struct Field {
    name: &'static str,
    required: bool,
    declared: Declared,
}

/// The members `operation` takes, in the order the model declares them, and an empty list for
/// an operation this front does not serve.
///
/// The model's own, from
/// `smithy_query(query="closure",operation="GetConfiguration,GetFlag")`: `application` and
/// `environment` target `Identifier` (length 1..64), `configuration` targets
/// `ConfigurationIdentifier` (1..128), `flag` targets `FlagKey` (1..64, pattern
/// `^[a-z][a-zA-Z\d_-]{0,63}$`), and `context` targets `RequestContext`, a map of at most 100
/// entries whose `RequestContextKey` and `RequestContextValue` are each at most 1024
/// characters. Every member but `context` is `@required`.
///
/// The one bound the service does NOT hold a request to is the context KEY's length: a context
/// key past it is served and a variant rule written against such a key is evaluated, so that
/// bound is declarative. The entry count and the context VALUE's length are enforced.
fn fields_of(operation: &str) -> &'static [Field] {
    const APPLICATION: Field = Field {
        name: "application",
        required: true,
        declared: Declared::Text {
            min: 1,
            max: 64,
            pattern: None,
        },
    };
    const ENVIRONMENT: Field = Field {
        name: "environment",
        required: true,
        declared: Declared::Text {
            min: 1,
            max: 64,
            pattern: None,
        },
    };
    const CONFIGURATION: Field = Field {
        name: "configuration",
        required: true,
        declared: Declared::Text {
            min: 1,
            max: 128,
            pattern: None,
        },
    };
    const FLAG: Field = Field {
        name: "flag",
        required: true,
        declared: Declared::Text {
            min: 1,
            max: 64,
            pattern: Some(FLAG_KEY_PATTERN),
        },
    };
    const CONTEXT: Field = Field {
        name: "context",
        required: false,
        declared: Declared::Entries {
            max: 100,
            max_value: 1024,
        },
    };
    match operation {
        "GetConfiguration" => &[APPLICATION, ENVIRONMENT, CONFIGURATION],
        "GetFlag" => &[APPLICATION, ENVIRONMENT, CONFIGURATION, FLAG, CONTEXT],
        _ => &[],
    }
}

/// The expression `FlagKey` declares, as the model writes it.
const FLAG_KEY_PATTERN: &str = r"^[a-z][a-zA-Z\d_-]{0,63}$";

/// Every expression this service's model declares, COMPILED ONCE.
///
/// Compiled off the request path and shared by every request: the expressions are the model's
/// own ([`fields_of`]), so no request can cause one to be compiled and two requests are held to
/// one program. An expression the engine cannot read is absent from the table, which
/// [`matches`] answers as a value it cannot hold against.
static DECLARED_PATTERNS: ::std::sync::LazyLock<Vec<(&'static str, Regex)>> =
    ::std::sync::LazyLock::new(|| {
        [FLAG_KEY_PATTERN]
            .into_iter()
            .filter_map(|pattern| Some((pattern, Regex::new(pattern).ok()?)))
            .collect()
    });

/// Whether `value` matches `pattern`.
///
/// Applied by the maintained regular-expression engine rather than by anything hand-written, so
/// the expression a refusal quotes is the expression that was applied.
fn matches(pattern: &str, value: &str) -> bool {
    DECLARED_PATTERNS
        .iter()
        .find(|(declared, _)| *declared == pattern)
        .is_some_and(|(_, expression)| expression.is_match(value))
}

/// The modelled `ValidationException` for the members of `operation`'s request `body` that are
/// outside what the model declares, or `None` for a request whose members are all within it —
/// and for a body that is not a JSON object at all, which is a failure of the request's FORM
/// rather than of its members and is left to the walk behind this front.
///
/// Every constraint a member breaks contributes ONE entry to `errors` and one clause to
/// `message`, in the order the model declares the members and their constraints.
pub(crate) fn refusal(operation: &str, body: &[u8]) -> Option<ValidationException> {
    let document: Value = ::serde_json::from_slice(body).ok()?;
    let members = document.as_object()?;
    let mut clauses: Vec<String> = Vec::new();
    let mut errors: Vec<ValidationError> = Vec::new();
    for field in fields_of(operation) {
        for (clause, error) in broken(field, members.get(field.name)) {
            clauses.push(clause);
            errors.push(ValidationError::fieldConstraint(error));
        }
    }
    if errors.is_empty() {
        return None;
    }
    Some(ValidationException {
        message: format!(
            "{} validation error{}: {}",
            errors.len(),
            if errors.len() == 1 { "" } else { "s" },
            clauses.join("; ")
        ),
        reason: REASON_FIELD_VALIDATION_FAILED.to_string(),
        errors: Some(errors),
    })
}

/// What `field` breaks, as the clause the message states and the entry `errors` carries — empty
/// for a member that breaks nothing.
///
/// A member the request does not carry at all, or carries as `null`, is absent: the model
/// requires it or it does not. A member that breaks MORE THAN ONE of the constraints its target
/// declares states each of them, because each is something the caller has to put right: the
/// EXPRESSION first, which is the shape the value has to take, and then the LENGTH, which is a
/// bound on it.
fn broken(field: &Field, value: Option<&Value>) -> Vec<(String, FieldConstraint)> {
    let present = match value {
        None | Some(Value::Null) => {
            if !field.required {
                return Vec::new();
            }
            return vec![(
                format!("{} is required", field.name),
                FieldConstraint {
                    field: field.name.to_string(),
                    // "It is omitted for a missing member" (`FieldConstraint$value`).
                    value: None,
                    constraint: Constraint::Required(true),
                },
            )];
        }
        Some(present) => present,
    };
    match field.declared {
        Declared::Text { min, max, pattern } => {
            let Some(text) = present.as_str() else {
                return vec![mistyped(field.name, "string", present)];
            };
            let mut broken = Vec::new();
            if pattern.is_some_and(|pattern| !matches(pattern, text)) {
                let pattern = pattern.unwrap_or_default();
                broken.push((
                    format!("{} must match {pattern}", field.name),
                    FieldConstraint {
                        field: field.name.to_string(),
                        // "The value as sent", which a pattern failure carries — and nothing at
                        // all for a value that is empty, which has nothing to state.
                        value: (!text.is_empty()).then(|| text.to_string()),
                        constraint: Constraint::Pattern(PatternConstraint {
                            pattern: pattern.to_string(),
                        }),
                    },
                ));
            }
            let tested = text.chars().count() as i64;
            if tested < min || tested > max {
                broken.push(outside_length(field.name, Some(min), max, tested));
            }
            broken
        }
        Declared::Entries { max, max_value } => {
            let Some(entries) = present.as_object() else {
                return vec![mistyped(field.name, "map", present)];
            };
            let tested = entries.len() as i64;
            if tested > max {
                return vec![outside_length(field.name, None, max, tested)];
            }
            // An entry is addressed by its key — "a[key] for a map value"
            // (`FieldConstraint$field`) — so a VALUE outside the length its own target declares
            // is reported at that position. The key's own length is left alone, however long it
            // is: the service serves such an entry and evaluates rules against it ([`fields_of`]).
            entries
                .iter()
                .flat_map(|(key, value)| {
                    let at = format!("{}[{key}]", field.name);
                    let mut broken = Vec::new();
                    match value.as_str() {
                        None => broken.push(mistyped(&at, "string", value)),
                        Some(text) => {
                            let length = text.chars().count() as i64;
                            if length > max_value {
                                broken.push(outside_length(&at, None, max_value, length));
                            }
                        }
                    }
                    broken
                })
                .collect()
        }
    }
}

/// The clause and the entry for a value whose LENGTH is outside what the member declares: the
/// whole declared range, and the length tested against it.
///
/// A member that declares a minimum states the range it admits; one bounded only from above
/// states that ceiling. Neither carries the value — "It is omitted for ... a length ...
/// failure" (`FieldConstraint$value`).
fn outside_length(field: &str, min: Option<i64>, max: i64, tested: i64) -> (String, FieldConstraint) {
    let clause = match min {
        Some(min) => format!("{field} length must be from {min} to {max}"),
        None => format!("{field} length must be at most {max}"),
    };
    (
        clause,
        FieldConstraint {
            field: field.to_string(),
            value: None,
            constraint: Constraint::Length(LengthConstraint {
                min,
                max: Some(max),
                tested,
            }),
        },
    )
}

/// The clause and the entry for a value that is not of the TYPE the member targets.
///
/// The value is carried where it has a text rendering of its own — a number or a boolean, which
/// is what a client that wrote one where text belongs sent — and left out for a composite,
/// which has none.
fn mistyped(field: &str, expected: &str, value: &Value) -> (String, FieldConstraint) {
    (
        format!("{field} must be a {expected}"),
        FieldConstraint {
            field: field.to_string(),
            value: match value {
                Value::Number(number) => Some(number.to_string()),
                Value::Bool(flag) => Some(flag.to_string()),
                _ => None,
            },
            constraint: Constraint::Type(TypeConstraint {
                expected: expected.to_string(),
            }),
        },
    )
}

/// Serves the two modelled operations through the refusal above, and hands every request it
/// states nothing about to the generated walk.
pub(crate) struct FieldConstraints;

impl ErasedOperation for FieldConstraints {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r ::aws_smithy_runtime_api::http::Request,
        ctx: &'r ::smithy_server_runtime::OperationContext<'r>,
    ) -> BoxFuture<'r, ::aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            let protocol = svc.definition().wire_protocol(req).protocol();
            let Ok(operation) = protocol.routing_key(req) else {
                return svc.definition().routing_error_response(req);
            };
            if let Some(exception) = refusal(operation, req.body().bytes().unwrap_or_default()) {
                let mut refused = protocol
                    .serialize_error(
                        &exception,
                        &crate::ops::types::SCHEMA_VALIDATION_EXCEPTION,
                        VALIDATION_CODE,
                        VALIDATION_STATUS,
                    )
                    .unwrap_or_else(|error| {
                        svc.definition().framework_error_response(error, req)
                    });
                super::error_class::named_on(&mut refused);
                return refused;
            }
            // Nothing this front states: run the generated deserialize -> validate -> handle ->
            // serialize walk. Reached through the routing table rather than through
            // `override_operation`, which would route straight back here.
            let mut answered = match svc.definition().routing_table().get(operation) {
                Some(op) => op.run(svc, req, ctx).await,
                None => svc.definition().routing_error_response(req),
            };
            // Whatever that walk answered, a failure of this interface names its class in the
            // header a client of it reads one from ([`super::error_class`]).
            super::error_class::named_on(&mut answered);
            answered
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request body of a read that breaks nothing.
    fn within_bounds() -> ::serde_json::Value {
        ::serde_json::json!({
            "application": "my-app",
            "environment": "prod",
            "configuration": "my-flags",
            "flag": "enable_checkout",
        })
    }

    /// One row: what the body states, and the `field`/clause the refusal names — `None` for a
    /// request this front states nothing about.
    struct Row {
        case: &'static str,
        body: ::serde_json::Value,
        field: Option<&'static str>,
    }

    /// RULE: a member outside the length its target declares is refused with the whole declared
    /// range and the length tested, for every member of both operations and at each published
    /// bound.
    #[test]
    fn a_member_outside_its_declared_length_is_refused_with_the_range_and_the_length() {
        // (the member, its declared maximum) — the model's own ranges, each with a minimum of 1.
        let members: &[(&str, usize)] = &[
            ("application", 64),
            ("environment", 64),
            ("configuration", 128),
            ("flag", 64),
        ];
        for (member, max) in members {
            // The bound itself, one past it, and the empty value the minimum refuses.
            for (case, length, refused) in [
                ("the longest value the bound admits", *max, false),
                ("one character past the bound", max + 1, true),
                ("the empty value", 0, true),
            ] {
                let mut body = within_bounds();
                body[*member] = ::serde_json::json!("a".repeat(length));
                let refusal = refusal("GetFlag", body.to_string().as_bytes());
                assert_eq!(
                    refusal.is_some(),
                    refused,
                    "case {member}/{case}: expected the request to be {}, got {refusal:?}",
                    if refused { "refused" } else { "served" }
                );
                let Some(refusal) = refusal else { continue };
                assert_eq!(
                    refusal.reason, REASON_FIELD_VALIDATION_FAILED,
                    "case {member}/{case}: expected the field-validation reason, got {refusal:?}"
                );
                let errors = refusal.errors.as_deref().unwrap_or_default();
                // A member that also declares an expression reports that clause too — a value
                // outside the length is outside the expression as well — so the length clause is
                // the one looked for among them.
                assert!(
                    errors.len() <= 2,
                    "case {member}/{case}: expected at most the expression clause beside the \
                     length one, got {errors:?}"
                );
                let constraint = errors
                    .iter()
                    .find_map(|error| match error {
                        ValidationError::fieldConstraint(constraint)
                            if matches!(constraint.constraint, Constraint::Length(_)) =>
                        {
                            Some(constraint)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| {
                        panic!("case {member}/{case}: expected a length constraint, got {errors:?}")
                    });
                assert_eq!(
                    constraint.field, *member,
                    "case {member}/{case}: expected the member at fault, got {constraint:?}"
                );
                let Constraint::Length(length_constraint) = &constraint.constraint else {
                    panic!("case {member}/{case}: expected a length constraint, got {constraint:?}");
                };
                assert_eq!(
                    (
                        length_constraint.min,
                        length_constraint.max,
                        length_constraint.tested
                    ),
                    (Some(1), Some(*max as i64), length as i64),
                    "case {member}/{case}: expected the declared range and the tested length, \
                     got {length_constraint:?}"
                );
                assert!(
                    refusal
                        .message
                        .starts_with(&format!("{} validation error", errors.len())),
                    "case {member}/{case}: expected the message to count the clauses, got {:?}",
                    refusal.message
                );
                assert!(
                    refusal
                        .message
                        .contains(&format!("{member} length must be from 1 to {max}")),
                    "case {member}/{case}: expected the length clause, got {:?}",
                    refusal.message
                );
                assert!(
                    constraint.value.is_none(),
                    "case {member}/{case}: a length failure carries no value, got {constraint:?}"
                );
            }
        }
    }

    /// RULE: `context` is held to the entry count and to the length of each VALUE the model
    /// declares, an entry is addressed by its own key, and a key's own length is not enforced
    /// however far past the declared bound it reaches.
    #[test]
    fn the_request_context_is_held_to_the_count_and_the_lengths_it_declares() {
        // The published bounds: at most 100 entries, each key and value at most 1024 characters.
        let mut at_the_count = ::serde_json::Map::new();
        for entry in 0..100 {
            at_the_count.insert(format!("k{entry}"), ::serde_json::json!("v"));
        }
        let mut past_the_count = at_the_count.clone();
        past_the_count.insert("one-too-many".to_string(), ::serde_json::json!("v"));
        let rows = vec![
            Row {
                case: "no context at all",
                body: within_bounds(),
                field: None,
            },
            Row {
                case: "an empty context",
                body: {
                    let mut body = within_bounds();
                    body["context"] = ::serde_json::json!({});
                    body
                },
                field: None,
            },
            Row {
                case: "the longest value the bound admits",
                body: {
                    let mut body = within_bounds();
                    body["context"] = ::serde_json::json!({ "tier": "a".repeat(1024) });
                    body
                },
                field: None,
            },
            Row {
                case: "a value one character past the bound",
                body: {
                    let mut body = within_bounds();
                    body["context"] = ::serde_json::json!({ "tier": "a".repeat(1025) });
                    body
                },
                field: Some("context[tier]"),
            },
            Row {
                case: "a key one character past the bound the model declares",
                body: {
                    let mut body = within_bounds();
                    body["context"] = ::serde_json::json!({ "k".repeat(1025): "v" });
                    body
                },
                field: None,
            },
            Row {
                case: "a key twice that bound",
                body: {
                    let mut body = within_bounds();
                    body["context"] = ::serde_json::json!({ "k".repeat(2048): "v" });
                    body
                },
                field: None,
            },
            Row {
                case: "an over-long key carrying an over-long value",
                body: {
                    let mut body = within_bounds();
                    body["context"] =
                        ::serde_json::json!({ "k".repeat(2048): "v".repeat(1025) });
                    body
                },
                field: Some("context"),
            },
            Row {
                case: "as many entries as the bound admits",
                body: {
                    let mut body = within_bounds();
                    body["context"] = Value::Object(at_the_count);
                    body
                },
                field: None,
            },
            Row {
                case: "one entry past the bound",
                body: {
                    let mut body = within_bounds();
                    body["context"] = Value::Object(past_the_count);
                    body
                },
                field: Some("context"),
            },
            Row {
                case: "a context that is not a map",
                body: {
                    let mut body = within_bounds();
                    body["context"] = ::serde_json::json!("tier=beta");
                    body
                },
                field: Some("context"),
            },
        ];
        for row in rows {
            let refusal = refusal("GetFlag", row.body.to_string().as_bytes());
            let Some(field) = row.field else {
                assert!(
                    refusal.is_none(),
                    "case {}: expected the request to be served, got {refusal:?}",
                    row.case
                );
                continue;
            };
            let refusal =
                refusal.unwrap_or_else(|| panic!("case {}: expected a refusal", row.case));
            let errors = refusal.errors.as_deref().unwrap_or_default();
            let named: Vec<&str> = errors
                .iter()
                .map(|error| match error {
                    ValidationError::fieldConstraint(constraint) => constraint.field.as_str(),
                    ValidationError::semanticError(_) => "<semantic>",
                })
                .collect();
            // A value past its own bound is reported at the position its key names; every other
            // row names the member.
            assert!(
                named
                    .iter()
                    .all(|at| *at == field || at.starts_with(&format!("{field}["))),
                "case {}: expected the refusal at {field:?}, got {named:?}",
                row.case
            );
        }
    }

    /// RULE: a flag key inside the declared length but outside the declared expression is
    /// refused against that expression, which the refusal quotes as the model writes it.
    ///
    /// The rows walk each way a key can fall outside `^[a-z][a-zA-Z\d_-]{0,63}$`, beside the
    /// keys it admits.
    #[test]
    fn a_flag_key_outside_the_declared_expression_is_refused_against_it() {
        // (the key, whether the expression admits it)
        let keys: &[(&str, bool)] = &[
            ("enable_checkout", true),
            ("a", true),
            ("mixed_Case-9", true),
            ("Enable", false),
            ("9enable", false),
            ("_enable", false),
            ("-enable", false),
            ("with space", false),
            ("with.dot", false),
            ("with/slash", false),
        ];
        for (key, admitted) in keys {
            let mut body = within_bounds();
            body["flag"] = ::serde_json::json!(key);
            let refusal = refusal("GetFlag", body.to_string().as_bytes());
            assert_eq!(
                refusal.is_none(),
                *admitted,
                "case {key:?}: expected the key to be {}, got {refusal:?}",
                if *admitted { "admitted" } else { "refused" }
            );
            let Some(refusal) = refusal else { continue };
            let errors = refusal.errors.as_deref().unwrap_or_default();
            let [ValidationError::fieldConstraint(constraint)] = errors else {
                panic!("case {key:?}: expected one field constraint, got {errors:?}");
            };
            let Constraint::Pattern(pattern) = &constraint.constraint else {
                panic!("case {key:?}: expected a pattern constraint, got {constraint:?}");
            };
            assert_eq!(
                pattern.pattern, FLAG_KEY_PATTERN,
                "case {key:?}: expected the expression the model declares"
            );
            assert_eq!(
                constraint.value.as_deref(),
                Some(*key),
                "case {key:?}: a pattern failure carries the value as sent"
            );
        }
    }

    /// RULE: a member the model requires is refused as absent when the request does not carry
    /// it, and the operation's OWN member list decides which members are read — `GetConfiguration`
    /// takes no `flag` and no `context`, so a request to it carrying neither is served.
    #[test]
    fn each_operation_is_held_to_the_members_its_own_model_declares() {
        let rows = vec![
            Row {
                case: "GetConfiguration with its three identifiers",
                body: ::serde_json::json!({
                    "application": "my-app",
                    "environment": "prod",
                    "configuration": "my-flags",
                }),
                field: None,
            },
            Row {
                case: "GetConfiguration with no application",
                body: ::serde_json::json!({
                    "environment": "prod",
                    "configuration": "my-flags",
                }),
                field: Some("application"),
            },
            Row {
                case: "GetConfiguration with a null environment",
                body: ::serde_json::json!({
                    "application": "my-app",
                    "environment": Value::Null,
                    "configuration": "my-flags",
                }),
                field: Some("environment"),
            },
            Row {
                case: "GetConfiguration with a numeric configuration",
                body: ::serde_json::json!({
                    "application": "my-app",
                    "environment": "prod",
                    "configuration": 7,
                }),
                field: Some("configuration"),
            },
        ];
        for row in rows {
            let refusal = refusal("GetConfiguration", row.body.to_string().as_bytes());
            match row.field {
                None => assert!(
                    refusal.is_none(),
                    "case {}: expected the request to be served, got {refusal:?}",
                    row.case
                ),
                Some(field) => {
                    let refusal =
                        refusal.unwrap_or_else(|| panic!("case {}: expected a refusal", row.case));
                    let errors = refusal.errors.as_deref().unwrap_or_default();
                    let [ValidationError::fieldConstraint(constraint)] = errors else {
                        panic!("case {}: expected one field constraint, got {errors:?}", row.case);
                    };
                    assert_eq!(
                        constraint.field, field,
                        "case {}: expected the member at fault",
                        row.case
                    );
                }
            }
        }
        // An operation this front does not serve states nothing, whatever its body carries.
        assert!(
            refusal("DescribeSomethingElse", b"{}").is_none(),
            "an operation this front does not serve states no field constraint"
        );
    }

    /// RULE: every member at fault is reported, so the message counts them and names each.
    #[test]
    fn every_member_at_fault_is_reported() {
        let body = ::serde_json::json!({
            "application": "",
            "environment": "prod",
            "configuration": "c".repeat(129),
            "flag": "Enable",
        });
        let refusal = refusal("GetFlag", body.to_string().as_bytes())
            .expect("three members outside their bounds are refused");
        let errors = refusal.errors.as_deref().unwrap_or_default();
        assert_eq!(
            errors.len(),
            3,
            "expected one entry per member at fault, got {errors:?}"
        );
        assert!(
            refusal.message.starts_with("3 validation errors: "),
            "expected the message to count the failures, got {:?}",
            refusal.message
        );
        for member in ["application", "configuration", "flag"] {
            assert!(
                refusal.message.contains(member),
                "expected the message to name {member:?}, got {:?}",
                refusal.message
            );
        }
    }
}
