// SPDX-License-Identifier: CC0-1.0

//! The layer ahead of this service's handlers that validates a request's JSON BODY, and
//! how a refusal of a value the request carried somewhere ELSE is answered instead.
//!
//! # The rule
//!
//! Amazon Managed Grafana fronts its control plane with a request validator that checks the
//! request BODY against the operation's schema and refuses a body that fails it with the
//! unmodelled code [`BAD_REQUEST_EXCEPTION`] and the fixed sentence
//! [`INVALID_REQUEST_BODY`] — the sentence names the body because the body is what it read.
//! One class of body is reported rather than named that way: a TAG COLLECTION carrying an
//! entry outside the window the model publishes for it, which that layer refuses in the same
//! class with the framework's constraint-violation REPORT about the collection
//! ([`crate::service::tag_entry_bounds`], over the one report builder this service states such
//! a refusal through).
//! A value the request carries OUTSIDE its body — an `@httpLabel` path segment, an
//! `@httpQuery` parameter, an `@httpHeader` — is not part of what that validator read, so
//! its refusal stays the service's own: the modelled `ValidationException`, carrying the
//! member's own constraint, with this service's sentence for a `@pattern`
//! ([`pattern_refusal`]).
//!
//! That refusal is ANSWERED from the model rather than worded outside it. The shape this
//! model declares for it carries more than a code and a message — `reason` is `@required`,
//! and a `fieldList` names the member at fault, both of which a client reads — so the whole
//! response is serialized from [`crate::ops::types::ValidationException`] through the codec
//! the request is served in ([`uri_refusal`]). It is the one shape every refusal of a
//! member's value this service raises is stated in, whether a handler or this door decided
//! it.
//!
//! Both codes belong to the ENDPOINT rather than to the operation a request addressed: a
//! request is refused by the layer that READ the value, ahead of the code that owns one
//! operation's errors, and a Smithy operation's own `errors` list is not an exhaustive
//! statement of what its endpoint answers. [`BAD_REQUEST_EXCEPTION`] is declared nowhere in
//! this model at all, and [`VALIDATION_EXCEPTION`] is declared by all but two of its
//! operations — see that constant for which two, and why they are refused with it too. What
//! IS a fact about the addressed operation is which half a refused value belongs to, which
//! is the next section.
//!
//! # Why the OPERATION decides, and not the member name
//!
//! Where a value travelled is a fact about the operation that was addressed, not about the
//! member's name: one name can be a body member on one operation and a URI label on
//! another. `CreateWorkspaceApiKey$keyName` is a body member of `POST
//! /workspaces/{workspaceId}/apikeys`, while `DeleteWorkspaceApiKey$keyName` is the
//! `@httpLabel` of `DELETE /workspaces/{workspaceId}/apikeys/{keyName}`, whose request
//! carries no body at all — and `AssociateLicense$grafanaToken` travels in a header.
//! `Service::override_refusal` is handed the violations ALONE — no operation, no request —
//! so it cannot place them, and any list of member names written beside it answers one of
//! the two operations wrongly.
//!
//! None of that placement is this service's to implement: [`::service_common::front_door`]
//! is the fleet's one home for this rule, and the door it hands back reads each violated
//! member's HTTP binding off the input schema of the operation it wraps, so the MODEL
//! decides which half a violation belongs to, per operation. This module holds only the
//! per-service halves — the wording this service states for a refused body, the shape it
//! answers a value refused outside one with, and the table of operations served behind the
//! door.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::service_common::front_door::{FrontDoor, BAD_REQUEST_EXCEPTION, INVALID_REQUEST_BODY};
use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::{
    ErasedOperation, Operation, OperationRoutingTable, Refused, ServerHttpProtocol, Violation,
    ViolationKind,
};
use ::std::sync::Arc;

use crate::ops::types::shared_types::SCHEMA_VALIDATION_EXCEPTION;
use crate::ops::types::ValidationException;

/// The error code this service's own refusal of a value carries (HTTP 400): the
/// `ValidationException` shape its MODEL declares, which is this endpoint's answer whichever
/// operation the refused request addressed.
///
/// The code is the SERVICE's and is not read off the addressed operation's own `errors`
/// list, which in this model is not an exhaustive statement of what that operation answers:
/// two of its twenty-five operations list no `ValidationException`
/// (`smithy_query(query="digest")`) — `DescribeWorkspaceConfiguration`, whose only declared
/// client error is `ResourceNotFoundException`, and `ListWorkspaces`, which lists no client
/// error at all while binding a `maxResults` the model bounds by a `@range` and a `nextToken`
/// it has to refuse when it issued none. `ListWorkspaces` answers that refusal from the
/// modelled shape too, which is what the widening recorded on its error channel
/// (`crate::ops::list_workspaces`) is for; a value refused outside the body is the same
/// refusal, so it carries this code on those two operations as well, and no wording here is
/// keyed to which operation was addressed.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The status that shape declares (`@httpError 400`): this endpoint's answer to a value it
/// read outside the request body and would not honour.
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// How this service's request validator words a BODY it refused: the unmodelled code and
/// the one fixed sentence, which name neither the member nor the value.
///
/// `None` — leaving the request whole to the service behind the door, which refuses it in
/// the modelled `ValidationException` naming each member — when any member the request
/// should have carried was ABSENT. That is not the class this validator has been recorded
/// answering for: its refusal is of a value that was PRESENT and outside a bound the model
/// declares. A body that breaks a class from each side is declined whole, so no refusal is
/// half in one voice and half in the other.
fn body_refusal(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
    let absent = refused
        .iter()
        .any(|(violation, _)| matches!(violation.kind, ViolationKind::MissingRequiredMember));
    (!absent).then(|| Refused {
        code: BAD_REQUEST_EXCEPTION.to_string(),
        message: INVALID_REQUEST_BODY.to_string(),
    })
}

/// How this service's request validator words a BODY it refused, over the whole request: the
/// REPORT the resource-tagging layer states for a tag collection carrying an entry outside the
/// window the model publishes for it ([`crate::service::tag_entry_bounds`]), else the fixed
/// sentence [`body_refusal`] states for every other refused body.
///
/// A report rather than a wording because that layer's clause quotes the whole collection the
/// request carried, which the violations alone cannot state: the walk reports one ENTRY with
/// the one bound it broke. The rule is the SERVICE's — which member a finding is about is read
/// off the request and the model, not from a list of operations — so it is attached to every
/// door of the table.
fn body_report(
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
    _input_schema: &'static Schema,
) -> Option<Refused> {
    crate::service::tag_entry_bounds::tag_entry_refusal(refused, req)
        .or_else(|| body_refusal(refused))
}

/// The modelled `ValidationException` this service states for a value the request carried
/// OUTSIDE its body, or `None` for a refusal this service leaves to the layers behind the
/// door.
///
/// Two classes are stated here, each because this service has been recorded answering it in
/// its own words rather than in the framework's:
///
/// * a value outside the `@pattern` the model declares for the member: `The <member> should
///   satisfy the pattern <pattern>.` — named by the member's own constraint, with the
///   rejected value NOT echoed back, where the framework's multi-service default quotes it.
///   The member is named by its own path, so an element of a query list (`tagKeys.1.member`)
///   is stated as the walk spells it, which is where AWS reports it;
/// * a `licenseType` outside `LicenseType`'s value set: the service speaks about the
///   LICENCE (`crate::state::license_type_invalid`) rather than listing the enum's members,
///   which is the generic member-constraint sentence of a different error class. Only that
///   member is stated this way, because it is the only one whose refusal the service has
///   been recorded wording about the thing the value names.
///
/// Every other bound on such a value — a `@length`, a `@range`, an enumerated value set on
/// any other member, an absent member — keeps the framework's clause, which names the member
/// and the requirement it broke, under the modelled `ValidationException` the service raises
/// for it.
///
/// Each shape is the service's own one statement of that refusal
/// ([`crate::state::value_outside_pattern`], [`crate::state::license_type_invalid`]), so a
/// refusal this door decides and one a handler decides are answered alike: the same
/// sentence, the same `reason` the model marks `@required`, and the same field list naming
/// the member at fault.
fn pattern_refusal(refused: &[(Violation, SubmittedEcho)]) -> Option<ValidationException> {
    refused
        .iter()
        .find_map(|(violation, submitted)| match &violation.kind {
            ViolationKind::Pattern(pattern) => Some(crate::state::value_outside_pattern(
                &violation.path,
                pattern,
            )),
            ViolationKind::EnumValue(_)
                if violation.path == crate::state::LICENSE_TYPE_MEMBER =>
            {
                Some(crate::state::license_type_invalid(
                    &violation.path,
                    refused_value(violation, submitted),
                ))
            }
            _ => None,
        })
}

/// The value the request carried for a refused member, as the walk hands it over.
///
/// The violation's own `value` is the member's value; the echo the door renders is read only
/// where the walk carried none, and an empty string stands for a member whose value this
/// walk did not keep — which is what a sentence naming the requested value has to say when
/// the request named nothing readable.
fn refused_value<'a>(violation: &'a Violation, submitted: &'a SubmittedEcho) -> &'a str {
    if let Some(value) = violation.value.as_deref() {
        return value;
    }
    match submitted {
        SubmittedEcho::Rendered(value) => value.as_str(),
        _ => "",
    }
}

/// How this service ANSWERS a refusal of a value the request carried outside its body: the
/// shape [`pattern_refusal`] states, under the code and the status the model declares for
/// it, or `None` leaving the WHOLE refusal to the layers behind the door — so no answer is
/// half in this service's voice and half in the framework's.
///
/// The response is serialized through the codec the request is SERVED in, so the envelope,
/// the media type and the `x-amzn-errortype` header are the ones every other error of this
/// service carries. A shape that codec could not write at all leaves the request to the
/// layers behind the door rather than dropping the diagnosis: nothing reaches here but this
/// one modelled shape, whose members are two strings and a list of pairs, so the arm is
/// unreachable for a well-formed codec rather than a failure this layer swallows.
fn uri_refusal(
    refused: &[(Violation, SubmittedEcho)],
    protocol: &dyn ServerHttpProtocol,
) -> Option<RtResponse> {
    let answered = pattern_refusal(refused)?;
    protocol
        .serialize_error(
            &answered,
            &SCHEMA_VALIDATION_EXCEPTION,
            VALIDATION_EXCEPTION,
            VALIDATION_EXCEPTION_STATUS,
        )
        .ok()
}

/// Serve `operation` behind this service's identity gate and then its front door, under its
/// own modelled name — the routing key the protocol resolves and the generated table is
/// keyed by, read off the operation rather than spelled again here.
///
/// The gate stands in FRONT of the door because AWS decides authorization at the IAM layer,
/// ahead of the service reading the request at all (see [`crate::service::identity_gate`]):
/// an unauthorized caller reads IAM's sentence rather than a complaint about the body it
/// sent.
fn serve<O: Operation + ErasedOperation + 'static, Eng: Send + Sync + 'static>(
    table: &mut OperationRoutingTable,
    engine: &Arc<Eng>,
    operation: O,
) {
    let door = FrontDoor::reporting(operation, body_report).answering_uri(uri_refusal);
    table.add_operation(
        O::NAME,
        Box::new(crate::service::identity_gate::IdentityGate::new(
            O::NAME,
            Arc::clone(engine),
            door,
        )) as Box<dyn ErasedOperation>,
    );
}

/// Serve `operation` the same way, with the page size taken off the request line it reads:
/// the one listing of this service that answers the whole set it serves whatever
/// `maxResults` names (see [`crate::service::ignored_page_size`]).
fn serve_unpaged<O: Operation + ErasedOperation + 'static, Eng: Send + Sync + 'static>(
    table: &mut OperationRoutingTable,
    engine: &Arc<Eng>,
    operation: O,
) {
    let door = FrontDoor::reporting(operation, body_report).answering_uri(uri_refusal);
    let unpaged = crate::service::ignored_page_size::IgnoredPageSize::new(door);
    table.add_operation(
        O::NAME,
        Box::new(crate::service::identity_gate::IdentityGate::new(
            O::NAME,
            Arc::clone(engine),
            unpaged,
        )) as Box<dyn ErasedOperation>,
    );
}

/// Every modelled operation of this service, each served behind the shared front door and
/// keyed by its own modelled name, so the rule is applied by ONE code path rather than per
/// operation.
///
/// An operation that binds nothing to its body — a read or a delete whose only members are
/// path labels — simply never has a body violation to find, which the door reads off that
/// operation's input schema, so it is served here too and nothing has to decide which
/// operations to list. What the table holds is therefore the service's WHOLE modelled
/// operation set, one [`serve`] call each, whatever a given operation's handler goes on to
/// answer — pinned by `every_modelled_operation_is_served_behind_the_door` below — so a
/// request is refused by the same rule whichever operation it addressed.
pub(super) fn table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    serve(
        &mut table,
        engine,
        crate::ops::associate_license::AssociateLicense::new(Arc::clone(engine)),
    );
    serve(
        &mut table,
        engine,
        crate::ops::create_workspace::CreateWorkspace::new(Arc::clone(engine)),
    );
    serve(
        &mut table,
        engine,
        crate::ops::create_workspace_api_key::CreateWorkspaceApiKey::new(Arc::clone(engine)),
    );
    serve(
        &mut table,
        engine,
        crate::ops::create_workspace_service_account::CreateWorkspaceServiceAccount::new(
            Arc::clone(engine),
        ),
    );
    serve(
        &mut table,
        engine,
        crate::ops::create_workspace_service_account_token::CreateWorkspaceServiceAccountToken::new(
            Arc::clone(engine),
        ),
    );
    serve(
        &mut table,
        engine,
        crate::ops::delete_workspace::DeleteWorkspace::new(Arc::clone(engine)),
    );
    serve(
        &mut table,
        engine,
        crate::ops::delete_workspace_api_key::DeleteWorkspaceApiKey::new(Arc::clone(engine)),
    );
    serve(
        &mut table,
        engine,
        crate::ops::delete_workspace_service_account::DeleteWorkspaceServiceAccount::new(
            Arc::clone(engine),
        ),
    );
    serve(
        &mut table,
        engine,
        crate::ops::delete_workspace_service_account_token::DeleteWorkspaceServiceAccountToken::new(
            Arc::clone(engine),
        ),
    );
    serve(
        &mut table,
        engine,
        crate::ops::describe_workspace::DescribeWorkspace::new(Arc::clone(engine)),
    );
    serve(
        &mut table,
        engine,
        crate::ops::describe_workspace_authentication::DescribeWorkspaceAuthentication::new(
            Arc::clone(engine),
        ),
    );
    serve(
        &mut table,
        engine,
        crate::ops::describe_workspace_configuration::DescribeWorkspaceConfiguration::new(
            Arc::clone(engine),
        ),
    );
    serve(
        &mut table,
        engine,
        crate::ops::disassociate_license::DisassociateLicense::new(Arc::clone(engine)),
    );
    serve(
        &mut table,
        engine,
        crate::ops::list_permissions::ListPermissions::new(Arc::clone(engine)),
    );
    serve(
        &mut table,
        engine,
        crate::ops::list_tags_for_resource::ListTagsForResource::new(Arc::clone(engine)),
    );
    serve_unpaged(
        &mut table,
        engine,
        crate::ops::list_versions::ListVersions::new(Arc::clone(engine)),
    );
    serve(
        &mut table,
        engine,
        crate::ops::list_workspace_service_account_tokens::ListWorkspaceServiceAccountTokens::new(
            Arc::clone(engine),
        ),
    );
    serve(
        &mut table,
        engine,
        crate::ops::list_workspace_service_accounts::ListWorkspaceServiceAccounts::new(Arc::clone(
            engine,
        )),
    );
    serve(
        &mut table,
        engine,
        crate::ops::list_workspaces::ListWorkspaces::new(Arc::clone(engine)),
    );
    serve(
        &mut table,
        engine,
        crate::ops::tag_resource::TagResource::new(Arc::clone(engine)),
    );
    serve(
        &mut table,
        engine,
        crate::ops::untag_resource::UntagResource::new(Arc::clone(engine)),
    );
    serve(
        &mut table,
        engine,
        crate::ops::update_permissions::UpdatePermissions::new(Arc::clone(engine)),
    );
    serve(
        &mut table,
        engine,
        crate::ops::update_workspace::UpdateWorkspace::new(Arc::clone(engine)),
    );
    serve(
        &mut table,
        engine,
        crate::ops::update_workspace_authentication::UpdateWorkspaceAuthentication::new(
            Arc::clone(engine),
        ),
    );
    serve(
        &mut table,
        engine,
        crate::ops::update_workspace_configuration::UpdateWorkspaceConfiguration::new(Arc::clone(
            engine,
        )),
    );
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every operation this service models, by the name the protocol resolves as a routing
    /// key and the table is keyed by. Source: `smithy_query(query="digest")`, whose
    /// `operation_count` is 25 and whose `operations` are these.
    const MODELLED_OPERATIONS: [&str; 25] = [
        "AssociateLicense",
        "CreateWorkspace",
        "CreateWorkspaceApiKey",
        "CreateWorkspaceServiceAccount",
        "CreateWorkspaceServiceAccountToken",
        "DeleteWorkspace",
        "DeleteWorkspaceApiKey",
        "DeleteWorkspaceServiceAccount",
        "DeleteWorkspaceServiceAccountToken",
        "DescribeWorkspace",
        "DescribeWorkspaceAuthentication",
        "DescribeWorkspaceConfiguration",
        "DisassociateLicense",
        "ListPermissions",
        "ListTagsForResource",
        "ListVersions",
        "ListWorkspaceServiceAccountTokens",
        "ListWorkspaceServiceAccounts",
        "ListWorkspaces",
        "TagResource",
        "UntagResource",
        "UpdatePermissions",
        "UpdateWorkspace",
        "UpdateWorkspaceAuthentication",
        "UpdateWorkspaceConfiguration",
    ];

    /// RULE: the door serves this service's WHOLE modelled operation set — every operation
    /// the model declares resolves to an entry under its own modelled name — so nothing
    /// decides per operation whether the body rule applies, and a name the model does not
    /// declare resolves to no entry at all.
    ///
    /// The rows are every operation of the model, which span the halves the module doc
    /// distinguishes: operations that bind members to their body and operations whose only
    /// members are path labels, query parameters or headers.
    #[test]
    fn every_modelled_operation_is_served_behind_the_door() {
        // The table is built over the engine type the operations are generic in, so this
        // row asks only which operations it holds, not what they answer.
        let table = table(&Arc::new(()));

        for operation in MODELLED_OPERATIONS {
            assert!(
                table.get(operation).is_some(),
                "case {operation:?}: the model declares this operation, so the door must serve \
                 it, got no entry under that routing key"
            );
        }

        // A key the model declares no operation under is the framework's "unknown
        // operation" signal, so the table answers for the modelled set and nothing wider.
        for absent in [
            "DescribeWorkspaces",
            "GetWorkspace",
            "createWorkspace",
            "",
        ] {
            assert!(
                table.get(absent).is_none(),
                "case {absent:?}: the model declares no such operation, so the door must hold \
                 no entry under that routing key"
            );
        }
    }

    /// The violations one request broke, as the door hands them to a wording.
    type Refused = Vec<(Violation, SubmittedEcho)>;

    /// One row of the body table: the case, what the body broke, and whether the request
    /// validator words that refusal.
    type BodyRow = (&'static str, Refused, bool);

    /// One row of the outside-the-body table: the case, what the request broke, and the
    /// message and `fieldList` this service's own answer carries for it, if it answers that
    /// refusal itself.
    type UriRow = (
        &'static str,
        Refused,
        Option<(String, Vec<(String, String)>)>,
    );

    /// One violation of `kind` at `path`, as the walk hands it over with the value the
    /// caller sent.
    fn violation(path: &str, kind: ViolationKind) -> (Violation, SubmittedEcho) {
        violation_of(path, kind, "submitted")
    }

    /// One violation of `kind` at `path` whose refused value was `value`, for a refusal
    /// whose sentence names the value the request carried.
    fn violation_of(path: &str, kind: ViolationKind, value: &str) -> (Violation, SubmittedEcho) {
        (
            Violation {
                path: path.to_string(),
                kind,
                value: Some(value.to_string()),
                sensitive: false,
            },
            SubmittedEcho::Rendered(value.to_string()),
        )
    }

    /// RULE: a body carrying a value outside a bound the model declares is refused by the
    /// request validator, and a body MISSING a member is left to the service, which states
    /// each absent member itself.
    ///
    /// The rows span the constraint classes a body member of this model can break — a
    /// `@length` on either side, a `@range` on either side, a `@pattern`, an enumerated
    /// value set — plus absence alone and absence alongside a class the validator does
    /// answer for.
    #[test]
    fn the_request_validator_answers_for_a_value_it_was_sent() {
        // (case, the violations one body broke, whether the validator words the refusal)
        let rows: Vec<BodyRow> = vec![
            (
                "a name past its length maximum",
                vec![violation("keyName", ViolationKind::MaxLength(100))],
                true,
            ),
            (
                "an empty name, below its length minimum",
                vec![violation("name", ViolationKind::MinLength(1))],
                true,
            ),
            (
                "a lifetime past its range maximum",
                vec![violation(
                    "secondsToLive",
                    ViolationKind::MaxValue("2592000".to_string()),
                )],
                true,
            ),
            (
                "a lifetime below its range minimum",
                vec![violation(
                    "secondsToLive",
                    ViolationKind::MinValue("1".to_string()),
                )],
                true,
            ),
            (
                "a workspace name outside its pattern",
                vec![violation(
                    "workspaceName",
                    ViolationKind::Pattern("^[a-zA-Z0-9-._~]{1,255}$".to_string()),
                )],
                true,
            ),
            (
                "a value outside an enumerated type's value set",
                vec![violation(
                    "permissionType",
                    ViolationKind::EnumValue(vec!["CUSTOMER_MANAGED".to_string()]),
                )],
                true,
            ),
            (
                "two values outside their bounds at once",
                vec![
                    violation("keyName", ViolationKind::MaxLength(100)),
                    violation("secondsToLive", ViolationKind::MaxValue("2592000".to_string())),
                ],
                true,
            ),
            (
                "a required member the body leaves out",
                vec![violation("keyRole", ViolationKind::MissingRequiredMember)],
                false,
            ),
            (
                "an absent member beside a value outside its bound",
                vec![
                    violation("keyRole", ViolationKind::MissingRequiredMember),
                    violation("keyName", ViolationKind::MaxLength(100)),
                ],
                false,
            ),
        ];

        for (case, refused, answered) in rows {
            let actual = body_refusal(&refused);
            assert_eq!(
                actual.is_some(),
                answered,
                "case {case:?}: expected the request validator to word this refusal: \
                 {answered}, got {actual:?}"
            );
            if let Some(chosen) = actual {
                assert_eq!(
                    (chosen.code.as_str(), chosen.message.as_str()),
                    (BAD_REQUEST_EXCEPTION, INVALID_REQUEST_BODY),
                    "case {case:?}: expected the validator's own code and sentence"
                );
            }
        }
    }

    /// The `ValidationExceptionReason` this service states for a refused member value.
    /// Source: `smithy_query(query="shape", shape="ValidationExceptionReason")` — the value
    /// set is `["UNKNOWN_OPERATION", "CANNOT_PARSE", "FIELD_VALIDATION_FAILED", "OTHER"]`,
    /// and `ValidationException$reason`, which carries one of them, is `@required`.
    const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

    /// RULE: a value the request carried outside its body keeps the modelled
    /// `ValidationException` — this service's own answer for a `@pattern` and for a
    /// `licenseType` outside its value set, each stated under the `reason` the model marks
    /// `@required` with a field list naming the member at fault, and the framework's clause
    /// for every other class.
    ///
    /// The rows span the URI bindings this service uses (a path label, a query parameter, a
    /// header, an element of a query list), the classes such a value can break, and — for
    /// the licence sentence, whose only variable part is the value — several values the
    /// request's own path segment can carry.
    #[test]
    fn a_value_outside_the_body_is_refused_in_the_modelled_shape() {
        // (case, the violations one request broke, the message and the field list this
        // service's own answer carries)
        let pattern = "^g-[0-9a-f]{10}$";
        let key_name = "^[a-zA-Z0-9-]{1,100}$";
        let stated = |member: &str, expression: &str| {
            Some((
                format!("The {member} should satisfy the pattern {expression}."),
                vec![(
                    member.to_string(),
                    format!("must satisfy the pattern {expression}"),
                )],
            ))
        };
        // The sentence this service states about a licence type it does not offer: fixed
        // text followed by the value the request's own path segment carried.
        let licence = |requested: &str| {
            let sentence = format!("License type requested is invalid. Requested license type: {requested}");
            Some((
                sentence.clone(),
                vec![("licenseType".to_string(), sentence)],
            ))
        };
        // `LicenseType`'s own value set, which a refused value is outside of. Source:
        // `smithy_query(query="shape",shape="LicenseType")` -> ENTERPRISE,
        // ENTERPRISE_FREE_TRIAL.
        let admitted = vec!["ENTERPRISE".to_string(), "ENTERPRISE_FREE_TRIAL".to_string()];
        let rows: Vec<UriRow> = vec![
            (
                "a workspace id label outside its pattern",
                vec![violation(
                    "workspaceId",
                    ViolationKind::Pattern(pattern.to_string()),
                )],
                stated("workspaceId", pattern),
            ),
            (
                "a workspace id QUERY parameter outside the same pattern",
                vec![violation(
                    "workspaceId",
                    ViolationKind::Pattern(pattern.to_string()),
                )],
                stated("workspaceId", pattern),
            ),
            (
                "another member, outside a pattern of its own",
                vec![violation(
                    "keyName",
                    ViolationKind::Pattern(key_name.to_string()),
                )],
                stated("keyName", key_name),
            ),
            (
                "an element of a query list, named by the path the walk spells",
                vec![violation(
                    "tagKeys.1.member",
                    ViolationKind::Pattern(key_name.to_string()),
                )],
                stated("tagKeys.1.member", key_name),
            ),
            (
                "a key name label past its length maximum",
                vec![violation("keyName", ViolationKind::MaxLength(100))],
                None,
            ),
            (
                "a page size past its range maximum",
                vec![violation(
                    "maxResults",
                    ViolationKind::MaxValue("100".to_string()),
                )],
                None,
            ),
            (
                "a tag key in the query list past its length maximum",
                vec![violation("tagKeys.1.member", ViolationKind::MaxLength(128))],
                None,
            ),
            (
                "a header past its length maximum",
                vec![violation("grafanaToken", ViolationKind::MaxLength(36))],
                None,
            ),
            (
                "a licence type outside LicenseType's value set",
                vec![violation_of(
                    "licenseType",
                    ViolationKind::EnumValue(admitted.clone()),
                    "STANDARD",
                )],
                licence("STANDARD"),
            ),
            (
                "another licence type outside that set",
                vec![violation_of(
                    "licenseType",
                    ViolationKind::EnumValue(admitted.clone()),
                    "enterprise",
                )],
                licence("enterprise"),
            ),
            (
                "a licence type whose prefix is an admitted value",
                vec![violation_of(
                    "licenseType",
                    ViolationKind::EnumValue(admitted.clone()),
                    "ENTERPRISE_TRIAL",
                )],
                licence("ENTERPRISE_TRIAL"),
            ),
            (
                "an enumerated member OTHER than the licence type",
                vec![violation_of(
                    "permissionType",
                    ViolationKind::EnumValue(vec!["CUSTOMER_MANAGED".to_string()]),
                    "OPERATOR_MANAGED",
                )],
                None,
            ),
            (
                "a licence type past a length bound rather than outside the set",
                vec![violation("licenseType", ViolationKind::MaxLength(36))],
                None,
            ),
            ("no violation of this half at all", vec![], None),
        ];

        for (case, refused, expected) in rows {
            let actual = pattern_refusal(&refused);
            let stated = actual.as_ref().map(|answered| {
                (
                    answered.message.clone(),
                    answered
                        .field_list
                        .iter()
                        .flatten()
                        .map(|field| (field.name.clone(), field.message.clone()))
                        .collect::<Vec<_>>(),
                )
            });
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            if let Some(answered) = actual {
                assert_eq!(
                    answered.reason, FIELD_VALIDATION_FAILED,
                    "case {case:?}: the shape's @required reason names the class of the \
                     failure, got {:?}",
                    answered.reason
                );
            }
        }
    }
}
