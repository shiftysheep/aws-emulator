// SPDX-License-Identifier: CC0-1.0

//! What Cloud Control API answers a LISTING of `AWS::LakeFormation::PrincipalPermissions` with,
//! through the assembled router, where the grants live in AWS Lake Formation and the Data Catalog
//! resource they are on lives in AWS Glue.
//!
//! The rule under test: **a listing of a resource type whose `list` handler is called WITH the
//! request's `ResourceModel` — a type whose resources are held ON a resource the request has to name,
//! rather than as an inventory of its own — reports what the OWNING service's own enumeration of that
//! resource answers, one resource description per record it reports, and never an empty page.** For a
//! grant of Data Catalog permissions that enumeration is `lakeformation:ListPermissions` of the
//! resource the model names, so what Cloud Control API reports and what Lake Formation's own listing
//! reports are ONE fact: a grant either service knows about is one the other reports, whichever API
//! made it, and one a revoke took away is reported by neither.
//!
//! Three crates have to agree for that to hold (Cloud Control API makes the call, Lake Formation
//! serves it and AWS Glue holds the Data Catalog resource), so the suite lives here rather than in any
//! one of them.
//!
//! The rows differ along what the rule generalises over: the KIND of Data Catalog resource the grants
//! are on (a database, a table), how many principals hold grants there, whether the model names the
//! Data Catalog id beside the resource's own name or leaves it to its documented default, and whether
//! anything was granted there at all beyond the default the database was created carrying. Paging and
//! a revoke are asserted beside them, over the same records.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The type whose grants this suite lists.
const PRINCIPAL_PERMISSIONS: &str = "AWS::LakeFormation::PrincipalPermissions";

/// The Region every request below is signed for.
const REGION: &str = "eu-west-1";

/// The account id every ARN this emulator mints carries, which is also the Data Catalog id a catalog
/// call defaults to.
const ACCOUNT: &str = "000000000000";

/// The group a database is created holding `ALL` for in an account under IAM access control, which is
/// the record every row's resource carries beside the grants it was given.
const IAM_ALLOWED_PRINCIPALS: &str = "IAM_ALLOWED_PRINCIPALS";

/// The emulator with the three services this suite exercises, on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudcontrol_cloudapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_lakeformation_awslakeformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes the
/// request and what each handler reads its Region from. The signature is never checked: this router
/// runs with request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one AWS Glue operation over its `awsJson1_1` wire.
async fn glue(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("glue.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSGlue.{operation}"))
        .header("authorization", authorization("glue"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Call one Lake Formation operation over its `restJson1` wire, on the URI that operation's own
/// `@http` binding declares (`POST /<operation>`).
async fn lakeformation(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("/{operation}"))
        .header("host", format!("lakeformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("lakeformation"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Call one Cloud Control API operation over its `awsJson1_0` wire.
async fn cloudcontrol(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudcontrolapi.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("CloudApiService.{operation}"))
        .header("authorization", authorization("cloudcontrolapi"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// One `ListResources` request body: the type, the model the listing carries (which for this type is
/// the list handler's own input) and the page bounds.
fn list_request(model: &Value, max_results: Option<i64>, next_token: Option<&str>) -> Value {
    let mut request = Map::new();
    request.insert("TypeName".to_string(), json!(PRINCIPAL_PERMISSIONS));
    request.insert("ResourceModel".to_string(), json!(model.to_string()));
    if let Some(max_results) = max_results {
        request.insert("MaxResults".to_string(), json!(max_results));
    }
    if let Some(token) = next_token {
        request.insert("NextToken".to_string(), json!(token));
    }
    Value::Object(request)
}

/// One resource description of a listing, read apart: `(the identifier, the resource model)`.
fn described(entry: &Value, case: &str) -> (String, Value) {
    let identifier = entry
        .get("Identifier")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an Identifier, got {entry}"))
        .to_string();
    let properties: Value = serde_json::from_str(
        entry
            .get("Properties")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected Properties, got {entry}")),
    )
    .unwrap_or_else(|_| panic!("case {case:?}: expected a JSON resource model, got {entry}"));
    (identifier, properties)
}

/// The grants one Cloud Control listing reports, as `(principal, permissions)` — the model's own
/// `Principal` and `Permissions`, which is what a client reading an inventory of grants acts on.
fn listed_grants(body: &Value, case: &str) -> Vec<(String, Vec<String>)> {
    descriptions(body, case)
        .iter()
        .map(|entry| {
            let (_, model) = described(entry, case);
            (principal_of(&model), permissions_of(&model, "Permissions"))
        })
        .collect()
}

/// The `ResourceDescriptions` of one listing.
fn descriptions(body: &Value, case: &str) -> Vec<Value> {
    body.get("ResourceDescriptions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a ResourceDescriptions list, got {body}"))
        .clone()
}

/// The principal a grant is held by, as either service's own document names it.
fn principal_of(entry: &Value) -> String {
    entry
        .get("Principal")
        .and_then(|principal| principal.get("DataLakePrincipalIdentifier"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One permission list of a record or a model, in the order it is reported.
fn permissions_of(entry: &Value, member: &str) -> Vec<String> {
    entry
        .get(member)
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .map(|value| value.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The grants LAKE FORMATION's own enumeration reports on `resource`, as `(principal, permissions)`:
/// the fact the Cloud Control listing has to agree with, read from the service that owns it rather
/// than written out here.
async fn held_on(
    router: &MultiServiceRouter,
    case: &str,
    resource: &Value,
) -> Vec<(String, Vec<String>)> {
    held_as(router, case, &json!({ "Resource": resource })).await
}

/// The same, for an enumeration narrowed the way `filter` names — the scope a Cloud Control listing
/// carrying the same model asks for.
async fn held_as(
    router: &MultiServiceRouter,
    case: &str,
    filter: &Value,
) -> Vec<(String, Vec<String>)> {
    let (status, body) = lakeformation(router, "ListPermissions", filter).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListPermissions to answer 200, got {status} {body}"
    );
    body.get("PrincipalResourcePermissions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a PrincipalResourcePermissions list, got {body}"))
        .iter()
        .map(|entry| (principal_of(entry), permissions_of(entry, "Permissions")))
        .collect()
}

/// One row of the agreement table.
struct Row {
    case: &'static str,
    /// The database the row's grants are made in, its own so the rows share nothing.
    database: &'static str,
    /// The table the row's grants are on, for a row that grants on a table.
    table: Option<&'static str>,
    /// The principals granted there, each with the permissions it is granted.
    granted: &'static [(&'static str, &'static [&'static str])],
    /// Whether the listing's model names the Data Catalog id beside the resource's own name.
    states_catalog: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a database one principal holds a grant on",
        database: "grants_one",
        table: None,
        granted: &[("role/analyst", &["DESCRIBE", "CREATE_TABLE"])],
        states_catalog: false,
    },
    Row {
        case: "a database three principals hold grants on",
        database: "grants_three",
        table: None,
        granted: &[
            ("role/analyst", &["DESCRIBE"]),
            ("role/engineer", &["ALTER", "DROP"]),
            ("user/auditor", &["CREATE_TABLE"]),
        ],
        states_catalog: false,
    },
    Row {
        case: "a database whose model also names the Data Catalog it is in",
        database: "grants_catalogued",
        table: None,
        granted: &[("role/analyst", &["DESCRIBE"])],
        states_catalog: true,
    },
    Row {
        case: "a database nothing was granted on beyond its own default",
        database: "grants_none",
        table: None,
        granted: &[],
        states_catalog: false,
    },
    Row {
        case: "a table two principals hold grants on",
        database: "grants_table",
        table: Some("orders"),
        granted: &[
            ("role/analyst", &["SELECT"]),
            ("role/engineer", &["ALTER", "INSERT"]),
        ],
        states_catalog: false,
    },
];

/// The ARN of the IAM entity a row grants to: the total function of the path and name it states.
fn principal_arn(entity: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:{entity}")
}

/// The Data Catalog resource a row's grants are on, as Lake Formation's own `Resource`, and the
/// `Resource` the listing's model names it by — the same resource, with the Data Catalog id where the
/// row states one.
fn resource_of(row: &Row, catalogued: bool) -> Value {
    let mut named = Map::new();
    if catalogued {
        named.insert("CatalogId".to_string(), json!(ACCOUNT));
    }
    match row.table {
        Some(table) => {
            named.insert("DatabaseName".to_string(), json!(row.database));
            named.insert("Name".to_string(), json!(table));
            json!({ "Table": Value::Object(named) })
        }
        None => {
            named.insert("Name".to_string(), json!(row.database));
            json!({ "Database": Value::Object(named) })
        }
    }
}

/// Create the Data Catalog resource a row's grants are on, and make every grant it states.
async fn seeded(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    let (status, body) = glue(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": row.database } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: setup — CreateDatabase answered {status} {body}"
    );
    if let Some(table) = row.table {
        let (status, body) = glue(
            router,
            "CreateTable",
            &json!({
                "DatabaseName": row.database,
                "TableInput": { "Name": table },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: setup — CreateTable answered {status} {body}"
        );
    }
    let resource = resource_of(row, false);
    for (entity, permissions) in row.granted {
        let (status, body) = lakeformation(
            router,
            "GrantPermissions",
            &json!({
                "Principal": { "DataLakePrincipalIdentifier": principal_arn(entity) },
                "Resource": resource,
                "Permissions": permissions,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: setup — the grant to {entity:?} answered {status} {body}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_grant_listing_reports_what_lake_formation_holds_on_the_resource() {
    let router = build_router();

    for row in ROWS {
        let case = row.case;
        seeded(&router, row).await;
        let resource = resource_of(row, row.states_catalog);

        let (status, body) = cloudcontrol(
            &router,
            "ListResources",
            &list_request(&json!({ "Resource": resource }), None, None),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to be served, got {status} {body}"
        );

        // What Lake Formation itself holds there: every grant the row made, beside the records the
        // resource carries of its own — the default an account under IAM access control grants the
        // IAM-allowed group, and what the creator of a table holds on it.
        let mut held = held_on(&router, case, &resource_of(row, false)).await;
        let granted: Vec<(String, Vec<String>)> = row
            .granted
            .iter()
            .map(|(entity, permissions)| {
                (
                    principal_arn(entity),
                    permissions.iter().map(|value| value.to_string()).collect(),
                )
            })
            .collect();
        for entry in &granted {
            assert!(
                held.contains(entry),
                "case {case:?}: setup — expected Lake Formation to hold {entry:?}, got {held:?}"
            );
        }
        assert!(
            held.iter()
                .any(|(principal, _)| principal == IAM_ALLOWED_PRINCIPALS),
            "case {case:?}: setup — expected the resource's own default record, got {held:?}"
        );

        // And the listing reports exactly those grants: an inventory read through Cloud Control API
        // and the owning service's own listing are one fact, down to the records no call of the
        // client's made.
        let mut listed = listed_grants(&body, case);
        listed.sort();
        held.sort();
        assert_eq!(
            listed, held,
            "case {case:?}: expected the listing to report {held:?}, got {listed:?} from {body}"
        );
        for entry in &granted {
            assert!(
                listed.contains(entry),
                "case {case:?}: expected the listing to report the grant {entry:?}, got {listed:?}"
            );
        }

        // Each row is reported under the identity of the grant it IS: the principal and the resource
        // as their own documents, joined by the delimiter the registry joins a compound primary
        // identifier with, and carried in the model as the two read-only properties they are.
        for entry in descriptions(&body, case) {
            let (identifier, model) = described(&entry, case);
            let (principal_half, resource_half) = identifier
                .split_once('|')
                .unwrap_or_else(|| panic!("case {case:?}: expected two halves, got {identifier:?}"));
            assert_eq!(
                (
                    model.get("PrincipalIdentifier").and_then(Value::as_str),
                    model.get("ResourceIdentifier").and_then(Value::as_str),
                ),
                (Some(principal_half), Some(resource_half)),
                "case {case:?}: expected the identity's halves as the model's read-only \
                 properties, got {model}"
            );
            // The principal half IS the `DataLakePrincipal` the grant was made to, as that
            // structure's own document.
            let named: Value = serde_json::from_str(principal_half).unwrap_or(Value::Null);
            assert_eq!(
                named
                    .get("DataLakePrincipalIdentifier")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                principal_of(&model),
                "case {case:?}: expected the principal half to name the grant's principal, got \
                 {identifier:?}"
            );
            // The resource half IS the `Resource` the grant is on, as that structure's own
            // document: every member the type publishes, the kind the grant is on carrying its
            // value and the rest `null` — which is what says which kind it is.
            let on: Value = serde_json::from_str(resource_half).unwrap_or(Value::Null);
            let named = on
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: expected a resource document, got {identifier:?}"));
            let populated: Vec<(&String, &Value)> = named
                .iter()
                .filter(|(_, value)| !value.is_null())
                .collect();
            let reported = model
                .get("Resource")
                .and_then(Value::as_object)
                .unwrap_or_else(|| panic!("case {case:?}: expected a Resource in {model}"));
            let expected: Vec<(&String, &Value)> = reported.iter().collect();
            assert_eq!(
                populated, expected,
                "case {case:?}: expected the resource half to name the resource the grant is on, \
                 got {identifier:?}"
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_grant_listing_pages_the_resources_grants_and_follows_a_revoke() {
    let router = build_router();
    let row = &Row {
        case: "the grants of one database, paged",
        database: "grants_paged",
        table: None,
        granted: &[
            ("role/analyst", &["DESCRIBE"]),
            ("role/engineer", &["ALTER"]),
            ("user/auditor", &["CREATE_TABLE"]),
        ],
        states_catalog: false,
    };
    let case = row.case;
    seeded(&router, row).await;
    let resource = resource_of(row, false);
    let model = json!({ "Resource": resource });

    // One grant per page: each page carries exactly one description and a token while another
    // follows, and the pages together report every grant once.
    let mut walked: Vec<(String, Vec<String>)> = Vec::new();
    let mut token: Option<String> = None;
    for _page in 0..8 {
        let (status, body) = cloudcontrol(
            &router,
            "ListResources",
            &list_request(&model, Some(1), token.as_deref()),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a page to be served, got {status} {body}"
        );
        let page = listed_grants(&body, case);
        assert!(
            page.len() <= 1,
            "case {case:?}: expected at most one grant per page, got {page:?}"
        );
        walked.extend(page);
        match body.get("NextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    let mut expected = held_on(&router, case, &resource).await;
    let mut paged = walked.clone();
    paged.sort();
    expected.sort();
    assert_eq!(
        paged, expected,
        "case {case:?}: expected the pages to report every grant once, got {walked:?}"
    );

    // A revoke takes the grant away in the owning service, so the listing stops reporting it: a
    // Cloud Control read of an inventory is that service's own state and not a copy of it.
    let (status, body) = lakeformation(
        &router,
        "RevokePermissions",
        &json!({
            "Principal": { "DataLakePrincipalIdentifier": principal_arn("role/engineer") },
            "Resource": resource,
            "Permissions": ["ALTER"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the revoke to be accepted, got {status} {body}"
    );
    let (status, body) = cloudcontrol(&router, "ListResources", &list_request(&model, None, None)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the listing to be served, got {status} {body}"
    );
    let mut listed = listed_grants(&body, case);
    let mut expected = held_on(&router, case, &resource).await;
    listed.sort();
    expected.sort();
    assert_eq!(
        listed, expected,
        "case {case:?}: expected the revoked grant to be reported by neither service, got \
         {listed:?} against {expected:?}"
    );
    assert!(
        !listed
            .iter()
            .any(|(principal, _)| *principal == principal_arn("role/engineer")),
        "case {case:?}: expected the revoked principal to be gone, got {listed:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_grant_listing_is_scoped_by_every_part_of_the_model_the_enumeration_takes() {
    let router = build_router();
    let row = &Row {
        case: "the grants of one principal on one database",
        database: "grants_narrowed",
        table: None,
        granted: &[
            ("role/analyst", &["DESCRIBE"]),
            ("role/engineer", &["ALTER", "DROP"]),
        ],
        states_catalog: false,
    };
    let case = row.case;
    seeded(&router, row).await;
    let resource = resource_of(row, false);

    // The model IS the list handler's input, so a model that also names the principal its grants are
    // held by is a listing of THAT principal's grants: the same scope the owning service's own
    // enumeration is asked for, down to the effective permissions such a filter answers.
    for entity in ["role/analyst", "role/engineer"] {
        let principal = json!({ "DataLakePrincipalIdentifier": principal_arn(entity) });
        let model = json!({ "Resource": resource, "Principal": principal });
        let (status, body) =
            cloudcontrol(&router, "ListResources", &list_request(&model, None, None)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to be served, got {status} {body}"
        );
        let mut listed = listed_grants(&body, case);
        let mut held = held_as(
            &router,
            case,
            &json!({ "Resource": resource, "Principal": principal }),
        )
        .await;
        listed.sort();
        held.sort();
        assert_eq!(
            listed, held,
            "case {case:?}: expected the listing of {entity:?} to report {held:?}, got {listed:?}"
        );
        assert!(
            !listed.is_empty()
                && listed
                    .iter()
                    .all(|(principal, _)| *principal == principal_arn(entity)),
            "case {case:?}: expected only {entity:?}'s own grants, got {listed:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_grant_listing_answers_a_resource_the_catalog_does_not_hold_as_the_owning_service_does() {
    let router = build_router();
    let case = "a model naming a database the Data Catalog does not hold";
    let resource = json!({ "Database": { "Name": "no_such_database" } });
    let model = json!({ "Resource": resource });

    // Whatever the owning service answers its own enumeration of that resource with is the fact the
    // listing has to carry: an answer it SERVES is a page (an empty one, there being no grant there),
    // and a refusal it WORDS is reported as the handler's verdict rather than as an empty page —
    // "this enumeration was refused" and "no principal holds a grant here" are different facts.
    let (owning_status, owning_body) =
        lakeformation(&router, "ListPermissions", &json!({ "Resource": resource })).await;
    let (status, body) =
        cloudcontrol(&router, "ListResources", &list_request(&model, None, None)).await;
    if (200..300).contains(&owning_status) {
        assert_eq!(
            status, 200,
            "case {case:?}: the owning service served the enumeration ({owning_body}), so the \
             listing must be served too, got {status} {body}"
        );
        let listed = listed_grants(&body, case);
        let held = owning_body
            .get("PrincipalResourcePermissions")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            listed.len(),
            held,
            "case {case:?}: expected the listing to report the {held} record(s) the owning service \
             reports, got {listed:?}"
        );
    } else {
        assert_eq!(
            status, 400,
            "case {case:?}: the owning service refused the enumeration ({owning_body}), so the \
             listing must report that refusal, got {status} {body}"
        );
        assert_eq!(
            body.get("__type").and_then(Value::as_str),
            Some("InvalidRequestException"),
            "case {case:?}: expected the modelled handler verdict, got {body}"
        );
        assert_eq!(
            body.get("Message").and_then(Value::as_str),
            owning_body.get("Message").and_then(Value::as_str),
            "case {case:?}: expected the owning service's own diagnostic, got {body}"
        );
    }
}
