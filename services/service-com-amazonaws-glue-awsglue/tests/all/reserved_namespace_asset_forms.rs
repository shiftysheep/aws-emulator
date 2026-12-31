// SPDX-License-Identifier: CC0-1.0

//! Which FORM a caller may set on an asset: the namespace a form's NAME is qualified by.
//!
//! # The rule
//!
//! A form of an asset is keyed by its name, and that name is the caller's own — except in the
//! namespace the service reserves for the types and forms IT defines (`amazon`, and every
//! namespace nested inside it, which is how this catalog spells its own published types:
//! `amazon::ReferenceLink`, `amazon.glue::Table`). A form keyed there belongs to the service,
//! so a `PutAsset` may carry it only as the form of the asset's OWN type — the key equal to the
//! asset type the same request names — and any other such entry is refused with HTTP 400 and
//! this operation's modelled `InvalidInputException`, naming the key the request carried, with
//! nothing stored. A key carrying no namespace, or one in a namespace the service does not
//! reserve, is the caller's own and is stored whatever it spells.
//!
//! The rows below differ along what the rule generalises over: the namespace the form key is
//! qualified by (the reserved one, one nested inside it, one the service does not reserve, none
//! at all), the name inside it, and the asset type the same request names (an unknown one, a
//! built-in one the key matches, a built-in one it does not).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// A form type of the catalog's own, which every row below names as its entry's form type: a
/// namespace-qualified reference names a type the catalog defines, so no row has to register one
/// for its form entry to resolve (`crate::catalog_defined_type_namespaces` pins that rule).
const CATALOG_DEFINED_FORM_TYPE: &str = "amazon::ReferenceLink";

/// The `Name` every put below stores its asset under.
const PUT_NAME: &str = "ReservedNamespaceForms";

/// One row: the asset type a put names, the form key it carries, and whether the catalog may
/// store it.
struct Row {
    case: &'static str,
    /// The asset identifier the row writes under, free per row so one row's record cannot be
    /// read for another's.
    identifier: &'static str,
    /// The `AssetTypeIdentifier` the put names the asset's type by.
    asset_type: String,
    /// The name the asset's one form is keyed by — what the rule is about.
    form_key: &'static str,
    /// Whether the put must be served.
    served: bool,
}

/// Store an asset carrying exactly one form, keyed by `form_key`.
async fn put_asset(router: &MultiServiceRouter, row: &Row, content: &str) -> (u16, Value) {
    call(
        router,
        "PutAsset",
        &json!({
            "Identifier": row.identifier,
            "AssetTypeIdentifier": &row.asset_type,
            "Name": PUT_NAME,
            "Forms": {
                row.form_key: {
                    "FormTypeIdentifier": CATALOG_DEFINED_FORM_TYPE,
                    "Content": content,
                },
            },
        }),
    )
    .await
}

/// The sentence a put refused for a form the caller may not author states.
fn reserved_form_refusal(form_key: &str) -> String {
    format!("forms in the reserved 'amazon' namespace are not allowed in PutAsset: {form_key}")
}

/// RULE: a form keyed in the namespace the service reserves for its own definitions may be
/// supplied only as the form of the asset's own type; every other such entry is refused as
/// invalid input naming that key and stores nothing, while a key outside that namespace is the
/// caller's own and round-trips.
#[tokio::test]
async fn a_reserved_namespace_form_is_only_the_assets_own_types_form() {
    let router = emulator();

    // An asset type no catalog defines, inside the bound its member declares
    // (`AssetTypeId`'s `length 1..256`, `smithy_query shape=AssetTypeId`).
    let unknown_type = "T".repeat(256);

    let rows: Vec<Row> = vec![
        Row {
            case: "the reserved key under an asset type nothing defines",
            identifier: "reserved-under-unknown",
            asset_type: unknown_type.clone(),
            form_key: "amazon::ReferenceLink",
            served: false,
        },
        Row {
            case: "the reserved key under an asset type of this account's own",
            identifier: "reserved-under-own",
            asset_type: "OrderAssetType".to_string(),
            form_key: "amazon::ReferenceLink",
            served: false,
        },
        Row {
            case: "a reserved key naming another built-in type",
            identifier: "reserved-other-builtin",
            asset_type: "amazon::ReferenceLink".to_string(),
            form_key: "amazon.glue::Table",
            served: false,
        },
        Row {
            case: "a key in a namespace nested inside the reserved one",
            identifier: "reserved-nested",
            asset_type: "amazon.glue::Table".to_string(),
            form_key: "amazon.datazone::AssetCommonDetailsForm",
            served: false,
        },
        Row {
            case: "a reserved key whose name no type carries",
            identifier: "reserved-unknown-name",
            asset_type: "amazon::ReferenceLink".to_string(),
            form_key: "amazon::Lineage",
            served: false,
        },
        Row {
            case: "the reserved key as the asset's own type's form",
            identifier: "reserved-own-type",
            asset_type: "amazon::ReferenceLink".to_string(),
            form_key: "amazon::ReferenceLink",
            served: true,
        },
        Row {
            case: "a nested reserved key as the asset's own type's form",
            identifier: "nested-own-type",
            asset_type: "amazon.glue::Table".to_string(),
            form_key: "amazon.glue::Table",
            served: true,
        },
        Row {
            case: "a key in a namespace the service does not reserve",
            identifier: "partner-namespace",
            asset_type: "OrderAssetType".to_string(),
            form_key: "partner_catalog::Reference",
            served: true,
        },
        Row {
            case: "a key carrying no namespace at all, under an asset type nothing defines",
            identifier: "unqualified-key",
            asset_type: unknown_type.clone(),
            form_key: "ReferenceLink",
            served: true,
        },
        Row {
            case: "a key whose namespace only opens like the reserved one",
            identifier: "amazonian-namespace",
            asset_type: "OrderAssetType".to_string(),
            form_key: "amazonian::Reference",
            served: true,
        },
    ];

    for row in &rows {
        let case = row.case;
        let content = format!("{{\"uri\":\"s3://amzn-s3-demo-bucket/{}\"}}", row.identifier);
        let (status, body) = put_asset(&router, row, &content).await;

        if !row.served {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the put to be refused, got {status} with {body}"
            );
            assert!(
                error_code(&body).ends_with("InvalidInputException"),
                "case {case:?}: expected InvalidInputException, got {} in {body}",
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                reserved_form_refusal(row.form_key),
                "case {case:?}: unexpected refusal wording, got {body}"
            );

            // Nothing was stored: the refused put left no asset behind for a later read.
            let (status, read) = call(
                &router,
                "GetAsset",
                &json!({ "Identifier": row.identifier }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: the refused put must store nothing, got {status} with {read}"
            );
            assert_eq!(
                error_message(&read),
                format!("Asset not found: {}", row.identifier),
                "case {case:?}: expected the asset miss, got {read}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected the put to be served, got {status} with {body}"
        );
        assert_eq!(
            (
                body.get("Id").and_then(Value::as_str),
                body.get("Name").and_then(Value::as_str),
                body.get("AssetTypeId").and_then(Value::as_str),
            ),
            (
                Some(row.identifier),
                Some(PUT_NAME),
                Some(row.asset_type.as_str()),
            ),
            "case {case:?}: the put must report the asset it stored, got {body}"
        );

        // Read back through the implemented reader: the form the put stored is the catalog's
        // record of it, keyed by the name the request chose.
        let read = ok(
            &router,
            "GetAsset",
            &json!({ "Identifier": row.identifier }),
        )
        .await;
        assert_eq!(
            read.pointer(&format!("/Forms/{}/Content", row.form_key)),
            Some(&json!(content)),
            "case {case:?}: the read must report the form the put stored, got {read}"
        );
    }
}

/// RULE (the ordering half): a put carrying a form the caller may not author is refused for
/// THAT form whatever else the request carries beside it — the refusal names the offending key
/// and not whichever entry a map walk reached first.
#[tokio::test]
async fn the_refusal_names_the_reserved_form_beside_a_caller_authored_one() {
    let router = emulator();

    let (status, body) = call(
        &router,
        "PutAsset",
        &json!({
            "Identifier": "mixed-forms",
            "AssetTypeIdentifier": "OrderAssetType",
            "Name": PUT_NAME,
            "Forms": {
                "Details": {
                    "FormTypeIdentifier": CATALOG_DEFINED_FORM_TYPE,
                    "Content": "{\"note\":\"mine\"}",
                },
                "amazon::ReferenceLink": {
                    "FormTypeIdentifier": CATALOG_DEFINED_FORM_TYPE,
                    "Content": "{\"uri\":\"s3://amzn-s3-demo-bucket/mixed\"}",
                },
            },
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a put carrying a reserved form beside a caller's own must be refused, got {status} \
         with {body}"
    );
    assert_eq!(
        error_message(&body),
        reserved_form_refusal("amazon::ReferenceLink"),
        "the refusal must name the reserved form key, got {body}"
    );
}
