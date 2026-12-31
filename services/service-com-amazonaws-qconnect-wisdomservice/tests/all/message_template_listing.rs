// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListMessageTemplates`, driven over HTTP through the same router the
//! production emulator mounts.
//!
//! RULE: the listing reports the WORKING COPY of every message template the named knowledge
//! base holds — "all the available Amazon Q in Connect message templates for the specified
//! knowledge base" (`smithy_query(query="doc",shape="ListMessageTemplates")`) — each as the
//! modelled `MessageTemplateSummary` rendered from the stored record, with
//! `activeVersionNumber` reporting "the version number of the message template version that is
//! activated" (`smithy_query(query="shape",shape="MessageTemplateSummary")`) and nothing at all
//! while none is. The page is bounded by `maxResults` and continued by the `nextToken` the
//! previous page handed back, so every template is reported exactly once across the pages; a
//! knowledge base this account holds none of is not found rather than an empty page, and a
//! continuation token this service did not mint names no position and is refused.
//!
//! The rows differ along what the rule generalises over: how many templates the knowledge base
//! holds, the page size (every template at once, one at a time, two of three), whether a
//! version has been activated, and which knowledge base is addressed — a second one holding
//! its own templates is what shows the listing is scoped to the parent the route names.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::body_schema_refusal::{call, router, ID, VALIDATION};

/// The channel subtype every template here is created under
/// (`smithy_query(query="shape",shape="ChannelSubtype")`).
const CHANNEL_SUBTYPE: &str = "EMAIL";

/// The knowledge-base type that holds message templates
/// (`smithy_query(query="shape",shape="KnowledgeBaseType")`).
const MESSAGE_TEMPLATES: &str = "MESSAGE_TEMPLATES";

/// The modelled error a listing of a knowledge base this account holds none of answers with
/// (`smithy_query(query="operation",operation="ListMessageTemplates")`: `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";

/// One message-template create body.
fn create_body(name: &str) -> Value {
    json!({
        "name": name,
        "channelSubtype": CHANNEL_SUBTYPE,
        "content": {"email": {"body": {"plainText": {"content": "hello"}}}},
    })
}

/// The `messageTemplateSummaries` of one reply, by `name`, in the order they were reported.
fn names(listed: &Value) -> Vec<String> {
    listed
        .pointer("/messageTemplateSummaries")
        .and_then(Value::as_array)
        .map(|summaries| {
            summaries
                .iter()
                .filter_map(|summary| summary.get("name").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: every template of the knowledge base is reported, as the stored record renders it, and
/// a second knowledge base's templates are not.
#[tokio::test]
async fn the_listing_reports_every_template_of_the_knowledge_base_it_names() {
    let router = router();

    let (_, _, _, created) = call(
        &router,
        "POST",
        "/knowledgeBases",
        Some(&json!({"name": "listing-kb", "knowledgeBaseType": MESSAGE_TEMPLATES})),
    )
    .await;
    let knowledge_base_id = created
        .pointer("/knowledgeBase/knowledgeBaseId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let knowledge_base_arn = created
        .pointer("/knowledgeBase/knowledgeBaseArn")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    // A SECOND knowledge base holding a template of its own: the listing must not report it.
    let (_, _, _, other) = call(
        &router,
        "POST",
        "/knowledgeBases",
        Some(&json!({"name": "listing-kb-other", "knowledgeBaseType": MESSAGE_TEMPLATES})),
    )
    .await;
    let other_id = other
        .pointer("/knowledgeBase/knowledgeBaseId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let (status, code, _, _) = call(
        &router,
        "POST",
        &format!("/knowledgeBases/{other_id}/messageTemplates"),
        Some(&create_body("listing-other-template")),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case \"a template of the other knowledge base\": expected the create to be served"
    );

    // An empty knowledge base reports the empty page rather than a refusal.
    let (status, code, _, listed) = call(
        &router,
        "GET",
        &format!("/knowledgeBases/{knowledge_base_id}/messageTemplates"),
        None,
    )
    .await;
    assert_eq!(
        (status, code.as_str(), names(&listed).as_slice()),
        (200, "", [].as_slice()),
        "case \"a knowledge base holding no template\": expected the empty page, got {listed}"
    );

    let created_names = ["listing-alpha", "listing-beta", "listing-gamma"];
    // Each create's own answer, by name: the ARN a summary reports is the one the create
    // minted, with no version qualifier, because a listing addresses no version.
    let mut created_arns: Vec<(String, String)> = Vec::new();
    for name in created_names {
        let (status, code, _, created) = call(
            &router,
            "POST",
            &format!("/knowledgeBases/{knowledge_base_id}/messageTemplates"),
            Some(&create_body(name)),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (200, ""),
            "case {name:?}: expected the create to be served, got {status} {code:?} ({created})"
        );
        created_arns.push((
            name.to_string(),
            created
                .pointer("/messageTemplate/messageTemplateArn")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ));
    }

    let (status, code, _, listed) = call(
        &router,
        "GET",
        &format!("/knowledgeBases/{knowledge_base_id}/messageTemplates"),
        None,
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case \"the whole listing\": expected HTTP 200, got {status} {code:?} ({listed})"
    );
    let reported: BTreeSet<String> = names(&listed).into_iter().collect();
    let expected: BTreeSet<String> = created_names.iter().map(|name| name.to_string()).collect();
    assert_eq!(
        reported, expected,
        "case \"the whole listing\": expected exactly this knowledge base's templates, got \
         {listed}"
    );
    assert!(
        listed.pointer("/nextToken").is_none(),
        "case \"the whole listing\": a page that reported everything hands back no token, got \
         {listed}"
    );

    // Each summary is the stored record: the ids and ARNs its create minted, the channel
    // subtype it was created under, and no activated version while none is activated.
    let summaries = listed
        .pointer("/messageTemplateSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for summary in &summaries {
        let name = summary
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let message_template_id = summary
            .get("messageTemplateId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let (status, code, _, read) = call(
            &router,
            "GET",
            &format!(
                "/knowledgeBases/{knowledge_base_id}/messageTemplates/{message_template_id}"
            ),
            None,
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (200, ""),
            "case {name:?}: every listed template reads back, got {status} {code:?} ({read})"
        );
        for (member, expected) in [
            ("knowledgeBaseId", Some(knowledge_base_id.as_str())),
            ("knowledgeBaseArn", Some(knowledge_base_arn.as_str())),
            ("channelSubtype", Some(CHANNEL_SUBTYPE)),
        ] {
            assert_eq!(
                summary.get(member).and_then(Value::as_str),
                expected,
                "case {name:?}: expected the summary's {member} to be the stored one, got \
                 {summary}"
            );
        }
        assert_eq!(
            summary.get("messageTemplateArn").and_then(Value::as_str),
            created_arns
                .iter()
                .find(|(created, _)| created == &name)
                .map(|(_, arn)| arn.as_str()),
            "case {name:?}: expected the summary's ARN to be the one the create minted, got \
             {summary}"
        );
        assert_eq!(
            summary.get("lastModifiedBy").and_then(Value::as_str),
            read.pointer("/messageTemplate/lastModifiedBy")
                .and_then(Value::as_str),
            "case {name:?}: expected the summary's lastModifiedBy to be the record's own, got \
             {summary}"
        );
        assert_eq!(
            summary.get("createdTime"),
            read.pointer("/messageTemplate/createdTime"),
            "case {name:?}: expected the summary's createdTime to be the record's own, got \
             {summary}"
        );
        assert!(
            summary.get("activeVersionNumber").is_none(),
            "case {name:?}: no version is activated, so the summary claims none, got {summary}"
        );
    }
}

/// RULE: the page is bounded by `maxResults` and continued by the token the previous page
/// handed back, and every template is reported exactly once across the pages.
#[tokio::test]
async fn the_listing_pages_every_template_exactly_once() {
    let router = router();

    let (_, _, _, created) = call(
        &router,
        "POST",
        "/knowledgeBases",
        Some(&json!({"name": "listing-paging-kb", "knowledgeBaseType": MESSAGE_TEMPLATES})),
    )
    .await;
    let knowledge_base_id = created
        .pointer("/knowledgeBase/knowledgeBaseId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let created_names = ["paging-one", "paging-two", "paging-three"];
    for name in created_names {
        call(
            &router,
            "POST",
            &format!("/knowledgeBases/{knowledge_base_id}/messageTemplates"),
            Some(&create_body(name)),
        )
        .await;
    }

    // (case, the page size)
    for (case, page_size) in [
        ("one template per page", 1usize),
        ("two of three per page", 2),
        ("every template in one page", 3),
        ("a page larger than the collection", 10),
    ] {
        let mut seen: Vec<String> = Vec::new();
        let mut next: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut uri = format!(
                "/knowledgeBases/{knowledge_base_id}/messageTemplates?maxResults={page_size}"
            );
            if let Some(token) = next.as_deref() {
                uri.push_str(&format!("&nextToken={token}"));
            }
            let (status, code, _, listed) = call(&router, "GET", &uri, None).await;
            assert_eq!(
                (status, code.as_str()),
                (200, ""),
                "case {case:?}: expected HTTP 200, got {status} {code:?} ({listed})"
            );
            let page = names(&listed);
            assert!(
                page.len() <= page_size,
                "case {case:?}: a page may not be larger than maxResults, got {listed}"
            );
            seen.extend(page);
            pages += 1;
            next = listed
                .pointer("/nextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if next.is_none() {
                break;
            }
            assert!(
                pages <= created_names.len(),
                "case {case:?}: the paging must terminate, got {pages} pages for {} templates",
                created_names.len()
            );
        }
        let reported: BTreeSet<String> = seen.iter().cloned().collect();
        let expected: BTreeSet<String> =
            created_names.iter().map(|name| name.to_string()).collect();
        assert_eq!(
            (reported, seen.len()),
            (expected, created_names.len()),
            "case {case:?}: expected every template exactly once across the pages, got {seen:?}"
        );
    }
}

/// RULE: the activated version is what the summary reports, and only once a version is
/// activated.
#[tokio::test]
async fn the_summary_reports_the_version_the_template_has_activated() {
    let router = router();

    let (_, _, _, created) = call(
        &router,
        "POST",
        "/knowledgeBases",
        Some(&json!({"name": "listing-active-kb", "knowledgeBaseType": MESSAGE_TEMPLATES})),
    )
    .await;
    let knowledge_base_id = created
        .pointer("/knowledgeBase/knowledgeBaseId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let (_, _, _, template) = call(
        &router,
        "POST",
        &format!("/knowledgeBases/{knowledge_base_id}/messageTemplates"),
        Some(&create_body("listing-active-template")),
    )
    .await;
    let message_template_id = template
        .pointer("/messageTemplate/messageTemplateId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    // Two published versions, and the SECOND one activated: the summary reports the activated
    // one and not the latest.
    let mut published: Vec<i64> = Vec::new();
    for round in 0..2 {
        let (status, code, _, version) = call(
            &router,
            "POST",
            &format!(
                "/knowledgeBases/{knowledge_base_id}/messageTemplates/{message_template_id}\
                 /versions"
            ),
            Some(&json!({})),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (200, ""),
            "case \"publish round {round}\": expected the publish to be served, got {status} \
             {code:?} ({version})"
        );
        published.push(
            version
                .pointer("/messageTemplate/versionNumber")
                .and_then(Value::as_i64)
                .unwrap_or_default(),
        );
    }
    let activated = published.first().copied().unwrap_or_default();

    let (status, code, _, activation) = call(
        &router,
        "POST",
        &format!(
            "/knowledgeBases/{knowledge_base_id}/messageTemplates/{message_template_id}/activate"
        ),
        Some(&json!({"versionNumber": activated})),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case \"activate the first version\": expected the activation to be served, got \
         {status} {code:?} ({activation})"
    );

    let (status, code, _, listed) = call(
        &router,
        "GET",
        &format!("/knowledgeBases/{knowledge_base_id}/messageTemplates"),
        None,
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case \"the listing after an activation\": expected HTTP 200, got {status} {code:?} \
         ({listed})"
    );
    assert_eq!(
        listed
            .pointer("/messageTemplateSummaries/0/activeVersionNumber")
            .and_then(Value::as_i64),
        Some(activated),
        "case \"the listing after an activation\": expected the activated version to be \
         reported, got {listed}"
    );
}

/// RULE: the parent is resolved before anything is listed, and a continuation token this
/// service did not mint names no position.
#[tokio::test]
async fn the_listing_refuses_an_absent_parent_and_a_token_it_did_not_mint() {
    let router = router();

    let (status, code, _, parsed) = call(
        &router,
        "GET",
        &format!("/knowledgeBases/{ID}/messageTemplates"),
        None,
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (404, NOT_FOUND),
        "case \"a knowledge base this account holds none of\": expected HTTP 404 {NOT_FOUND:?}, \
         got {status} {code:?} ({parsed})"
    );

    let (_, _, _, created) = call(
        &router,
        "POST",
        "/knowledgeBases",
        Some(&json!({"name": "listing-token-kb", "knowledgeBaseType": MESSAGE_TEMPLATES})),
    )
    .await;
    let knowledge_base_id = created
        .pointer("/knowledgeBase/knowledgeBaseId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    // (case, the token)
    for (case, token) in [
        ("a token of this service's own shape but not its minting", "bm90LWEtdG9rZW4"),
        ("a token that is not even base64", "not-a-token"),
    ] {
        let (status, code, _, parsed) = call(
            &router,
            "GET",
            &format!(
                "/knowledgeBases/{knowledge_base_id}/messageTemplates?nextToken={token}"
            ),
            None,
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION:?}, got {status} {code:?} ({parsed})"
        );
    }
}
