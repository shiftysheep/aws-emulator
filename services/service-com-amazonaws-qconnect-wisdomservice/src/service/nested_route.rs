// SPDX-License-Identifier: CC0-1.0

//! The stage of this endpoint's front door that decides WHO is calling a route addressing a
//! resource INSIDE another resource, and what it answers a caller it cannot place.
//!
//! A REST front door authorizes the call against the resource its path names before any
//! member-level constraint is evaluated. Where the route addresses something inside a
//! resource — a sub-resource, a sub-collection of one, or an action on one — the identifiers
//! the path carries are what that authorization resolves, so a segment that is no identifier
//! of this service names nothing any permission of this account could cover: the recorded
//! wire answer for such a request is HTTP 401 with the bare `{"message":"Unauthorized"}`
//! body, not the 400 the modelled identifier pattern would state, which the request never
//! reaches. The recordings behind it span a create on a sub-collection, a delete of a
//! sub-resource and the reads of one, each on a different resource family, and each with the
//! parent's segment or the child's off that form.
//!
//! A route that addresses a TOP-LEVEL resource — the item of a collection this endpoint
//! publishes at its root, and the tagging surface that addresses any resource by its whole
//! ARN — is not nested in anything, and its recorded answer to a label outside the form its
//! model declares is the service's own modelled constraint refusal (HTTP 400
//! `ValidationException` with AWS's constraint-violation sentence). So WHICH routes this
//! stage answers for is read off the MODEL — the `@http` URI each operation publishes, and
//! the `@pattern` each of its `@httpLabel` members declares — rather than from a list of
//! operations or of member names, and a route the model gains needs no row here.
//!
//! The status, the body and the one fixed sentence are the shared ones
//! ([`::service_common::front_door::UnauthorizedTarget`], which answers
//! `unauthorized_response`), the fleet's one home for that refusal. `CreateSession` keeps its
//! OWN authorization decision ahead of this stage
//! (`crate::ops::create_session::CreateSessionAuthorization`): that operation models an
//! authorization error, and a label the identifier grammar ADMITS can still name no resource
//! of this account — an ARN of another account or partition — which is the half this stage
//! does not decide.
//!
//! Being named from [`crate::service::EmulatedService::override_operation`] is what makes
//! this a front-DOOR rule rather than a per-handler one: that seam is the only point ahead of
//! the framework walk (deserialize -> validate -> `handle`), so the decision is made before
//! the request is deserialized, before its input is validated and before any handler or body
//! layer runs — exactly where the recorded answer places it. Naming an operation also keeps
//! the request behind the emulator's own signature verification, so a caller the
//! authentication layer cannot verify is still refused ahead of this stage.
//!
//! The Amazon Connect Wisdom view of this SAME endpoint
//! (`services/service-com-amazonaws-wisdom-wisdomservice/src/service/nested_route.rs`) takes
//! the decision from its own copy of this stage, so a client cannot get a different answer
//! depending on which key it addressed.

use ::aws_smithy_schema::Schema;
use ::service_common::front_door::UnauthorizedTarget;
use ::service_common::unapplied_patterns::modelled_pattern_admits;
use ::service_common::validation_message::declared_pattern;
use ::service_common::{path_matches_http_uri, percent_decode_path_label};
use ::smithy_server_runtime::ErasedOperation;

/// Every operation INPUT shape of this service, as the schemas codegen derives from the
/// Smithy model: each one carries its operation's `@http` URI — the route — and the
/// `@pattern` of every `@httpLabel` that route binds.
///
/// ALL of them rather than the ones one recording happens to name: the rule is about the
/// ROUTE, so every route this endpoint publishes is offered to it and the decision below is
/// what separates them. `grep -h 'super::types::.*_INPUT_SCHEMA' src/ops/*.rs` names exactly
/// these, one per operation file.
const INPUT_SCHEMAS: &[&Schema] = {
    use crate::ops::types;

    &[
        types::ACTIVATE_MESSAGE_TEMPLATE_INPUT_SCHEMA,
        types::CREATE_AI_AGENT_INPUT_SCHEMA,
        types::CREATE_AI_AGENT_VERSION_INPUT_SCHEMA,
        types::CREATE_AI_GUARDRAIL_INPUT_SCHEMA,
        types::CREATE_AI_GUARDRAIL_VERSION_INPUT_SCHEMA,
        types::CREATE_AI_PROMPT_INPUT_SCHEMA,
        types::CREATE_AI_PROMPT_VERSION_INPUT_SCHEMA,
        types::CREATE_ASSISTANT_ASSOCIATION_INPUT_SCHEMA,
        types::CREATE_ASSISTANT_INPUT_SCHEMA,
        types::CREATE_CONTENT_ASSOCIATION_INPUT_SCHEMA,
        types::CREATE_CONTENT_INPUT_SCHEMA,
        types::CREATE_KNOWLEDGE_BASE_INPUT_SCHEMA,
        types::CREATE_MESSAGE_TEMPLATE_ATTACHMENT_INPUT_SCHEMA,
        types::CREATE_MESSAGE_TEMPLATE_INPUT_SCHEMA,
        types::CREATE_MESSAGE_TEMPLATE_VERSION_INPUT_SCHEMA,
        types::CREATE_QUICK_RESPONSE_INPUT_SCHEMA,
        types::CREATE_SESSION_INPUT_SCHEMA,
        types::DEACTIVATE_MESSAGE_TEMPLATE_INPUT_SCHEMA,
        types::DELETE_AI_AGENT_INPUT_SCHEMA,
        types::DELETE_AI_AGENT_VERSION_INPUT_SCHEMA,
        types::DELETE_AI_GUARDRAIL_INPUT_SCHEMA,
        types::DELETE_AI_GUARDRAIL_VERSION_INPUT_SCHEMA,
        types::DELETE_AI_PROMPT_INPUT_SCHEMA,
        types::DELETE_AI_PROMPT_VERSION_INPUT_SCHEMA,
        types::DELETE_ASSISTANT_ASSOCIATION_INPUT_SCHEMA,
        types::DELETE_ASSISTANT_INPUT_SCHEMA,
        types::DELETE_CONTENT_ASSOCIATION_INPUT_SCHEMA,
        types::DELETE_CONTENT_INPUT_SCHEMA,
        types::DELETE_IMPORT_JOB_INPUT_SCHEMA,
        types::DELETE_KNOWLEDGE_BASE_INPUT_SCHEMA,
        types::DELETE_MESSAGE_TEMPLATE_ATTACHMENT_INPUT_SCHEMA,
        types::DELETE_MESSAGE_TEMPLATE_INPUT_SCHEMA,
        types::DELETE_QUICK_RESPONSE_INPUT_SCHEMA,
        types::GET_AI_AGENT_INPUT_SCHEMA,
        types::GET_AI_GUARDRAIL_INPUT_SCHEMA,
        types::GET_AI_PROMPT_INPUT_SCHEMA,
        types::GET_ASSISTANT_ASSOCIATION_INPUT_SCHEMA,
        types::GET_ASSISTANT_INPUT_SCHEMA,
        types::GET_CONTENT_ASSOCIATION_INPUT_SCHEMA,
        types::GET_CONTENT_INPUT_SCHEMA,
        types::GET_CONTENT_SUMMARY_INPUT_SCHEMA,
        types::GET_IMPORT_JOB_INPUT_SCHEMA,
        types::GET_KNOWLEDGE_BASE_INPUT_SCHEMA,
        types::GET_MESSAGE_TEMPLATE_INPUT_SCHEMA,
        types::GET_NEXT_MESSAGE_INPUT_SCHEMA,
        types::GET_QUICK_RESPONSE_INPUT_SCHEMA,
        types::GET_RECOMMENDATIONS_INPUT_SCHEMA,
        types::GET_SESSION_INPUT_SCHEMA,
        types::LIST_AI_AGENTS_INPUT_SCHEMA,
        types::LIST_AI_AGENT_VERSIONS_INPUT_SCHEMA,
        types::LIST_AI_GUARDRAILS_INPUT_SCHEMA,
        types::LIST_AI_GUARDRAIL_VERSIONS_INPUT_SCHEMA,
        types::LIST_AI_PROMPTS_INPUT_SCHEMA,
        types::LIST_AI_PROMPT_VERSIONS_INPUT_SCHEMA,
        types::LIST_ASSISTANTS_INPUT_SCHEMA,
        types::LIST_ASSISTANT_ASSOCIATIONS_INPUT_SCHEMA,
        types::LIST_CONTENTS_INPUT_SCHEMA,
        types::LIST_CONTENT_ASSOCIATIONS_INPUT_SCHEMA,
        types::LIST_IMPORT_JOBS_INPUT_SCHEMA,
        types::LIST_KNOWLEDGE_BASES_INPUT_SCHEMA,
        types::LIST_MESSAGES_INPUT_SCHEMA,
        types::LIST_MESSAGE_TEMPLATES_INPUT_SCHEMA,
        types::LIST_MESSAGE_TEMPLATE_VERSIONS_INPUT_SCHEMA,
        types::LIST_MODELS_INPUT_SCHEMA,
        types::LIST_QUICK_RESPONSES_INPUT_SCHEMA,
        types::LIST_SPANS_INPUT_SCHEMA,
        types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        types::NOTIFY_RECOMMENDATIONS_RECEIVED_INPUT_SCHEMA,
        types::PUT_FEEDBACK_INPUT_SCHEMA,
        types::QUERY_ASSISTANT_INPUT_SCHEMA,
        types::REGISTER_ASSISTANT_REPLICA_KEY_INPUT_SCHEMA,
        types::REGISTER_KNOWLEDGE_BASE_REPLICA_KEY_INPUT_SCHEMA,
        types::REMOVE_ASSISTANT_AI_AGENT_INPUT_SCHEMA,
        types::REMOVE_KNOWLEDGE_BASE_TEMPLATE_URI_INPUT_SCHEMA,
        types::RENDER_MESSAGE_TEMPLATE_INPUT_SCHEMA,
        types::RETRIEVE_INPUT_SCHEMA,
        types::SEARCH_CONTENT_INPUT_SCHEMA,
        types::SEARCH_MESSAGE_TEMPLATES_INPUT_SCHEMA,
        types::SEARCH_QUICK_RESPONSES_INPUT_SCHEMA,
        types::SEARCH_SESSIONS_INPUT_SCHEMA,
        types::SEND_MESSAGE_INPUT_SCHEMA,
        types::START_CONTENT_UPLOAD_INPUT_SCHEMA,
        types::START_IMPORT_JOB_INPUT_SCHEMA,
        types::TAG_RESOURCE_INPUT_SCHEMA,
        types::UNTAG_RESOURCE_INPUT_SCHEMA,
        types::UPDATE_AI_AGENT_INPUT_SCHEMA,
        types::UPDATE_AI_GUARDRAIL_INPUT_SCHEMA,
        types::UPDATE_AI_PROMPT_INPUT_SCHEMA,
        types::UPDATE_ASSISTANT_AI_AGENT_INPUT_SCHEMA,
        types::UPDATE_CONTENT_INPUT_SCHEMA,
        types::UPDATE_KNOWLEDGE_BASE_TEMPLATE_URI_INPUT_SCHEMA,
        types::UPDATE_MESSAGE_TEMPLATE_INPUT_SCHEMA,
        types::UPDATE_MESSAGE_TEMPLATE_METADATA_INPUT_SCHEMA,
        types::UPDATE_QUICK_RESPONSE_INPUT_SCHEMA,
        types::UPDATE_SESSION_DATA_INPUT_SCHEMA,
        types::UPDATE_SESSION_INPUT_SCHEMA,
    ]
};

/// How many path segments a route that addresses a TOP-LEVEL resource has: the collection
/// this endpoint publishes at its root, and the item's own identifier
/// (`/assistants/{assistantId}`, `/knowledgeBases/{knowledgeBaseId}`, `/tags/{resourceArn}`).
/// A route with more than these addresses something INSIDE such a resource.
const TOP_LEVEL_RESOURCE_SEGMENTS: usize = 2;

/// A bare identifier of the form this service mints, used to ask a label's declared
/// expression whether it is an identifier grammar at all — whether the label names a resource
/// by its ID.
///
/// It is a PROBE of the model's own expression rather than a value any request carries: the
/// label of a nested route targets one of this model's id shapes, whose expressions admit
/// this form (with or without a version qualifier after it), while the tagging surface's
/// label targets `Arn`, whose expression requires a whole ARN and admits no bare id. So this
/// is what tells a label that names a resource by its identifier from one that names it some
/// other way, without naming either shape.
const A_BARE_IDENTIFIER: &str = "00000000-0000-0000-0000-000000000000";

/// The front door's refusal of a caller it has no resource to authorize, as the one
/// [`ErasedOperation`] this service hands back from its `override_operation` seam for such a
/// request. Stateless: it reads nothing and writes nothing.
static UNAUTHORIZED: UnauthorizedTarget = UnauthorizedTarget;

/// The operation that answers a request on `path` whose nested route names no resource this
/// endpoint can authorize, or `None` for every other request — which is served exactly as it
/// was before this stage existed.
pub fn refusal(path: &str) -> Option<&'static dyn ErasedOperation> {
    names_no_resource_to_authorize(path).then_some(&UNAUTHORIZED as &dyn ErasedOperation)
}

/// Whether `path` is a route addressing a resource inside another whose identifiers it does
/// not carry: at least one of its labels names a resource by its identifier and the segment
/// the request put there is outside the expression the model declares for it.
fn names_no_resource_to_authorize(path: &str) -> bool {
    INPUT_SCHEMAS
        .iter()
        .any(|input_schema| route_identifiers_are_absent(input_schema, path))
}

/// The same question asked of ONE route: the route `input_schema`'s operation publishes.
///
/// `false` for a route the path is not, for a route that addresses a top-level resource, and
/// for one every identifier of which the request carried in the form its model declares —
/// those requests walk on, so the operation still answers a label the model refuses with its
/// own modelled constraint refusal where no resource had to be authorized first.
fn route_identifiers_are_absent(input_schema: &Schema, path: &str) -> bool {
    let Some(template) = input_schema.http().map(|binding| binding.uri()) else {
        return false;
    };
    if segments(route_path(template)).len() <= TOP_LEVEL_RESOURCE_SEGMENTS
        || !path_matches_http_uri(template, path)
    {
        return false;
    }
    carried_identifiers(input_schema, template, path)
        .into_iter()
        .any(|(grammar, carried)| !modelled_pattern_admits(grammar, &carried))
}

/// Every identifier `path` carries for the route `template` binds, as the expression the
/// model declares for that label paired with the segment the request put there.
///
/// A label is read as an identifier when its declared expression admits a bare id
/// ([`A_BARE_IDENTIFIER`]); a label declaring no expression at all, and one whose expression
/// is no identifier grammar, is not one of them. The segment is percent-decoded, because a
/// label addressed by ARN travels with its separators escaped — the same decoding the
/// framework's own `@httpLabel` binding does, so this reads the value the handler would have
/// seen.
fn carried_identifiers(
    input_schema: &Schema,
    template: &str,
    path: &str,
) -> Vec<(&'static str, String)> {
    let mut carried = segments(path).into_iter();
    let mut identifiers = Vec::new();
    for segment in segments(route_path(template)) {
        let Some(value) = carried.next() else {
            break;
        };
        let Some(label) = segment
            .strip_prefix('{')
            .and_then(|label| label.strip_suffix('}'))
        else {
            continue;
        };
        let Some(grammar) = declared_pattern(input_schema, label) else {
            continue;
        };
        if modelled_pattern_admits(grammar, A_BARE_IDENTIFIER) {
            identifiers.push((grammar, percent_decode_path_label(value)));
        }
    }
    identifiers
}

/// The PATH of a route's `@http` URI: a query literal a pattern pins selects between routes
/// sharing a path and binds no label, so it is dropped.
fn route_path(template: &str) -> &str {
    template.split('?').next().unwrap_or(template)
}

/// The `/`-separated segments of a path, read the way the framework's route matcher reads
/// them — leading and trailing `/` ignored, nothing else skipped — so this and
/// [`path_matches_http_uri`] cannot disagree about which segment is which.
fn segments(path: &str) -> Vec<&str> {
    let trimmed = path.trim_matches('/');
    if trimmed.is_empty() {
        Vec::new()
    } else {
        trimmed.split('/').collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An identifier of the form every id label of this model declares.
    const ID: &str = "11111111-1111-1111-1111-111111111111";

    /// RULE: a route that addresses a resource inside another has no resource to authorize
    /// when one of the identifiers its path carries is outside the form the model declares
    /// for it; a route that addresses a top-level resource is judged by the operation's own
    /// input validation instead.
    #[test]
    fn a_nested_route_without_its_identifiers_names_no_resource_to_authorize() {
        // (case, path, whether the front door has no resource to authorize)
        let rows: &[(&str, String, bool)] = &[
            (
                "a sub-collection whose parent is no identifier",
                "/assistants/not-an-id/associations".to_string(),
                true,
            ),
            (
                "a sub-resource whose own segment is no identifier",
                format!("/knowledgeBases/{ID}/quickResponses/not-an-id"),
                true,
            ),
            (
                "a sub-resource whose parent is no identifier",
                format!("/knowledgeBases/not-an-id/quickResponses/{ID}"),
                true,
            ),
            (
                "an action on a nested resource whose parent is no identifier",
                format!("/assistants/not-an-id/sessions/{ID}/recommendations"),
                true,
            ),
            (
                "a message template whose own segment is no identifier",
                format!("/knowledgeBases/{ID}/messageTemplates/not-an-id"),
                true,
            ),
            (
                "a nested route carrying every identifier in its declared form",
                format!("/knowledgeBases/{ID}/quickResponses/{ID}"),
                false,
            ),
            (
                "a top-level resource whose label is no identifier",
                "/assistants/not-an-id".to_string(),
                false,
            ),
            (
                "the tagging route, whose label is a whole ARN rather than an id",
                "/tags/not-an-arn".to_string(),
                false,
            ),
            (
                "a root collection, which carries no label at all",
                "/knowledgeBases".to_string(),
                false,
            ),
            (
                "a path this endpoint binds no route for",
                format!("/assistants/{ID}/nothing-here"),
                false,
            ),
        ];

        for (case, path, expected) in rows {
            assert_eq!(
                names_no_resource_to_authorize(path),
                *expected,
                "case {case:?}: expected names_no_resource_to_authorize({path:?}) to be \
                 {expected}"
            );
        }
    }
}
