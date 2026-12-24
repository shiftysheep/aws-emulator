// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the one fact `IsService` and `ApplicationType` both name, as
//! `UpdateApplication` (`PATCH /applications/{Arn}`) leaves it — read back through
//! `GetApplication` and through the `applicationType` filter of `ListApplications`.
//!
//! RULE: the application type is the half of that fact this service DERIVES from the
//! deprecated service flag, so an update that moves the flag and names no type of its
//! own stores the type re-derived from the new flag, while a type the request names is
//! stored as sent and a type only a caller can have named is left alone — no stored
//! application reports a derived type contradicting its flag, to a read or to the
//! listing that filters on it.
//!
//! Every assertion goes over the wire through the same [`MultiServiceRouter`] the
//! production emulator mounts (see `harness.rs`): only the HTTP status and the JSON body
//! are inspected, so a response that is not computed from persisted state cannot pass.

use serde_json::{json, Value};

use super::harness::{encode_label, Emulator, Reply, REGION};

/// Every value the model's `ApplicationType` enum publishes
/// (`smithy_query(query="shape", shape="ApplicationType")`), so a row can be checked
/// against the whole filter surface rather than only the type it expects.
const APPLICATION_TYPES: &[&str] = &["STANDARD", "SERVICE", "MCP_SERVER", "A2A_SERVER"];

async fn create(emulator: &Emulator, body: Value) -> Reply {
    emulator
        .send("POST", "/applications", REGION, Some(body))
        .await
}

/// `GET /applications/{Arn}`: the identifier travels in a `@httpLabel`, so its `:` and
/// `/` are percent-encoded.
async fn get(emulator: &Emulator, identifier: &str) -> Reply {
    emulator
        .send(
            "GET",
            &format!("/applications/{}", encode_label(identifier)),
            REGION,
            None,
        )
        .await
}

/// `PATCH /applications/{Arn}` with `body`.
async fn update(emulator: &Emulator, identifier: &str, body: Value) -> Reply {
    emulator
        .send(
            "PATCH",
            &format!("/applications/{}", encode_label(identifier)),
            REGION,
            Some(body),
        )
        .await
}

/// `GET /applications?applicationType=<application_type>`.
async fn list_of_type(emulator: &Emulator, application_type: &str) -> Reply {
    emulator
        .send(
            "GET",
            &format!("/applications?applicationType={application_type}"),
            REGION,
            None,
        )
        .await
}

/// The `IsService` a reply reports: the model defaults the member to false, so a reply
/// that spells out no value reports false.
fn is_service(reply: &Reply) -> bool {
    reply
        .field("IsService")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// The `ApplicationType` a reply reports.
fn application_type(reply: &Reply) -> Option<String> {
    reply.string("ApplicationType")
}

/// The create body of a row: the members every application needs, plus whatever the row
/// sets on top of them.
fn create_body(name: &str, namespace: &str, extra: &Value) -> Value {
    let mut body = json!({
        "Name": name,
        "Namespace": namespace,
        "ApplicationSourceConfig": {
            "ExternalUrlConfig": { "AccessUrl": "https://example.com/flagged" }
        },
    });
    let object = body.as_object_mut().expect("the create body is an object");
    if let Some(extra) = extra.as_object() {
        for (member, value) in extra {
            object.insert(member.clone(), value.clone());
        }
    }
    body
}

/// One row: what the create stored, what the PATCH carries, and the pair a read must
/// report afterwards.
struct Row {
    label: &'static str,
    /// The members the create sends beyond the name, namespace and source config.
    created: Value,
    patch: Value,
    expected_type: &'static str,
    expected_is_service: bool,
}

/// The table. Its rows differ along what the rule generalises over: which half of the
/// fact the create named, whether the PATCH moves the flag, re-sends it unchanged, names
/// a type beside it, names only a type, or touches neither member, and whether the
/// stored type is one the service derives (`STANDARD`, `SERVICE`) or one only a caller
/// can have named (`MCP_SERVER`, `A2A_SERVER`).
fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "the flag raised on an application created with neither member",
            created: json!({}),
            patch: json!({ "IsService": true }),
            expected_type: "SERVICE",
            expected_is_service: true,
        },
        Row {
            label: "the flag cleared on an application the create marked a service",
            created: json!({ "IsService": true }),
            patch: json!({ "IsService": false }),
            expected_type: "STANDARD",
            expected_is_service: false,
        },
        Row {
            label: "the flag re-sent unchanged, so nothing is re-derived",
            created: json!({ "IsService": true }),
            patch: json!({ "IsService": true }),
            expected_type: "SERVICE",
            expected_is_service: true,
        },
        Row {
            label: "the flag re-sent unchanged beside a type the caller named explicitly",
            created: json!({ "IsService": true, "ApplicationType": "STANDARD" }),
            patch: json!({ "IsService": true }),
            expected_type: "STANDARD",
            expected_is_service: true,
        },
        Row {
            label: "the flag raised on an application whose type only a caller can name",
            created: json!({ "ApplicationType": "MCP_SERVER" }),
            patch: json!({ "IsService": true }),
            expected_type: "MCP_SERVER",
            expected_is_service: true,
        },
        Row {
            label: "the flag raised on the other type only a caller can name",
            created: json!({
                "ApplicationType": "A2A_SERVER",
                "AuthConfig": { "AuthType": "CONNECT_JWT" },
            }),
            patch: json!({ "IsService": true }),
            expected_type: "A2A_SERVER",
            expected_is_service: true,
        },
        Row {
            label: "the flag and a type in one body, so the named type is stored",
            created: json!({}),
            patch: json!({ "IsService": true, "ApplicationType": "MCP_SERVER" }),
            expected_type: "MCP_SERVER",
            expected_is_service: true,
        },
        Row {
            label: "the flag raised and the derived type named with it",
            created: json!({}),
            patch: json!({ "IsService": true, "ApplicationType": "SERVICE" }),
            expected_type: "SERVICE",
            expected_is_service: true,
        },
        Row {
            label: "a type alone, which the service never derives the flag from",
            created: json!({}),
            patch: json!({ "ApplicationType": "SERVICE" }),
            expected_type: "SERVICE",
            expected_is_service: false,
        },
        Row {
            label: "neither member, so the pair the create stored is left alone",
            created: json!({ "IsService": true }),
            patch: json!({ "Description": "an update that touches neither half" }),
            expected_type: "SERVICE",
            expected_is_service: true,
        },
    ]
}

#[tokio::test]
async fn an_update_leaves_the_service_flag_and_the_application_type_naming_one_fact() {
    for (index, row) in rows().into_iter().enumerate() {
        let label = row.label;
        // One emulator per row, so a row's listing cannot see another row's applications.
        let emulator = Emulator::new();
        let created = create(
            &emulator,
            create_body(
                &format!("flagged-app-{index}"),
                &format!("flagged-ns-{index}"),
                &row.created,
            ),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: expected the create to answer HTTP 200, got {} / {}",
            created.status, created.body
        );
        let id = created
            .string("Id")
            .unwrap_or_else(|| panic!("case {label:?}: the create reports the id it minted"));

        let patched = update(&emulator, &id, row.patch.clone()).await;
        assert_eq!(
            patched.status, 200,
            "case {label:?}: expected HTTP 200 from UpdateApplication, got {} / {}",
            patched.status, patched.body
        );

        let fetched = get(&emulator, &id).await;
        assert_eq!(
            fetched.status, 200,
            "case {label:?}: expected the application to still be readable, got {} / {}",
            fetched.status, fetched.body
        );
        assert_eq!(
            application_type(&fetched).as_deref(),
            Some(row.expected_type),
            "case {label:?}: expected ApplicationType {:?}, got {:?}",
            row.expected_type,
            application_type(&fetched)
        );
        assert_eq!(
            is_service(&fetched),
            row.expected_is_service,
            "case {label:?}: expected IsService {}, got {:?}",
            row.expected_is_service,
            fetched.field("IsService")
        );

        // The stored type is what the listing FILTERS on, so the application is reported
        // under the type a read reports for it and under no other published type, and
        // the summary carries the same pair the read does.
        for filter in APPLICATION_TYPES {
            let listed = list_of_type(&emulator, filter).await;
            assert_eq!(
                listed.status, 200,
                "case {label:?}: expected HTTP 200 from ListApplications, got {} / {}",
                listed.status, listed.body
            );
            let page = listed
                .field("Applications")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let summary = page
                .iter()
                .find(|summary| summary.get("Id").and_then(Value::as_str) == Some(id.as_str()));
            if *filter == row.expected_type {
                let summary = summary.unwrap_or_else(|| {
                    panic!(
                        "case {label:?}: expected the application to be listed under \
                         applicationType={filter}, got {}",
                        listed.body
                    )
                });
                assert_eq!(
                    summary.get("ApplicationType").and_then(Value::as_str),
                    Some(row.expected_type),
                    "case {label:?}: expected the summary's ApplicationType to be {:?}, got {summary}",
                    row.expected_type
                );
                assert_eq!(
                    summary
                        .get("IsService")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    row.expected_is_service,
                    "case {label:?}: expected the summary's IsService to be {}, got {summary}",
                    row.expected_is_service
                );
            } else {
                assert!(
                    summary.is_none(),
                    "case {label:?}: expected no result under applicationType={filter} for an \
                     application of type {:?}, got {}",
                    row.expected_type,
                    listed.body
                );
            }
        }
    }
}
