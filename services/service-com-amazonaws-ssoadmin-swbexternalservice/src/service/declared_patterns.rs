// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern` this service DECLARES for a member and the boundary cannot APPLY,
//! applied.
//!
//! # The rule
//!
//! A member's `@pattern` is a rule about the REQUEST: a value the expression does not admit
//! is refused as request validation — this service's own clause naming the member and quoting
//! the expression ([`super::refusal`]) — before any rule the operation's own semantics state,
//! and so before anything is resolved or stored. That holds for every expression this model
//! declares.
//!
//! The framework's constraint walk compiles an expression with the `regex` crate and treats
//! one it cannot compile as SATISFIED (`pattern_matches` in
//! `vendor/smithy-schema-server/src/constraints.rs`, read-only from here). That crate has no
//! look-around, so the requirement a member whose expression carries one states reaches no
//! request at all: the value travels into the handler, where it is answered by whatever
//! semantic rule looks at it next — a different requirement, naming a constraint the model
//! does not declare for that member.
//!
//! This module closes that gap for the members this service's handlers hold to their declared
//! expression. The CHECK is the model's own expression text, evaluated by the shared home for
//! it (`service_common::unapplied_patterns::modelled_pattern_admits`, which reads an
//! expression the boundary's engine cannot compile with a look-around-capable one under an
//! explicit step budget, and leaves a value no engine can decide admitted — the framework's
//! own treatment). The WORDING is this service's one clause form, so a value refused here and
//! one refused by the walk read alike.
//!
//! Only the members a handler can reach this way are reached: the walk owns every expression
//! it does compile, and a value is never refused twice for one expression.

/// The ISO-8601 duration FORM a permission set's `SessionDuration` has to take.
///
/// SOURCE: the `Duration` shape's `@pattern`
/// (`smithy_query(query="shape",shape="Duration",model_path="services/service-com-amazonaws-ssoadmin-swbexternalservice/smithy-model/com-amazonaws-ssoadmin-swbexternalservice.json")`),
/// quoted as the model writes it. Its `(?=\d|T\d)` look-ahead — "a designator, and a digit
/// behind it" — is what the boundary's engine cannot compile, which is why this expression
/// is named here at all; the suite below pins it against the model and asserts it is the
/// only expression of this model in that position.
pub const DURATION_PATTERN: &str =
    r"^(-?)P(?=\d|T\d)(?:(\d+)Y)?(?:(\d+)M)?(?:(\d+)([DW]))?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+(?:\.\d+)?)S)?)?$";

/// The member path a clause about a permission-set write's `SessionDuration` names: the
/// framework's own lowerCamel path, which for a top-level member is the member's own name —
/// the same spelling `CreatePermissionSet` and `UpdatePermissionSet` declare it under.
const SESSION_DURATION_MEMBER: &str = "sessionDuration";

/// The refusal `value` earns from the expression `pattern` declares for the member at
/// `member_path`, or `None` when the expression admits it (or when no member was sent).
///
/// The one place a handler of this service holds a value to a declared expression, so every
/// such refusal is the same clause about the member that carried the value.
#[must_use]
pub fn refusal_outside_a_declared_pattern(
    member_path: &str,
    pattern: &'static str,
    value: Option<&str>,
) -> Option<String> {
    let value = value?;
    if ::service_common::unapplied_patterns::modelled_pattern_admits(pattern, value) {
        return None;
    }
    Some(super::refusal::value_outside_declared_pattern(
        member_path,
        pattern,
    ))
}

/// The refusal the `SessionDuration` of a permission-set write earns for being outside the
/// ISO-8601 duration FORM its member declares, or `None` when the form admits it.
///
/// Asked of the REQUEST alone and before every semantic rule of the operation — including the
/// window the span has to fall in (`crate::state::session_duration_refusal`), which is a rule
/// about the span a well-formed value NAMES and cannot be asked of a value that names none.
#[must_use]
pub fn session_duration_form_refusal(session_duration: Option<&str>) -> Option<String> {
    refusal_outside_a_declared_pattern(
        SESSION_DURATION_MEMBER,
        DURATION_PATTERN,
        session_duration,
    )
}

#[cfg(test)]
mod tests {
    use ::serde_json::Value;
    use ::std::collections::BTreeSet;

    use super::*;

    /// The shapes whose `@pattern` this module names, by shape id.
    const NAMED_SHAPES: [&str; 1] = ["com.amazonaws.ssoadmin#Duration"];

    /// This service's own Smithy model. Read at test time rather than embedded: no non-test
    /// build needs the JSON.
    fn model() -> Value {
        let path = ::std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("smithy-model/com-amazonaws-ssoadmin-swbexternalservice.json");
        let text = ::std::fs::read_to_string(&path).expect("this service's own Smithy model");
        ::serde_json::from_str(&text).expect("a Smithy JSON AST model")
    }

    /// The `@pattern` of one shape of the model, as the AST spells the trait.
    fn declared_pattern(shape: &Value) -> Option<&str> {
        shape["traits"]["smithy.api#pattern"].as_str()
    }

    /// GUARD: the expression this module quotes is the model's own, character for character —
    /// so a clause cannot publish an expression the model does not declare.
    #[test]
    fn the_quoted_expression_is_the_models_own() {
        let model = model();
        for id in NAMED_SHAPES {
            let declared = declared_pattern(&model["shapes"][id])
                .unwrap_or_else(|| panic!("case {id:?}: the model declares no @pattern for it"));
            assert_eq!(
                declared, DURATION_PATTERN,
                "case {id:?}: expected the model's own expression {declared:?}, got {:?}",
                DURATION_PATTERN
            );
        }
    }

    /// GUARD on [`NAMED_SHAPES`]: every shape of this model whose expression the boundary
    /// validator cannot compile — and therefore never applies — is one this module names, so
    /// a model that grows another such member fails here rather than silently admitting every
    /// value for it.
    ///
    /// The expressions come from the MODEL rather than from a second hand-written list, and
    /// the question is the one the shared home asks of the boundary's own engine.
    #[test]
    fn every_expression_the_boundary_cannot_apply_is_named_here() {
        let model = model();
        let shapes = model["shapes"].as_object().expect("the model's shapes");
        let mut unapplied: BTreeSet<&str> = BTreeSet::new();
        for (id, shape) in shapes {
            let Some(pattern) = declared_pattern(shape) else {
                continue;
            };
            // The shared home keys its compiled readings by the expression's text, so the
            // text it is asked about outlives the call; a model is read once here.
            let quoted: &'static str = Box::leak(pattern.to_owned().into_boxed_str());
            if !::service_common::unapplied_patterns::applied_at_the_boundary(quoted) {
                unapplied.insert(id);
            }
        }
        let named: BTreeSet<&str> = NAMED_SHAPES.into_iter().collect();
        assert_eq!(
            unapplied, named,
            "expected the expressions the boundary cannot apply to be exactly the ones named \
             here ({named:?}), got {unapplied:?}"
        );
    }

    /// THE RULE over the forms the `Duration` expression generalises over: a value the
    /// expression admits earns no refusal, and one outside it earns the clause naming the
    /// member and the published expression — whatever is wrong with the value.
    #[test]
    fn a_value_outside_the_declared_expression_earns_the_clause() {
        // (case, the value sent, whether the expression admits it)
        let rows: [(&str, &str, bool); 14] = [
            ("an hour in the ISO-8601 form", "PT1H", true),
            ("the longest form, every designator", "P1Y2M3DT4H5M6S", true),
            ("a fractional second", "PT1H0.5S", true),
            ("a week, the W designator", "P1W", true),
            ("the signed form the expression admits", "-PT1H", true),
            ("a zero day component", "P0DT6H", true),
            // The recorded case: an hour with no leading designator.
            ("hours with no leading P", "1H", false),
            ("a designator with no digit behind it", "PT", false),
            ("the designator alone", "P", false),
            ("a bare number of seconds", "3600", false),
            ("the lower-case designators", "pt1h", false),
            ("a duration with trailing text", "PT1H later", false),
            ("a duration with leading space", " PT1H", false),
            ("a sign with no designator", "-1H", false),
        ];

        let expected = format!(
            "Value of input '{SESSION_DURATION_MEMBER}' failed to satisfy constraint: Member \
             must satisfy regular expression pattern: {}",
            DURATION_PATTERN
                .trim_start_matches('^')
                .trim_end_matches('$')
        );
        for (case, value, admitted) in rows {
            let actual = session_duration_form_refusal(Some(value));
            if admitted {
                assert!(
                    actual.is_none(),
                    "case {case:?} ({value:?}): the expression admits it, got {actual:?}"
                );
            } else {
                assert_eq!(
                    actual.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?} ({value:?}): expected {expected:?}, got {actual:?}"
                );
            }
        }
    }

    /// A member the request did not carry states nothing: `SessionDuration` is optional on
    /// both writes that take it.
    #[test]
    fn an_absent_member_earns_no_refusal() {
        let actual = session_duration_form_refusal(None);
        assert!(
            actual.is_none(),
            "an absent SessionDuration earns no refusal, got {actual:?}"
        );
    }
}
