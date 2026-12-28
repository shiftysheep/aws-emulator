// SPDX-License-Identifier: CC0-1.0

//! The LIMITS and the VERSIONING a domain's REST data plane holds a write to, driven over the
//! real wire path: a signed request to the endpoint `DescribeDomain` published, through the
//! multi-service router, into the mounted service. What is asserted is what a client sees.
//!
//! Five rules, each asserted over a SET of inputs rather than one call:
//!
//! * a request addressing a document by an id longer than the bytes the engine takes is
//!   refused by the engine's own request validation, and the document is not stored;
//! * a document that would take an index's mappings past `index.mapping.total_fields.limit` is
//!   refused, and neither the field nor the document is added — and an explicit mapping update
//!   is held to the same limit;
//! * a `terms` clause naming more terms than `index.max_terms_count` admits is refused per
//!   shard, and raising the setting admits the same query;
//! * a write carrying `version_type=external` is stored AT the version it carries, and one
//!   that is not ahead of the stored version is a conflict;
//! * a `script` an update carries is RUN over the document's own context, and what it leaves in
//!   `ctx._source` is stored while `ctx.op` decides whether there is a write at all.
//!
//! Each table's rows differ along what its rule generalises over — the length of an id and the
//! route that carries it, the limit an index states, the number of terms a clause names, the
//! version a write carries against the one stored, and what a script does to the context — and
//! each rule is driven through more than one of the requests that ask for it where more than
//! one does.
//!
//! The control-plane harness comes from [`super::domain_lifecycle`] and the REST harness from
//! [`super::domain_rest_data_plane`]; this suite adds no second copy of either.

use serde_json::{json, Value};

use service_com_amazonaws_opensearch_amazonopensearchservice::service::domain_rest::payload;

use super::data_source_registry::created_domain;
use super::domain_lifecycle::{Answer, Emulator, DEFAULT_ACCESS_KEY_ID};
use super::domain_rest_bulk_and_index_apis::{bulk, created_index};
use super::domain_rest_data_plane::{endpoint_of, error_type, rest, rest_payload};

/// The most bytes a document id may run to, which the engine validates every request
/// addressing a document by its id against.
const MAX_ID_BYTES: usize = 512;

/// One signed request to the domain's own endpoint.
async fn call(emulator: &Emulator, host: &str, method: &str, path: &str, body: Option<Value>) -> Answer {
    rest(emulator, DEFAULT_ACCESS_KEY_ID, host, method, path, body).await
}

/// The `error.reason` a refused answer carries.
fn reason(answer: &Answer) -> String {
    answer.body["error"]["reason"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// How many documents an index holds, as its own `_count` reports it.
async fn count(emulator: &Emulator, host: &str, index: &str) -> u64 {
    let answered = call(emulator, host, "GET", &format!("/{index}/_count"), None).await;
    answered.body["count"].as_u64().unwrap_or_default()
}

/// RULE: a request that addresses a document by an id longer than the bytes the engine takes is
/// refused by the engine's own request validation — `400`
/// `action_request_validation_exception`, naming the id, the bound and the length submitted —
/// and nothing of the request is performed.
///
/// The rows span what the rule generalises over: the length of the id (well inside the bound,
/// exactly at it, one byte past it, far past it) and the ENCODING it is written in, since the
/// bound counts bytes and not characters.
#[tokio::test]
async fn an_id_longer_than_the_engine_takes_is_refused_before_anything_is_stored() {
    let emulator = Emulator::new();
    created_domain(&emulator, "id-bounds").await;
    let host = endpoint_of(&emulator, "id-bounds");

    // (the case, the id, whether the engine takes it)
    let rows: [(&str, String, bool); 6] = [
        ("one byte", "a".to_string(), true),
        ("well inside the bound", "a".repeat(64), true),
        ("exactly at the bound", "a".repeat(MAX_ID_BYTES), true),
        ("one byte past the bound", "a".repeat(MAX_ID_BYTES + 1), false),
        (
            // Two bytes per character, so half as many characters reach the bound.
            "a multi-byte id at the bound",
            "é".repeat(MAX_ID_BYTES / 2),
            true,
        ),
        (
            "a multi-byte id one character past it",
            "é".repeat(MAX_ID_BYTES / 2 + 1),
            false,
        ),
    ];
    let mut taken = 0_u64;
    for (case, id, accepted) in &rows {
        let answered = call(
            &emulator,
            &host,
            "PUT",
            &format!("/ids/_doc/{id}?refresh=true"),
            Some(json!({ "field": case })),
        )
        .await;
        if *accepted {
            taken += 1;
            assert_eq!(
                answered.status, 201,
                "case {case:?}: expected the write to be taken, got {} with {:?}",
                answered.status, answered.body
            );
            continue;
        }
        let expected = format!(
            "Validation Failed: 1: id [{id}] is too long, must be no longer than {MAX_ID_BYTES} \
             bytes but was: {};",
            id.len()
        );
        assert_eq!(
            (answered.status, error_type(&answered), reason(&answered)),
            (
                400,
                "action_request_validation_exception".to_string(),
                expected
            ),
            "case {case:?}: expected the engine's validation failure, got {} with {:?}",
            answered.status,
            answered.body
        );
        let held = call(&emulator, &host, "GET", &format!("/ids/_doc/{id}"), None).await;
        assert_eq!(
            (held.status, held.body["found"].as_bool()),
            (404, Some(false)),
            "case {case:?}: expected the refused document not to be stored, got {:?}",
            held.body
        );
    }
    let held = count(&emulator, &host, "ids").await;
    assert_eq!(
        held, taken,
        "case \"the index afterwards\": expected only the {taken} taken writes to be held, got \
         {held}"
    );
}

/// RULE: the same validation holds on every route that addresses a document by an id it may
/// store — the create, the update and each action of a bulk stream — and a bulk stream whose
/// validation fails performs NO item at all.
#[tokio::test]
async fn every_route_that_addresses_a_document_by_id_validates_that_id() {
    let emulator = Emulator::new();
    created_domain(&emulator, "id-routes").await;
    let host = endpoint_of(&emulator, "id-routes");
    let long = "a".repeat(MAX_ID_BYTES + 1);

    // (the case, the method, the path, the body)
    let rows: [(&str, &str, String, Option<Value>); 4] = [
        (
            "the document write",
            "PUT",
            format!("/routes/_doc/{long}"),
            Some(json!({ "n": 1 })),
        ),
        (
            "the create that must not replace one",
            "PUT",
            format!("/routes/_create/{long}"),
            Some(json!({ "n": 1 })),
        ),
        (
            "the partial update",
            "POST",
            format!("/routes/_update/{long}"),
            Some(json!({ "doc": { "n": 1 } })),
        ),
        (
            "the document write addressed by POST",
            "POST",
            format!("/routes/_doc/{long}"),
            Some(json!({ "n": 1 })),
        ),
    ];
    for (case, method, path, body) in rows {
        let answered = call(&emulator, &host, method, &path, body).await;
        assert_eq!(
            (answered.status, error_type(&answered)),
            (400, "action_request_validation_exception".to_string()),
            "case {case:?}: expected the engine's validation failure, got {} with {:?}",
            answered.status,
            answered.body
        );
    }

    // A bulk stream is validated as ONE request: the over-long id fails the whole request, so
    // the item beside it is not applied either.
    let answered = bulk(
        &emulator,
        &host,
        "/_bulk",
        &[
            json!({ "index": { "_index": "routes", "_id": "short" } }),
            json!({ "n": 1 }),
            json!({ "index": { "_index": "routes", "_id": long } }),
            json!({ "n": 2 }),
        ],
    )
    .await;
    assert_eq!(
        (answered.status, error_type(&answered)),
        (400, "action_request_validation_exception".to_string()),
        "case \"a bulk stream naming an over-long id\": expected the whole request to fail, got \
         {} with {:?}",
        answered.status,
        answered.body
    );
    let held = call(&emulator, &host, "GET", "/routes/_doc/short", None).await;
    assert_eq!(
        (held.status, held.body["found"].as_bool()),
        (404, None),
        "case \"a bulk stream naming an over-long id\": expected no item to be applied, so not \
         even the index it named exists, got {:?}",
        held.body
    );
}

/// RULE: a document that would take an index's mappings past the fields it may hold
/// (`index.mapping.total_fields.limit`) is refused with `400`
/// `illegal_argument_exception` naming that limit, and neither the field it would have added
/// nor the document itself is stored.
///
/// The rows span the limit an index may state, and each row walks the whole way to it: every
/// document up to the limit is taken and the one past it is refused.
#[tokio::test]
async fn a_document_past_the_total_fields_limit_is_refused_and_maps_nothing() {
    let emulator = Emulator::new();
    created_domain(&emulator, "field-limits").await;
    let host = endpoint_of(&emulator, "field-limits");

    for limit in [1_usize, 2, 5] {
        let index = format!("fields-{limit}");
        created_index(
            &emulator,
            &host,
            &index,
            json!({ "settings": { "index": { "mapping": { "total_fields": { "limit": limit } } } } }),
        )
        .await;
        // Each document introduces exactly ONE field, so the index maps as many fields as it
        // holds documents.
        for at in 0..limit {
            let answered = call(
                &emulator,
                &host,
                "PUT",
                &format!("/{index}/_doc/doc-{at}?refresh=true"),
                Some(json!({ format!("f{at}"): at })),
            )
            .await;
            assert_eq!(
                answered.status, 201,
                "case \"limit {limit}, field {at}\": expected the write to be taken, got {} with \
                 {:?}",
                answered.status, answered.body
            );
        }
        let refused = call(
            &emulator,
            &host,
            "PUT",
            &format!("/{index}/_doc/past?refresh=true"),
            Some(json!({ "past": 1 })),
        )
        .await;
        assert_eq!(
            (refused.status, error_type(&refused), reason(&refused)),
            (
                400,
                "illegal_argument_exception".to_string(),
                format!("Limit of total fields [{limit}] has been exceeded")
            ),
            "case \"limit {limit}, one field past it\": expected the engine's refusal, got {} \
             with {:?}",
            refused.status,
            refused.body
        );
        let held = call(&emulator, &host, "GET", &format!("/{index}/_doc/past"), None).await;
        assert_eq!(
            (held.status, held.body["found"].as_bool()),
            (404, Some(false)),
            "case \"limit {limit}, one field past it\": expected the document not to be stored, \
             got {:?}",
            held.body
        );
        let mapping = call(&emulator, &host, "GET", &format!("/{index}/_mapping"), None).await;
        assert!(
            mapping.body[&index]["mappings"]["properties"]["past"].is_null(),
            "case \"limit {limit}, one field past it\": expected the field not to be mapped, got \
             {:?}",
            mapping.body
        );
        let counted = count(&emulator, &host, &index).await;
        assert_eq!(
            counted,
            limit as u64,
            "case \"limit {limit}, one field past it\": expected the count to be unchanged, got \
             {counted}"
        );
        // A document naming only fields the index ALREADY maps is still taken: the limit bounds
        // what a write adds.
        let again = call(
            &emulator,
            &host,
            "PUT",
            &format!("/{index}/_doc/doc-0?refresh=true"),
            Some(json!({ "f0": 99 })),
        )
        .await;
        assert_eq!(
            again.status, 200,
            "case \"limit {limit}, a write adding no field\": expected it to be taken, got {} \
             with {:?}",
            again.status, again.body
        );
        // And an EXPLICIT mapping update is held to the same limit, so one figure bounds the
        // index however the field would have been added.
        let mapped = call(
            &emulator,
            &host,
            "PUT",
            &format!("/{index}/_mapping"),
            Some(json!({ "properties": { "explicit": { "type": "keyword" } } })),
        )
        .await;
        assert_eq!(
            (mapped.status, error_type(&mapped), reason(&mapped)),
            (
                400,
                "illegal_argument_exception".to_string(),
                format!("Limit of total fields [{limit}] has been exceeded")
            ),
            "case \"limit {limit}, an explicit mapping update past it\": expected the same \
             refusal, got {} with {:?}",
            mapped.status,
            mapped.body
        );
    }
}

/// RULE: a `terms` clause naming more terms than the index admits
/// (`index.max_terms_count`) is refused per shard — `400`
/// `search_phase_execution_exception` whose root cause is the shard's own
/// `query_shard_exception` naming the count, the maximum and the setting — while a clause at
/// the maximum runs; raising the setting admits the clause that was refused.
///
/// The rows span the maximum an index may state, and each row asks the question at the maximum,
/// one past it, and again once the setting has been raised.
#[tokio::test]
async fn a_terms_clause_past_the_indexs_max_terms_count_is_refused_per_shard() {
    let emulator = Emulator::new();
    created_domain(&emulator, "term-limits").await;
    let host = endpoint_of(&emulator, "term-limits");

    for maximum in [1_usize, 2, 5] {
        let index = format!("terms-{maximum}");
        created_index(
            &emulator,
            &host,
            &index,
            json!({
                "settings": { "index": { "max_terms_count": maximum } },
                "mappings": { "properties": { "tag": { "type": "keyword" } } },
            }),
        )
        .await;
        let values: Vec<Value> = (0..=maximum).map(|at| json!(format!("t{at}"))).collect();
        for (at, value) in values.iter().enumerate() {
            let answered = call(
                &emulator,
                &host,
                "PUT",
                &format!("/{index}/_doc/doc-{at}?refresh=true"),
                Some(json!({ "tag": value })),
            )
            .await;
            assert_eq!(
                answered.status, 201,
                "case \"maximum {maximum}, document {at}\": expected the write to be taken, got \
                 {} with {:?}",
                answered.status, answered.body
            );
        }
        let path = format!("/{index}/_search");
        let searched = |terms: Vec<Value>| {
            let body = json!({ "query": { "terms": { "tag": terms } } });
            call(&emulator, &host, "POST", &path, Some(body))
        };
        let at_maximum = searched(values[..maximum].to_vec()).await;
        assert_eq!(
            (
                at_maximum.status,
                at_maximum.body["hits"]["total"]["value"].as_u64()
            ),
            (200, Some(maximum as u64)),
            "case \"maximum {maximum}, a clause at the maximum\": expected it to run, got {} \
             with {:?}",
            at_maximum.status,
            at_maximum.body
        );
        let past = searched(values.clone()).await;
        let expected = format!(
            "failed to create query: The number of terms [{}] used in the Terms Query request \
             has exceeded the allowed maximum of [{maximum}]. This maximum can be set by \
             changing the [index.max_terms_count] index level setting.",
            values.len()
        );
        assert_eq!(
            (
                past.status,
                error_type(&past),
                past.body["error"]["root_cause"][0]["type"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                past.body["error"]["root_cause"][0]["reason"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            ),
            (
                400,
                "search_phase_execution_exception".to_string(),
                "query_shard_exception".to_string(),
                expected
            ),
            "case \"maximum {maximum}, a clause one past it\": expected the shard's own refusal, \
             got {} with {:?}",
            past.status,
            past.body
        );
        // Raising the setting admits exactly the clause that was refused.
        let raised = call(
            &emulator,
            &host,
            "PUT",
            &format!("/{index}/_settings"),
            Some(json!({ "index": { "max_terms_count": maximum + 1 } })),
        )
        .await;
        assert_eq!(
            raised.status, 200,
            "case \"maximum {maximum}, raising the setting\": expected it to be accepted, got {} \
             with {:?}",
            raised.status, raised.body
        );
        let admitted = searched(values.clone()).await;
        assert_eq!(
            (
                admitted.status,
                admitted.body["hits"]["total"]["value"].as_u64()
            ),
            (200, Some(values.len() as u64)),
            "case \"maximum {maximum}, the same clause once raised\": expected it to run, got {} \
             with {:?}",
            admitted.status,
            admitted.body
        );
    }
}

/// One step of the external-versioning table.
struct Versioned {
    case: &'static str,
    /// The `version_type` the write names, and the version it carries.
    version_type: &'static str,
    version: u64,
    /// The status it is answered with, and the `_version` the document is then at.
    status: u16,
    held: u64,
}

/// RULE: a write naming `version_type=external` is stored AT the version it carries rather than
/// at the next number of the index's own count, and a write whose version is not ahead of the
/// stored one is refused with `409` `version_conflict_engine_exception` naming the stored and
/// the submitted version — strictly ahead for `external`, ahead or equal for `external_gte`.
///
/// The rows walk one document through what the rule generalises over: the first write, a repeat
/// at the same version, a write below the stored one, a write above it, and the inclusive form
/// of the type at the stored version.
#[tokio::test]
async fn an_external_version_is_stored_and_a_write_not_ahead_of_it_is_refused() {
    let emulator = Emulator::new();
    created_domain(&emulator, "versioned").await;
    let host = endpoint_of(&emulator, "versioned");

    let rows: &[Versioned] = &[
        Versioned {
            case: "the first write, at the version the caller carries",
            version_type: "external",
            version: 5,
            status: 201,
            held: 5,
        },
        Versioned {
            case: "the same version again",
            version_type: "external",
            version: 5,
            status: 409,
            held: 5,
        },
        Versioned {
            case: "a version below the stored one",
            version_type: "external",
            version: 3,
            status: 409,
            held: 5,
        },
        Versioned {
            case: "the stored version under the inclusive type",
            version_type: "external_gte",
            version: 5,
            status: 200,
            held: 5,
        },
        Versioned {
            case: "a version above the stored one",
            version_type: "external",
            version: 9,
            status: 200,
            held: 9,
        },
        Versioned {
            case: "a version far above it",
            version_type: "external",
            version: 1_000,
            status: 200,
            held: 1_000,
        },
        Versioned {
            case: "a version below the stored one, inclusive",
            version_type: "external_gte",
            version: 999,
            status: 409,
            held: 1_000,
        },
    ];
    for row in rows {
        let answered = call(
            &emulator,
            &host,
            "PUT",
            &format!(
                "/ledger/_doc/entry?refresh=true&version_type={}&version={}",
                row.version_type, row.version
            ),
            Some(json!({ "at": row.version })),
        )
        .await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected {}, got {} with {:?}",
            row.case, row.status, answered.status, answered.body
        );
        if row.status == 409 {
            let ahead = if row.version_type == "external_gte" {
                "higher than"
            } else {
                "higher or equal to"
            };
            assert_eq!(
                (error_type(&answered), reason(&answered)),
                (
                    "version_conflict_engine_exception".to_string(),
                    format!(
                        "[entry]: version conflict, current version [{}] is {ahead} the one \
                         provided [{}]",
                        row.held, row.version
                    )
                ),
                "case {:?}: expected the engine's conflict, got {:?}",
                row.case,
                answered.body
            );
        } else {
            assert_eq!(
                answered.body["_version"].as_u64(),
                Some(row.held),
                "case {:?}: expected the carried version to be reported, got {:?}",
                row.case,
                answered.body
            );
        }
        // Whatever the write came to, the document reads back at the version the rule says it
        // is at.
        let held = call(&emulator, &host, "GET", "/ledger/_doc/entry", None).await;
        assert_eq!(
            (held.status, held.body["_version"].as_u64()),
            (200, Some(row.held)),
            "case {:?}: expected the stored version to be {}, got {:?}",
            row.case,
            row.held,
            held.body
        );
    }

    // The same rule inside a bulk stream, where the action's own metadata carries it.
    let answered = bulk(
        &emulator,
        &host,
        "/_bulk",
        &[
            json!({ "index": { "_index": "ledger", "_id": "entry", "version_type": "external", "version": 7 } }),
            json!({ "at": 7 }),
            json!({ "index": { "_index": "ledger", "_id": "streamed", "version_type": "external", "version": 42 } }),
            json!({ "at": 42 }),
        ],
    )
    .await;
    assert_eq!(
        (
            answered.status,
            answered.body["items"][0]["index"]["status"].as_u64(),
            answered.body["items"][1]["index"]["_version"].as_u64(),
        ),
        (200, Some(409), Some(42)),
        "case \"a bulk stream carrying external versions\": expected the stale item refused and \
         the fresh one stored at its own version, got {:?}",
        answered.body
    );
}

/// RULE: a `script` an update carries is RUN over the document's own context — `ctx._source` is
/// the document and `params` the parameters the request declared — and what it leaves there is
/// stored, while `ctx.op` decides whether there is a write at all: `none` leaves the document
/// untouched and reports `noop`.
///
/// The rows span what the rule generalises over: a field incremented by a parameter, a field
/// set to a value, a member added, a document left alone through `ctx.op`, and a script written
/// as its source alone.
#[tokio::test]
async fn a_scripted_update_runs_the_script_over_the_documents_context() {
    let emulator = Emulator::new();
    created_domain(&emulator, "scripted").await;
    let host = endpoint_of(&emulator, "scripted");

    // (the case, the document stored first, the script body, the result, the version
    // afterwards, the document afterwards)
    let rows: [(&str, Value, Value, &str, u64, Value); 5] = [
        (
            "a counter incremented by a parameter",
            json!({ "n": 1 }),
            json!({ "script": { "lang": "painless", "source": "ctx._source.n += params.by", "params": { "by": 4 } } }),
            "updated",
            2,
            json!({ "n": 5 }),
        ),
        (
            "a field set to a value",
            json!({ "state": "pending", "n": 1 }),
            json!({ "script": { "source": "ctx._source.state = 'done'" } }),
            "updated",
            2,
            json!({ "state": "done", "n": 1 }),
        ),
        (
            "a member the document did not carry",
            json!({ "n": 1 }),
            json!({ "script": { "source": "ctx._source.seen = true" } }),
            "updated",
            2,
            json!({ "n": 1, "seen": true }),
        ),
        (
            "a script asking for no write at all",
            json!({ "n": 1 }),
            json!({ "script": { "source": "ctx.op = 'none'" } }),
            "noop",
            1,
            json!({ "n": 1 }),
        ),
        (
            "a script written as its source alone",
            json!({ "n": 7 }),
            json!({ "script": "ctx._source.n++" }),
            "updated",
            2,
            json!({ "n": 8 }),
        ),
    ];
    for (at, (case, stored, body, result, version, expected)) in rows.into_iter().enumerate() {
        let index = format!("script-{at}");
        let written = call(
            &emulator,
            &host,
            "PUT",
            &format!("/{index}/_doc/1?refresh=true"),
            Some(stored),
        )
        .await;
        assert_eq!(
            written.status, 201,
            "case {case:?}: expected the document to be stored, got {} with {:?}",
            written.status, written.body
        );
        let answered = call(
            &emulator,
            &host,
            "POST",
            &format!("/{index}/_update/1?refresh=true"),
            Some(body),
        )
        .await;
        assert_eq!(
            (
                answered.status,
                answered.body["result"].as_str(),
                answered.body["_version"].as_u64()
            ),
            (200, Some(result), Some(version)),
            "case {case:?}: expected {result} at version {version}, got {} with {:?}",
            answered.status,
            answered.body
        );
        let held = call(&emulator, &host, "GET", &format!("/{index}/_doc/1"), None).await;
        assert_eq!(
            (held.body["_source"].clone(), held.body["_version"].as_u64()),
            (expected.clone(), Some(version)),
            "case {case:?}: expected the document the script left, got {:?}",
            held.body
        );
    }
}

/// RULE: a script-only update of a document the index does not hold is refused with `404`
/// `document_missing_exception`, while the same call carrying an `upsert` — or asking for the
/// script itself to build the document with `scripted_upsert` — creates it.
#[tokio::test]
async fn a_scripted_update_of_a_missing_document_is_refused_unless_it_upserts() {
    let emulator = Emulator::new();
    created_domain(&emulator, "upserts").await;
    let host = endpoint_of(&emulator, "upserts");
    // The index has to exist for the update to be a missing DOCUMENT rather than a missing
    // index, which is what the engine answers an update naming neither.
    created_index(&emulator, &host, "upserts", json!({})).await;

    let script = json!({ "lang": "painless", "source": "ctx._source.n += params.by", "params": { "by": 1 } });
    let refused = call(
        &emulator,
        &host,
        "POST",
        "/upserts/_update/absent?refresh=true",
        Some(json!({ "script": script })),
    )
    .await;
    assert_eq!(
        (refused.status, error_type(&refused)),
        (404, "document_missing_exception".to_string()),
        "case \"a script-only update of a missing document\": expected the engine's refusal, got \
         {} with {:?}",
        refused.status,
        refused.body
    );

    // (the case, the body, the document the index then holds)
    let rows: [(&str, Value, Value); 2] = [
        (
            "a script beside an upsert document",
            json!({ "script": script, "upsert": { "n": 10 } }),
            json!({ "n": 10 }),
        ),
        (
            "a script asked to build the document itself",
            json!({ "script": script, "upsert": { "n": 10 }, "scripted_upsert": true }),
            json!({ "n": 11 }),
        ),
    ];
    for (at, (case, body, expected)) in rows.into_iter().enumerate() {
        let id = format!("created-{at}");
        let answered = call(
            &emulator,
            &host,
            "POST",
            &format!("/upserts/_update/{id}?refresh=true"),
            Some(body),
        )
        .await;
        assert_eq!(
            (answered.status, answered.body["result"].as_str()),
            (201, Some("created")),
            "case {case:?}: expected the document to be created, got {} with {:?}",
            answered.status,
            answered.body
        );
        let held = call(
            &emulator,
            &host,
            "GET",
            &format!("/upserts/_doc/{id}"),
            None,
        )
        .await;
        assert_eq!(
            (held.status, held.body["_source"].clone()),
            (200, expected.clone()),
            "case {case:?}: expected the document the upsert built, got {:?}",
            held.body
        );
    }

    // The same script, through the OTHER request that asks for one: the `update` action of a
    // bulk stream.
    let streamed = bulk(
        &emulator,
        &host,
        "/_bulk?refresh=true",
        &[
            json!({ "update": { "_index": "upserts", "_id": "created-0" } }),
            json!({ "script": script }),
        ],
    )
    .await;
    assert_eq!(
        (
            streamed.status,
            streamed.body["items"][0]["update"]["status"].as_u64()
        ),
        (200, Some(200)),
        "case \"a scripted update inside a bulk stream\": expected it applied, got {:?}",
        streamed.body
    );
    let held = call(&emulator, &host, "GET", "/upserts/_doc/created-0", None).await;
    assert_eq!(
        held.body["_source"]["n"].as_u64(),
        Some(11),
        "case \"a scripted update inside a bulk stream\": expected the script applied once, got \
         {:?}",
        held.body
    );
}

/// RULE: a request body past the maximum payload a domain's endpoint accepts is refused with
/// `413` and NO body at all, and nothing of it is read; a body within the maximum is served.
#[tokio::test]
async fn a_body_past_the_endpoints_payload_maximum_is_refused_with_no_body() {
    let emulator = Emulator::new();
    created_domain(&emulator, "payloads").await;
    let host = endpoint_of(&emulator, "payloads");

    // A body one byte past the maximum, which is not read at all — it is not even JSON.
    let past = String::from_utf8(vec![b'x'; payload::MAX_PAYLOAD_BYTES + 1])
        .expect("the filler is ASCII");
    let refused = rest_payload(
        &emulator,
        DEFAULT_ACCESS_KEY_ID,
        &host,
        "POST",
        "/_bulk",
        past,
    )
    .await;
    assert_eq!(
        (refused.status, refused.body.clone()),
        (413, Value::Null),
        "case \"one byte past the payload maximum\": expected 413 with no body, got {} with {:?}",
        refused.status,
        refused.body
    );

    // And a body within the maximum is served, so the ceiling refuses nothing below it.
    let served = bulk(
        &emulator,
        &host,
        "/_bulk?refresh=true",
        &[
            json!({ "index": { "_index": "payloads", "_id": "1" } }),
            json!({ "n": 1 }),
        ],
    )
    .await;
    assert_eq!(
        (served.status, served.body["errors"].as_bool()),
        (200, Some(false)),
        "case \"a body within the payload maximum\": expected it served, got {} with {:?}",
        served.status,
        served.body
    );
    let counted = count(&emulator, &host, "payloads").await;
    assert_eq!(
        counted, 1,
        "case \"the index afterwards\": expected only the served write to be held, got {counted}"
    );
}
