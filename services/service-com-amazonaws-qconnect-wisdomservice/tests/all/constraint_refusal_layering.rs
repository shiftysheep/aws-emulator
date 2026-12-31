// SPDX-License-Identifier: CC0-1.0

//! WHICH layer of this endpoint states a constraint its request body breaks, and how that
//! statement renders the value it is about — driven over HTTP through the same router the
//! production emulator mounts.
//!
//! Three rules, each the generalisation of one recorded refusal:
//!
//! * RULE 1 — for the quick-response SEARCH and the message-template CREATE, a value in the
//!   body outside a modelled `@length` bound is refused by the operation's own modelled
//!   `ValidationException` carrying AWS's constraint-violation sentence, while a token outside
//!   an enumerated type's value set stays the fixed sentence of the layer ahead of them. The
//!   sentence names the member path the value sat at — and where the bound belongs to the
//!   ELEMENT shape of a list, the clause is stated AT THE LIST, quoting the list the request
//!   carried and nesting every requirement that element shape declares, so two offending
//!   values of one list are ONE validation error.
//! * RULE 2 — a clause quotes the value as the request carried it, however long that value
//!   was, and quotes NOTHING for a member the model marks `@sensitive`.
//! * RULE 3 — a value inside a sub-document this service validates in its own body parser (the
//!   knowledge-base create's vector-ingestion configuration, the assistant-association
//!   create's association input) is refused by that parser whichever constraint class it broke
//!   — HTTP 400, `BadRequestException` and the one fixed sentence, which names neither the
//!   member nor the value nor the bound — while the same classes broken elsewhere in those two
//!   bodies stay the service's own modelled refusal.
//! * RULE 4 — the `@length` MINIMUM of a message-template ATTRIBUTE value is the one modelled
//!   requirement this endpoint does not apply at all: an EMPTY attribute value is stored and
//!   read back as the empty string, while its maximum is still applied.
//!
//! The rows differ along what each rule generalises over: the operation, the constraint class
//! (a `@length` maximum and minimum, a `@range` at both ends, a `@pattern`, an enumerated
//! set), the member's depth (the body's top level, inside a structure, inside a list element,
//! inside a union), WHICH element of a list carried it, how many members of one request are
//! refused, how far past the bound the value is, and the published bound itself (a value AT
//! each bound is admitted and reaches the handler).
//!
//! Every bound and every member path below is read off the model, with the `smithy_query` call
//! that reads it named beside it; nothing here is a value copied out of one recorded run.

use serde_json::{json, Value};

use super::body_schema_refusal::{call, router, BAD_REQUEST, ID, INVALID_REQUEST_BODY, VALIDATION};

/// The published bounds of the quick-response search's two value lists
/// (`smithy_query(query="shape",shape="QuickResponseFilterValueList,QuickResponseQueryValueList")`:
/// a filter value is `len 1..2048`, a query value `len 1..1024`, and both lists are
/// `len 1..5 @uniqueItems`).
const FILTER_VALUE_MAX: usize = 2048;
const QUERY_VALUE_MAX: usize = 1024;
const VALUE_MIN: usize = 1;

/// The published maximum of a message-template attribute value
/// (`smithy_query(query="shape",shape="MessageTemplateAttributeValue")`: `len 1..32767`,
/// `@sensitive`).
const ATTRIBUTE_VALUE_MAX: usize = 32767;

/// The published maxima of the members these rows carry outside an attributes document
/// (`smithy_query(query="shape",shape="Name,NonEmptyString,UploadId")`: `Name` is `len 1..255`
/// with pattern `^[a-zA-Z0-9\s_.,-]+`, `NonEmptyString` — which `CreateContent`'s
/// `clientToken` targets — `len 1..4096`, and `UploadId` `len 1..1200`).
const NAME_MAX: usize = 255;
const CLIENT_TOKEN_MAX: usize = 4096;
const UPLOAD_ID_MAX: usize = 1200;

/// The published bounds of the knowledge-base create's semantic chunking configuration
/// (`smithy_query(query="shape",shape="SemanticChunkingConfiguration")`: `maxTokens`
/// `range 1..`, `bufferSize` `range 0..1`, `breakpointPercentileThreshold` `range 50..99`, all
/// three `@required`).
const BUFFER_SIZE_MIN: i64 = 0;
const BUFFER_SIZE_MAX: i64 = 1;
const BREAKPOINT_MIN: i64 = 50;
const BREAKPOINT_MAX: i64 = 99;

/// One enumerated value of each type a row leans on, so no row's only fault is a token outside
/// a value set it did not mean to break
/// (`smithy_query(query="shape",shape="QuickResponseFilterOperator,QuickResponseQueryOperator,ChannelSubtype,ChunkingStrategy,AssociationType")`).
const FILTER_OPERATOR: &str = "EQUALS";
const QUERY_OPERATOR: &str = "CONTAINS";
const CHANNEL_SUBTYPE: &str = "EMAIL";
const SEMANTIC: &str = "SEMANTIC";
const EXTERNAL_BEDROCK: &str = "EXTERNAL_BEDROCK_KNOWLEDGE_BASE";

/// An ARN of the form `BedrockKnowledgeBaseArn`'s pattern admits
/// (`smithy_query(query="shape",shape="ExternalBedrockKnowledgeBaseConfig")`), so a row whose
/// subject is the access role names a well-formed knowledge base beside it.
const BEDROCK_ARN: &str =
    "arn:aws:bedrock:us-west-2:123456789012:knowledge-base/ABCDEFGHIJ";

/// An ARN of the form `AccessRoleArn`'s pattern admits (same query), for the rows whose subject
/// is something else.
const ACCESS_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/qconnect-bedrock-access";

/// The marker the framework's own walk elides a long value into
/// (`vendor/smithy-schema-server/src/constraints.rs`), which AWS never sends: no clause of this
/// endpoint may carry it.
const ELISION: &str = "... [";

/// A run of `len` characters every `@pattern` these members declare admits, so a row's only
/// fault is the bound it was built to break.
fn filler(character: char, len: usize) -> String {
    std::iter::repeat_n(character, len).collect()
}

/// The clause AWS states at a list MEMBER for a constraint its elements broke: the list the
/// request carried, and the element shape's whole declared set — its `@length` maximum first,
/// then its minimum, which is the order the framework's own requirement sentences are listed in
/// (`services/common/src/validation_message.rs`).
fn element_clause(member: &str, values: &[&str], max: usize) -> String {
    format!(
        "1 validation error detected: Value '[{}]' at '{member}' failed to satisfy constraint: \
         Member must satisfy constraint: [Member must have length less than or equal to {max}, \
         Member must have length greater than or equal to {VALUE_MIN}]",
        values.join(", ")
    )
}

/// A `SearchQuickResponses` body carrying one filter per element of `values`.
fn filters(values: &[&[&str]]) -> Value {
    let filters: Vec<Value> = values
        .iter()
        .map(|values| json!({ "name": "name", "operator": FILTER_OPERATOR, "values": values }))
        .collect();
    json!({ "searchExpression": { "filters": filters } })
}

/// A `SearchQuickResponses` body carrying one query per element of `values`.
fn queries(values: &[&[&str]]) -> Value {
    let queries: Vec<Value> = values
        .iter()
        .map(|values| json!({ "name": "content", "operator": QUERY_OPERATOR, "values": values }))
        .collect();
    json!({ "searchExpression": { "queries": queries } })
}

/// `POST /knowledgeBases/{knowledgeBaseId}/search/quickResponses`
/// (`smithy_query(query="operation",operation="SearchQuickResponses")`).
fn search_uri() -> String {
    format!("/knowledgeBases/{ID}/search/quickResponses")
}

/// A `CreateMessageTemplate` body whose `defaultAttributes` carry `recommendations`, each
/// element's `catalogItem` holding `link`.
fn template_with_links(links: &[&str]) -> Value {
    let recommendations: Vec<Value> = links
        .iter()
        .map(|link| json!({ "catalogItem": { "id": "sku-100", "name": "Trail shoe", "link": link } }))
        .collect();
    json!({
        "name": "layering-template",
        "channelSubtype": CHANNEL_SUBTYPE,
        "content": {"email": {"body": {"plainText": {"content": "hello"}}}},
        "defaultAttributes": {"customerProfileAttributes": {"recommendations": recommendations}},
    })
}

/// `POST /knowledgeBases/{knowledgeBaseId}/messageTemplates`
/// (`smithy_query(query="operation",operation="CreateMessageTemplate")`).
fn template_uri() -> String {
    format!("/knowledgeBases/{ID}/messageTemplates")
}

/// A `CreateKnowledgeBase` body whose semantic chunking configuration carries these three
/// bounded integers.
fn semantic_chunking(max_tokens: i64, buffer_size: i64, breakpoint: i64) -> Value {
    json!({
        "name": format!("layering-kb-{max_tokens}-{buffer_size}-{breakpoint}"),
        "knowledgeBaseType": "CUSTOM",
        "vectorIngestionConfiguration": {
            "chunkingConfiguration": {
                "chunkingStrategy": SEMANTIC,
                "semanticChunkingConfiguration": {
                    "maxTokens": max_tokens,
                    "bufferSize": buffer_size,
                    "breakpointPercentileThreshold": breakpoint,
                },
            },
        },
    })
}

/// A `CreateAssistantAssociation` body naming an external Bedrock knowledge base.
fn bedrock_association(bedrock_arn: &str, access_role_arn: &str) -> Value {
    json!({
        "associationType": EXTERNAL_BEDROCK,
        "association": {
            "externalBedrockKnowledgeBaseConfig": {
                "bedrockKnowledgeBaseArn": bedrock_arn,
                "accessRoleArn": access_role_arn,
            }
        },
    })
}

/// RULE 1: a `@length` bound broken by one of a quick-response search's filter or query VALUES
/// is the service's own modelled refusal, stated at the LIST member with the list the request
/// carried and the element shape's whole declared set.
#[tokio::test]
async fn a_search_value_outside_its_length_bound_is_stated_at_the_list_member() {
    let router = router();

    let one_over = filler('f', FILTER_VALUE_MAX + 1);
    let far_over = filler('g', FILTER_VALUE_MAX * 2);
    let other_over = filler('h', FILTER_VALUE_MAX + 7);
    let admitted = filler('k', FILTER_VALUE_MAX);
    let query_over = filler('q', QUERY_VALUE_MAX + 1);
    let empty = String::new();

    // (case, body, the message the refusal states)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a filter value one past the filter-value maximum",
            filters(&[&[one_over.as_str()]]),
            element_clause(
                "searchExpression.filters.1.member.values",
                &[one_over.as_str()],
                FILTER_VALUE_MAX,
            ),
        ),
        (
            "a filter value many times past that maximum",
            filters(&[&[far_over.as_str()]]),
            element_clause(
                "searchExpression.filters.1.member.values",
                &[far_over.as_str()],
                FILTER_VALUE_MAX,
            ),
        ),
        (
            "two offending values in ONE filter list: one validation error, both quoted",
            filters(&[&[one_over.as_str(), other_over.as_str()]]),
            element_clause(
                "searchExpression.filters.1.member.values",
                &[one_over.as_str(), other_over.as_str()],
                FILTER_VALUE_MAX,
            ),
        ),
        (
            "an offending value in the SECOND filter element, after one the model admits",
            filters(&[&[admitted.as_str()], &[one_over.as_str()]]),
            element_clause(
                "searchExpression.filters.2.member.values",
                &[one_over.as_str()],
                FILTER_VALUE_MAX,
            ),
        ),
        (
            "an empty filter value, which breaks the element shape's MINIMUM",
            filters(&[&[empty.as_str()]]),
            element_clause(
                "searchExpression.filters.1.member.values",
                &[empty.as_str()],
                FILTER_VALUE_MAX,
            ),
        ),
        (
            "a QUERY value one past the query-value maximum, whose element shape declares its \
             own bound",
            queries(&[&[query_over.as_str()]]),
            element_clause(
                "searchExpression.queries.1.member.values",
                &[query_over.as_str()],
                QUERY_VALUE_MAX,
            ),
        ),
    ];

    for (case, body, expected) in rows {
        let (status, code, message, parsed) =
            call(&router, "POST", &search_uri(), Some(&body)).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION:?}, got {status} {code:?} ({parsed})"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the clause stated at the list member, got {message:?}"
        );
    }
}

/// RULE 1, the other half: a token outside an enumerated type's value set, and a value AT the
/// published bound, keep their own answers — the layer ahead of the handlers for the first, the
/// handler itself for the second.
#[tokio::test]
async fn the_enumerated_class_and_the_admitted_value_keep_their_own_answers() {
    let router = router();

    let at_bound = filler('k', FILTER_VALUE_MAX);
    let at_query_bound = filler('q', QUERY_VALUE_MAX);
    let at_minimum = filler('m', VALUE_MIN);

    // (case, body, the error code the answer carries)
    let refused: Vec<(&str, Value)> = vec![
        (
            "a filter operator outside QuickResponseFilterOperator",
            json!({
                "searchExpression": {
                    "filters": [{"name": "name", "operator": "CONTAINS", "values": ["a value"]}]
                }
            }),
        ),
        (
            "a query operator outside QuickResponseQueryOperator",
            json!({
                "searchExpression": {
                    "queries": [{"name": "content", "operator": "EQUALS", "values": ["a value"]}]
                }
            }),
        ),
    ];
    for (case, body) in refused {
        let (status, code, message, parsed) =
            call(&router, "POST", &search_uri(), Some(&body)).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, BAD_REQUEST, INVALID_REQUEST_BODY),
            "case {case:?}: expected the body layer's refusal, got {status} {code:?} ({parsed})"
        );
    }

    // A value AT either bound is no refusal at all: the search reaches the handler, which
    // answers for the knowledge base the route names — none is stored under this label.
    let admitted: Vec<(&str, Value)> = vec![
        ("a filter value exactly at the maximum", filters(&[&[at_bound.as_str()]])),
        ("a filter value exactly at the minimum", filters(&[&[at_minimum.as_str()]])),
        ("a query value exactly at the maximum", queries(&[&[at_query_bound.as_str()]])),
    ];
    for (case, body) in admitted {
        let (status, code, _, parsed) = call(&router, "POST", &search_uri(), Some(&body)).await;
        assert_eq!(
            (status, code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the body to reach the handler, got {status} {code:?} \
             ({parsed})"
        );
    }
}

/// RULE 1 for the message-template create, and RULE 2 for the `@sensitive` members its
/// attributes document is built from: the refusal names the member path and quotes NO value.
#[tokio::test]
async fn a_message_template_attribute_past_its_maximum_names_the_member_and_no_value() {
    let router = router();

    let over_long = filler('l', ATTRIBUTE_VALUE_MAX + 1);
    let admitted = filler('l', ATTRIBUTE_VALUE_MAX);

    // (case, body, the member path the clause names)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a catalog-item link one past the attribute maximum",
            template_with_links(&[over_long.as_str()]),
            "defaultAttributes.customerProfileAttributes.recommendations.1.member.catalogItem.link",
        ),
        (
            "the same link in the SECOND recommendation, after one the model admits",
            template_with_links(&[admitted.as_str(), over_long.as_str()]),
            "defaultAttributes.customerProfileAttributes.recommendations.2.member.catalogItem.link",
        ),
        (
            "an attribute of the profile itself, one structure shallower",
            json!({
                "name": "layering-template-first-name",
                "channelSubtype": CHANNEL_SUBTYPE,
                "content": {"email": {"body": {"plainText": {"content": "hello"}}}},
                "defaultAttributes": {
                    "customerProfileAttributes": {"firstName": over_long.as_str()}
                },
            }),
            "defaultAttributes.customerProfileAttributes.firstName",
        ),
    ];

    for (case, body, member) in rows {
        let (status, code, message, parsed) =
            call(&router, "POST", &template_uri(), Some(&body)).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION:?}, got {status} {code:?} ({parsed})"
        );
        let expected = format!(
            "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
             Member must have length less than or equal to {ATTRIBUTE_VALUE_MAX}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the clause naming the member and no value, got {message:?}"
        );
        assert!(
            !parsed.to_string().contains("llll"),
            "case {case:?}: the value of a @sensitive member reaches no part of the answer"
        );
    }

    // The other half: the enumerated class of the same operation is still the body layer's.
    let (status, code, message, parsed) = call(
        &router,
        "POST",
        &template_uri(),
        Some(&json!({
            "name": "layering-template-channel",
            "channelSubtype": "TELEPATHY",
            "content": {"email": {"body": {"plainText": {"content": "hello"}}}},
        })),
    )
    .await;
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (400, BAD_REQUEST, INVALID_REQUEST_BODY),
        "case \"a channelSubtype outside ChannelSubtype\": expected the body layer's refusal, \
         got {status} {code:?} ({parsed})"
    );
}

/// RULE 2: the value a clause quotes is the value the request carried, whole — the framework's
/// own elision marker reaches no answer, whatever the member and however long the value.
#[tokio::test]
async fn a_refused_value_is_quoted_whole_however_long_it_is() {
    let router = router();

    let token = filler('t', CLIENT_TOKEN_MAX + 1);
    let long_token = filler('u', CLIENT_TOKEN_MAX * 2);
    let upload_id = filler('p', UPLOAD_ID_MAX + 1);
    let name = filler('n', NAME_MAX + 1);
    let long_name = filler('m', NAME_MAX * 4);

    // (case, the create's uri, the body, the member the clause names, the value it quotes, the
    // requirement it states)
    let rows: Vec<(&str, String, Value, &str, &str, String)> = vec![
        (
            "a CreateContent clientToken one past its maximum",
            format!("/knowledgeBases/{ID}/contents"),
            json!({"name": "layering-content", "uploadId": "an-upload", "clientToken": token}),
            "clientToken",
            token.as_str(),
            format!("Member must have length less than or equal to {CLIENT_TOKEN_MAX}"),
        ),
        (
            "a CreateContent clientToken many times past it",
            format!("/knowledgeBases/{ID}/contents"),
            json!({
                "name": "layering-content-2",
                "uploadId": "an-upload",
                "clientToken": long_token,
            }),
            "clientToken",
            long_token.as_str(),
            format!("Member must have length less than or equal to {CLIENT_TOKEN_MAX}"),
        ),
        (
            "a CreateContent uploadId past its own, much smaller maximum",
            format!("/knowledgeBases/{ID}/contents"),
            json!({"name": "layering-content-3", "uploadId": upload_id}),
            "uploadId",
            upload_id.as_str(),
            format!("Member must have length less than or equal to {UPLOAD_ID_MAX}"),
        ),
        (
            "a CreateMessageTemplate name one past its maximum",
            template_uri(),
            json!({
                "name": name,
                "channelSubtype": CHANNEL_SUBTYPE,
                "content": {"email": {"body": {"plainText": {"content": "hello"}}}},
            }),
            "name",
            name.as_str(),
            format!("Member must have length less than or equal to {NAME_MAX}"),
        ),
        (
            "a CreateMessageTemplate name many times past it",
            template_uri(),
            json!({
                "name": long_name,
                "channelSubtype": CHANNEL_SUBTYPE,
                "content": {"email": {"body": {"plainText": {"content": "hello"}}}},
            }),
            "name",
            long_name.as_str(),
            format!("Member must have length less than or equal to {NAME_MAX}"),
        ),
    ];

    for (case, uri, body, member, value, requirement) in rows {
        let (status, code, message, parsed) = call(&router, "POST", &uri, Some(&body)).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION:?}, got {status} {code:?} ({parsed})"
        );
        let expected = format!(
            "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
             constraint: {requirement}"
        );
        assert_eq!(
            message.len(),
            expected.len(),
            "case {case:?}: expected a clause of {} characters quoting the whole value, got {} \
             ({message:?})",
            expected.len(),
            message.len()
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the whole value quoted, got {message:?}"
        );
        assert!(
            !message.contains(ELISION),
            "case {case:?}: no clause may carry the framework's elision marker, got {message:?}"
        );
    }
}

/// RULE 3: a value inside a sub-document this service parses itself is refused by that parser,
/// whichever constraint class it broke and however deep it sits.
#[tokio::test]
async fn a_value_inside_a_parsed_sub_document_is_refused_by_the_body_layer() {
    let router = router();

    let association_uri = format!("/assistants/{ID}/associations");
    let user_arn = "arn:aws:iam::123456789012:user/an-operator";

    // (case, uri, body)
    let rows: Vec<(&str, String, Value)> = vec![
        (
            "a bufferSize one past its range maximum",
            "/knowledgeBases".to_string(),
            semantic_chunking(300, BUFFER_SIZE_MAX + 1, 95),
        ),
        (
            "a bufferSize one below its range minimum",
            "/knowledgeBases".to_string(),
            semantic_chunking(300, BUFFER_SIZE_MIN - 1, 95),
        ),
        (
            "a breakpointPercentileThreshold one past ITS maximum",
            "/knowledgeBases".to_string(),
            semantic_chunking(300, 0, BREAKPOINT_MAX + 1),
        ),
        (
            "a breakpointPercentileThreshold one below ITS minimum",
            "/knowledgeBases".to_string(),
            semantic_chunking(300, 0, BREAKPOINT_MIN - 1),
        ),
        (
            "a maxTokens below its minimum, two structures deep",
            "/knowledgeBases".to_string(),
            semantic_chunking(0, 0, 95),
        ),
        (
            "an IAM USER arn as the access role, outside the role pattern",
            association_uri.clone(),
            bedrock_association(BEDROCK_ARN, user_arn),
        ),
        (
            "an access role arn far under the member's length minimum",
            association_uri.clone(),
            bedrock_association(BEDROCK_ARN, "arn:aws:iam::1:role/x"),
        ),
        (
            "a malformed Bedrock knowledge-base arn beside a well-formed role",
            association_uri.clone(),
            bedrock_association("arn:aws:bedrock:us-west-2:123456789012:agent/A", ACCESS_ROLE_ARN),
        ),
        (
            "both members of the union's structure outside their patterns",
            association_uri.clone(),
            bedrock_association("not-an-arn-at-all", user_arn),
        ),
    ];

    for (case, uri, body) in rows {
        let (status, code, message, parsed) = call(&router, "POST", &uri, Some(&body)).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, BAD_REQUEST, INVALID_REQUEST_BODY),
            "case {case:?}: expected the body layer's refusal, got {status} {code:?} ({parsed})"
        );
        // The sentence is the whole answer: no member, no value, no bound and no clause.
        let whole = parsed.to_string();
        for unstated in [
            "bufferSize",
            "accessRoleArn",
            "validation error",
            "failed to satisfy constraint",
            user_arn,
        ] {
            assert!(
                !whole.contains(unstated),
                "case {case:?}: this refusal states nothing of the request, got {unstated:?} in \
                 {whole}"
            );
        }
    }
}

/// RULE 4: the `@length` MINIMUM of a message-template ATTRIBUTE value is the one modelled
/// requirement this endpoint does not apply — an EMPTY attribute value is stored and read back
/// as the empty string, wherever a document built from that shape travels, while the MAXIMUM is
/// still enforced.
#[tokio::test]
async fn an_empty_message_template_attribute_value_is_stored_and_read_back() {
    let router = router();

    let (_, _, _, knowledge_base) = call(
        &router,
        "POST",
        "/knowledgeBases",
        Some(&json!({"name": "empty-attribute-kb", "knowledgeBaseType": "MESSAGE_TEMPLATES"})),
    )
    .await;
    let knowledge_base_id = knowledge_base
        .pointer("/knowledgeBase/knowledgeBaseId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    // The create: an empty catalog-item link inside a recommendation, the deepest attribute
    // this document nests.
    let case = "a create whose catalog-item link is empty";
    let (status, code, message, created) = call(
        &router,
        "POST",
        &format!("/knowledgeBases/{knowledge_base_id}/messageTemplates"),
        Some(&template_with_links(&[""])),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case {case:?}: expected the create to be served, got {status} {code:?} {message:?} \
         ({created})"
    );
    let message_template_id = created
        .pointer("/messageTemplate/messageTemplateId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    const LINK: &str = "/messageTemplate/defaultAttributes/customerProfileAttributes\
                        /recommendations/0/catalogItem/link";
    assert_eq!(
        created.pointer(LINK).and_then(Value::as_str),
        Some(""),
        "case {case:?}: expected the create to report the empty link it stored, got {created}"
    );
    let (status, _, _, read) = call(
        &router,
        "GET",
        &format!("/knowledgeBases/{knowledge_base_id}/messageTemplates/{message_template_id}"),
        None,
    )
    .await;
    assert_eq!(
        (status, read.pointer(LINK).and_then(Value::as_str)),
        (200, Some("")),
        "case {case:?}: expected the stored link to read back as the empty string, got {read}"
    );

    // The update: the same document on the other write of a template, at another attribute.
    let case = "an update whose profile attribute is empty";
    let (status, code, message, updated) = call(
        &router,
        "POST",
        &format!("/knowledgeBases/{knowledge_base_id}/messageTemplates/{message_template_id}"),
        Some(&json!({
            "content": {"email": {"body": {"plainText": {"content": "hello"}}}},
            "defaultAttributes": {"customerProfileAttributes": {"firstName": ""}},
        })),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case {case:?}: expected the update to be served, got {status} {code:?} {message:?} \
         ({updated})"
    );
    assert_eq!(
        updated
            .pointer("/messageTemplate/defaultAttributes/customerProfileAttributes/firstName")
            .and_then(Value::as_str),
        Some(""),
        "case {case:?}: expected the update to report the empty attribute it stored, got \
         {updated}"
    );

    // The render: the same document as a render's required attributes.
    let case = "a render whose supplied attribute is empty";
    let (status, code, message, rendered) = call(
        &router,
        "POST",
        &format!(
            "/knowledgeBases/{knowledge_base_id}/messageTemplates/{message_template_id}/render"
        ),
        Some(&json!({
            "attributes": {"customerProfileAttributes": {"firstName": ""}}
        })),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case {case:?}: expected the render to be served, got {status} {code:?} {message:?} \
         ({rendered})"
    );

    // And the maximum is still applied on each of the three, which is what makes this the
    // MINIMUM going unapplied rather than the bound going unchecked.
    let over_long = filler('z', ATTRIBUTE_VALUE_MAX + 1);
    let rows: Vec<(&str, String, Value)> = vec![
        (
            "a create whose attribute is past the maximum",
            format!("/knowledgeBases/{knowledge_base_id}/messageTemplates"),
            template_with_links(&[over_long.as_str()]),
        ),
        (
            "an update whose attribute is past the maximum",
            format!("/knowledgeBases/{knowledge_base_id}/messageTemplates/{message_template_id}"),
            json!({
                "defaultAttributes": {"customerProfileAttributes": {"firstName": over_long}}
            }),
        ),
        (
            "a render whose attribute is past the maximum",
            format!(
                "/knowledgeBases/{knowledge_base_id}/messageTemplates/{message_template_id}\
                 /render"
            ),
            json!({"attributes": {"customerProfileAttributes": {"firstName": over_long}}}),
        ),
    ];
    for (case, uri, body) in rows {
        let (status, code, _, parsed) = call(&router, "POST", &uri, Some(&body)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the maximum to be applied, got {status} {code:?} ({parsed})"
        );
    }
}

/// RULE 3, the other half: a constraint broken ELSEWHERE in those same two bodies is the
/// service's own modelled refusal, and a sub-document every bound admits reaches the handler.
#[tokio::test]
async fn the_rest_of_those_two_bodies_keeps_the_services_own_refusal() {
    let router = router();

    // (case, uri, body, the member the clause names)
    let rows: Vec<(&str, String, Value, &str)> = vec![
        (
            "a nested appIntegrationArn outside its pattern, in the OTHER sub-document of the \
             same create",
            "/knowledgeBases".to_string(),
            json!({
                "name": "layering-kb-app-integration",
                "knowledgeBaseType": "EXTERNAL",
                "sourceConfiguration": {"appIntegrations": {"appIntegrationArn": "not-an-arn"}},
            }),
            "sourceConfiguration.appIntegrations.appIntegrationArn",
        ),
        (
            "the knowledge-base create's own name outside its pattern",
            "/knowledgeBases".to_string(),
            json!({"name": "@@@", "knowledgeBaseType": "CUSTOM"}),
            "name",
        ),
    ];

    for (case, uri, body, member) in rows {
        let (status, code, message, parsed) = call(&router, "POST", &uri, Some(&body)).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION:?}, got {status} {code:?} ({parsed})"
        );
        assert!(
            message.contains(&format!("at '{member}'")),
            "case {case:?}: expected the clause to name {member:?}, got {message:?}"
        );
    }

    // And the admitted direction, at each published bound of the chunking configuration: the
    // create is served and the knowledge base reads back.
    let admitted: [(&str, i64); 2] = [
        ("a bufferSize at its range minimum", BUFFER_SIZE_MIN),
        ("a bufferSize at its range maximum", BUFFER_SIZE_MAX),
    ];
    for (case, buffer_size) in admitted {
        let (status, code, _, parsed) = call(
            &router,
            "POST",
            "/knowledgeBases",
            Some(&semantic_chunking(300, buffer_size, BREAKPOINT_MIN)),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (200, ""),
            "case {case:?}: expected the create to be served, got {status} {code:?} ({parsed})"
        );
        let knowledge_base_id = parsed
            .pointer("/knowledgeBase/knowledgeBaseId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let (status, code, _, read) = call(
            &router,
            "GET",
            &format!("/knowledgeBases/{knowledge_base_id}"),
            None,
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (200, ""),
            "case {case:?}: expected the knowledge base to read back, got {status} {code:?} \
             ({read})"
        );
        assert_eq!(
            read.pointer(
                "/knowledgeBase/vectorIngestionConfiguration/chunkingConfiguration\
                 /semanticChunkingConfiguration/bufferSize"
            )
            .and_then(Value::as_i64),
            Some(buffer_size),
            "case {case:?}: expected the stored bufferSize to be the one submitted, got {read}"
        );
    }
}
