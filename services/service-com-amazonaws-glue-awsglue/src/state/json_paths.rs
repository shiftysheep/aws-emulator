// SPDX-License-Identifier: CC0-1.0

//! The JSON PATH expressions this service admits where a request names one, and the clause a
//! value outside them is refused with.
//!
//! One statement of that grammar, because it belongs to the kind of VALUE rather than to one
//! member: every path a REST connector's response configuration states — where the result data
//! sits in the answer, and where the error information does — is admitted and refused the same
//! way.
//!
//! WHAT IS STATED HERE AND WHY. The expression this service holds such a value to
//! ([`JSON_PATH_PATTERN`]) is WIDER than the one `JsonPathString` declares
//! (`smithy_query(query="shape",shape="JsonPathString")`, which admits a dot-separated trail
//! under the root and nothing else): the service accepts a BRACKET segment at the root —
//! `$['orders']`, `$[0]` — and the wildcard `*` inside a segment, and a refusal quotes the
//! expression it really applied. The members carrying such a value are therefore taken off the
//! boundary's pattern check (`skip_validation` on `ResponseConfiguration` in
//! `src/ops/types/`) and judged by the operation that reads the configuration, so the grammar a
//! value is ADMITTED against and the one its refusal QUOTES are the same one.

use ::smithy_server_runtime::{Refusal, Violation, ViolationKind};

/// The expression a JSON path member of this service is held to, anchored as the model writes
/// an expression (the anchoring pair is dropped where a clause QUOTES it, the way this service
/// quotes every expression it publishes — `super::glue_stated_pattern`).
///
/// Read against `JsonPathString`'s own expression: the trailing segment class is the model's
/// plus `*`, and the leading `(\[[^\]]+\])*` is the bracket form the model's does not admit, so
/// a path AWS serves — a segment named in brackets, a wildcard over the elements of one — is
/// stored rather than refused.
pub const JSON_PATH_PATTERN: &str = r"^\$(\[[^\]]+\])*(\.[a-zA-Z0-9_.@\[\]\(\)\*-]+)*$";

/// Whether `value` is a JSON path this service admits.
///
/// Compiled once per process and matched with the one regular-expression engine this crate
/// admits and matches under (`regex`), so the grammar stated above is the grammar applied.
#[must_use]
pub fn is_admitted_json_path(value: &str) -> bool {
    static JSON_PATH: ::std::sync::OnceLock<::regex::Regex> = ::std::sync::OnceLock::new();
    JSON_PATH
        .get_or_init(|| {
            ::regex::Regex::new(JSON_PATH_PATTERN).expect("the JSON path expression compiles")
        })
        .is_match(value)
}

/// The constraint refusal a JSON path outside [`is_admitted_json_path`] earns at `member_path`,
/// or `None` for a value the grammar admits.
///
/// AWS's own validation-error envelope over the one clause that fired, naming the value the
/// caller submitted, the member path it was sent at and the expression it had to satisfy —
/// built through the one renderer this service words a constraint clause with
/// (`crate::service::glue_constraint_refusal`), exactly as the sibling checks
/// [`crate::service::hash_string_pattern_refusal`] and
/// [`crate::service::worker_types::worker_type_refusal`] are, so a clause this service states
/// itself reads like one the boundary states for an expression it does apply.
///
/// The value is quoted back under the ceiling every clause of this emulator quotes one under
/// (`service_common::validation::quoted_echo`); the CHECK is always made against the bytes the
/// caller sent.
#[must_use]
pub fn json_path_refusal(member_path: &str, value: &str) -> Option<String> {
    if is_admitted_json_path(value) {
        return None;
    }
    crate::service::glue_constraint_refusal(&Refusal::Invalid(vec![Violation {
        path: member_path.to_string(),
        kind: ViolationKind::Pattern(JSON_PATH_PATTERN.to_string()),
        value: Some(::service_common::validation::quoted_echo(value).into_owned()),
        sensitive: false,
    }]))
    .map(|refused| refused.message)
}
