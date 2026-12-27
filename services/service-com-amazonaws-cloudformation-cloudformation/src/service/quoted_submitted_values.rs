// SPDX-License-Identifier: CC0-1.0

//! How much of the value it refused a constraint clause of this service QUOTES.
//!
//! ## The rule
//!
//! An AWS constraint message is BUILT FROM THE REQUEST — `1 validation error detected: Value
//! '<value>' at '<member>' failed to satisfy constraint: <requirement>` — so the value it
//! echoes is the value the caller sent, which is the one place the refusal reports the
//! offending input back. The framework's own constraint walk elides a long value into that
//! clause at a flat ceiling sized for the members most models declare
//! (`vendor/smithy-schema-server/src/constraints.rs`), so a member whose own declared maximum
//! is ABOVE that ceiling would be refused with a clause quoting a prefix nobody submitted.
//!
//! This model declares exactly one such member: the `TemplateURL` every operation that takes a
//! template by reference carries (`@length(1..5120)`,
//! `smithy_query(query="shape",shape="TemplateURL")`). A URL refused for its own length is
//! therefore quoted WHOLE, under this service's own per-clause ceiling
//! ([`LARGEST_QUOTED_VALUE_BYTES`]) rather than the shared default — which is what
//! [`::service_common::validation::refusing_violations_with_lists_quoting_up_to`] exists for.
//! The ceiling is a constant of this service and not a function of the request, so no response
//! is sized by the request.
//!
//! Nothing else about the refusal changes: the violations are the framework's own walk's, over
//! the same built input, so this cannot refuse a request the framework would accept; the member
//! paths, the clause order and every requirement are the framework's, restated only where this
//! service states one in its own words ([`super::as_the_service_states_them`]); and the code is
//! the one code its Query API publishes for a refused request.
//!
//! ## Where it is applied
//!
//! Off the ONE collecting walk this service already makes per request
//! ([`super::list_element_refusals`]), which states this ceiling for it: the two choices a
//! service makes about a clause's value half — how much of one value it quotes, and whether a
//! clause stated at a LIST member quotes the whole list — are read out of the same walk rather
//! than out of two.

use ::aws_smithy_schema_server::constraints::Violation;
use ::smithy_server_runtime::Refused;

use super::VALIDATION_REFUSAL_CODE;

/// The largest single value one clause of this service quotes.
///
/// Stated by the SERVICE because this model declares a member above the shared default: a
/// `TemplateURL` may be 5,120 bytes, and a value refused FOR being past that maximum is longer
/// still, so the ceiling sits a bounded multiple above the declared maximum rather than at it —
/// a URL refused for its length is quoted whole, as the clause echoes it. A constant, so the
/// refusal's size does not follow the request's.
pub const LARGEST_QUOTED_VALUE_BYTES: usize = 16 * 1024;

/// The dotted path the validating walk names a `TemplateURL` member at: the lowerCamel
/// spelling every violation path takes.
const TEMPLATE_URL_PATH: &str = "templateURL";

/// The refusal this service states over `violations`, or `None` when none of them is about the
/// member whose value the shared ceiling would elide — which leaves the framework's own answer,
/// and this service's other wordings of it, exactly as they are.
///
/// The violations are handed in already collected under [`LARGEST_QUOTED_VALUE_BYTES`], so the
/// sentence is the framework's own envelope over them and only the ECHO inside it is longer
/// than the shared default would have made it.
pub fn stated(violations: &[Violation]) -> Option<Refused> {
    if !violations
        .iter()
        .any(|violation| violation.path == TEMPLATE_URL_PATH)
    {
        return None;
    }
    let stated = super::as_the_service_states_them(violations);
    Some(Refused {
        // The one code this service's Query API publishes for a refused request, restated
        // because a chosen refusal carries both halves.
        code: VALIDATION_REFUSAL_CODE.to_string(),
        message: ::aws_smithy_schema_server::envelope(&stated)?,
    })
}
