// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for an Organizational Report's DATA: the report
//! `CreateAgentOrganizationalReport` records, the download location
//! `GetAgentOrganizationalReportData` hands out for it, and the artifact a client downloads
//! from that location.
//!
//! The rules pinned here, each over a TABLE of inputs rather than one request:
//!
//! 1. `GetAgentOrganizationalReportData` answers a report the clock has made ready with a
//!    `downloadUrl` PRESIGNED against this emulator — it leads back to the endpoint the call
//!    was made on, is signed for this service, addresses the report and the format asked
//!    for, and declares the bounded validity this service gives such an address — plus the
//!    `expiresAt` that address stops verifying at. Following it serves the artifact under
//!    the media type of the format asked for, in all three published formats.
//! 2. The artifact is the SNAPSHOT the create took: its rows are the recommendations the
//!    store held at that instant, and a recommendation moved afterwards does not change a
//!    report already taken — while a report taken after the move reports it. Downloading
//!    changes nothing a later caller sees: two downloads of one report are byte for byte one
//!    document.
//! 3. The create's `filters` narrow that snapshot: a filter naming what the organization
//!    holds selects the rows it holds, and one naming anything else selects none.
//! 4. A request this service cannot serve is refused and hands out NO address: a caller that
//!    belongs to no organization, or whose AWS Organizations integration is not enabled, is
//!    not entitled to the organization at all (`super::agent_preferences`, which pins that
//!    rule), and for an entitled caller a `format` the request did not carry, and one whose
//!    value the `OrganizationalReportFormat` enum does not publish, are each a
//!    `400 ValidationException` whose `Message`, `Reason` and `Fields` name the member and the
//!    constraint class it broke; a `reportId` naming no report of this account and Region is
//!    this operation's modelled `404 ResourceNotFoundException`; and a report the pipeline has
//!    not finished materialising is a `400 ValidationException` naming the state it is in.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production; a download goes through the same dispatch a client's own `GET` of the URL
//! would. The HTTP client lives in `super::workload_harness`; the profile and generation the
//! recommendations come from are minted by the operations in `super::agent_goals` and
//! `super::agent_recommendations`.
//!
//! Nothing here waits for a fixed span: a test that needs a transition the clock owes makes
//! that transition DUE in the store and reads the resource back over HTTP, so no outcome
//! depends on how fast the host runs.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::agent_goals::member;
use super::workload_harness::{encode_path_segment, Client, Downloaded, SIGNED_REGION};

/// `CreateAgentOrganizationalReport`: `POST /api/v1/agent-organizational-reports`.
const REPORTS_PATH: &str = "/api/v1/agent-organizational-reports";

/// Every value the `OrganizationalReportFormat` enum publishes (`smithy_query(query="shape",
/// shape="OrganizationalReportFormat")`), which is also the set of encodings an artifact is
/// served in.
const FORMATS: [&str; 3] = ["CSV", "JSON", "PARQUET"];

/// The fields a SigV4 query-signed URL carries: what makes it verifiable, and what bounds
/// how long it verifies for.
const SIGNATURE_FIELDS: [&str; 6] = [
    "X-Amz-Algorithm",
    "X-Amz-Credential",
    "X-Amz-Date",
    "X-Amz-Expires",
    "X-Amz-SignedHeaders",
    "X-Amz-Signature",
];

/// `CreateAgentOrganizationalReport` over the wire.
async fn create_report(client: &Client, body: Value) -> super::workload_harness::Answer {
    client.send("POST", REPORTS_PATH, Some(body)).await
}

/// `GetAgentOrganizationalReportData`:
/// `GET /api/v1/agent-organizational-reports/{reportId}/data`, with `format` bound to the
/// query string. `query` is passed as sent, empty for a request that names none.
async fn get_report_data(
    client: &Client,
    report_id: &str,
    query: &str,
) -> super::workload_harness::Answer {
    let suffix = if query.is_empty() {
        String::new()
    } else {
        format!("?{query}")
    };
    client
        .send(
            "GET",
            &format!(
                "{REPORTS_PATH}/{}/data{suffix}",
                encode_path_segment(report_id)
            ),
            None,
        )
        .await
}

/// The `reportId` a successful create answered with, in the modelled `UUID` form.
async fn report_created(client: &Client, case: &str, body: Value) -> String {
    let answer = create_report(client, body).await;
    assert_eq!(
        answer.status, 202,
        "case {case:?}: expected CreateAgentOrganizationalReport 202, got {answer:?}"
    );
    let report_id = member(&answer, "reportId").to_string();
    assert!(
        report_id.len() == 36 && report_id.matches('-').count() == 4,
        "case {case:?}: expected a UUID reportId, got {report_id:?}"
    );
    assert_eq!(
        member(&answer, "state"),
        state::ORGANIZATIONAL_REPORT_PIPELINE[0],
        "case {case:?}: a freshly created report is in the pipeline's first state, got \
         {answer:?}"
    );
    report_id
}

/// Make the materialisation of `report_id` DUE, as the clock does once this service's
/// materialisation span has passed, by backdating the create instant the report's state is
/// derived from. Nothing waits for the span: the transition is owed, so a test makes it owed
/// rather than depending on how fast the host runs.
fn make_ready(client: &Client, report_id: &str) {
    let state_handle = client.store();
    let mut store = state_handle.lock();
    let record = store
        .organizational_reports
        .get_mut(report_id)
        .expect("the report under test must be stored");
    record.created_at -= state::ORGANIZATIONAL_REPORT_MATERIALISATION;
}

/// A profile whose one generation over `pillars` has already produced its recommendations:
/// the generation is started over the wire and its completion is then made DUE in the store,
/// for the reason [`make_ready`] gives.
async fn generated(client: &Client, name: &str, pillars: &[&str]) -> String {
    let profile_arn = super::agent_goals::profile_arn_of(client, name, 1).await;
    let started =
        super::agent_recommendations::start_generation(client, &profile_arn, pillars, "RESOURCE")
            .await;
    assert_eq!(
        started.status, 200,
        "case {name:?}: expected StartAgentRecommendationGeneration 200, got {started:?}"
    );
    {
        let state_handle = client.store();
        let mut store = state_handle.lock();
        let generations = store
            .agent_generations
            .get_mut(&profile_arn)
            .expect("the started generation must be stored");
        for generation in generations.values_mut() {
            let span = state::GENERATION_QUEUE_DURATION + state::GENERATION_RUN_DURATION;
            generation.starts_at -= span;
            generation.ends_at -= span;
        }
    }
    // The recommendations the completed generation produced are materialised by the next
    // operation that looks for them, which the listing below is.
    let listed = super::agent_recommendations::recommendations_of(client, &profile_arn, name).await;
    assert!(
        !listed.is_empty(),
        "case {name:?}: a completed generation produced recommendations, got {listed:?}"
    );
    profile_arn
}

/// The query fields a URL carries, `name` to `value`, each as the URL spells it.
fn query_fields(case: &str, url: &str) -> BTreeMap<String, String> {
    let query = url
        .split_once('?')
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a presigned URL carrying a query, got {url:?}")
        })
        .1;
    query
        .split('&')
        .filter_map(|field| field.split_once('='))
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

/// THE PRESIGNING half of rule 1, asserted on one URL: it leads BACK to this emulator, is
/// signed for this service, addresses this Region's report in the format asked for, and
/// carries the bounded validity this service gives such an address.
fn assert_presigned_for(case: &str, url: &str, report_id: &str, format: &str) {
    assert!(
        url.starts_with(smithy_server_runtime::UNSERVED_URL_BASE),
        "case {case:?}: a presigned URL leads back to this emulator \
         ({}), got {url:?}",
        smithy_server_runtime::UNSERVED_URL_BASE
    );
    let location = url.split('?').next().unwrap_or(url);
    let expected = state::organizational_report_data_path(SIGNED_REGION, report_id, format)
        .unwrap_or_else(|| panic!("case {case:?}: a published format has an address"));
    assert!(
        location.ends_with(&expected),
        "case {case:?}: expected the address to name this Region's report and format \
         ({expected}), got {url:?}"
    );
    let fields = query_fields(case, url);
    for field in SIGNATURE_FIELDS {
        assert!(
            fields.get(field).is_some_and(|value| !value.is_empty()),
            "case {case:?}: a presigned URL carries {field}, got {url:?}"
        );
    }
    assert!(
        fields
            .get("X-Amz-Credential")
            .is_some_and(|scope| scope.contains(state::ARN_NAMESPACE)),
        "case {case:?}: the URL must be signed for this service, got {url:?}"
    );
    let expires = fields
        .get("X-Amz-Expires")
        .and_then(|expires| expires.parse::<u64>().ok())
        .unwrap_or_default();
    assert_eq!(
        expires,
        state::ORGANIZATIONAL_REPORT_DOWNLOAD_VALIDITY.as_secs(),
        "case {case:?}: expected the validity this service gives a data address, got {url:?}"
    );
}

/// The instant a presigned URL states it was signed at (`X-Amz-Date`, the basic ISO 8601
/// form SigV4 writes), read back so `expiresAt` can be judged against the URL itself rather
/// than against the wall clock.
fn signed_at(case: &str, url: &str) -> SystemTime {
    let stamp = query_fields(case, url)
        .get("X-Amz-Date")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: a presigned URL states when it was signed"));
    let calendar = format!(
        "{}-{}-{}T{}:{}:{}Z",
        &stamp[0..4],
        &stamp[4..6],
        &stamp[6..8],
        &stamp[9..11],
        &stamp[11..13],
        &stamp[13..15],
    );
    let parsed = ::aws_smithy_types::DateTime::from_str(
        &calendar,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .unwrap_or_else(|error| panic!("case {case:?}: X-Amz-Date is an instant, got {error}"));
    SystemTime::UNIX_EPOCH + Duration::from_secs(u64::try_from(parsed.secs()).unwrap_or_default())
}

/// The `downloadUrl` and `expiresAt` of a successful data read.
async fn served_location(client: &Client, case: &str, report_id: &str, format: &str) -> String {
    let answer = get_report_data(client, report_id, &format!("format={format}")).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected GetAgentOrganizationalReportData 200, got {answer:?}"
    );
    let url = member(&answer, "downloadUrl").to_string();
    assert_presigned_for(case, &url, report_id, format);
    // `expiresAt` is "Expiration time of downloadUrl", so it is the end of the window the URL
    // itself declares: the instant it was signed at plus the validity it carries. Judged
    // against the URL rather than against the wall clock, so the assertion cannot depend on
    // how fast the host runs. The instant is carried the way this service's protocol carries
    // every timestamp — epoch seconds — exactly as the suites beside this one read one.
    let reported = answer
        .body
        .get("expiresAt")
        .and_then(Value::as_f64)
        .unwrap_or_default();
    let expected = (signed_at(case, &url) + state::ORGANIZATIONAL_REPORT_DOWNLOAD_VALIDITY)
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    assert!(
        (reported - expected).abs() <= 1.0,
        "case {case:?}: expected expiresAt to end the window the URL declares ({expected}), \
         got {reported}"
    );
    url
}

/// The rows a downloaded artifact carries, as `column` to `value` maps, read back through
/// the format's own reader so what is asserted is what a client parses.
fn rows_of(case: &str, format: &str, downloaded: &Downloaded) -> Vec<BTreeMap<String, String>> {
    assert_eq!(
        downloaded.status, 200,
        "case {case:?}: expected the artifact to be served, got {downloaded:?}"
    );
    assert_eq!(
        downloaded.content_type,
        state::organizational_report_media_type(format).unwrap_or_default(),
        "case {case:?}: expected the media type of {format}, got {:?}",
        downloaded.content_type
    );
    match format {
        "CSV" => {
            let mut reader = ::csv::Reader::from_reader(downloaded.body.as_slice());
            let headers: Vec<String> = reader
                .headers()
                .unwrap_or_else(|error| panic!("case {case:?}: the CSV has a header, got {error}"))
                .iter()
                .map(str::to_string)
                .collect();
            reader
                .records()
                .filter_map(Result::ok)
                .map(|record| {
                    headers
                        .iter()
                        .cloned()
                        .zip(record.iter().map(str::to_string))
                        .filter(|(_, value)| !value.is_empty())
                        .collect()
                })
                .collect()
        }
        "JSON" => {
            let documents: Vec<Value> = ::serde_json::from_slice(&downloaded.body)
                .unwrap_or_else(|error| panic!("case {case:?}: the JSON parses, got {error}"));
            documents
                .iter()
                .map(|document| {
                    document
                        .as_object()
                        .map(|object| {
                            object
                                .iter()
                                .filter_map(|(column, value)| {
                                    value
                                        .as_str()
                                        .map(|value| (column.clone(), value.to_string()))
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .collect()
        }
        _ => {
            let reader = ::parquet::file::reader::SerializedFileReader::new(
                ::bytes::Bytes::from(downloaded.body.clone()),
            )
            .unwrap_or_else(|error| panic!("case {case:?}: a Parquet reader reads it, {error}"));
            ::parquet::file::reader::FileReader::get_row_iter(&reader, None)
                .unwrap_or_else(|error| panic!("case {case:?}: the rows are read, {error}"))
                .filter_map(Result::ok)
                .map(|row| {
                    row.get_column_iter()
                        .filter_map(|(column, field)| match field {
                            ::parquet::record::Field::Null => None,
                            ::parquet::record::Field::Str(text) => {
                                Some((column.clone(), text.clone()))
                            }
                            other => Some((column.clone(), other.to_string())),
                        })
                        .collect()
                })
                .collect()
        }
    }
}

/// Download the artifact at `url` and read its rows back.
async fn artifact_rows(
    client: &Client,
    case: &str,
    url: &str,
    format: &str,
) -> Vec<BTreeMap<String, String>> {
    let downloaded = client.download(url).await;
    rows_of(case, format, &downloaded)
}

/// Rule 1: a completed report's data is served at the presigned address the call hands out,
/// in every published format, and the rows it carries are the recommendations the store
/// holds.
///
/// The rows differ along what the rule generalises over: the format the artifact is asked
/// for in, which is also the encoding it is read back through.
#[tokio::test]
async fn the_data_of_a_ready_report_is_served_at_the_address_it_hands_out() {
    let client = Client::new();
    super::agent_preferences::entitle_caller(&client).await;
    let profile_arn = generated(&client, "report-data-formats", &["SECURITY"]).await;
    let listed =
        super::agent_recommendations::recommendations_of(&client, &profile_arn, "formats").await;
    let expected: Vec<String> = listed
        .iter()
        .map(|item| super::agent_recommendations::text(item, "recommendationArn"))
        .collect();

    let report_id = report_created(&client, "formats", json!({ "label": "every format" })).await;
    make_ready(&client, &report_id);

    for format in FORMATS {
        let case = format!("the {format} encoding");
        let url = served_location(&client, &case, &report_id, format).await;
        let rows = artifact_rows(&client, &case, &url, format).await;
        let reported: Vec<String> = rows
            .iter()
            .map(|row| row.get("recommendationArn").cloned().unwrap_or_default())
            .collect();
        assert_eq!(
            reported.len(),
            expected.len(),
            "case {case:?}: expected one row per stored recommendation, got {rows:?}"
        );
        for arn in &expected {
            assert!(
                reported.contains(arn),
                "case {case:?}: expected the artifact to report {arn}, got {reported:?}"
            );
        }
        for row in &rows {
            assert_eq!(
                row.get("profileArn").map(String::as_str),
                Some(profile_arn.as_str()),
                "case {case:?}: a row names the profile its recommendation belongs to, got \
                 {row:?}"
            );
            assert_eq!(
                row.get("accountId").map(String::as_str),
                Some(engine::emulator_account_id()),
                "case {case:?}: a row names the account the profile belongs to, got {row:?}"
            );
            assert_eq!(
                row.get("pillar").map(String::as_str),
                Some("SECURITY"),
                "case {case:?}: a row names the pillar the finding came from, got {row:?}"
            );
            assert_eq!(
                row.get("status").map(String::as_str),
                Some("ACTIVE"),
                "case {case:?}: a row names the status the recommendation is in, got {row:?}"
            );
        }
    }
}

/// Rule 2: the artifact is the snapshot the CREATE took — a recommendation moved afterwards
/// leaves an existing report's artifact byte for byte unchanged, while a report taken after
/// the move reports the new value. Downloading one twice answers one document.
#[tokio::test]
async fn the_artifact_is_the_snapshot_the_create_took() {
    let client = Client::new();
    super::agent_preferences::entitle_caller(&client).await;
    let profile_arn = generated(&client, "report-data-snapshot", &["COST_OPTIMIZATION"]).await;
    let listed =
        super::agent_recommendations::recommendations_of(&client, &profile_arn, "snapshot").await;
    let arn = super::agent_recommendations::text(
        listed
            .first()
            .unwrap_or_else(|| panic!("case \"snapshot\": a recommendation was produced")),
        "recommendationArn",
    );

    let before = report_created(&client, "before the move", json!({})).await;
    make_ready(&client, &before);
    let first_url = served_location(&client, "before the move", &before, "CSV").await;
    let first = client.download(&first_url).await;
    assert_eq!(
        first.status, 200,
        "case \"before the move\": expected the artifact to be served, got {first:?}"
    );

    let moved = super::agent_recommendations::update_status(
        &client,
        &arn,
        json!({ "status": "COMPLETED", "updateReason": "implemented under test" }),
    )
    .await;
    assert_eq!(
        moved.status, 200,
        "case \"the move\": expected UpdateAgentRecommendationStatus 200, got {moved:?}"
    );

    let again = client.download(&first_url).await;
    assert_eq!(
        again.body, first.body,
        "case \"after the move\": a report already taken is unchanged, got {again:?}"
    );
    let rows = rows_of("after the move", "CSV", &again);
    assert_eq!(
        rows.first().and_then(|row| row.get("status")).cloned(),
        Some("ACTIVE".to_string()),
        "case \"after the move\": the snapshot keeps the status it captured, got {rows:?}"
    );

    let after = report_created(&client, "after the move", json!({})).await;
    make_ready(&client, &after);
    let later_url = served_location(&client, "a report taken after the move", &after, "CSV").await;
    let later = artifact_rows(&client, "a report taken after the move", &later_url, "CSV").await;
    assert_eq!(
        later.first().and_then(|row| row.get("status")).cloned(),
        Some("COMPLETED".to_string()),
        "case \"a report taken after the move\": a later snapshot reports the move, got \
         {later:?}"
    );
}

/// Rule 3: the create's `filters` narrow the snapshot the artifact carries.
///
/// The rows differ along what the rule generalises over: which member narrows it, and
/// whether the value it names is one the organization holds.
#[tokio::test]
async fn the_create_filters_narrow_the_snapshot() {
    let client = Client::new();
    super::agent_preferences::entitle_caller(&client).await;
    let profile_arn = generated(&client, "report-data-filters", &["RESILIENCE"]).await;
    let held =
        super::agent_recommendations::recommendations_of(&client, &profile_arn, "filters").await;
    let held = held.len();
    assert!(held > 0, "the organization holds a recommendation to filter");

    let cases: &[(&str, Value, usize)] = &[
        ("no filters at all", json!({}), held),
        (
            "the pillar the findings came from",
            json!({ "filters": { "pillars": ["RESILIENCE"] } }),
            held,
        ),
        (
            "another pillar",
            json!({ "filters": { "pillars": ["SECURITY"] } }),
            0,
        ),
        (
            "the status they are in",
            json!({ "filters": { "statuses": ["ACTIVE"] } }),
            held,
        ),
        (
            "a status none of them is in",
            json!({ "filters": { "statuses": ["SUPPRESSED"] } }),
            0,
        ),
        (
            "the type the generation was started for",
            json!({ "filters": { "recommendationTypes": ["RESOURCE"] } }),
            held,
        ),
        (
            "another type",
            json!({ "filters": { "recommendationTypes": ["APPLICATION"] } }),
            0,
        ),
        (
            "the account the profile belongs to",
            json!({ "filters": { "accountIds": [engine::emulator_account_id()] } }),
            held,
        ),
        (
            "another account",
            json!({ "filters": { "accountIds": ["123456789012"] } }),
            0,
        ),
        (
            "an organizational unit no profile of this account names",
            json!({ "filters": { "organizationalUnitIds": ["ou-abcd-12345678"] } }),
            0,
        ),
        (
            "a window the findings fall in",
            json!({ "filters": { "createdAtRange": { "from": 1 } } }),
            held,
        ),
        (
            "a window that has not started yet",
            json!({ "filters": { "createdAtRange": { "from": 4_102_444_800i64 } } }),
            0,
        ),
        (
            "a bound at the far end of the timestamp range",
            json!({ "filters": { "createdAtRange": { "from": i64::MAX } } }),
            0,
        ),
        (
            "a bound before the epoch",
            json!({ "filters": { "createdAtRange": { "from": i64::MIN } } }),
            held,
        ),
    ];

    for (case, body, expected) in cases {
        let report_id = report_created(&client, case, body.clone()).await;
        make_ready(&client, &report_id);
        let url = served_location(&client, case, &report_id, "JSON").await;
        let rows = artifact_rows(&client, case, &url, "JSON").await;
        assert_eq!(
            rows.len(),
            *expected,
            "case {case:?}: expected {expected} selected row(s), got {rows:?}"
        );
    }
}

/// Rule 4: a data request this service cannot serve is refused and hands out no address.
///
/// The rows differ along what the rule generalises over: which member of the request was
/// wrong, and whether the report named exists, belongs to another Region or is not ready.
#[tokio::test]
async fn a_data_request_this_service_cannot_serve_is_refused() {
    let client = Client::new();
    super::agent_preferences::entitle_caller(&client).await;
    let ready = report_created(&client, "a ready report", json!({})).await;
    make_ready(&client, &ready);
    let materialising = report_created(&client, "a report still materialising", json!({})).await;
    let absent = "0140c998-d495-4e63-8b16-6aedee07c22a";

    // A `format` the request does not carry at all, and one whose value the
    // `OrganizationalReportFormat` enum does not publish: each is refused naming that member
    // and the diagnostic of the constraint class it broke, in the envelope the surfaces of
    // this plane state a per-field refusal in. The diagnostics are the plane's own recorded
    // wording — 'Field is required' for an absent `@required` member and 'Value is not a
    // permitted value' for a value outside an enum's published set.
    for (case, query, diagnostic) in [
        ("format omitted", "", "Field is required"),
        (
            "a format outside the enum",
            "format=NOT_A_FORMAT",
            "Value is not a permitted value",
        ),
    ] {
        let refused = get_report_data(&client, &ready, query).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected 400, got {refused:?}"
        );
        assert_eq!(
            refused.error_code, "ValidationException",
            "case {case:?}: expected the modelled ValidationException, got {refused:?}"
        );
        assert_eq!(
            refused.body.get("Message").and_then(Value::as_str),
            Some(state::FIELDS_FAILED_VALIDATION_SENTENCE),
            "case {case:?}: expected the class sentence, got {refused:?}"
        );
        assert_eq!(
            refused.body.get("Reason").and_then(Value::as_str),
            Some(state::REASON_FIELD_VALIDATION_FAILED),
            "case {case:?}: expected the modelled classification, got {refused:?}"
        );
        assert_eq!(
            refused.body.get("Fields"),
            Some(&json!([{
                "Name": state::ORGANIZATIONAL_REPORT_FORMAT_MEMBER,
                "Message": diagnostic,
            }])),
            "case {case:?}: expected one finding naming the member at fault, got {refused:?}"
        );
        assert!(
            refused.body.get("downloadUrl").is_none(),
            "case {case:?}: a refusal hands out no address, got {refused:?}"
        );
    }

    // A report this account holds none of in this Region has no artifact to report.
    for (case, report_id) in [
        ("an id no create minted", absent.to_string()),
        ("an id of another Region", {
            let elsewhere = report_created(&client, "another Region's report", json!({})).await;
            // The report belongs to the Region its create was signed for; this endpoint is
            // another one, reached by moving the record to that Region's store.
            let moved = {
                let state_handle = client.store();
                let mut store = state_handle.lock();
                store
                    .organizational_reports
                    .remove(&elsewhere)
                    .expect("the report under test must be stored")
            };
            let other = client.store_in("eu-west-1");
            other
                .lock()
                .organizational_reports
                .insert(elsewhere.clone(), moved);
            elsewhere
        }),
    ] {
        let answer = get_report_data(&client, &report_id, "format=CSV").await;
        assert_eq!(
            answer.status, 404,
            "case {case:?}: expected 404, got {answer:?}"
        );
        assert_eq!(
            answer.error_code, "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found, got {answer:?}"
        );
        assert_eq!(
            answer.body.get("ResourceId").and_then(Value::as_str),
            Some(report_id.as_str()),
            "case {case:?}: the refusal names the id as sent, got {answer:?}"
        );
        assert_eq!(
            answer.body.get("ResourceType").and_then(Value::as_str),
            Some(state::ORGANIZATIONAL_REPORT_RESOURCE_TYPE),
            "case {case:?}: the refusal names the kind of resource, got {answer:?}"
        );
    }

    // A report the pipeline has not finished materialising has no artifact yet, and the
    // refusal names the state it IS in — which is what a caller polls on.
    let early = get_report_data(&client, &materialising, "format=CSV").await;
    assert_eq!(
        early.status, 400,
        "case \"a report still materialising\": expected 400, got {early:?}"
    );
    assert_eq!(
        early.error_code, "ValidationException",
        "case \"a report still materialising\": expected a ValidationException, got {early:?}"
    );
    let message = early
        .body
        .get("Message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(
        message.contains(&materialising)
            && state::ORGANIZATIONAL_REPORT_PIPELINE
                .iter()
                .any(|state| message.contains(state)),
        "case \"a report still materialising\": expected the state in force to be named, got \
         {early:?}"
    );
    assert!(
        early.body.get("downloadUrl").is_none(),
        "case \"a report still materialising\": a refusal hands out no address, got {early:?}"
    );
}

/// Rule 2's idempotency half: `CreateAgentOrganizationalReport` "is idempotent on the
/// caller-supplied clientToken", so a retry answers the report the first call created and
/// takes no second snapshot, while the same token spent on different parameters is the
/// modelled conflict.
#[tokio::test]
async fn a_repeated_create_answers_the_report_the_first_one_took() {
    let client = Client::new();
    let token = "a-token-under-test";
    let body = json!({ "clientToken": token, "label": "idempotent" });
    let first = report_created(&client, "the first create", body.clone()).await;
    let repeat = create_report(&client, body).await;
    assert_eq!(
        repeat.status, 202,
        "case \"the retry\": expected 202, got {repeat:?}"
    );
    assert_eq!(
        member(&repeat, "reportId"),
        first,
        "case \"the retry\": expected the report the first create took, got {repeat:?}"
    );
    assert_eq!(
        client.store().lock().organizational_reports.len(),
        1,
        "case \"the retry\": expected no second report to be recorded"
    );

    let different = create_report(
        &client,
        json!({ "clientToken": token, "label": "something else" }),
    )
    .await;
    assert_eq!(
        different.status, 409,
        "case \"the token spent on other parameters\": expected 409, got {different:?}"
    );
    assert_eq!(
        different.error_code, "ConflictException",
        "case \"the token spent on other parameters\": expected the modelled conflict, got \
         {different:?}"
    );
    assert_eq!(
        client.store().lock().organizational_reports.len(),
        1,
        "case \"the token spent on other parameters\": expected nothing further to be recorded"
    );
}
