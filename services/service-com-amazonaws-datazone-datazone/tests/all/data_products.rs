// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the DataZone data product lifecycle
//! (`CreateDataProduct`/`GetDataProduct`).
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the response body as evidence, so a handler that answered
//! from a hardcoded value instead of from the store would fail here.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. `CreateDataProduct` mints a data product under an existing, `AVAILABLE` domain and an
//!    existing project in that domain, persists every member the request named, and
//!    `GetDataProduct` reports the stored record back — at its latest revision, or at the
//!    revision a read pins.
//! 2. A created product is its own first revision, created by the CALLER, reports the
//!    terminal `CREATED` status and carries the items and metadata forms the request
//!    listed, in order.
//! 3. The documented prerequisites are refused with the operation's own modelled errors: an
//!    item naming an asset the domain holds no record of (or pinning a revision that asset
//!    has no record of) with `ValidationException`, a missing project with
//!    `ResourceNotFoundException`, a name another product of the domain already holds with
//!    `ConflictException`, and a request naming one form name twice with
//!    `ValidationException`.
//! 4. A repeated `clientToken` returns the product the first call created instead of a
//!    second one, and a read changes nothing a later caller sees.
//! 5. A stored product is part of the domain's searchable inventory, so `Search` in the
//!    `DATA_PRODUCT` scope answers from the same record `GetDataProduct` reads.

use crate::harness::Emulator;
use serde_json::{json, Value};

/// The `ValidationException` message DataZone answers a data-product request whose `items`
/// name assets, or asset revisions, the domain holds no record of — fixed text naming
/// neither the asset nor the revision
/// (`crate::state::DATA_PRODUCT_ITEMS_INVALID_MESSAGE`).
const ITEMS_INVALID: &str = "One or more assets with versions provided in the input are invalid.";

/// The `ResourceNotFoundException` message DataZone answers for a data product it cannot
/// find (`crate::state::ResourceKind::DataProduct`).
const DATA_PRODUCT_NOT_FOUND: &str = "Requested dataProduct cannot be found in domain";

/// The `ResourceNotFoundException` message DataZone answers for a project it cannot find
/// (`crate::state::ResourceKind::Project`).
const PROJECT_NOT_FOUND: &str = "Project not found";

/// `DataProductId`'s modelled pattern, `^[a-zA-Z0-9_-]{1,36}$` (smithy_query
/// shape="DataProductId").
fn is_data_product_id(id: &str) -> bool {
    (1..=36).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Where the data products of a domain live: `POST /v2/domains/{domainIdentifier}/data-products`
/// (smithy_query operation="CreateDataProduct").
fn products_uri(domain: &str) -> String {
    format!("/v2/domains/{domain}/data-products")
}

/// One `CreateDataProduct` request. The rows differ along what the rule generalises over:
/// which optional members are present, how many items the product packages (the modelled
/// `DataProductItems` is `len 1..`), whether an item pins a revision of the asset it names
/// or carries glossary terms of its own, how many metadata forms are attached (the modelled
/// `FormInputList` is 0..10), and how long the name is (`DataProductName` is `len 1..64`).
struct ProductCase {
    label: &'static str,
    /// The request body, minus `owningProjectIdentifier` and the `identifier` of each item,
    /// which the test fills with the project and the assets it created.
    body: Value,
    /// Which of the fixture's assets the product's items name, by index, so the expected
    /// items can be compared against the stored assets rather than against a literal.
    items: Vec<usize>,
}

fn product_cases() -> Vec<ProductCase> {
    vec![
        ProductCase {
            label: "required members only",
            body: json!({ "name": "minimal-product" }),
            items: vec![],
        },
        ProductCase {
            label: "description, glossary terms and one item",
            body: json!({
                "name": "orders product",
                "description": "everything about orders",
                "glossaryTerms": ["term0000000000000001", "term0000000000000002"],
                "items": [{ "itemType": "ASSET" }],
            }),
            items: vec![0],
        },
        ProductCase {
            label: "three items, one pinning a revision and one carrying its own terms",
            body: json!({
                "name": "customer 360",
                "items": [
                    { "itemType": "ASSET", "revision": "1" },
                    { "itemType": "ASSET", "glossaryTerms": ["term0000000000000003"] },
                    { "itemType": "ASSET" },
                ],
            }),
            items: vec![0, 1, 2],
        },
        ProductCase {
            label: "two metadata forms and an item",
            body: json!({
                "name": "finance marts",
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
        },
        ProductCase {
            label: "a name at the modelled maximum and an empty form list",
            body: json!({
                "name": "n".repeat(64),
                "description": "d".repeat(4096),
                "formsInput": [],
            }),
            items: vec![],
        },
    ]
}

/// The forms a case's request asked for, as the response reports them: a form that names a
/// type but no revision of it is bound to that type's first revision, a form that names no
/// type has no type revision either (the rule `crate::asset_lifecycle` states for every
/// operation taking a form list), and a form that names a type carries how that type renders
/// (`crate::service::recorded_response_members`).
fn expected_forms(body: &Value) -> Vec<Value> {
    body.get("formsInput")
        .and_then(Value::as_array)
        .map(|forms| {
            forms
                .iter()
                .map(|form| {
                    let mut reported = serde_json::Map::new();
                    reported.insert("formName".to_string(), form["formName"].clone());
                    if let Some(type_name) = form.get("typeIdentifier") {
                        reported.insert("typeName".to_string(), type_name.clone());
                        reported.insert(
                            "typeRevision".to_string(),
                            form.get("typeRevision").cloned().unwrap_or(json!("1")),
                        );
                    }
                    if let Some(content) = form.get("content") {
                        reported.insert("content".to_string(), content.clone());
                    }
                    if form.get("typeIdentifier").is_some() {
                        reported.insert(
                            "renderingConfig".to_string(),
                            json!({ "collapse": false }),
                        );
                    }
                    Value::Object(reported)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Create the three catalog assets every case's items are drawn from, and answer their ids.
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

/// `case`'s request body with the project and the fixture's asset ids filled in.
fn request_for(case: &ProductCase, project: &str, assets: &[String]) -> Value {
    let mut body = case.body.clone();
    body["owningProjectIdentifier"] = json!(project);
    if let Some(items) = body.get_mut("items").and_then(Value::as_array_mut) {
        for (item, asset) in items.iter_mut().zip(case.items.iter()) {
            item["identifier"] = json!(assets[*asset]);
        }
    }
    body
}

#[tokio::test]
async fn created_data_products_are_persisted_and_reported_by_get_data_product() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-domain").await;
    let project = dz.project(&domain, "product owner").await;
    let assets = fixture_assets(&dz, &domain, &project).await;
    let products_uri = products_uri(&domain);

    let mut created: Vec<(&'static str, String, Value, Value)> = Vec::new();
    for case in product_cases() {
        let body = request_for(&case, &project, &assets);
        let answer = dz.call("POST", &products_uri, Some(body.clone())).await;
        assert_eq!(
            answer.status, 201,
            "case {:?}: expected 201, got {} {:?}",
            case.label, answer.status, answer.body
        );
        let id = answer.s("id");
        assert!(
            is_data_product_id(&id),
            "case {:?}: expected an id matching ^[a-zA-Z0-9_-]{{1,36}}$, got {id:?}",
            case.label
        );
        // A created product IS the product's first revision, it belongs to the domain and
        // project the request named, and its metadata is stored by this very call — so the
        // status it reports is the terminal one.
        assert_eq!(
            (
                answer.s("revision").as_str(),
                answer.s("domainId").as_str(),
                answer.s("owningProjectId").as_str(),
                answer.s("status").as_str(),
            ),
            ("1", domain.as_str(), project.as_str(), "CREATED"),
            "case {:?}: expected the first CREATED revision of a product in {domain}/{project}, \
             got {:?}",
            case.label,
            answer.body
        );
        // `createdBy` is the CALLER's DataZone user, not anything the body carried, and the
        // first revision was made by the same caller at the same instant.
        assert_eq!(
            answer.s("createdBy"),
            service_com_amazonaws_datazone_datazone::state::CALLER_USER_PROFILE_ID,
            "case {:?}: createdBy must name the calling user",
            case.label
        );
        assert_eq!(
            (
                answer.s("firstRevisionCreatedBy"),
                answer.body.get("firstRevisionCreatedAt").cloned(),
            ),
            (
                answer.s("createdBy"),
                answer.body.get("createdAt").cloned()
            ),
            "case {:?}: the first revision of a new product is the creation itself",
            case.label
        );
        assert!(
            answer.body.get("createdAt").is_some(),
            "case {:?}: expected a createdAt, got {:?}",
            case.label,
            answer.body
        );
        // Every member the request named is reported back as it was sent: the name, the
        // description, the glossary terms and the items — including an item that pinned no
        // revision, which is reported with none rather than with an invented one.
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
            Some(&json!(expected_forms(&body))),
            "case {:?}: unexpected formsOutput {:?}",
            case.label,
            answer.body.get("formsOutput")
        );
        created.push((case.label, id, body, answer.body));
    }

    // Distinct creates never share an id.
    for (index, (label_a, id_a, _, _)) in created.iter().enumerate() {
        for (label_b, id_b, _, _) in created.iter().skip(index + 1) {
            assert_ne!(
                id_a, id_b,
                "cases {label_a:?} and {label_b:?}: two products were given the same id {id_a:?}"
            );
        }
    }

    // GetDataProduct reports the stored record for every case: the same members the create
    // answered, since `GetDataProductOutput` and `CreateDataProductOutput` describe one
    // product alike (smithy_query operation="CreateDataProduct,GetDataProduct"). Reading it
    // again — with and without the revision pinned — answers that record every time.
    for (label, id, _, reported) in &created {
        let got = dz.call("GET", &format!("{products_uri}/{id}"), None).await;
        assert_eq!(
            (got.status, got.body.clone()),
            (200, reported.clone()),
            "case {label:?}: GetDataProduct must answer the record the create stored, got {} {:?}",
            got.status,
            got.body
        );
        let pinned = dz
            .call("GET", &format!("{products_uri}/{id}?revision=1"), None)
            .await;
        assert_eq!(
            (pinned.status, pinned.body.clone()),
            (200, reported.clone()),
            "case {label:?}: reading the product's only revision by number must answer the \
             same record, got {} {:?}",
            pinned.status,
            pinned.body
        );
        // A read changes nothing a later caller sees.
        let again = dz.call("GET", &format!("{products_uri}/{id}"), None).await;
        assert_eq!(
            (again.status, again.body),
            (200, reported.clone()),
            "case {label:?}: a second read must answer exactly what the first one did"
        );
    }
}

/// One request this service refuses, and the modelled failure it answers with.
struct RefusalCase {
    label: &'static str,
    /// The request body, with the fixture's project and asset filled in by the test.
    body: Value,
    status: u16,
    error_code: &'static str,
    message: String,
}

#[tokio::test]
async fn a_create_that_breaks_a_documented_prerequisite_is_refused_as_modelled() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-refusals").await;
    let project = dz.project(&domain, "product owner").await;
    let assets = fixture_assets(&dz, &domain, &project).await;
    let products_uri = products_uri(&domain);

    // One product to collide a name with.
    let held = dz
        .call(
            "POST",
            &products_uri,
            Some(json!({
                "name": "already taken",
                "owningProjectIdentifier": project,
            })),
        )
        .await;
    assert_eq!(
        held.status, 201,
        "creating the product whose name is then collided with: got {} {:?}",
        held.status, held.body
    );
    let held_id = held.s("id");

    let cases = vec![
        RefusalCase {
            label: "an item naming an asset no record of which is stored",
            body: json!({
                "name": "absent asset item",
                "owningProjectIdentifier": project,
                "items": [{ "itemType": "ASSET", "identifier": "absentasset000000001" }],
            }),
            status: 400,
            error_code: "ValidationException",
            message: ITEMS_INVALID.to_string(),
        },
        RefusalCase {
            label: "a second item naming an absent asset beside one that is stored",
            body: json!({
                "name": "one absent item",
                "owningProjectIdentifier": project,
                "items": [
                    { "itemType": "ASSET", "identifier": assets[0] },
                    { "itemType": "ASSET", "identifier": "absentasset000000002" },
                ],
            }),
            status: 400,
            error_code: "ValidationException",
            message: ITEMS_INVALID.to_string(),
        },
        RefusalCase {
            label: "an item pinning a revision the asset it names has no record of",
            body: json!({
                "name": "absent asset revision",
                "owningProjectIdentifier": project,
                "items": [{ "itemType": "ASSET", "identifier": assets[0], "revision": "7" }],
            }),
            status: 400,
            error_code: "ValidationException",
            message: ITEMS_INVALID.to_string(),
        },
        RefusalCase {
            label: "an owning project the domain does not hold",
            body: json!({
                "name": "absent project",
                "owningProjectIdentifier": "absentproject0000001",
            }),
            status: 404,
            error_code: "ResourceNotFoundException",
            message: PROJECT_NOT_FOUND.to_string(),
        },
        RefusalCase {
            label: "a name another product of the domain already holds",
            body: json!({
                "name": "already taken",
                "owningProjectIdentifier": project,
            }),
            status: 409,
            error_code: "ConflictException",
            message: format!("Conflict with dataProduct {held_id}"),
        },
        RefusalCase {
            label: "one form name named twice",
            body: json!({
                "name": "two forms of a name",
                "owningProjectIdentifier": project,
                "formsInput": [
                    { "formName": "SameName", "content": "{}" },
                    { "formName": "SameName" },
                ],
            }),
            status: 400,
            error_code: "ValidationException",
            message: "formsInput names the form SameName more than once; a form name is \
                      unique within formsInput"
                .to_string(),
        },
    ];

    for case in cases {
        let answer = dz
            .call("POST", &products_uri, Some(case.body.clone()))
            .await;
        assert_eq!(
            (
                answer.status,
                answer.error_code.as_str(),
                answer.s("message")
            ),
            (case.status, case.error_code, case.message.clone()),
            "case {:?}: unexpected refusal {} {:?}",
            case.label,
            answer.status,
            answer.body
        );
        // A refusal stores nothing: the name it carried is still free, so a create that
        // repairs the fault succeeds.
        let name = case.body["name"].as_str().unwrap_or_default().to_string();
        if name == "already taken" {
            continue;
        }
        let repaired = dz
            .call(
                "POST",
                &products_uri,
                Some(json!({ "name": name, "owningProjectIdentifier": project })),
            )
            .await;
        assert_eq!(
            repaired.status, 201,
            "case {:?}: the refusal must have stored nothing, so the repaired create \
             succeeds; got {} {:?}",
            case.label,
            repaired.status,
            repaired.body
        );
    }
}

#[tokio::test]
async fn a_replayed_client_token_answers_with_the_product_the_first_call_created() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-idempotency").await;
    let project = dz.project(&domain, "product owner").await;
    let assets = fixture_assets(&dz, &domain, &project).await;
    let products_uri = products_uri(&domain);

    // The rows differ along the request the token is carried on: one that packages
    // nothing, and one that packages an asset and attaches a form.
    let cases = vec![
        (
            "a product with no items",
            json!({
                "name": "replayed-minimal",
                "owningProjectIdentifier": project,
                "clientToken": "token-minimal",
            }),
        ),
        (
            "a product with an item and a form",
            json!({
                "name": "replayed-full",
                "owningProjectIdentifier": project,
                "clientToken": "token-full",
                "items": [{ "itemType": "ASSET", "identifier": assets[1] }],
                "formsInput": [{ "formName": "Notes", "content": "{}" }],
            }),
        ),
    ];

    let mut ids = Vec::new();
    for (label, body) in &cases {
        let first = dz.call("POST", &products_uri, Some(body.clone())).await;
        assert_eq!(
            first.status, 201,
            "case {label:?}: expected 201, got {} {:?}",
            first.status, first.body
        );
        let replay = dz.call("POST", &products_uri, Some(body.clone())).await;
        assert_eq!(
            (replay.status, replay.body.clone()),
            (201, first.body.clone()),
            "case {label:?}: a replayed clientToken must answer with the product the first \
             call created, got {} {:?}",
            replay.status,
            replay.body
        );
        ids.push(first.s("id"));
    }

    // Two tokens, two products: the replay answered with the first product rather than
    // creating a second, so the domain holds exactly the two the distinct tokens created.
    let searched = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/search"),
            Some(json!({ "searchScope": "DATA_PRODUCT" })),
        )
        .await;
    let mut found: Vec<String> = searched
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| {
            item.get("dataProductItem")?
                .get("id")?
                .as_str()
                .map(str::to_string)
        })
        .collect();
    found.sort();
    let mut expected = ids.clone();
    expected.sort();
    assert_eq!(
        (searched.status, found),
        (200, expected.clone()),
        "two distinct tokens must leave exactly two products behind, got {} {:?}",
        searched.status,
        searched.body
    );
}

#[tokio::test]
async fn a_product_the_store_does_not_hold_is_reported_as_a_miss() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-misses").await;
    let project = dz.project(&domain, "product owner").await;
    let products_uri = products_uri(&domain);

    let created = dz
        .call(
            "POST",
            &products_uri,
            Some(json!({ "name": "the one product", "owningProjectIdentifier": project })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the product every miss is compared against: got {} {:?}",
        created.status, created.body
    );
    let id = created.s("id");

    // The rows differ along WHAT is missing: the product, or a revision of a product that
    // is there.
    let cases = vec![
        (
            "an identifier no product of the domain is stored under",
            format!("{products_uri}/absentproduct00000001"),
        ),
        (
            "a revision the stored product has no record of",
            format!("{products_uri}/{id}?revision=2"),
        ),
    ];
    for (label, uri) in cases {
        let answer = dz.call("GET", &uri, None).await;
        assert_eq!(
            (
                answer.status,
                answer.error_code.as_str(),
                answer.s("message")
            ),
            (
                404,
                "ResourceNotFoundException",
                DATA_PRODUCT_NOT_FOUND.to_string()
            ),
            "case {label:?}: expected the modelled not-found error, got {} {:?}",
            answer.status,
            answer.body
        );
        assert!(
            !answer.s("message").contains(&id),
            "case {label:?}: a not-found message must not echo an identifier, got {:?}",
            answer.s("message")
        );
    }

    // The product beside the misses is still readable, with its own identity.
    let survivor = dz
        .call("GET", &format!("{products_uri}/{id}"), None)
        .await;
    assert_eq!(
        (survivor.status, survivor.s("name").as_str()),
        (200, "the one product"),
        "the stored product must still read back, got {} {:?}",
        survivor.status,
        survivor.body
    );
}

#[tokio::test]
async fn a_stored_product_is_part_of_the_domains_searchable_inventory() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-search").await;
    let project = dz.project(&domain, "product owner").await;
    let other_project = dz.project(&domain, "another owner").await;
    let assets = fixture_assets(&dz, &domain, &project).await;
    let products_uri = products_uri(&domain);

    for (name, owner, description) in [
        ("orders product", &project, "orders, by day"),
        ("payments product", &project, "payments, by day"),
        ("shared product", &other_project, "owned elsewhere"),
    ] {
        let created = dz
            .call(
                "POST",
                &products_uri,
                Some(json!({
                    "name": name,
                    "description": description,
                    "owningProjectIdentifier": owner,
                    "items": [{ "itemType": "ASSET", "identifier": assets[0] }],
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "creating the product {name:?}: got {} {:?}",
            created.status, created.body
        );
    }

    // The rows differ along how the search narrows: everything in the scope, one owning
    // project, and free text that only one product's attributes carry.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "every product of the domain",
            json!({ "searchScope": "DATA_PRODUCT" }),
            vec!["orders product", "payments product", "shared product"],
        ),
        (
            "narrowed to one owning project",
            json!({ "searchScope": "DATA_PRODUCT", "owningProjectIdentifier": other_project }),
            vec!["shared product"],
        ),
        (
            "free text a single product carries",
            json!({ "searchScope": "DATA_PRODUCT", "searchText": "payments" }),
            vec!["payments product"],
        ),
    ];
    for (label, body, expected) in cases {
        let answer = dz
            .call("POST", &format!("/v2/domains/{domain}/search"), Some(body))
            .await;
        let mut names: Vec<String> = answer
            .body
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|item| {
                item.get("dataProductItem")?
                    .get("name")?
                    .as_str()
                    .map(str::to_string)
            })
            .collect();
        names.sort();
        assert_eq!(
            (answer.status, names),
            (
                200,
                expected.iter().map(|name| name.to_string()).collect()
            ),
            "case {label:?}: unexpected matches {} {:?}",
            answer.status,
            answer.body
        );
    }
}
