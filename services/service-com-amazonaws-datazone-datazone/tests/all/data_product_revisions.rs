// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `CreateDataProductRevision`.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the response body as evidence, so a handler that answered from
//! a hardcoded value instead of from the store would fail here.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. Recording a revision appends the NEXT, higher-numbered revision of the addressed data
//!    product: the metadata the request carries is persisted as that revision, the product's
//!    identity (`id`, `domainId`, `owningProjectId`) is untouched, the status is the terminal
//!    `CREATED`, `createdBy`/`createdAt` are the CALLER and this instant, and
//!    `firstRevisionCreatedBy`/`firstRevisionCreatedAt` keep pointing at the revision the
//!    create recorded.
//! 2. A revision already recorded is never rewritten: after any number of further revisions,
//!    `GetDataProduct` still reads EACH earlier revision back by number exactly as the call
//!    that recorded it answered, and `ListDataProductRevisions` reports the whole history.
//! 3. The documented prerequisites are refused with the operation's own modelled errors: a
//!    product the domain does not hold with `ResourceNotFoundException`, an identifier no
//!    domain of this store serves with `AccessDeniedException`, an item naming an asset the
//!    domain holds no record of (or pinning a revision that asset has no record of) with
//!    `ValidationException`, a name another product of the domain already holds with
//!    `ConflictException`, a request naming one form name twice with `ValidationException`,
//!    and a domain that is not available with `ConflictException`.
//! 4. A repeated `clientToken` answers with the revision the first call recorded instead of
//!    appending a second one.

use crate::harness::{park_domain_unavailable, Emulator, UNAVAILABLE_DOMAIN_STATUS};
use serde_json::{json, Value};

/// The `ResourceNotFoundException` message DataZone answers for a data product it cannot
/// find (`crate::state::ResourceKind::DataProduct`).
const DATA_PRODUCT_NOT_FOUND: &str = "Requested dataProduct cannot be found in domain";

/// The `ValidationException` message DataZone answers a data-product request whose `items`
/// name assets, or asset revisions, the domain holds no record of — fixed text naming
/// neither the asset nor the revision
/// (`crate::state::DATA_PRODUCT_ITEMS_INVALID_MESSAGE`).
const ITEMS_INVALID: &str =
    "One or more assets with versions provided in the input are invalid.";

/// Where the data products of a domain live (smithy_query operation="CreateDataProduct").
fn products_uri(domain: &str) -> String {
    format!("/v2/domains/{domain}/data-products")
}

/// Where the revisions of one data product live:
/// `POST /v2/domains/{domainIdentifier}/data-products/{identifier}/revisions`
/// (smithy_query operation="CreateDataProductRevision").
fn revisions_uri(domain: &str, product: &str) -> String {
    format!("/v2/domains/{domain}/data-products/{product}/revisions")
}

/// Create the three catalog assets the cases' items are drawn from, and answer their ids.
async fn fixture_assets(dz: &Emulator, domain: &str, project: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for name in ["orders", "customers", "payments"] {
        let created = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/assets"),
                Some(json!({
                    "name": name,
                    "typeIdentifier": "amazon.datazone.RelationalTable",
                    "owningProjectIdentifier": project,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "creating the fixture asset {name:?}: expected 201, got {} {:?}",
            created.status, created.body
        );
        ids.push(created.s("id"));
    }
    ids
}

/// Create one data product under `project` and answer the create's answer.
async fn create_product(dz: &Emulator, domain: &str, project: &str, body: Value) -> Value {
    let mut request = body;
    request["owningProjectIdentifier"] = json!(project);
    let created = dz
        .call("POST", &products_uri(domain), Some(request.clone()))
        .await;
    assert_eq!(
        created.status, 201,
        "creating the data product {:?}: expected 201, got {} {:?}",
        request.get("name"),
        created.status,
        created.body
    );
    created.body
}

/// One `CreateDataProductRevision` request. The rows differ along what the rule generalises
/// over: which optional members are present, how many data assets the revision packages (the
/// modelled `DataProductItems` is `len 1..`), whether an item pins a revision of the asset it
/// names or carries glossary terms of its own, how many metadata forms are attached (the
/// modelled `FormInputList` is `len 0..10`), and how long the name is (`DataProductName` is
/// `len 1..64`).
struct RevisionCase {
    label: &'static str,
    /// The request body, minus the `identifier` of each item, which the test fills with the
    /// assets it created.
    body: Value,
    /// Which of the fixture's assets this revision's items name, by index.
    items: Vec<usize>,
    /// `formsOutput` as the service reports the forms this request attaches: a form that
    /// names a type but no revision of it is bound to that type's first revision, a form that
    /// names no type has no type revision either, and a form that names a type carries how it
    /// renders — the rule [`crate::data_products`] states for every operation taking a form
    /// list.
    forms_output: Value,
}

fn revision_cases() -> Vec<RevisionCase> {
    vec![
        RevisionCase {
            label: "required members only",
            body: json!({ "name": "revised-minimal" }),
            items: vec![],
            forms_output: json!([]),
        },
        RevisionCase {
            label: "description, glossary terms and one item",
            body: json!({
                "name": "revised with terms",
                "description": "orders, restated",
                "glossaryTerms": ["term0000000000000001", "term0000000000000002"],
                "items": [{ "itemType": "ASSET" }],
            }),
            items: vec![0],
            forms_output: json!([]),
        },
        RevisionCase {
            label: "three items, one pinning a revision and one carrying its own terms",
            body: json!({
                "name": "revised customer 360",
                "items": [
                    { "itemType": "ASSET", "revision": "1" },
                    { "itemType": "ASSET", "glossaryTerms": ["term0000000000000003"] },
                    { "itemType": "ASSET" },
                ],
            }),
            items: vec![0, 1, 2],
            forms_output: json!([]),
        },
        RevisionCase {
            label: "two metadata forms, one of them typed",
            body: json!({
                "name": "revised with forms",
                "items": [{ "itemType": "ASSET" }],
                "formsInput": [
                    {
                        "formName": "RelationalTableForm",
                        "typeIdentifier": "amazon.datazone.RelationalTableFormType",
                        "typeRevision": "3",
                        "content": "{\"columns\":[]}",
                    },
                    { "formName": "_private_notes" },
                ],
            }),
            items: vec![2],
            forms_output: json!([
                {
                    "formName": "RelationalTableForm",
                    "typeName": "amazon.datazone.RelationalTableFormType",
                    "typeRevision": "3",
                    "content": "{\"columns\":[]}",
                    "renderingConfig": { "collapse": false },
                },
                { "formName": "_private_notes" },
            ]),
        },
        RevisionCase {
            label: "a name at the modelled maximum, a description at its own, and no forms",
            body: json!({
                "name": "n".repeat(64),
                "description": "d".repeat(4096),
                "formsInput": [],
            }),
            items: vec![],
            forms_output: json!([]),
        },
    ]
}

/// `case`'s request body with the fixture's asset ids filled in.
fn request_for(case: &RevisionCase, assets: &[String]) -> Value {
    let mut body = case.body.clone();
    if let Some(items) = body.get_mut("items").and_then(Value::as_array_mut) {
        for (item, asset) in items.iter_mut().zip(case.items.iter()) {
            item["identifier"] = json!(assets[*asset]);
        }
    }
    body
}

#[tokio::test]
async fn each_recorded_revision_is_persisted_and_stays_readable_by_number() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-revision-domain").await;
    let project = dz.project(&domain, "product owner").await;
    let assets = fixture_assets(&dz, &domain, &project).await;

    let created = create_product(
        &dz,
        &domain,
        &project,
        json!({ "name": "the original product" }),
    )
    .await;
    let id = created["id"].as_str().expect("a created product has an id").to_string();
    let revisions_uri = revisions_uri(&domain, &id);

    // The create IS the product's first revision, so every revision below is numbered from
    // there; each recorded revision is kept beside the answer that recorded it.
    let mut history: Vec<(String, String, Value)> =
        vec![("the create".to_string(), "1".to_string(), created.clone())];

    for (index, case) in revision_cases().into_iter().enumerate() {
        let body = request_for(&case, &assets);
        let answer = dz.call("POST", &revisions_uri, Some(body.clone())).await;
        assert_eq!(
            answer.status, 201,
            "case {:?}: expected 201, got {} {:?}",
            case.label, answer.status, answer.body
        );
        // The NEXT number: one past the greatest revision recorded so far, so a product's
        // revision numbers never go backwards.
        let expected_number = (index + 2).to_string();
        assert_eq!(
            answer.s("revision"),
            expected_number,
            "case {:?}: expected revision {expected_number}, got {:?}",
            case.label,
            answer.body
        );
        // The product's identity is untouched: a revision names neither the product, the
        // domain nor the owning project, so none of them can change.
        assert_eq!(
            (
                answer.s("id").as_str(),
                answer.s("domainId").as_str(),
                answer.s("owningProjectId").as_str(),
                answer.s("status").as_str(),
            ),
            (id.as_str(), domain.as_str(), project.as_str(), "CREATED"),
            "case {:?}: expected the same product in {domain}/{project} at the terminal status, \
             got {:?}",
            case.label,
            answer.body
        );
        // `createdBy` is the CALLER's DataZone user, not anything the body carried, and the
        // `firstRevision*` members keep naming the revision the create recorded.
        assert_eq!(
            answer.s("createdBy"),
            service_com_amazonaws_datazone_datazone::state::CALLER_USER_PROFILE_ID,
            "case {:?}: createdBy must name the calling user, got {:?}",
            case.label,
            answer.body
        );
        assert!(
            answer.body.get("createdAt").is_some(),
            "case {:?}: expected a createdAt, got {:?}",
            case.label,
            answer.body
        );
        assert_eq!(
            (
                answer.s("firstRevisionCreatedBy"),
                answer.body.get("firstRevisionCreatedAt").cloned(),
            ),
            (
                created["createdBy"].as_str().unwrap_or("<absent>").to_string(),
                created.get("createdAt").cloned(),
            ),
            "case {:?}: the firstRevision members must still name the create, got {:?}",
            case.label,
            answer.body
        );
        // Every member the request named is reported back as it was sent — including an item
        // that pinned no revision, which is reported with none rather than with an invented
        // one — and a member the request left out is absent at this revision.
        for member in ["name", "description", "glossaryTerms", "items"] {
            assert_eq!(
                answer.body.get(member),
                body.get(member),
                "case {:?}: expected {member} as the request named it, got {:?}",
                case.label,
                answer.body.get(member)
            );
        }
        assert_eq!(
            answer.body.get("formsOutput"),
            Some(&case.forms_output),
            "case {:?}: unexpected formsOutput {:?}",
            case.label,
            answer.body.get("formsOutput")
        );
        history.push((
            case.label.to_string(),
            expected_number,
            answer.body.clone(),
        ));
    }

    // A revision already recorded is never rewritten: EVERY earlier revision still reads back
    // by number, exactly as the call that recorded it answered — the create's own revision
    // included.
    for (label, number, recorded) in &history {
        let read = dz
            .call(
                "GET",
                &format!("{}/{id}?revision={number}", products_uri(&domain)),
                None,
            )
            .await;
        assert_eq!(
            (read.status, read.body.clone()),
            (200, recorded.clone()),
            "case {label:?}: revision {number} must still read back as it was recorded, got {} \
             {:?}",
            read.status,
            read.body
        );
    }

    // A read that pins no revision reports the product at its LATEST, which is the revision
    // the last call recorded.
    let (last_label, last_number, last_recorded) =
        history.last().expect("the history is not empty").clone();
    let latest = dz
        .call("GET", &format!("{}/{id}", products_uri(&domain)), None)
        .await;
    assert_eq!(
        (latest.status, latest.body.clone()),
        (200, last_recorded),
        "case {last_label:?}: the product's latest revision must be {last_number}, got {} {:?}",
        latest.status,
        latest.body
    );

    // And the whole history is listed, newest first, each revision exactly once.
    let listed = dz.call("GET", &revisions_uri, None).await;
    let numbers: Vec<String> = listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| item["revision"].as_str().unwrap_or("<absent>").to_string())
        .collect();
    let expected: Vec<String> = history
        .iter()
        .rev()
        .map(|(_, number, _)| number.clone())
        .collect();
    assert_eq!(
        numbers, expected,
        "the listing must report the whole history newest first, expected {expected:?}, got {:?}",
        listed.body
    );
}

#[tokio::test]
async fn a_revision_breaking_a_prerequisite_is_refused_with_the_modelled_error() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-revision-refusals").await;
    let project = dz.project(&domain, "product owner").await;
    let assets = fixture_assets(&dz, &domain, &project).await;

    let created = create_product(&dz, &domain, &project, json!({ "name": "revisable" })).await;
    let id = created["id"].as_str().expect("a created product has an id").to_string();
    // A second product, whose name the revision below may not take.
    let held = create_product(&dz, &domain, &project, json!({ "name": "already taken" })).await;
    let held_id = held["id"].as_str().expect("a created product has an id").to_string();

    // Each row: the request, and the refusal it earns.
    let rows: Vec<(&str, String, Value, u16, &str, String)> = vec![
        (
            // A permission is held ON a domain, so the caller holds none on an identifier
            // the store serves no domain for: authorization decides the request before any
            // lookup.
            "a domain nothing created",
            revisions_uri("dzd_0000000000", &id),
            json!({ "name": "revised" }),
            403,
            "AccessDeniedException",
            String::new(),
        ),
        (
            "a data product the domain does not hold",
            revisions_uri(&domain, "nosuchdataproduct"),
            json!({ "name": "revised" }),
            404,
            "ResourceNotFoundException",
            DATA_PRODUCT_NOT_FOUND.to_string(),
        ),
        (
            "an item naming an asset the domain holds no record of",
            revisions_uri(&domain, &id),
            json!({
                "name": "revised",
                "items": [{ "itemType": "ASSET", "identifier": "nosuchasset" }],
            }),
            400,
            "ValidationException",
            ITEMS_INVALID.to_string(),
        ),
        (
            "an item pinning a revision the asset has no record of",
            revisions_uri(&domain, &id),
            json!({
                "name": "revised",
                "items": [{ "itemType": "ASSET", "identifier": assets[0], "revision": "7" }],
            }),
            400,
            "ValidationException",
            ITEMS_INVALID.to_string(),
        ),
        (
            "a name another data product of the domain already holds",
            revisions_uri(&domain, &id),
            json!({ "name": "already taken" }),
            409,
            "ConflictException",
            format!("Conflict with dataProduct {held_id}"),
        ),
        (
            "one form name named twice",
            revisions_uri(&domain, &id),
            json!({
                "name": "revised",
                "formsInput": [{ "formName": "notes" }, { "formName": "notes" }],
            }),
            400,
            "ValidationException",
            String::new(),
        ),
    ];

    for (label, uri, body, status, code, message) in rows {
        let answer = dz.call("POST", &uri, Some(body)).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (status, code),
            "case {label:?}: expected {status} {code}, got {} {:?}",
            answer.status,
            answer.body
        );
        if !message.is_empty() {
            assert_eq!(
                answer.s("message"),
                message,
                "case {label:?}: expected the service's own sentence, got {:?}",
                answer.body
            );
        }
    }

    // None of the refusals recorded anything: the product is still at the revision its
    // create left it at.
    let read = dz
        .call("GET", &format!("{}/{id}", products_uri(&domain)), None)
        .await;
    assert_eq!(
        (read.status, read.body.clone()),
        (200, created.clone()),
        "the refused calls must leave the product exactly as it was, got {} {:?}",
        read.status,
        read.body
    );

    // Keeping the product's OWN name is no collision with itself: a revision may restate it.
    let kept = dz
        .call(
            "POST",
            &revisions_uri(&domain, &id),
            Some(json!({ "name": "revisable", "description": "same name, new revision" })),
        )
        .await;
    assert_eq!(
        (kept.status, kept.s("revision").as_str()),
        (201, "2"),
        "case \"a revision keeping the product's own name\": expected 201 at revision 2, got {} \
         {:?}",
        kept.status,
        kept.body
    );
}

#[tokio::test]
async fn a_revision_of_a_product_in_a_domain_that_is_not_available_is_refused() {
    let (dz, engine) = Emulator::with_engine();
    let domain = dz.available_domain("data-product-revision-parked").await;
    let project = dz.project(&domain, "product owner").await;
    let created = create_product(&dz, &domain, &project, json!({ "name": "parked product" })).await;
    let id = created["id"].as_str().expect("a created product has an id").to_string();

    // A domain whose delete is under way cannot take a revision.
    park_domain_unavailable(&engine, &domain);
    let answer = dz
        .call(
            "POST",
            &revisions_uri(&domain, &id),
            Some(json!({ "name": "revised while parked" })),
        )
        .await;
    assert_eq!(
        (answer.status, answer.error_code.as_str()),
        (409, "ConflictException"),
        "case \"a domain that is not available\": expected 409 ConflictException, got {} {:?}",
        answer.status,
        answer.body
    );
    assert_eq!(
        answer.s("message"),
        format!("Domain {domain} is {UNAVAILABLE_DOMAIN_STATUS}, so it cannot accept a data product revision"),
        "case \"a domain that is not available\": expected the refusal to name the domain's \
         status, got {:?}",
        answer.body
    );
}

#[tokio::test]
async fn a_replayed_client_token_answers_with_the_revision_the_first_call_recorded() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-revision-idempotency").await;
    let project = dz.project(&domain, "product owner").await;
    let assets = fixture_assets(&dz, &domain, &project).await;
    let created = create_product(&dz, &domain, &project, json!({ "name": "retried product" })).await;
    let id = created["id"].as_str().expect("a created product has an id").to_string();
    let uri = revisions_uri(&domain, &id);

    // The rows differ along the request the token is carried on: one that packages nothing,
    // and one that packages an asset and attaches a form.
    let rows = vec![
        (
            "a revision that packages nothing",
            json!({ "name": "retried revision a", "clientToken": "token-a" }),
        ),
        (
            "a revision that packages an asset and attaches a form",
            json!({
                "name": "retried revision b",
                "description": "retried",
                "items": [{ "itemType": "ASSET", "identifier": assets[1] }],
                "formsInput": [{ "formName": "notes", "content": "{}" }],
                "clientToken": "token-b",
            }),
        ),
    ];

    let mut recorded: Vec<(&str, Value)> = Vec::new();
    for (label, body) in &rows {
        let first = dz.call("POST", &uri, Some(body.clone())).await;
        assert_eq!(
            first.status, 201,
            "case {label:?}: expected 201, got {} {:?}",
            first.status, first.body
        );
        let replay = dz.call("POST", &uri, Some(body.clone())).await;
        assert_eq!(
            (replay.status, replay.body.clone()),
            (201, first.body.clone()),
            "case {label:?}: a replayed token must answer the recorded revision, got {} {:?}",
            replay.status,
            replay.body
        );
        recorded.push((label, first.body));
    }

    // A replay whose body differs still answers the revision the token already recorded,
    // rather than recording what the second request asked for.
    let (label, first_body) = recorded[0].clone();
    let differing = dz
        .call(
            "POST",
            &uri,
            Some(json!({ "name": "a different name", "clientToken": "token-a" })),
        )
        .await;
    assert_eq!(
        (differing.status, differing.body.clone()),
        (201, first_body),
        "case {label:?}: a replayed token must answer what it recorded, got {} {:?}",
        differing.status,
        differing.body
    );

    // Two distinct tokens left exactly two revisions behind, on top of the create's.
    let listed = dz.call("GET", &uri, None).await;
    let numbers: Vec<String> = listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| item["revision"].as_str().unwrap_or("<absent>").to_string())
        .collect();
    assert_eq!(
        numbers,
        vec!["3".to_string(), "2".to_string(), "1".to_string()],
        "the retries must leave exactly three revisions behind, got {:?}",
        listed.body
    );
}
