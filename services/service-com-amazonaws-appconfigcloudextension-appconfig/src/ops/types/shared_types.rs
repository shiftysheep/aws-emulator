// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached by more than one operation: the modelled failures both
//! reads of the Extension's cache answer with, and the one wording each of them has.
//!
//! Each structure/union is declared exactly once across this service's `types/`
//! modules, and `types/mod.rs` re-exports them all.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-appconfigcloudextension-appconfig.json");

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#ValidationException")]
#[derive(Debug, Clone, Default)]
pub struct ValidationException {
    pub message: String,
    pub reason: String,
    pub errors: Option<Vec<ValidationError>>,
}

#[smithy_macros::smithy(union_for = "com.amazonaws.appconfigcloudextension#ValidationError")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum ValidationError {
    fieldConstraint(FieldConstraint),
    semanticError(SemanticError),
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#SemanticError")]
#[derive(Debug, Clone, Default)]
pub struct SemanticError {
    pub problem: String,
    pub item: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#FieldConstraint")]
#[derive(Debug, Clone)]
pub struct FieldConstraint {
    pub field: String,
    pub value: Option<String>,
    pub constraint: Constraint,
}

#[smithy_macros::smithy(union_for = "com.amazonaws.appconfigcloudextension#Constraint")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum Constraint {
    Required(bool),
    Type(TypeConstraint),
    Length(LengthConstraint),
    Range(RangeConstraint),
    Pattern(PatternConstraint),
    Enum(EnumConstraint),
    Union(bool),
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#TypeConstraint")]
#[derive(Debug, Clone, Default)]
pub struct TypeConstraint {
    pub expected: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#LengthConstraint")]
#[derive(Debug, Clone, Default)]
pub struct LengthConstraint {
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub tested: i64,
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#RangeConstraint")]
#[derive(Debug, Clone, Default)]
pub struct RangeConstraint {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#PatternConstraint")]
#[derive(Debug, Clone, Default)]
pub struct PatternConstraint {
    pub pattern: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#EnumConstraint")]
#[derive(Debug, Clone, Default)]
pub struct EnumConstraint {
    pub allowed: Vec<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.appconfigcloudextension#InternalServerException")]
#[derive(Debug, Clone, Default)]
pub struct InternalServerException {
    pub message: String,
}

/// The values `ValidationExceptionReason` accepts on the wire.
pub const VALIDATION_EXCEPTION_REASON_VALUES: &[&str] =
    &["FIELD_VALIDATION_FAILED", "CANNOT_PARSE", "UNKNOWN_OPERATION"];

/// The reason a refusal of a request's own members carries: one or more members
/// failed validation, or the request was refused for a reason named in `errors`.
pub const REASON_FIELD_VALIDATION_FAILED: &str = VALIDATION_EXCEPTION_REASON_VALUES[0];

/// The `SemanticError::problem` of a request naming a configuration the Extension holds
/// nothing for, as `ValidationException` itself documents its `errors` member ("A
/// configuration or flag that doesn't exist is a semanticError with problem
/// RESOURCE_NOT_FOUND or FLAG_NOT_FOUND").
pub const PROBLEM_RESOURCE_NOT_FOUND: &str = "RESOURCE_NOT_FOUND";

/// The `SemanticError::problem` of a request naming a flag the cached configuration
/// profile does not configure; see [`PROBLEM_RESOURCE_NOT_FOUND`].
pub const PROBLEM_FLAG_NOT_FOUND: &str = "FLAG_NOT_FOUND";

/// The `SemanticError::problem` of a flag read of a configuration that cannot hold flags
/// at all — a different failure from [`PROBLEM_FLAG_NOT_FOUND`], which is a profile that
/// holds flags and none under the key asked for. `problem` is "An UPPER_SNAKE code for
/// what was wrong" and an open string, so the set is not closed by the model.
pub const PROBLEM_FLAG_UNREADABLE: &str = "FLAG_UNREADABLE";

/// The input member a flag refusal is about.
const FLAG_MEMBER: &str = "flag";

/// The modelled `ValidationException` (HTTP 400) for a triple the Extension's cache
/// holds no configuration for — the refusal BOTH reads answer, so neither can word it
/// differently from the other.
///
/// The Extension serves what its poll of AWS AppConfig put in its cache, so a read it
/// holds nothing for is refused with what that service answers the poll: `item` is the
/// RESOURCE AppConfig reports it does not hold — the level of the hierarchy, or the
/// deployment that would have put a configuration into the environment — and `message`
/// is that refusal's own wording. No `value`: what is missing is a resource AppConfig
/// does not hold rather than a member of the request, and `value` is "the value the
/// problem concerns".
pub fn unserved_configuration(resource: &str, message: &str) -> ValidationException {
    ValidationException {
        message: message.to_string(),
        reason: REASON_FIELD_VALIDATION_FAILED.to_string(),
        errors: Some(vec![ValidationError::semanticError(SemanticError {
            problem: PROBLEM_RESOURCE_NOT_FOUND.to_string(),
            item: Some(resource.to_string()),
            value: None,
        })]),
    }
}

/// The modelled `ValidationException` (HTTP 400) for a flag a cached configuration that
/// DOES hold flags does not configure. A configuration that holds no flag document at all
/// is [`flag_unreadable`] instead.
///
/// A SEMANTIC failure rather than one of the request's form: the key is a flag key the
/// model admits and the configuration simply configures no flag under it, so the message
/// states exactly that — fixed text naming the thing that was not found and the thing it
/// was looked for in, with the flag key and the configuration profile taken from the
/// request — and the failure travels in `errors` as the `semanticError` the shape
/// documents for it ("A configuration or flag that doesn't exist is a semanticError with
/// problem RESOURCE_NOT_FOUND or FLAG_NOT_FOUND").
pub fn no_such_flag(configuration: &str, flag: &str) -> ValidationException {
    ValidationException {
        message: format!("flag '{flag}' not found in configuration '{configuration}'"),
        reason: REASON_FIELD_VALIDATION_FAILED.to_string(),
        errors: Some(vec![ValidationError::semanticError(SemanticError {
            problem: PROBLEM_FLAG_NOT_FOUND.to_string(),
            item: Some(FLAG_MEMBER.to_string()),
            value: Some(flag.to_string()),
        })]),
    }
}

/// The modelled `ValidationException` (HTTP 400) for a flag read of a configuration whose
/// content is not a flag document at all, whatever that content happens to hold.
///
/// A different failure from [`no_such_flag`], and the one a client has to act on
/// differently: a profile that holds no flags under the key asked for is put right by
/// fixing the key or configuring the flag, while a profile that cannot hold flags is put
/// right by deploying one of a configuration type that can — which is why the message
/// names that remediation. Fixed text with the flag key and the configuration profile
/// taken from the request, and the failure travels in `errors` as
/// [`PROBLEM_FLAG_UNREADABLE`].
pub fn flag_unreadable(configuration: &str, flag: &str) -> ValidationException {
    ValidationException {
        message: format!(
            "unable to read flag '{flag}' from configuration '{configuration}'; use a \
             configuration type that supports flags (e.g. AWS.AppConfig.FeatureFlags)"
        ),
        reason: REASON_FIELD_VALIDATION_FAILED.to_string(),
        errors: Some(vec![ValidationError::semanticError(SemanticError {
            problem: PROBLEM_FLAG_UNREADABLE.to_string(),
            item: Some(FLAG_MEMBER.to_string()),
            value: Some(flag.to_string()),
        })]),
    }
}

/// What the Extension says when its own cache cannot be reached at all: the modelled
/// `InternalServerException` (HTTP 500), whose shape documents it as "An unexpected
/// internal error occurred. Retry the request."
///
/// Fixed text that carries nothing from the request — the request is not what went
/// wrong. Reached only when this service's store is absent from the engine the
/// operation was constructed with, which no client can cause.
pub const CACHE_UNREACHABLE_MESSAGE: &str =
    "The Extension's configuration cache is unavailable. Retry the request.";

/// The modelled `InternalServerException` for a cache that cannot be read; see
/// [`CACHE_UNREACHABLE_MESSAGE`].
pub fn cache_unreachable() -> InternalServerException {
    InternalServerException {
        message: CACHE_UNREACHABLE_MESSAGE.to_string(),
    }
}
