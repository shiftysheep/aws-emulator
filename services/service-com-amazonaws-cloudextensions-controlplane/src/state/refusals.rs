// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a refusal — the one place each of its modelled errors is built.
//!
//! Three of this service's error shapes say in the model that their `message` is "A short
//! summary that is the same for every" instance of that error, and name the members that
//! carry the details instead: `resourceType`/`identifier` on `ResourceNotFoundException`,
//! `conflict` on `ConflictException`, `reason`/`errors` on `ValidationException`,
//! `resourceType`/`resourceId` on `ServiceQuotaExceededException`. So the summary is a
//! CONSTANT here and the details are built per refusal, which is also what keeps two
//! operations from stating one failure two ways.

use crate::ops::types::*;

/// The summary every `ResourceNotFoundException` of this service carries: the short, fixed
/// sentence AWS words this error class with, identical for every instance ("A short summary
/// that is the same for every ResourceNotFoundException. Read resourceType and identifier
/// for the details."), with the details in `resourceType` and `identifier`.
///
/// It is NOT the shape's `@documentation` sentence: that sentence describes the error class
/// to a reader of the model, while this is the text the service puts on the wire.
pub const RESOURCE_NOT_FOUND_MESSAGE: &str = "Resource cannot be found";

/// The summary every `ConflictException` of this service carries: the short, fixed
/// sentence AWS words this error class with, identical for every instance ("A short summary
/// that is the same for every" one of them), with the detail in `conflict`.
pub const CONFLICT_MESSAGE: &str = "Conflicting request";

/// The summary every `ValidationException` of this service carries: the short, fixed
/// sentence AWS words this error class with ("A short summary that is the same for every
/// ValidationException. Read reason and errors for the details."), with the details in
/// `reason` and `errors`.
pub const VALIDATION_MESSAGE: &str = "Invalid request";

/// The summary every `ServiceQuotaExceededException` of this service carries.
///
/// The shape's own sentence: unlike the three classes above, nothing recorded or documented
/// states a short summary AWS words this class with, and inventing one would put a sentence
/// on the wire that no caller matches.
pub const QUOTA_EXCEEDED_MESSAGE: &str = "The request would exceed a service quota for the account.";

/// The summary every `InternalServerException` of this service carries, the shape's own
/// sentence for the failure it reports.
pub const INTERNAL_SERVER_MESSAGE: &str =
    "The service couldn't process the request because of an internal error. Retry with \
     capped exponential backoff and jitter.";

/// The modelled `InternalServerException` for a request that reached a handler mounted on
/// an engine that holds no store for this service: the one failure on this side of the
/// wire that cannot be answered from state.
pub fn store_unavailable() -> InternalServerException {
    InternalServerException {
        message: INTERNAL_SERVER_MESSAGE.to_string(),
        // Nothing here is rate-limited, so there is no wait to report: "When present, the
        // number of seconds to wait before retrying".
        retry_after_seconds: None,
    }
}

/// The `ValidationExceptionReason` for a request whose fields did not validate: "One or
/// more input fields failed validation."
pub const REASON_FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

// How `resourceType` names each resource class of this service: "The type of resource that
// was not found", named as this API ADDRESSES that resource — the singular of the path
// segment its own collection is served under (`/profiles`, `/profiles/{id}/entries`,
// `/extensions`), which is also the segment of its ARN template. A resource nested under
// another is therefore named by its own segment alone, not by the compound name of the
// shape that declares it.

/// How `resourceType` names a profile, served under `/profiles`.
pub const PROFILE_RESOURCE_TYPE: &str = "Profile";

/// How `resourceType` names a profile entry, served under its profile's `/entries`.
pub const ENTRY_RESOURCE_TYPE: &str = "Entry";

/// How `resourceType` names an extension, served under `/extensions`.
pub const EXTENSION_RESOURCE_TYPE: &str = "Extension";

/// How a conflict names a profile entry as the DEPENDENCY it is about ("The dependency
/// causing the conflict"): the resource as the model declares it
/// (`com.amazonaws.cloudextensions#ProfileEntry`), which is what a caller reconciling a
/// profile's entries matches on. It is not [`ENTRY_RESOURCE_TYPE`]: that member answers
/// which resource a LOOKUP did not find, and names it as the API addresses it.
pub const PROFILE_ENTRY_DEPENDENCY: &str = "ProfileEntry";

/// How `resourceType` names the account a quota is measured over: "such as the account
/// that holds a set of profiles" (`ServiceQuotaExceededException$resourceType`).
pub const ACCOUNT_RESOURCE_TYPE: &str = "Account";

/// The `UpdateStrategy` value under which an entry does NOT adopt a later release: "The
/// update strategy to use when a new extension version is available."
pub const UPDATE_STRATEGY_MANUAL: &str = "MANUAL";

/// The `UpdateStrategy` value under which an entry adopts every later release its selector
/// admits: "Automatically update to newer versions that match the versionSelector."
pub const UPDATE_STRATEGY_AUTOMATIC: &str = "AUTOMATIC";

/// The modelled `ResourceNotFoundException` for an identifier that names no resource of
/// `resource_type`: the constant summary, the type that was not found, and "The identifier
/// that was used in the lookup."
pub fn not_found(resource_type: &str, identifier: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: RESOURCE_NOT_FOUND_MESSAGE.to_string(),
        resource_type: Some(resource_type.to_string()),
        identifier: Some(identifier.to_string()),
    }
}

/// The modelled `ConflictException` for a request giving `field` a `value` that
/// `conflicts_with` already uses: "A field that must be unique has a value another
/// resource already uses."
pub fn duplicate_value(field: &str, value: &str, conflicts_with: &str) -> ConflictException {
    ConflictException {
        message: CONFLICT_MESSAGE.to_string(),
        conflict: Some(Conflict::duplicateValue(DuplicateValueConflict {
            field: field.to_string(),
            value: value.to_string(),
            conflicts_with: Some(conflicts_with.to_string()),
        })),
    }
}

/// The modelled `ConflictException` for a request blocked by the state of a resource it
/// depends on: `dependency` is "The dependency causing the conflict", `identifier` the
/// dependency's own identifier, and `problem` "The problem caused by the dependency's
/// state."
pub fn dependency_state(dependency: &str, identifier: &str, problem: &str) -> ConflictException {
    ConflictException {
        message: CONFLICT_MESSAGE.to_string(),
        conflict: Some(Conflict::dependencyState(DependencyStateConflict {
            dependency: Some(dependency.to_string()),
            identifier: Some(identifier.to_string()),
            // The dependency is in no lifecycle state that explains the refusal: what
            // blocks the request is that it already exists, which `problem` names.
            state: None,
            problem: Some(problem.to_string()),
        })),
    }
}

/// The `problem` code for a second entry binding an extension the profile already has an
/// entry for ("Each profile can have one entry per extension." — the `ProfileEntry`
/// resource).
pub const PROBLEM_EXTENSION_ALREADY_IN_PROFILE: &str = "EXTENSION_ALREADY_IN_PROFILE";

/// The modelled `ValidationException` reporting `errors`, the field-level detail of a
/// request this service refused: the constant summary, the reason a caller branches on, and
/// the errors themselves.
///
/// The ONE place a field-level refusal of this service is assembled, so no operation can
/// answer one without the `reason` the shape requires or without the detail it names.
pub fn validation_failure(errors: Vec<ValidationError>) -> ValidationException {
    ValidationException {
        message: VALIDATION_MESSAGE.to_string(),
        reason: REASON_FIELD_VALIDATION_FAILED.to_string(),
        errors: Some(errors),
    }
}

/// One `FieldConstraint`: `field` is "The path of the field that failed validation, with
/// nested members joined by dots", `constraint` is "The reason why the field's value is
/// invalid", and `value` is "The value the constraint evaluated: the field's value, or its
/// length when the constraint is len" — absent where the member is `@sensitive` or where
/// the refusal is about something other than the value.
pub fn constraint_violation(
    field: &str,
    value: Option<&str>,
    constraint: &str,
) -> FieldConstraint {
    FieldConstraint {
        field: Some(field.to_string()),
        value: value.map(str::to_string),
        constraint: Some(constraint.to_string()),
        constraint_values_from: None,
    }
}

/// The modelled `ValidationException` for one field whose value failed a constraint:
/// `field` is "The path of the field that failed validation, with nested members joined by
/// dots", and `constraint` is "The reason why the field's value is invalid."
///
/// `value` is the field's own value, carried only where the member is not `@sensitive`: a
/// refusal never echoes a value the model marks sensitive.
pub fn field_constraint(field: &str, value: Option<&str>, constraint: &str) -> ValidationException {
    validation_failure(vec![ValidationError::fieldConstraint(constraint_violation(
        field, value, constraint,
    ))])
}

/// The modelled `ValidationException` for "A problem with the request that a single field
/// constraint doesn't describe": `problem` is "An uppercase code naming the problem",
/// `item` "The field or item the problem applies to", and `value` "The value that caused
/// the problem, when there is one" — left out for a value the model marks sensitive.
pub fn semantic_error(problem: &str, item: &str, value: Option<&str>) -> ValidationException {
    validation_failure(vec![ValidationError::semanticError(SemanticError {
        problem: problem.to_string(),
        item: Some(item.to_string()),
        value: value.map(str::to_string),
    })])
}

/// The modelled `ValidationException` reporting ONE `SemanticError` per value in `values`,
/// all of them the same `problem` with the same `item`: a request that fails one semantic
/// rule in several places is refused once, naming each place, because `errors` is "A list of
/// specific field-level validation errors".
///
/// `values` carries "The value that caused the problem" of each error, in the order the
/// service found them.
pub fn semantic_errors<'a>(
    problem: &str,
    item: &str,
    values: impl IntoIterator<Item = &'a str>,
) -> ValidationException {
    validation_failure(
        values
            .into_iter()
            .map(|value| {
                ValidationError::semanticError(SemanticError {
                    problem: problem.to_string(),
                    item: Some(item.to_string()),
                    value: Some(value.to_string()),
                })
            })
            .collect(),
    )
}

/// The `problem` code for an `approve` entry naming a capability the extension version
/// does not declare — the code the model itself gives as an example of one
/// (`SemanticError$problem`: "such as `UNKNOWN_CAPABILITY`").
pub const PROBLEM_UNKNOWN_CAPABILITY: &str = "UNKNOWN_CAPABILITY";

/// The `problem` code for a capability the extension declares as mandatory ("Whether this
/// capability is mandatory for the extension to function") that the request's `approve` does
/// not name: "Capabilities must be explicitly approved by the deployer before the extension
/// can use them", so a binding that approves none of them grants the extension nothing it
/// cannot function without.
pub const PROBLEM_REQUIRED_CAPABILITY_REQUIRES_APPROVAL: &str =
    "REQUIRED_CAPABILITY_REQUIRES_APPROVAL";

/// The `problem` code for a `settings` member naming a setting the extension version does
/// not declare. The submitted settings "will be validated against the extension's
/// settings' definitions" (`CreateProfileEntryOutput$effectiveSettings`), and a setting
/// the schema does not declare has no definition to validate against.
pub const PROBLEM_UNKNOWN_SETTING: &str = "UNKNOWN_SETTING";

/// The `problem` code for an `interfaces` key naming an interface the extension version
/// does not declare. The member is "keyed by the id of an interface the extension
/// declares", so a key that names none configures nothing.
pub const PROBLEM_UNKNOWN_INTERFACE: &str = "UNKNOWN_INTERFACE";

/// The modelled `ServiceQuotaExceededException` for a request that would take
/// `resource_id` past the quota on `resource_type`.
pub fn quota_exceeded(resource_type: &str, resource_id: &str) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: QUOTA_EXCEEDED_MESSAGE.to_string(),
        resource_type: Some(resource_type.to_string()),
        resource_id: Some(resource_id.to_string()),
        // "The service code for quota lookup" is this service's own code, the name its
        // requests are signed with; there is no published quota code to report beside it.
        service_code: Some(super::ARN_NAMESPACE.to_string()),
        quota_code: None,
    }
}

/// The dotted path of the `nextToken` member, as a refusal names it.
pub const NEXT_TOKEN_FIELD: &str = "nextToken";

/// Why a `nextToken` this service did not issue is refused. A continuation token is
/// opaque and meaningful only to the listing that minted it, so the requirement is its
/// provenance, not its shape.
pub const NEXT_TOKEN_CONSTRAINT: &str =
    "must be a pagination token a previous call of this operation returned";

/// The modelled `ValidationException` for a `nextToken` that names no position in the
/// listing replaying it. The token's own text is not echoed: it tells the caller nothing
/// it does not already hold, and the refusal is about where the token came from.
pub fn invalid_next_token() -> ValidationException {
    field_constraint(NEXT_TOKEN_FIELD, None, NEXT_TOKEN_CONSTRAINT)
}

// The ARN-ADDRESSED tagging operations (`/tags/{resourceArn}`, by method) are served by the
// resource-tagging layer in front of this service, and that layer refuses what it can decide
// about a `resourceArn` ITSELF, in its own classes rather than in any shape this model
// declares: it reads the ARN's syntax and its VENDOR first, and only then looks the resource
// up. Every sentence, code and status is the shared one each service answering that layer
// states (`::service_common::tagging_refusal`,
// `::service_common::validation_message::expected_vendor`), so no two of them drift.

/// The refusal that layer answers for a `resourceArn` it will not look anything up for, or
/// `None` for one it will.
///
/// Two things it decides from the value alone, before any resource is resolved:
///
/// * a value it cannot parse as an ARN at all earns its syntax sentence;
/// * an ARN whose VENDOR field names another service earns the sentence naming the vendor
///   expected — this service's own ARN namespace — because such an ARN can name no resource
///   of THIS service however the account changes.
///
/// Both carry that layer's bad-request class and status, which
/// [`crate::scaffolded::Scaffolded::bad_request`] answers them under. An ARN of this vendor
/// is looked up, and a value that resolves to nothing — one past the length any ARN of this
/// service has among them — is [`tagged_resource_not_found`].
pub fn foreign_resource_arn(resource_arn: &str) -> Option<String> {
    match ::service_common::arn::parse(resource_arn) {
        None => Some(::service_common::tagging_refusal::TAG_BAD_REQUEST_MESSAGE.to_string()),
        Some(arn) => (arn.vendor != super::ARN_NAMESPACE).then(|| {
            ::service_common::validation_message::expected_vendor(super::ARN_NAMESPACE)
        }),
    }
}

/// The refusal that layer answers for a `resourceArn` it resolved to no resource of this
/// service.
///
/// Resource-agnostic and value-free: the layer resolved nothing, so it has no resource type
/// to name and echoes no part of the ARN it was handed.
pub fn tagged_resource_not_found() -> ::service_common::tagging_refusal::TaggingRefusal {
    ::service_common::tagging_refusal::TaggingRefusal::not_found()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which `resourceArn` that layer refuses before any lookup, and with which sentence.
    #[test]
    fn the_layer_refuses_only_what_it_decides_from_the_value() {
        let expected_vendor =
            ::service_common::validation_message::expected_vendor(super::super::ARN_NAMESPACE);
        // (case, the value a caller sent, the sentence the layer answers)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a value that is no ARN at all",
                "not-an-arn",
                Some(::service_common::tagging_refusal::TAG_BAD_REQUEST_MESSAGE),
            ),
            (
                "an ARN missing its resource field",
                "arn:aws:cloudextensions:us-west-2:000000000000",
                Some(::service_common::tagging_refusal::TAG_BAD_REQUEST_MESSAGE),
            ),
            (
                "another vendor's resource",
                "arn:aws:s3:::some-bucket",
                Some(&expected_vendor),
            ),
            (
                "another partition's other vendor",
                "arn:aws-cn:lambda:cn-north-1:000000000000:function:f",
                Some(&expected_vendor),
            ),
            (
                "this vendor's profile",
                "arn:aws:cloudextensions:us-west-2:000000000000:profiles/abcdefghij",
                None,
            ),
            (
                // Past the length of any ARN this service mints, and still this vendor's: it
                // is looked up, and the lookup's verdict is the answer.
                "this vendor's ARN, far past the modelled length",
                "arn:aws:cloudextensions:us-west-2:000000000000:profiles/aaaaaaaaaa",
                None,
            ),
        ];
        for (case, value, expected) in rows {
            let refusal = foreign_resource_arn(value);
            assert_eq!(
                refusal.as_deref(),
                *expected,
                "case {case:?}: got {refusal:?}"
            );
            assert!(
                refusal.as_deref().is_none_or(|stated| !stated.contains(value)),
                "case {case:?}: the layer's sentences are fixed text and echo no value, got \
                 {refusal:?}"
            );
        }
    }
}
