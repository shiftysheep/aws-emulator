// SPDX-License-Identifier: CC0-1.0

//! What a `ClientToken` means on the business-metadata catalog's writes.
//!
//! RULE: `ClientToken` is the request's `@idempotencyToken`
//! (`smithy_query(query="operation", operation="PutAsset,UpdateAsset,PutAttachment,PutFormType,
//! CreateGlossary,CreateGlossaryTerm")`), so it names ONE request. On a write keyed by the
//! resource's own address (`PutAsset`, `UpdateAsset`, `PutAttachment`, `PutFormType`) a REPLAY
//! — the same address and the same values — is answered with the answer the first request was
//! served with; a DIFFERENT request under that token is no replay and is refused, leaving the
//! stored resource exactly as it was. What the replay LEAVES follows the write it replays: a
//! record carrying the instant it was last written at (the asset put, the asset update, the
//! form type put) is not written at all, so that instant does not move even where another write
//! has landed on it since, while a last-wins named slot whose record is stamped nowhere (the
//! attachment write, "if an attachment with the same name already exists, it is overwritten")
//! has the replay's own content applied again. On a CREATE,
//! whose resource is addressed by a name it mints (`CreateGlossary`, `CreateGlossaryTerm`), the
//! name is the identity: a second create under a name already held is refused with the modelled
//! `AlreadyExistsException` whatever token it carries, so a replay after the resource exists is
//! that duplicate-name refusal and never a second record.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: the operation, which member of the
//! request the replay changes (a name, a description, a form, a schema), and the token itself
//! (a plain one, one at the published length bound, one carrying the tab the expression
//! admits).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok, written_as_reported};

/// The published maximum of `HashString`, the shape every `ClientToken` of this service
/// targets: "len 1..255" (`smithy_query(query="shape",shape="HashString")`).
const MAX_CLIENT_TOKEN_LENGTH: usize = 255;

/// The sentence this service states when one `ClientToken` is used for two different requests.
const TOKEN_REUSED: &str = "Not fully identical request";

/// The asset type every asset below is an instance of: a definition of the catalog's own.
const CATALOG_ASSET_TYPE: &str = "catalog::Table";

/// Every token shape the rule generalises over: a plain one, one at the published length bound
/// and one carrying the tab `HashString`'s expression admits
/// (`^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$`).
fn tokens() -> Vec<(&'static str, String)> {
    vec![
        ("a plain token", "token-one".to_string()),
        ("a token at the published length bound", "t".repeat(MAX_CLIENT_TOKEN_LENGTH)),
        ("a token carrying a tab", "token\twith-tab".to_string()),
    ]
}

/// A token that is NOT `token` and is still inside the published bound: the request under it
/// is a fresh request rather than a replay.
fn another_token(token: &str) -> String {
    let kept: String = token
        .chars()
        .take(MAX_CLIENT_TOKEN_LENGTH - "-other".len())
        .collect();
    format!("{kept}-other")
}

/// `token` scoped to `scope`, inside the published bound: a token names ONE request, so each
/// row of a table below drives its own.
fn scoped_token(token: &str, scope: &str) -> String {
    format!("{scope}-{token}")
        .chars()
        .take(MAX_CLIENT_TOKEN_LENGTH)
        .collect()
}

/// The asset the store holds under `identifier`, as a read reports it.
async fn read_asset(router: &MultiServiceRouter, identifier: &str) -> Value {
    ok(router, "GetAsset", &json!({ "Identifier": identifier })).await
}

/// RULE: a `PutAsset` replay writes nothing and answers with the stored asset, and the same
/// token carrying a different request is refused with the stored asset left as it was.
#[tokio::test]
async fn a_put_asset_token_replays_the_one_request_it_was_served_for() {
    let router = emulator();

    // (case, the member the second put changes, the value it changes it to)
    let changes: Vec<(&str, &str, Value)> = vec![
        ("a changed name", "Name", json!("renamed ledger")),
        ("a changed description", "Description", json!("orders guide")),
        ("a changed form", "Forms", json!({ "Audit": { "Content": "{\"a\":2}" } })),
        ("a changed asset type", "AssetTypeId", json!("catalog::ReferenceLink")),
    ];

    for (token_case, token_base) in tokens() {
        for (change_case, member, value) in &changes {
            let case = format!("{token_case}, {change_case}");
            let token = scoped_token(&token_base, member);
            let identifier = format!(
                "token-asset-{}-{member}",
                token_case.replace(|c: char| !c.is_alphanumeric(), "")
            );
            let first = json!({
                "Identifier": &identifier,
                "Name": "quarterly ledger",
                "Description": "ledger owned by finance",
                "AssetTypeId": CATALOG_ASSET_TYPE,
                "Forms": {},
                "ClientToken": &token,
            });
            let created = ok(&router, "PutAsset", &written_as_reported(&first)).await;
            let stored = read_asset(&router, &identifier).await;

            // The REPLAY: the same request under the same token answers with the record the
            // first put wrote and moves nothing.
            let replayed = ok(&router, "PutAsset", &written_as_reported(&first)).await;
            assert_eq!(
                replayed, created,
                "case {case:?}: a replay must answer with the first put's own answer; expected \
                 {created}, got {replayed}"
            );
            assert_eq!(
                read_asset(&router, &identifier).await,
                stored,
                "case {case:?}: a replay must write nothing"
            );

            // The REUSE: the same token carrying another request is refused, and the asset is
            // untouched.
            let mut changed = first.clone();
            changed[*member] = value.clone();
            let (status, body) = call(&router, "PutAsset", &written_as_reported(&changed)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: a reused token must be refused, got {status} with {body}"
            );
            assert!(
                error_code(&body).contains("InvalidInputException"),
                "case {case:?}: expected InvalidInputException, got {}",
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                TOKEN_REUSED,
                "case {case:?}: unexpected refusal wording, got {body}"
            );
            assert_eq!(
                read_asset(&router, &identifier).await,
                stored,
                "case {case:?}: a refused put must leave the stored asset as it was"
            );

            // A FRESH token is no replay at all: the same change is applied under it.
            let mut fresh = changed.clone();
            fresh["ClientToken"] = json!(another_token(&token));
            let applied = ok(&router, "PutAsset", &written_as_reported(&fresh)).await;
            assert_ne!(
                applied.get(*member),
                created.get(*member),
                "case {case:?}: a fresh token must apply the change, got {applied}"
            );
        }
    }
}

/// RULE: an `UpdateAsset` retry under its own token writes nothing — the asset's `UpdatedAt`
/// does not move — and the same token naming different members is refused.
#[tokio::test]
async fn an_update_asset_token_replays_the_one_request_it_was_served_for() {
    let router = emulator();

    for (token_case, token) in tokens() {
        let identifier = format!(
            "token-update-{}",
            token_case.replace(|c: char| !c.is_alphanumeric(), "")
        );
        ok(
            &router,
            "PutAsset",
            &written_as_reported(&json!({
                "Identifier": &identifier,
                "Name": "before",
                "AssetTypeId": CATALOG_ASSET_TYPE,
                "Forms": {},
            })),
        )
        .await;

        let update = json!({
            "Identifier": &identifier,
            "Name": "after",
            "Description": "described by the update",
            "ClientToken": &token,
        });
        let updated = ok(&router, "UpdateAsset", &update).await;
        let held = read_asset(&router, &identifier).await;

        let retried = ok(&router, "UpdateAsset", &update).await;
        assert_eq!(
            retried, updated,
            "case {token_case:?}: a retry must answer with the first update's own answer; \
             expected {updated}, got {retried}"
        );
        assert_eq!(
            read_asset(&router, &identifier).await,
            held,
            "case {token_case:?}: a retry must write nothing, so UpdatedAt must not move"
        );

        // The same token naming a different change is no retry.
        let mut changed = update.clone();
        changed["Name"] = json!("renamed again");
        let (status, body) = call(&router, "UpdateAsset", &changed).await;
        assert_eq!(
            status, 400,
            "case {token_case:?}: a reused token must be refused, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            TOKEN_REUSED,
            "case {token_case:?}: unexpected refusal wording, got {body}"
        );
        assert_eq!(
            read_asset(&router, &identifier).await,
            held,
            "case {token_case:?}: a refused update must change nothing"
        );
    }
}

/// RULE: a `PutFormType` replay writes nothing — the form type's `UpdatedAt` does not move —
/// and the same token carrying another schema is refused with the stored schema left as it was.
#[tokio::test]
async fn a_put_form_type_token_replays_the_one_request_it_was_served_for() {
    let router = emulator();

    for (token_case, token) in tokens() {
        let name = format!(
            "TokenForm{}",
            token_case
                .replace(|c: char| !c.is_alphanumeric(), "")
                .chars()
                .take(40)
                .collect::<String>()
        );
        let first = json!({
            "Name": &name,
            "Schema": format!("structure {name} {{ a: String }}"),
            "ClientToken": &token,
        });
        let created = ok(&router, "PutFormType", &first).await;
        let stamped = ok(&router, "GetFormType", &json!({ "Identifier": &name })).await;

        let replayed = ok(&router, "PutFormType", &first).await;
        assert_eq!(
            replayed, created,
            "case {token_case:?}: a replay must answer with the first put's own answer; expected \
             {created}, got {replayed}"
        );
        let after_replay = ok(&router, "GetFormType", &json!({ "Identifier": &name })).await;
        assert_eq!(
            after_replay.get("UpdatedAt"),
            stamped.get("UpdatedAt"),
            "case {token_case:?}: a replay must not move UpdatedAt, got {after_replay}"
        );

        // The same token carrying another schema is no replay.
        let mut changed = first.clone();
        changed["Schema"] = json!(format!("structure {name} {{ b: Integer }}"));
        let (status, body) = call(&router, "PutFormType", &changed).await;
        assert_eq!(
            status, 400,
            "case {token_case:?}: a reused token must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("ConcurrentModificationException"),
            "case {token_case:?}: expected ConcurrentModificationException, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            TOKEN_REUSED,
            "case {token_case:?}: unexpected refusal wording, got {body}"
        );
        let unchanged = ok(&router, "GetFormType", &json!({ "Identifier": &name })).await;
        assert_eq!(
            unchanged.get("Schema"),
            stamped.get("Schema"),
            "case {token_case:?}: a refused put must leave the stored schema as it was, got \
             {unchanged}"
        );
    }
}

/// RULE: a create's resource is addressed by a NAME, so a second create under a name already
/// held is refused as a duplicate whatever token it carries — the replay of a create included.
#[tokio::test]
async fn a_create_under_a_held_name_is_refused_whatever_token_it_carries() {
    let router = emulator();

    for (token_case, token) in tokens() {
        let glossary_name = format!(
            "Glossary{}",
            token_case.replace(|c: char| !c.is_alphanumeric(), "")
        );
        let create = json!({ "Name": &glossary_name, "ClientToken": &token });
        let created = ok(&router, "CreateGlossary", &create).await;
        let glossary_id = created["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {token_case:?}: the create must mint an Id"))
            .to_string();

        // (case, the request the second create sends)
        let refused: Vec<(&str, Value)> = vec![
            ("the create replayed under its own token", create.clone()),
            (
                "the same name under another token",
                json!({ "Name": &glossary_name, "ClientToken": another_token(&token) }),
            ),
            ("the same name under no token", json!({ "Name": &glossary_name })),
        ];
        for (case, request) in &refused {
            let (status, body) = call(&router, "CreateGlossary", request).await;
            assert_eq!(
                status, 400,
                "case {token_case:?}/{case:?}: expected 400, got {status} with {body}"
            );
            assert!(
                error_code(&body).contains("AlreadyExistsException"),
                "case {token_case:?}/{case:?}: expected AlreadyExistsException, got {body}"
            );
        }

        // The term one level down follows the same rule inside its glossary.
        let term = json!({
            "GlossaryIdentifier": &glossary_id,
            "Name": "ShipmentWeight",
            "ShortDescription": "Gross weight of one shipment",
            "ClientToken": &token,
        });
        ok(&router, "CreateGlossaryTerm", &term).await;
        let (status, body) = call(&router, "CreateGlossaryTerm", &term).await;
        assert_eq!(
            status, 400,
            "case {token_case:?}: a repeated term create must be refused, got {status} with \
             {body}"
        );
        assert!(
            error_code(&body).contains("AlreadyExistsException"),
            "case {token_case:?}: expected AlreadyExistsException, got {body}"
        );
    }
}

/// RULE: a `ClientToken` outside what `HashString`'s expression admits is refused before
/// anything is stored — the expression admits the printable ranges and the tab and nothing
/// else, so a token carrying a line terminator is no token this service takes.
#[tokio::test]
async fn a_client_token_outside_the_modelled_expression_is_refused() {
    let router = emulator();

    // (case, the token, whether the request must be served)
    let rows: Vec<(&str, String, bool)> = vec![
        ("a token carrying a line feed", "line\nfeed".to_string(), false),
        ("a token ending in a line feed", "trailing\n".to_string(), false),
        (
            "a token carrying a carriage return",
            "carriage\rreturn".to_string(),
            false,
        ),
        ("a token carrying a tab", "tab\there".to_string(), true),
        ("a plain token", "plain-token".to_string(), true),
    ];

    for (index, (case, token, served)) in rows.iter().enumerate() {
        let name = format!("TokenShape{index}");
        let (status, body) = call(
            &router,
            "PutFormType",
            &json!({
                "Name": &name,
                "Schema": format!("structure {name} {{ a: String }}"),
                "ClientToken": token,
            }),
        )
        .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: the token must be served, got {status} with {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: the token must be refused, got {status} with {body}"
        );
        assert!(
            error_message(&body).contains("at 'clientToken' failed to satisfy constraint"),
            "case {case:?}: the clause must name the token member, got {body}"
        );

        // Nothing was stored for a refused request.
        let (read_status, read_body) =
            call(&router, "GetFormType", &json!({ "Identifier": &name })).await;
        assert_eq!(
            read_status, 400,
            "case {case:?}: a refused put must store nothing, got {read_status} with {read_body}"
        );
    }
}

/// RULE: the answer a replay is owed is the FIRST answer, so a write that lands on the same
/// resource under ANOTHER token between a request and its replay neither makes that replay
/// apply again nor changes what it answers.
///
/// The rows differ along the write whose replay is driven: the asset put, the asset update and
/// the form type put, each with an intervening write of its own kind.
#[tokio::test]
async fn a_replay_after_an_intervening_write_answers_the_first_request_and_writes_nothing() {
    let router = emulator();

    // The asset put.
    let put = json!({
        "Identifier": "intervened-asset",
        "Name": "quarterly ledger",
        "Description": "ledger owned by finance",
        "AssetTypeId": CATALOG_ASSET_TYPE,
        "Forms": {},
        "ClientToken": "first-token",
    });
    let first = ok(&router, "PutAsset", &written_as_reported(&put)).await;
    let mut intervening = put.clone();
    intervening["Name"] = json!("renamed ledger");
    intervening["ClientToken"] = json!("second-token");
    ok(&router, "PutAsset", &written_as_reported(&intervening)).await;
    let held = read_asset(&router, "intervened-asset").await;

    let replayed = ok(&router, "PutAsset", &written_as_reported(&put)).await;
    assert_eq!(
        replayed, first,
        "case the asset put: a replay must answer the first request's own answer; expected \
         {first}, got {replayed}"
    );
    assert_eq!(
        read_asset(&router, "intervened-asset").await,
        held,
        "case the asset put: a replay must leave the intervening write's record standing"
    );

    // The asset update, over the asset the puts above left behind.
    let update = json!({
        "Identifier": "intervened-asset",
        "Name": "runbook published",
        "Description": "published",
        "ClientToken": "update-token",
    });
    let first_update = ok(&router, "UpdateAsset", &update).await;
    let mut intervening = update.clone();
    intervening["Name"] = json!("runbook reviewed");
    intervening["Description"] = json!("reviewed once");
    intervening["ClientToken"] = json!("another-update-token");
    ok(&router, "UpdateAsset", &intervening).await;
    let held = read_asset(&router, "intervened-asset").await;

    let replayed = ok(&router, "UpdateAsset", &update).await;
    assert_eq!(
        replayed, first_update,
        "case the asset update: a retry must answer the first request's own answer; expected \
         {first_update}, got {replayed}"
    );
    assert_eq!(
        read_asset(&router, "intervened-asset").await,
        held,
        "case the asset update: a retry must leave the intervening write's record standing"
    );

    // The form type put.
    let form_type = json!({
        "Name": "InterveningForm",
        "Schema": "structure InterveningForm { a: String }",
        "ClientToken": "form-token",
    });
    let first_form = ok(&router, "PutFormType", &form_type).await;
    let mut intervening = form_type.clone();
    intervening["Schema"] = json!("structure InterveningForm { b: Integer }");
    intervening["ClientToken"] = json!("another-form-token");
    ok(&router, "PutFormType", &intervening).await;
    let held = ok(
        &router,
        "GetFormType",
        &json!({ "Identifier": "InterveningForm" }),
    )
    .await;

    let replayed = ok(&router, "PutFormType", &form_type).await;
    assert_eq!(
        replayed, first_form,
        "case the form type put: a replay must answer the first request's own answer; expected \
         {first_form}, got {replayed}"
    );
    assert_eq!(
        ok(
            &router,
            "GetFormType",
            &json!({ "Identifier": "InterveningForm" }),
        )
        .await,
        held,
        "case the form type put: a replay must leave the intervening write's record standing"
    );
}

/// RULE: the attachment write answers a replay with the first request's own answer and leaves
/// the slot holding the content that request carried, and the same token carrying another
/// document is refused with the stored attachment left as it was.
#[tokio::test]
async fn a_put_attachment_token_replays_the_one_request_it_was_served_for() {
    let router = emulator();
    ok(
        &router,
        "PutAsset",
        &written_as_reported(&json!({
            "Identifier": "attachment-token-asset",
            "Name": "Attached",
            "AssetTypeId": CATALOG_ASSET_TYPE,
            "Forms": {},
        })),
    )
    .await;

    let write = json!({
        "AssetIdentifier": "attachment-token-asset",
        "AttachmentName": "tokened",
        "FormTypeId": "catalog::Resource",
        "Content": "{\"token\":\"first\"}",
        "ClientToken": "attachment-token",
    });
    let first = ok(&router, "PutAttachment", &written_as_reported(&write)).await;
    let held = read_asset(&router, "attachment-token-asset").await;

    let replayed = ok(&router, "PutAttachment", &written_as_reported(&write)).await;
    assert_eq!(
        replayed, first,
        "case the replay: a replay must answer the first request's own answer; expected {first}, \
         got {replayed}"
    );
    assert_eq!(
        read_asset(&router, "attachment-token-asset").await,
        held,
        "case the replay: a replay must leave the slot holding its own content"
    );

    let mut changed = write.clone();
    changed["Content"] = json!("{\"token\":\"changed\"}");
    let (status, body) = call(&router, "PutAttachment", &written_as_reported(&changed)).await;
    assert_eq!(
        status, 400,
        "case the reuse: a reused token must be refused, got {status} with {body}"
    );
    assert_eq!(
        error_message(&body),
        TOKEN_REUSED,
        "case the reuse: unexpected refusal wording, got {body}"
    );
    assert_eq!(
        read_asset(&router, "attachment-token-asset").await,
        held,
        "case the reuse: a refused write must leave the stored attachment as it was"
    );

    // A fresh token is no replay: the same change is applied under it.
    let mut fresh = changed.clone();
    fresh["ClientToken"] = json!("another-attachment-token");
    ok(&router, "PutAttachment", &written_as_reported(&fresh)).await;
    let read = read_asset(&router, "attachment-token-asset").await;
    assert_eq!(
        read.pointer("/Attachments/tokened/Content"),
        Some(&json!("{\"token\":\"changed\"}")),
        "case a fresh token: the write must replace the attachment, got {read}"
    );
}

/// The form type every attachment below names: one the catalog itself defines, so no row has to
/// register one of its own.
const CATALOG_FORM_TYPE: &str = "catalog::Resource";

/// Store an asset for one row of the table below to attach to.
async fn given_asset(router: &MultiServiceRouter, identifier: &str) {
    ok(
        router,
        "PutAsset",
        &written_as_reported(&json!({
            "Identifier": identifier,
            "Name": "Attached",
            "AssetTypeId": CATALOG_ASSET_TYPE,
            "Forms": {},
        })),
    )
    .await;
}

/// The document the asset `identifier` reports under the attachment `name`, as a read of the
/// asset reports it.
async fn attachment_content(
    router: &MultiServiceRouter,
    identifier: &str,
    name: &str,
) -> Option<Value> {
    read_asset(router, identifier)
        .await
        .pointer(&format!("/Attachments/{name}/Content"))
        .cloned()
}

/// The names the asset `identifier` reports attachments under, sorted — the map is a JSON
/// object, whose member order is no part of the answer.
async fn attachment_names(router: &MultiServiceRouter, identifier: &str) -> Vec<String> {
    let read = read_asset(router, identifier).await;
    let mut names: Vec<String> = read
        .get("Attachments")
        .and_then(Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// RULE: the attachment slot is last-wins, and its record carries nothing stamped per call, so a
/// REPLAY of a tokened attachment write applies that write's own content again — the slot reads
/// the replayed document even where writes under other tokens have overwritten it since — while
/// answering the first delivery's own answer and leaving every other attachment of the asset
/// where it is.
///
/// The rows differ along what the rule generalises over: the document the replayed write
/// carries and the form it is reported in, the attachment name, how many writes under other
/// tokens landed on the slot in between, and whether the asset holds a second attachment the
/// replay must not touch.
#[tokio::test]
async fn a_put_attachment_replay_reapplies_its_content_over_an_intervening_overwrite() {
    let router = emulator();

    // One attachment name beside the longest the model admits: `AttachmentName` is
    // "len 1..256, pattern ^[a-zA-Z][a-zA-Z0-9_]*$"
    // (`smithy_query(query="shape",shape="AttachmentName")`).
    let longest_name = format!("a{}", "x".repeat(255));

    // One row of the table below.
    struct Row {
        /// The case this row stands for.
        case: &'static str,
        /// The attachment name the writes address.
        name: String,
        /// The document the replayed write sends.
        sent: &'static str,
        /// The document a read of the asset reports for it.
        reported: &'static str,
        /// The documents the writes under tokens of their own send, in order.
        intervening: Vec<&'static str>,
        /// Whether the asset holds a second attachment the replay must not touch.
        beside: bool,
    }

    let rows: Vec<Row> = vec![
        Row {
            case: "a compact document and one intervening overwrite",
            name: "qualityGate".to_string(),
            sent: r#"{"grade":"amber","owner":"ingest"}"#,
            reported: r#"{"grade":"amber","owner":"ingest"}"#,
            intervening: vec![r#"{"grade":"green","owner":"ingest"}"#],
            beside: false,
        },
        Row {
            case: "a spaced document, reported compact, beside another attachment",
            name: "spaced".to_string(),
            sent: r#"{ "grade" : "amber" , "tags" : [ "a" , "b" ] }"#,
            reported: r#"{"grade":"amber","tags":["a","b"]}"#,
            intervening: vec![r#"{"grade":"green"}"#],
            beside: true,
        },
        Row {
            case: "text that is no JSON document at all, and two intervening overwrites",
            name: "plain".to_string(),
            sent: "grade: amber",
            reported: "grade: amber",
            intervening: vec!["grade: green", "grade: red"],
            beside: false,
        },
        Row {
            case: "an empty document and one intervening overwrite",
            name: "empty".to_string(),
            sent: "{ }",
            reported: "{}",
            intervening: vec![r#"{"grade":"green"}"#],
            beside: true,
        },
        Row {
            case: "the longest attachment name the model admits",
            name: longest_name,
            sent: r#"{"owner":"alpha"}"#,
            reported: r#"{"owner":"alpha"}"#,
            intervening: vec![r#"{"owner":"beta"}"#],
            beside: false,
        },
        Row {
            case: "no intervening write at all",
            name: "untouched".to_string(),
            sent: r#"{"owner":"alpha"}"#,
            reported: r#"{"owner":"alpha"}"#,
            intervening: vec![],
            beside: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let Row {
            case,
            name,
            sent,
            reported,
            intervening,
            beside,
        } = row;
        let identifier = format!("replayed-attachment-{index}");
        given_asset(&router, &identifier).await;

        // A second attachment, written before the slot under test, that the replay must leave
        // exactly where it is.
        let sidecar = r#"{"side":"car"}"#;
        if *beside {
            ok(
                &router,
                "PutAttachment",
                &written_as_reported(&json!({
                    "AssetIdentifier": &identifier,
                    "AttachmentName": "sidecar",
                    "FormTypeId": CATALOG_FORM_TYPE,
                    "Content": sidecar,
                })),
            )
            .await;
        }

        let write = json!({
            "AssetIdentifier": &identifier,
            "AttachmentName": name,
            "FormTypeId": CATALOG_FORM_TYPE,
            "Content": sent,
            "ClientToken": format!("replayed-token-{index}"),
        });
        let first = ok(&router, "PutAttachment", &written_as_reported(&write)).await;
        assert_eq!(
            attachment_content(&router, &identifier, name).await,
            Some(json!(reported)),
            "case {case:?}: the first write must land on the slot"
        );

        // Writes under tokens of their own, each landing on the same slot: the slot holds the
        // last of them.
        for (step, content) in intervening.iter().enumerate() {
            let mut overwrite = write.clone();
            overwrite["Content"] = json!(content);
            overwrite["ClientToken"] = json!(format!("overwrite-token-{index}-{step}"));
            ok(&router, "PutAttachment", &written_as_reported(&overwrite)).await;
        }
        if let Some(last) = intervening.last() {
            assert_eq!(
                attachment_content(&router, &identifier, name).await,
                Some(json!(last)),
                "case {case:?}: the intervening write must land on the slot"
            );
        }

        // The REPLAY: the first request verbatim, under the token it first carried.
        let replayed = ok(&router, "PutAttachment", &written_as_reported(&write)).await;
        assert_eq!(
            replayed, first,
            "case {case:?}: a replay must answer the first delivery's own answer; expected \
             {first}, got {replayed}"
        );
        let after = attachment_content(&router, &identifier, name).await;
        assert_eq!(
            after,
            Some(json!(reported)),
            "case {case:?}: a replay must write its own content back onto the slot, got {after:?}"
        );

        // Every other attachment of the asset is where it was.
        let mut expected_names: Vec<String> = vec![name.clone()];
        if *beside {
            expected_names.push("sidecar".to_string());
            let held = attachment_content(&router, &identifier, "sidecar").await;
            assert_eq!(
                held,
                Some(json!(sidecar)),
                "case {case:?}: a replay must leave the asset's other attachment alone, got \
                 {held:?}"
            );
        }
        expected_names.sort();
        let names = attachment_names(&router, &identifier).await;
        assert_eq!(
            names, expected_names,
            "case {case:?}: a replay must leave the attachment names as they were, got {names:?}"
        );
    }
}
