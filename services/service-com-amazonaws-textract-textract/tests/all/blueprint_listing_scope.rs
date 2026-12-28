// SPDX-License-Identifier: CC0-1.0

//! What a `ListBlueprints` request is in scope of, asserted over a TABLE of requests rather
//! than one call.
//!
//! RULE: every filter the request supplies narrows the listing, and a record is reported only
//! when each of them admits it; WHAT an admitted blueprint contributes depends on whether the
//! request named one blueprint's `BlueprintArn`:
//!
//! * a listing that names none enumerates BLUEPRINTS, one row per stored record;
//! * a listing that names one enumerates that blueprint's immutable VERSIONS, oldest first —
//!   this service reports a blueprint's versions through no other operation — so a blueprint
//!   no version has been cut from contributes no row and the answer is a 200 with an empty
//!   `Blueprints` list.
//!
//! A published blueprint is the exception to the version rule, because nothing in any account
//! can cut a version from one: Amazon Textract publishes it as it stands, so its catalogue
//! entry is the single row its own ARN reports.
//!
//! The membership of the unnarrowed listing is `crate::blueprint_version_lifecycle`' rule,
//! and the refusal an ARN naming no blueprint at all draws is
//! `crate::intelligence_control_plane`'.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use service_com_amazonaws_textract_textract::state::intelligence;
use service_com_amazonaws_textract_textract::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is served in: textract serves a request carrying no credential
/// scope in its default Region.
const REGION: &str = "us-east-1";

/// One row of a listing, as the two members that say WHICH blueprint and which cut it
/// reports: `BlueprintArn` and the optional `BlueprintVersion`.
type ListedRow = (String, Option<String>);

/// One case of the table below: what it is, the request it sends, and the rows that request
/// must report in order.
type ListingCase = (&'static str, Value, Vec<ListedRow>);

/// The emulator, with this one service mounted on a shared engine.
fn harness() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// One call in this service's own wire envelope (`awsJson1_1`).
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("Textract.{operation}"))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice::<Value>(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

fn string_member(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A blueprint schema naming `fields`, in the form the Textract Blueprint schema takes.
fn schema(fields: &[&str]) -> String {
    let properties: Map<String, Value> = fields
        .iter()
        .map(|field| ((*field).to_string(), json!({ "type": "string" })))
        .collect();
    json!({ "class": "Invoice", "properties": Value::Object(properties) }).to_string()
}

/// Create a blueprint and hand back its `BlueprintArn`.
async fn create_blueprint(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "CreateBlueprint",
        &json!({ "BlueprintName": name, "Schema": schema(&["InvoiceNumber"]) }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: the blueprint must be created, got {status} with {body}"
    );
    string_member(&body, "BlueprintArn")
}

/// Cut one immutable version of `blueprint_arn` and hand back its `BlueprintVersion`.
async fn cut_version(router: &MultiServiceRouter, blueprint_arn: &str) -> String {
    let (status, body) = call(
        router,
        "CreateBlueprintVersion",
        &json!({ "BlueprintArn": blueprint_arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {blueprint_arn:?}: the version must be cut, got {status} with {body}"
    );
    string_member(&body, "BlueprintVersion")
}

/// Create a project associating `blueprints` with itself, and hand back its `ProjectArn`.
async fn create_project(router: &MultiServiceRouter, name: &str, blueprints: &[&str]) -> String {
    let mut request = json!({
        "ProjectName": name,
        "ExtractionConfiguration": {
            "BoundingBox": { "State": "ENABLED" },
            "Granularity": { "Types": ["PAGE"] },
            "OutputFormat": {
                "AdditionalFileFormat": { "State": "DISABLED" },
                "TextFormat": { "Types": ["PLAIN_TEXT"] },
            },
        },
    });
    if !blueprints.is_empty() {
        let items: Vec<Value> = blueprints
            .iter()
            .map(|arn| json!({ "BlueprintArn": arn }))
            .collect();
        request["CustomConfiguration"] = json!({ "Blueprints": items });
    }
    let (status, body) = call(router, "CreateProject", &request).await;
    assert_eq!(
        status, 200,
        "case {name:?}: the project must be created, got {status} with {body}"
    );
    string_member(&body, "ProjectArn")
}

/// The `(BlueprintArn, BlueprintVersion)` of every row a `ListBlueprints` request reports, in
/// the order the pages report them, paged to the end at `page_size`.
async fn listed(
    router: &MultiServiceRouter,
    case: &str,
    request: &Value,
    page_size: Option<u32>,
) -> Vec<ListedRow> {
    let mut seen: Vec<ListedRow> = Vec::new();
    let mut next: Option<String> = None;
    // A generous page budget: the tables below hold a handful of rows, so a listing still
    // handing out cursors after 64 pages is a defect rather than a slow host.
    for _ in 0..64u32 {
        let mut page_request = request.as_object().cloned().unwrap_or_default();
        if let Some(size) = page_size {
            page_request.insert("MaxResults".to_string(), json!(size));
        }
        if let Some(token) = &next {
            page_request.insert("NextToken".to_string(), json!(token));
        }
        let (status, body) = call(router, "ListBlueprints", &Value::Object(page_request)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the listing must succeed, got {status} with {body}"
        );
        for entry in body
            .get("Blueprints")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            seen.push((
                string_member(&entry, "BlueprintArn"),
                entry
                    .get("BlueprintVersion")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            ));
        }
        next = body
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next.is_none() {
            break;
        }
    }
    assert!(
        next.is_none(),
        "case {case:?}: the listing must end, still holding {next:?}"
    );
    seen
}

/// Every row a listing narrowed to `arn` reports, as `(arn, Some(version))` pairs.
fn version_rows(arn: &str, versions: &[String]) -> Vec<ListedRow> {
    versions
        .iter()
        .map(|version| (arn.to_string(), Some(version.clone())))
        .collect()
}

/// RULE: a listing narrowed to one `BlueprintArn` reports that blueprint's immutable versions,
/// oldest first — none at all while no version has been cut from it — while a listing naming
/// no `BlueprintArn` reports each stored blueprint once; and every other filter the request
/// supplies must admit the blueprint too.
#[tokio::test]
async fn a_listing_narrowed_to_one_blueprint_reports_that_blueprint_s_versions() {
    let router = harness();

    // The subjects differ along how many versions have been cut from them: none, one, and
    // several, which is what the rule generalises over.
    let unversioned = create_blueprint(&router, "scope-unversioned").await;
    let versioned_once = create_blueprint(&router, "scope-versioned-once").await;
    let versioned_thrice = create_blueprint(&router, "scope-versioned-thrice").await;
    let once = vec![cut_version(&router, &versioned_once).await];
    let mut thrice: Vec<String> = Vec::new();
    for _ in 0..3u32 {
        thrice.push(cut_version(&router, &versioned_thrice).await);
    }
    // A project that associates one subject, and one that associates nothing, so the project
    // filter is exercised on a request that also names an ARN.
    let associating = create_project(&router, "scope-associating", &[&versioned_thrice]).await;
    let associating_nothing = create_project(&router, "scope-plain", &[]).await;
    // The published catalogue is this service's own, so the row naming one is built from it:
    // `intelligence::PUBLIC_BLUEPRINTS` is what `ListBlueprints(SERVICE)` reports.
    let published = intelligence::PUBLIC_BLUEPRINTS
        .first()
        .expect("Amazon Textract publishes a catalogue");
    let published_arn = intelligence::public_blueprint_arn(REGION, published.blueprint_name);

    let account = intelligence::RESOURCE_OWNER_ACCOUNT;
    let service = intelligence::RESOURCE_OWNER_SERVICE;
    // Rows differ along how many versions the named blueprint holds, along which other filters
    // the request carries, along the named blueprint's owner, and along the page size the
    // listing is cut at.
    let rows: Vec<ListingCase> = vec![
        (
            "an ARN naming a blueprint no version was cut from",
            json!({ "BlueprintArn": unversioned.clone() }),
            vec![],
        ),
        (
            "an ARN naming a blueprint with one version",
            json!({ "BlueprintArn": versioned_once.clone() }),
            version_rows(&versioned_once, &once),
        ),
        (
            "an ARN naming a blueprint with three versions",
            json!({ "BlueprintArn": versioned_thrice.clone() }),
            version_rows(&versioned_thrice, &thrice),
        ),
        (
            "an ARN under the owner that holds it",
            json!({ "BlueprintArn": versioned_thrice.clone(), "ResourceOwner": account }),
            version_rows(&versioned_thrice, &thrice),
        ),
        (
            "an ARN under an owner that does not hold it",
            json!({ "BlueprintArn": versioned_thrice.clone(), "ResourceOwner": service }),
            vec![],
        ),
        (
            "an ARN under a project that associates the blueprint",
            json!({
                "BlueprintArn": versioned_thrice.clone(),
                "ProjectFilter": { "ProjectArn": associating.clone() },
            }),
            version_rows(&versioned_thrice, &thrice),
        ),
        (
            "an ARN under a project that associates nothing",
            json!({
                "BlueprintArn": versioned_thrice.clone(),
                "ProjectFilter": { "ProjectArn": associating_nothing.clone() },
            }),
            vec![],
        ),
        (
            "an ARN naming a published blueprint",
            json!({ "BlueprintArn": published_arn.clone() }),
            vec![(published_arn.clone(), None)],
        ),
        (
            "an ARN naming a published blueprint under the service owner",
            json!({ "BlueprintArn": published_arn.clone(), "ResourceOwner": service }),
            vec![(published_arn.clone(), None)],
        ),
        (
            "no ARN at all reports each stored blueprint once, at its latest version",
            json!({ "ResourceOwner": account }),
            vec![
                (unversioned.clone(), None),
                (versioned_once.clone(), once.last().cloned()),
                (versioned_thrice.clone(), thrice.last().cloned()),
            ],
        ),
    ];
    for (case, request, expected) in &rows {
        // Every row at a page size smaller than it, at its own size, and with none named at
        // all: the pages are cut from the one listing, so the rows and their order hold
        // whatever the page size.
        for page_size in [None, Some(1), Some(2), Some(8)] {
            let case = format!("{case} at MaxResults {page_size:?}");
            let reported = listed(&router, &case, request, page_size).await;
            assert_eq!(
                &reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}

/// RULE: a listing narrowed to one `BlueprintArn` reports the blueprint AT each cut, so every
/// row agrees with the read that pins the same version, and a row appears exactly when the cut
/// it describes does.
#[tokio::test]
async fn each_version_row_agrees_with_the_read_that_pins_it() {
    let router = harness();
    let blueprint = create_blueprint(&router, "scope-round-trip").await;

    // Rows differ along how many versions stand when the listing is taken: the listing is
    // taken again after every cut, so each state from none to three is a case.
    let mut standing: Vec<String> = Vec::new();
    for cut in 0..=3u32 {
        let case = format!("{cut} version(s) cut");
        let reported = listed(
            &router,
            &case,
            &json!({ "BlueprintArn": blueprint.clone() }),
            None,
        )
        .await;
        assert_eq!(
            reported,
            version_rows(&blueprint, &standing),
            "case {case:?}: expected one row per cut, got {reported:?}"
        );

        // Each row reports what the read pinning that version reports: the same owner, the
        // blueprint's own CreationTime and the instant the cut was taken.
        let summaries = {
            let (status, body) = call(
                &router,
                "ListBlueprints",
                &json!({ "BlueprintArn": blueprint.clone() }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the listing must succeed, got {status} with {body}"
            );
            body.get("Blueprints")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        for (index, version) in standing.iter().enumerate() {
            let summary = &summaries[index];
            let (status, read) = call(
                &router,
                "GetBlueprint",
                &json!({ "BlueprintArn": blueprint.clone(), "BlueprintVersion": version }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: version {version:?} must read back, got {status} with {read}"
            );
            assert_eq!(
                string_member(summary, "BlueprintName"),
                string_member(&read, "BlueprintName"),
                "case {case:?}: version {version:?} must be reported under the name the read \
                 does, got {summary} against {read}"
            );
            assert_eq!(
                string_member(summary, "ResourceOwner"),
                intelligence::RESOURCE_OWNER_ACCOUNT,
                "case {case:?}: version {version:?} belongs to the account that cut it, got \
                 {summary}"
            );
            assert_eq!(
                summary.get("CreationTime"),
                read.get("CreationTime"),
                "case {case:?}: version {version:?} must report the CreationTime the read does, \
                 got {summary} against {read}"
            );
            assert_eq!(
                summary.get("LastModifiedTime"),
                read.get("LastModifiedTime"),
                "case {case:?}: version {version:?} must report the instant it was cut, as the \
                 read does, got {summary} against {read}"
            );
        }

        if cut < 3 {
            standing.push(cut_version(&router, &blueprint).await);
        }
    }

    // And a cut that is deleted leaves the listing, the others staying put.
    while let Some(version) = standing.pop() {
        let (status, body) = call(
            &router,
            "DeleteBlueprint",
            &json!({ "BlueprintArn": blueprint.clone(), "BlueprintVersion": version.clone() }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {version:?}: deleting the version must succeed, got {status} with {body}"
        );
        let case = format!("version {version:?} deleted");
        let reported = listed(
            &router,
            &case,
            &json!({ "BlueprintArn": blueprint.clone() }),
            None,
        )
        .await;
        assert_eq!(
            reported,
            version_rows(&blueprint, &standing),
            "case {case:?}: expected one row per standing cut, got {reported:?}"
        );
    }
}
