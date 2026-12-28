// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a `clientToken` presented again with a request that is not
//! the one it was recorded for.
//!
//! The rule, from every `clientToken` member's own doc — `CreateConnection`: "A retry
//! with an identical request returns the original connection. A different request
//! returns ValidationException"; `CreateAgentContext`: "The same token with a different
//! request returns ValidationException"; `CreateCurationPolicy` and
//! `UpdateCurationPolicy`: "A token used with different parameters is a
//! ValidationException whose message names `clientToken`". The refusal is 400
//! ValidationException stating the rule, with the member named and NOTHING of the
//! caller's request in the sentence: the token is the value being refused, not part of
//! the text that refuses it.
//!
//! The rows differ along the form of the token (one character, a UUID, the longest the
//! member's `@length` admits, and punctuation its `@pattern` admits) and along the
//! operation that remembers it, so neither the token's shape nor the operation changes
//! the sentence.

use crate::context_wire::{glue_connection_input, mapping, Wire};

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateAgentContextInput, CreateAgentContextOutput, CreateConnectionInput,
    CreateConnectionOutput, CreateCurationPolicyInput, CreateCurationPolicyOutput,
    CREATE_AGENT_CONTEXT_INPUT_SCHEMA, CREATE_CONNECTION_INPUT_SCHEMA,
    CREATE_CURATION_POLICY_INPUT_SCHEMA,
};

/// AWS's sentence for this class on `CreateConnection`, verbatim.
const CONNECTION_REFUSAL: &str =
    "Invalid value for `clientToken`: the clientToken was already used with a different request. \
     Reuse a token only to retry an identical request; send a new token to create a different \
     connection.";

/// The same sentence on `CreateAgentContext`, whose only differing part is what a new
/// token would let the operation do.
const AGENT_CONTEXT_REFUSAL: &str =
    "Invalid value for `clientToken`: the clientToken was already used with a different request. \
     Reuse a token only to retry an identical request; send a new token to create a different \
     agent context.";

/// And on `CreateCurationPolicy`.
const CURATION_POLICY_REFUSAL: &str =
    "Invalid value for `clientToken`: the clientToken was already used with a different request. \
     Reuse a token only to retry an identical request; send a new token to create a different \
     curation policy.";

/// A Cedar policy document, which `policyDocument` requires.
const POLICY_DOCUMENT: &str =
    "permit(principal, action, resource) when { context.entityCount <= 10 };";

/// `ClientToken`'s own `@length` maximum, from
/// `smithy_query(query="shape", shape="ClientToken")`: 1..64.
const LONGEST_TOKEN: usize = 64;

#[tokio::test]
async fn a_token_reused_with_another_request_states_the_rule_and_echoes_nothing() {
    // Every row is a form of the token the member accepts: `ClientToken` is
    // `@length(1..64)` with `@pattern "^[\x21-\x7E]+$"`, printable ASCII without a space.
    let longest = "t".repeat(LONGEST_TOKEN);
    let rows: &[(&str, &str)] = &[
        ("a one-character token", "!"),
        ("a UUID-shaped token", "11111111-2222-3333-4444-555555555555"),
        ("the longest token the member accepts", longest.as_str()),
        ("punctuation the pattern admits", "!#$%&*+/=?^_`{|}~"),
    ];

    for (case, token) in rows {
        let wire = Wire::new();

        // CreateConnection: the retry differs in `name`, a member the token's doc does
        // not exclude from the comparison.
        let connection_request = CreateConnectionInput {
            client_token: Some((*token).to_string()),
            ..glue_connection_input("first-source")
        };
        let connection: CreateConnectionOutput = wire
            .served(
                case,
                "CreateConnection",
                CREATE_CONNECTION_INPUT_SCHEMA,
                &connection_request,
                200,
            )
            .await;
        let (status, code, message) = wire
            .refused(
                case,
                "CreateConnection",
                CREATE_CONNECTION_INPUT_SCHEMA,
                &CreateConnectionInput {
                    name: "second-source".to_string(),
                    ..connection_request.clone()
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationException", CONNECTION_REFUSAL),
            "case {case:?}: CreateConnection must state the rule, got ({status}, {code:?}, \
             {message:?})"
        );
        assert!(
            !message.contains(*token) && !message.contains("second-source"),
            "case {case:?}: the refusal must echo neither the token nor the rejected request, \
             got {message:?}"
        );

        // CreateAgentContext: the retry differs in `description`.
        let agent_context_request = CreateAgentContextInput {
            client_token: Some((*token).to_string()),
            connection_mappings: vec![mapping(&connection.id)],
            ..Default::default()
        };
        let _: CreateAgentContextOutput = wire
            .served(
                case,
                "CreateAgentContext",
                CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
                &agent_context_request,
                200,
            )
            .await;
        let (status, code, message) = wire
            .refused(
                case,
                "CreateAgentContext",
                CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
                &CreateAgentContextInput {
                    description: Some("another request".to_string()),
                    ..agent_context_request.clone()
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationException", AGENT_CONTEXT_REFUSAL),
            "case {case:?}: CreateAgentContext must state the rule, got ({status}, {code:?}, \
             {message:?})"
        );
        assert!(
            !message.contains(*token) && !message.contains("another request"),
            "case {case:?}: the refusal must echo neither the token nor the rejected request, \
             got {message:?}"
        );

        // CreateCurationPolicy: the retry differs in `policyDocument`.
        let policy_request = CreateCurationPolicyInput {
            client_token: Some((*token).to_string()),
            name: "first-policy".to_string(),
            policy_document: POLICY_DOCUMENT.to_string(),
            ..Default::default()
        };
        let _: CreateCurationPolicyOutput = wire
            .served(
                case,
                "CreateCurationPolicy",
                CREATE_CURATION_POLICY_INPUT_SCHEMA,
                &policy_request,
                200,
            )
            .await;
        let (status, code, message) = wire
            .refused(
                case,
                "CreateCurationPolicy",
                CREATE_CURATION_POLICY_INPUT_SCHEMA,
                &CreateCurationPolicyInput {
                    policy_document: "permit(principal, action, resource);".to_string(),
                    ..policy_request.clone()
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationException", CURATION_POLICY_REFUSAL),
            "case {case:?}: CreateCurationPolicy must state the rule, got ({status}, {code:?}, \
             {message:?})"
        );
        assert!(
            !message.contains(*token),
            "case {case:?}: the refusal must not echo the token, got {message:?}"
        );
    }
}

#[tokio::test]
async fn the_refusal_names_the_member_in_its_field_list() {
    // `ValidationException.reason`'s `fieldValidationFailed` requires that "`fieldList`
    // describes them", and the curation-policy docs state the message "names
    // `clientToken`" — so the member the refusal is about is readable from the envelope
    // and not only from the prose.
    let wire = Wire::new();
    let token = "tok-field-list";
    let request = CreateConnectionInput {
        client_token: Some(token.to_string()),
        ..glue_connection_input("first-source")
    };
    let case = "the envelope of a reused token";
    let _: CreateConnectionOutput = wire
        .served(
            case,
            "CreateConnection",
            CREATE_CONNECTION_INPUT_SCHEMA,
            &request,
            200,
        )
        .await;
    let (status, members) = wire
        .refused_members(
            case,
            "CreateConnection",
            CREATE_CONNECTION_INPUT_SCHEMA,
            &CreateConnectionInput {
                name: "second-source".to_string(),
                ..request
            },
        )
        .await;
    assert_eq!(
        (status, members.get("reason").map(String::as_str)),
        (400, Some("fieldValidationFailed")),
        "case {case:?}: expected the field-validation reason, got {members:?}"
    );
    assert_eq!(
        members.get("message").map(String::as_str),
        Some(CONNECTION_REFUSAL),
        "case {case:?}: expected the rule, got {members:?}"
    );
}
