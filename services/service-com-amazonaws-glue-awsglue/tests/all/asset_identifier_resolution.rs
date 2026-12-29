// SPDX-License-Identifier: CC0-1.0

//! An `AssetId` is RESOLVED by the business-metadata catalog, not constraint-checked on the
//! wire.
//!
//! RULE: every operation that ADDRESSES an asset by its identifier answers from the catalog's
//! own records — the asset the identifier names, or this surface's modelled
//! `EntityNotFoundException` and the sentence `Asset not found: <identifier>` for one it holds
//! nothing under — whatever shape that identifier has, and `PutAsset` stores the identifier its
//! caller chose verbatim and reports it back. The `@length` and `@pattern` the model declares
//! on `AssetId` (`smithy_query(query="shape",shape="AssetId")`: `@length 1..1087`, pattern
//! `^[a-zA-Z0-9\-\:\/\.\_\*]+$`) therefore reach no request: a probe for an asset is told the
//! not-found it branches on and never a constraint refusal.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: the operation addressing the asset
//! (the read, the write, the update, both attachment operations, both glossary term operations
//! and the iterable-form batch read), and the SHAPE of the identifier — inside the modelled
//! expression, carrying punctuation outside it, at the published length bound, one past it and
//! far past it.
//!
//! The one shape that is NOT resolved is a member carrying no value at all: it names no asset,
//! so it is refused as the missing parameter it is, which the suite's own table below pins over
//! every operation of the surface.
//!
//! `DeleteAsset` is no row of the miss table and is driven by the round-trip suite below
//! instead: it models no miss at all (`smithy_query(query="operation",
//! operation="DeleteAsset")` declares no `EntityNotFoundException`), so an identifier it holds
//! nothing under removes nothing and is still served. `ListIterableForms` is no row either: it
//! resolves an `AssetId` the same way, and the suite that drives the whole of that operation
//! asserts the rule over the same identifier shapes
//! (`crate::iterable_form_item_listing`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    call, catalog_refusal_message, emulator, error_code, error_message, ok, written_as_reported,
};

/// The published maximum of `AssetId`: "len 1..1087"
/// (`smithy_query(query="shape",shape="AssetId")`).
const MAX_ASSET_ID_LENGTH: usize = 1087;

/// The asset type every asset below is an instance of: a definition of the catalog's own, which
/// needs no registration.
const CATALOG_ASSET_TYPE: &str = "catalog::Table";

/// A form `GlossaryTermId` admits, so the term list of the two association requests below is
/// inside its own modelled constraint ("len 1..36", pattern `^[a-z0-9]+$` —
/// `smithy_query(query="shape",shape="GlossaryTermId")`) and the asset is what the refusal is
/// about.
const A_TERM_ID: &str = "aterm0000000001";

/// Every identifier shape the rule generalises over, as `(case, identifier)`: one the modelled
/// expression admits, ones carrying punctuation it does not, one AT the published length bound,
/// one past it and one far past it.
fn identifier_shapes() -> Vec<(&'static str, String)> {
    vec![
        ("an identifier the modelled expression admits", "plain-asset-id".to_string()),
        ("an identifier carrying a fragment marker", "notes#section_3".to_string()),
        ("an identifier carrying a space", "two words".to_string()),
        ("an identifier carrying a percent sign", "50%-complete".to_string()),
        (
            "an identifier at the published length bound",
            "a".repeat(MAX_ASSET_ID_LENGTH),
        ),
        (
            "an identifier one character past the bound",
            "b".repeat(MAX_ASSET_ID_LENGTH + 1),
        ),
        (
            "an identifier far past the bound",
            "c".repeat(MAX_ASSET_ID_LENGTH * 2),
        ),
    ]
}

/// The requests that ADDRESS the asset `identifier`, as `(case, operation, request)`: one per
/// operation of this surface that resolves an `AssetId`.
fn addressed_by(identifier: &str) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("the asset read", "GetAsset", json!({ "Identifier": identifier })),
        ("the asset update", "UpdateAsset", json!({ "Identifier": identifier, "Name": "Renamed" })),
        (
            "the attachment write",
            "PutAttachment",
            json!({
                "AssetIdentifier": identifier,
                "AttachmentName": "audit",
                "Content": "{}",
                "FormTypeId": "catalog::Resource",
            }),
        ),
        (
            "the attachment delete",
            "DeleteAttachment",
            json!({ "AssetIdentifier": identifier, "AttachmentName": "audit" }),
        ),
        (
            "the glossary term association",
            "AssociateGlossaryTerms",
            json!({ "AssetIdentifier": identifier, "GlossaryTermIdentifiers": [A_TERM_ID] }),
        ),
        (
            "the glossary term disassociation",
            "DisassociateGlossaryTerms",
            json!({ "AssetIdentifier": identifier, "GlossaryTermIdentifiers": [A_TERM_ID] }),
        ),
        (
            "the iterable form batch read",
            "BatchGetIterableForms",
            json!({
                "AssetIdentifier": identifier,
                "IterableFormName": "columns",
                "ItemIdentifiers": ["column_1"],
            }),
        ),
    ]
}

/// RULE: an identifier this catalog holds no asset under is the surface's own miss, whatever
/// shape it has and whichever operation addressed it — never a constraint refusal.
#[tokio::test]
async fn an_identifier_of_any_shape_resolves_to_this_surfaces_own_miss() {
    let router = emulator();

    for (shape_case, identifier) in identifier_shapes() {
        for (operation_case, operation, request) in addressed_by(&identifier) {
            let case = format!("{shape_case}, {operation_case}");
            let (status, body) = call(&router, operation, &written_as_reported(&request)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: an absent asset must be refused with 400, got {status} with \
                 {body}"
            );
            assert!(
                error_code(&body).contains("EntityNotFoundException"),
                "case {case:?}: expected EntityNotFoundException, got {} in {body}",
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                catalog_refusal_message(
                    operation,
                    &format!("Asset not found: {identifier}")
                ),
                "case {case:?}: expected this surface's own miss wording, got {body}"
            );
        }
    }
}

/// RULE (the other side of the same member): a member that NAMES the asset a request addresses
/// and carries NO VALUE names no asset at all, so the request is refused with the operation's
/// modelled `InvalidInputException` stating that parameter's requirement — `<member> is
/// required`, the member spelled as the request model publishes it — rather than resolved and
/// answered as an asset that does not exist.
///
/// The rows differ along what the rule generalises over: the operation (the read, the put, the
/// update, the delete, both attachment operations, both glossary term operations and the
/// iterable-form batch read) and the member each of them names the asset by (`identifier` where
/// the asset is the whole address, `assetIdentifier` where it is named beside the resource the
/// call acts on).
#[tokio::test]
async fn an_identifier_carrying_no_value_is_refused_as_a_missing_parameter() {
    let router = emulator();

    // (case, operation, request, the member the refusal names)
    let mut rows: Vec<(String, &'static str, Value, &'static str)> = addressed_by("")
        .into_iter()
        .map(|(case, operation, request)| {
            let member = if request.get("AssetIdentifier").is_some() {
                "assetIdentifier"
            } else {
                "identifier"
            };
            (case.to_string(), operation, request, member)
        })
        .collect();
    // The two operations the miss table leaves out, because neither resolves an absent asset to
    // a miss: the put MINTS the record under the identifier, and the delete models no miss.
    rows.push((
        "the asset put".to_string(),
        "PutAsset",
        json!({
            "Identifier": "",
            "Name": "Nameless",
            "AssetTypeId": CATALOG_ASSET_TYPE,
            "Forms": {},
        }),
        "identifier",
    ));
    rows.push((
        "the asset delete".to_string(),
        "DeleteAsset",
        json!({ "Identifier": "" }),
        "identifier",
    ));

    for (case, operation, request, member) in &rows {
        let (status, body) = call(&router, operation, &written_as_reported(request)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a value-less identifier must be refused with 400, got {status} with \
             {body}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            format!("{member} is required"),
            "case {case:?}: expected the parameter's requirement, got {body}"
        );
    }

    // The control: nothing was written under the empty identifier by any of them, so the put
    // above minted no record a later read could find.
    let (status, body) = call(&router, "GetAsset", &json!({ "Identifier": "" })).await;
    assert_eq!(
        status, 400,
        "a read of the empty identifier must stay refused, got {status} with {body}"
    );
}

/// RULE: a put stores the identifier its caller chose verbatim, whatever shape it has, and
/// every later read reports it whole — so an identifier the modelled expression does not admit
/// round-trips rather than being refused.
#[tokio::test]
async fn an_identifier_of_any_shape_round_trips_through_a_put() {
    let router = emulator();

    for (case, identifier) in identifier_shapes() {
        let written = ok(
            &router,
            "PutAsset",
            &written_as_reported(&json!({
                "Identifier": &identifier,
                "Name": "Stored",
                "AssetTypeId": CATALOG_ASSET_TYPE,
                "Forms": {},
            })),
        )
        .await;
        assert_eq!(
            written.get("Id").and_then(Value::as_str),
            Some(identifier.as_str()),
            "case {case:?}: the put must report the identifier it stored, got {written}"
        );

        // The identifier the put reported addresses the record: the read answers with it
        // whole, however long it is.
        let read = ok(&router, "GetAsset", &json!({ "Identifier": &identifier })).await;
        assert_eq!(
            read.get("Id").and_then(Value::as_str),
            Some(identifier.as_str()),
            "case {case:?}: the read must report the stored identifier whole, got {read}"
        );
        assert_eq!(
            read.get("Name").and_then(Value::as_str),
            Some("Stored"),
            "case {case:?}: the read must report the asset the put stored, got {read}"
        );

        // And the delete reaches that same record, after which the identifier resolves to
        // nothing again.
        ok(&router, "DeleteAsset", &json!({ "Identifier": &identifier })).await;
        let (status, body) = call(&router, "GetAsset", &json!({ "Identifier": &identifier })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a deleted asset must no longer resolve, got {status} with {body}"
        );
    }
}

/// RULE: the OTHER members of these operations keep the bounds the model declares for them, so
/// nothing about the identifier's resolution widens what the rest of a request may carry.
#[tokio::test]
async fn the_other_members_keep_their_modelled_bounds() {
    let router = emulator();
    let identifier = "bounded-members-asset";
    ok(
        &router,
        "PutAsset",
        &written_as_reported(&json!({
            "Identifier": identifier,
            "Name": "Stored",
            "AssetTypeId": CATALOG_ASSET_TYPE,
            "Forms": {},
        })),
    )
    .await;

    // (case, operation, request, the member path the clause names)
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "an attachment name past its maximum",
            "DeleteAttachment",
            json!({
                "AssetIdentifier": identifier,
                "AttachmentName": format!("A{}", "n".repeat(256)),
            }),
            "attachmentName",
        ),
        (
            "an iterable form name past its maximum",
            "DeleteAttachment",
            json!({
                "AssetIdentifier": identifier,
                "AttachmentName": "audit",
                "IterableFormName": format!("c{}", "o".repeat(256)),
                "ItemIdentifier": "column_1",
            }),
            "iterableFormName",
        ),
        (
            "an update name past its maximum",
            "UpdateAsset",
            json!({ "Identifier": identifier, "Name": "N".repeat(257) }),
            "name",
        ),
    ];

    for (case, operation, request, member_path) in &rows {
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a value past its modelled bound must be refused, got {status} with \
             {body}"
        );
        assert!(
            error_message(&body).contains(&format!("at '{member_path}' failed to satisfy")),
            "case {case:?}: the clause must name {member_path:?}, got {body}"
        );
    }
}

/// RULE (the asset the identifier names is the record the operation acts on): an identifier
/// outside the modelled expression addresses its own record and no other, so two assets whose
/// identifiers differ only in a character the expression does not admit stay two assets.
#[tokio::test]
async fn an_identifier_outside_the_expression_addresses_its_own_record() {
    let router = emulator();

    let rows: Vec<(&str, &str)> = vec![
        ("the plain identifier", "report-2026"),
        ("the same text with a fragment marker", "report-2026#part"),
        ("the same text with a space", "report-2026 part"),
    ];
    for (case, identifier) in &rows {
        ok(
            &router,
            "PutAsset",
            &written_as_reported(&json!({
                "Identifier": identifier,
                "Name": case,
                "AssetTypeId": CATALOG_ASSET_TYPE,
                "Forms": {},
            })),
        )
        .await;
    }

    for (case, identifier) in &rows {
        let read = ok(&router, "GetAsset", &json!({ "Identifier": identifier })).await;
        assert_eq!(
            read.get("Name").and_then(Value::as_str),
            Some(*case),
            "case {case:?}: each identifier must address its own record, got {read}"
        );
    }
}

/// The control: the attachment surface resolves an identifier of any shape before it reads the
/// rest of the request, so a write naming an absent asset reports the ASSET and not the form
/// type beside it.
#[tokio::test]
async fn the_asset_is_what_an_attachment_write_reports_first() {
    let router: MultiServiceRouter = emulator();

    for (case, identifier) in identifier_shapes() {
        let (status, body) = call(
            &router,
            "PutAttachment",
            &written_as_reported(&json!({
                "AssetIdentifier": &identifier,
                "AttachmentName": "audit",
                "Content": "{}",
                "FormTypeId": "NeverRegistered",
            })),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            catalog_refusal_message("PutAttachment", &format!("Asset not found: {identifier}")),
            "case {case:?}: the asset is resolved before the form type, got {body}"
        );
    }
}
