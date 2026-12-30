// SPDX-License-Identifier: CC0-1.0

//! The member names this service PUBLISHES for the requests a client fills in.
//!
//! RULE under test: where this crate's overlay model (`smithy-model/local-additions.json`, see
//! `smithy-model/LOCAL-ADDITIONS.md`) restates a shape a REQUEST is deserialized from — the
//! shape the crate's input type, and so every client model generated from this service's
//! published surface, is rendered from — every member the published snapshot declares is
//! restated under the snapshot's OWN name, at the snapshot's own target and with the
//! snapshot's own traits, and a second spelling the service also accepts is only ADDED beside
//! them, carrying no `@required` of its own. So a client written against the API as the model
//! defines it can state every member of a request, and a requirement that only the member's
//! DOCUMENTATION states is the handler's to state rather than the shape's.
//!
//! Why a suite of its own: the overlay SHADOWS the snapshot's shape of the same name, so the
//! published request surface is the overlay's member list and nothing else. An overlay that
//! renames a member it restates, or marks one required the snapshot leaves optional, refuses a
//! conforming client's call before any handler runs — the call never reaches the emulator at
//! all — which no suite driving the service with the service's own spelling would notice. The
//! first test therefore compares the two model files member for member, over every request
//! shape the overlay restates. The second drives the surface over the wire for the half the
//! member list alone cannot show: that the asset type is published OPTIONAL, so a put that
//! states none reaches the handler rather than the request boundary.
//!
//! What a put spelled with the modelled member names STORES, and the attachment flow that
//! hangs off it, is pinned by `crate::asset_form_request_member_names`, whose table drives both
//! published spellings of both identifiers end to end; this suite does not repeat it.
//!
//! The rows differ along what the rule generalises over: which restated request shape is
//! checked and what kind of member it adds (a second spelling of an identifier, a setting, an
//! encryption directive); and on the wire, how the asset type misses.

use serde_json::{json, Map, Value};

use crate::wire::{
    call, carried_catalog_answer, constraint_message, emulator, error_code, error_message, ok,
    ASSET_TYPE_IDENTIFIER_REQUIRED,
};

/// The published snapshot every wire shape of this crate is generated from.
const SNAPSHOT: &str = "smithy-model/com-amazonaws-glue-awsglue.json";

/// The overlay model beside it, which the request types of this suite's surface are rendered
/// from.
const OVERLAY: &str = "smithy-model/local-additions.json";

/// One row of the model table: a request shape the overlay restates, and the members it adds
/// to the snapshot's own list.
///
/// Source: the `#[smithy_macros::smithy(shape = …, model = "smithy-model/local-additions.json")]`
/// declarations of `src/ops/types/recorded_catalog_shapes.rs` — every INPUT shape of this crate
/// rendered from the overlay.
const RESTATED_REQUEST_SHAPES: &[(&str, &str, &[&str])] = &[
    (
        "the asset put's request",
        "com.amazonaws.glue#PutAssetRequest",
        &["AssetTypeId"],
    ),
    (
        "one form of an asset put",
        "com.amazonaws.glue#AssetFormInput",
        &["FormTypeId"],
    ),
    (
        "the attachment write's request",
        "com.amazonaws.glue#PutAttachmentRequest",
        &["FormTypeId"],
    ),
    (
        "the catalog export write's request",
        "com.amazonaws.glue#PutDataCatalogExportConfigurationInput",
        &["EncryptionConfiguration", "ExportSetting"],
    ),
];

/// The `shapes` object of one model file of this crate, keyed by shape id.
fn shapes_of(path: &str) -> Map<String, Value> {
    let text = std::fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_else(|error| panic!("case {path}: the model file reads back: {error}"));
    let parsed: Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("case {path}: the model file parses: {error}"));
    parsed["shapes"]
        .as_object()
        .unwrap_or_else(|| panic!("case {path}: a Smithy model declares shapes"))
        .clone()
}

/// `declaration` with every documentation trait dropped, recursively — and with a traits object
/// left empty by that dropped too, so a member the snapshot documents compares equal to the
/// same member restated with no traits at all.
///
/// Documentation is prose: what the overlay restates is what codegen and the request-boundary
/// walk READ — targets, types and constraint traits — so comparing declarations ignores the one
/// trait that carries no wire behaviour.
fn without_docs(declaration: &Value) -> Value {
    match declaration {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .filter(|(key, _)| key.as_str() != "smithy.api#documentation")
                .map(|(key, value)| (key.clone(), without_docs(value)))
                .filter(|(key, value)| {
                    key.as_str() != "traits" || !value.as_object().is_some_and(Map::is_empty)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_docs).collect()),
        other => other.clone(),
    }
}

/// The members one shape of a model declares, keyed by member name.
fn members_of(case: &str, shapes: &Map<String, Value>, shape_id: &str) -> Map<String, Value> {
    shapes
        .get(shape_id)
        .unwrap_or_else(|| panic!("case {case}: {shape_id} must be declared"))
        .get("members")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("case {case}: {shape_id} must declare members"))
        .clone()
}

// ---------------------------------------------------------------------------
// 1. The published request surface against the snapshot it restates
// ---------------------------------------------------------------------------

/// Every request shape the overlay publishes carries the snapshot's own members, under the
/// snapshot's own names and traits, plus exactly the spellings it adds — each of them optional.
#[test]
fn every_published_request_shape_restates_the_snapshots_members_and_adds_only_optional_ones() {
    let snapshot = shapes_of(SNAPSHOT);
    let overlay = shapes_of(OVERLAY);

    for (case, shape_id, additions) in RESTATED_REQUEST_SHAPES {
        let declared = members_of(case, &snapshot, shape_id);
        let published = members_of(case, &overlay, shape_id);

        // Every modelled member is published as the snapshot declares it: the same name, the
        // same target, and the same traits — so a member the snapshot leaves optional is not
        // published as required, and one it marks required still is.
        for (member, modelled) in &declared {
            let found = published.get(member).unwrap_or_else(|| {
                panic!(
                    "case {case}: {shape_id} must publish the modelled member {member}, \
                     published {:?}",
                    published.keys().collect::<Vec<_>>()
                )
            });
            assert_eq!(
                without_docs(found),
                without_docs(modelled),
                "case {case}: {member} must be published as the snapshot declares it, got {found}"
            );
        }

        // And it adds exactly the spellings this crate accepts beside them — so a snapshot
        // refresh that declares one itself, or an overlay that invents another, fails here.
        // Compared as a SET: the order members are declared in is no part of the rule.
        let mut added: Vec<&str> = published
            .keys()
            .filter(|member| !declared.contains_key(*member))
            .map(String::as_str)
            .collect();
        added.sort_unstable();
        let mut expected: Vec<&str> = additions.to_vec();
        expected.sort_unstable();
        assert_eq!(
            added, expected,
            "case {case}: expected the added members {expected:?}, got {added:?}"
        );

        // An ADDED member is a second way to state a value, never a new requirement: a client
        // generated from the snapshot's member names states none of them.
        for member in *additions {
            let traits = published[*member]
                .get("traits")
                .cloned()
                .unwrap_or(Value::Null);
            assert!(
                traits.get("smithy.api#required").is_none(),
                "case {case}: the added member {member} must stay optional, got {traits}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 2. What the published requiredness means on the wire
// ---------------------------------------------------------------------------

/// Register a form type under `name`, which the asset surface's writes resolve their form types
/// against.
async fn given_form_type(router: &smithy_server_runtime::MultiServiceRouter, name: &str) {
    ok(
        router,
        "PutFormType",
        &json!({ "Name": name, "Schema": format!("structure {name} {{ note: String }}") }),
    )
    .await;
}

/// The asset type is published as the snapshot declares it — optional — so a put that states
/// none reaches the HANDLER, which is what states the requirement the member's documentation
/// declares ("This field is required"); a value outside the member's modelled bounds is still
/// refused before the handler, and neither refusal stores an asset.
///
/// The rows differ along how the asset type misses: stated under no member name at all, and
/// stated as a value shorter than the modelled `@length` bound admits.
#[tokio::test]
async fn the_asset_types_requirement_is_the_handlers_and_not_the_published_shapes() {
    let router = emulator();
    given_form_type(&router, "DetailsForm").await;

    let unstated = "no-asset-type";
    let (status, body) = call(
        &router,
        "PutAsset",
        &json!({
            "Identifier": unstated,
            "Name": unstated,
            "Forms": { "Details": { "FormTypeIdentifier": "DetailsForm", "Content": "{}" } },
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"no asset type under either member name\": expected 400, got {status} with {body}"
    );
    assert!(
        error_code(&body).contains("InvalidInputException"),
        "case \"no asset type under either member name\": expected InvalidInputException, \
         got {body}"
    );
    // The handler's own sentence, in the modelled error's own `Message` member — not the
    // request-boundary refusal of a missing required member, whose clause is the validation
    // envelope's.
    assert_eq!(
        error_message(&body),
        ASSET_TYPE_IDENTIFIER_REQUIRED,
        "case \"no asset type under either member name\": expected the handler's refusal, \
         got {body}"
    );
    // The front end serving this surface carries that answer out beside it, so the member an
    // SDK reads an error's text from carries the document the handler's answer states — and
    // neither member carries the boundary's own validation clause, which is what a published
    // `@required` member would have earned.
    assert_eq!(
        constraint_message(&body),
        carried_catalog_answer(Some(ASSET_TYPE_IDENTIFIER_REQUIRED)),
        "case \"no asset type under either member name\": expected the handler's refusal to be \
         carried out as the surface's front end carries one, got {body}"
    );
    assert!(
        !error_message(&body).contains("validation error detected"),
        "case \"no asset type under either member name\": the published member carries no \
         @required, so the boundary must not refuse the request, got {body}"
    );

    // The bounds the snapshot states for the member are published with it: `AssetTypeId` is
    // "len 1..256" (`smithy_query shape=AssetTypeId`), so the empty string is refused BEFORE
    // the handler — which is why the refusal is not the handler's own sentence.
    let under_bound = "asset-type-under-bound";
    let (status, body) = call(
        &router,
        "PutAsset",
        &json!({
            "AssetTypeIdentifier": "",
            "Identifier": under_bound,
            "Name": under_bound,
            "Forms": { "Details": { "FormTypeIdentifier": "DetailsForm", "Content": "{}" } },
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"an asset type shorter than the modelled bound\": expected 400, got {status} \
         with {body}"
    );
    assert_ne!(
        error_message(&body),
        ASSET_TYPE_IDENTIFIER_REQUIRED,
        "case \"an asset type shorter than the modelled bound\": the modelled bound must be \
         enforced before the handler's own requirement, got {body}"
    );

    // Neither refusal stored anything a read can find: the asset surface answers a miss with
    // its modelled `EntityNotFoundException`.
    for case in [unstated, under_bound] {
        let (status, body) = call(&router, "GetAsset", &json!({ "Identifier": case })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a refused put must store no asset, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("EntityNotFoundException"),
            "case {case:?}: expected EntityNotFoundException from the read, got {body}"
        );
    }
}
