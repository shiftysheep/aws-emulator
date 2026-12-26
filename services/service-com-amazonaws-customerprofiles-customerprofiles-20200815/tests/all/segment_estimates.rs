// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `CreateSegmentEstimate` and `GetSegmentEstimate`.
//!
//! The rule under test: a segment estimate is the COUNT of the domain's profiles the criteria
//! the create carried select — the criteria being read exactly as a stored segment
//! definition's are (`GetSegmentMembership`), with the groups combined by `Include`, a group's
//! dimensions and source segments by its `Type` and `SourceType`, and each dimension comparing
//! what the profile carries for the member it names against its `Values` under its
//! `DimensionType`. The create mints an `EstimateId` and persists the query; the read reports
//! that query as the clock has it — `RUNNING` until its answer falls due, then the status and
//! the count it came to — and changes nothing. Criteria this service cannot read off a stored
//! profile report the modelled `FAILED` status with a `Message` rather than a count nothing
//! computed, an id no create of the domain issued is `ResourceNotFoundException` (404), and a
//! request that states no single segment query is `BadRequestException` (400).
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::segment_estimates::SEGMENT_ESTIMATE_SPAN;

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// How long a case waits between two reads of an estimate while it polls one. The answer is
/// owed by the CLOCK, so a case looks again rather than sleeping a span out.
const POLL_STEP: std::time::Duration = std::time::Duration::from_millis(50);

/// The longest a case polls an estimate before it concludes the query is stuck: far longer
/// than the span the service measures the answer in, so a loaded or slow host has generous
/// room, while a poll that never settles still ends.
const POLL_BUDGET: std::time::Duration = std::time::Duration::from_secs(120);

/// `CreateSegmentEstimate` over the wire:
/// `POST /domains/{DomainName}/segment-estimates`.
async fn create_estimate(emulator: &Emulator, domain: &str, body: Value) -> (u16, Value) {
    emulator
        .post(&format!("/domains/{domain}/segment-estimates"), body)
        .await
}

/// `GetSegmentEstimate` over the wire:
/// `GET /domains/{DomainName}/segment-estimates/{EstimateId}`.
async fn read_estimate(emulator: &Emulator, domain: &str, estimate_id: &str) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/segment-estimates/{estimate_id}"),
            None,
        )
        .await
}

/// A create that is expected to succeed: the response's two echoed members are asserted and
/// the `EstimateId` it minted is handed back.
async fn start_estimate(emulator: &Emulator, domain: &str, case: &str, body: Value) -> String {
    let (status, created) = create_estimate(emulator, domain, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateSegmentEstimate 200, got {status} {created:?}"
    );
    assert_eq!(
        created.get("DomainName").and_then(Value::as_str),
        Some(domain),
        "case {case:?}: the create echoes the domain it was addressed to, got {created:?}"
    );
    created
        .get("EstimateId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no EstimateId in {created:?}"))
        .to_string()
}

/// The estimate once its query's answer has fallen due: read again until it reports a status
/// other than `RUNNING`, which is the condition a client polls for.
async fn settled_estimate(emulator: &Emulator, domain: &str, case: &str, estimate_id: &str) -> Value {
    let deadline = std::time::Instant::now() + POLL_BUDGET;
    loop {
        let (status, read) = read_estimate(emulator, domain, estimate_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetSegmentEstimate 200, got {status} {read:?}"
        );
        if read.get("Status").and_then(Value::as_str) != Some("RUNNING") {
            return read;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: a client polling the estimate must read a settled status inside \
             {POLL_BUDGET:?} (the query span is {SEGMENT_ESTIMATE_SPAN:?}), it read {read:?}"
        );
        ::tokio::time::sleep(POLL_STEP).await;
    }
}

/// `SegmentQuery` holding ONE group of dimensions, with the group's two combining options and
/// the structure's own `Include` stated.
fn one_group(include: &str, group_type: &str, dimensions: Vec<Value>) -> Value {
    json!({
        "Include": include,
        "Groups": [{ "Type": group_type, "SourceType": "ALL", "Dimensions": dimensions }],
    })
}

/// One `Dimension` on the profile's own members.
fn profile_dimension(body: Value) -> Value {
    json!({ "ProfileAttributes": body })
}

/// One condition: a `DimensionType` out of the modelled enum and the values it applies to.
fn condition(dimension_type: &str, values: &[&str]) -> Value {
    json!({ "DimensionType": dimension_type, "Values": values })
}

/// The four profiles every criteria case is counted over, created in `domain`.
///
/// They differ along every member the cases segment on — both name members, the birth date,
/// the address city and two entries of the `Attributes` map — so a case's expectation is a
/// statement about the criteria and not about which profile was written first.
async fn seed_profiles(emulator: &Emulator, domain: &str) {
    for profile in [
        json!({
            "FirstName": "Ada",
            "LastName": "Lovelace",
            "BirthDate": "1815-12-10",
            "Address": { "City": "London", "Country": "UK" },
            "Attributes": { "LoyaltyTier": "GOLD", "LifetimeSpend": "1200" },
        }),
        json!({
            "FirstName": "Alan",
            "LastName": "Turing",
            "BirthDate": "1912-06-23",
            "Address": { "City": "Wilmslow", "Country": "UK" },
            "Attributes": { "LoyaltyTier": "SILVER", "LifetimeSpend": "300" },
        }),
        json!({
            "FirstName": "Grace",
            "LastName": "Hopper",
            "BirthDate": "1906-12-09",
            "Address": { "City": "New York", "Country": "US" },
            "Attributes": { "LoyaltyTier": "GOLD", "LifetimeSpend": "900" },
        }),
        json!({
            "FirstName": "Alonzo",
            "LastName": "Church",
            "BirthDate": "1903-06-14",
            "Address": { "City": "Washington", "Country": "US" },
            "Attributes": { "LoyaltyTier": "BRONZE", "LifetimeSpend": "50" },
        }),
    ] {
        emulator.create_profile(domain, profile).await;
    }
}

/// An estimate reports the number of the domain's profiles its criteria select, over a table
/// of criteria spanning what the reading generalises over: the member compared, the comparison
/// asked for, the number of values and conditions, how the groups and the dimensions are
/// combined, and criteria stated over another definition's profiles.
#[tokio::test]
async fn an_estimate_counts_the_profiles_its_criteria_select() {
    let emulator = Emulator::new();
    emulator.create_domain("countdom", 90).await;
    seed_profiles(&emulator, "countdom").await;

    // One stored definition the source-segment case below counts the profiles of: the two
    // profiles carrying the GOLD loyalty tier.
    let (status, defined) = emulator
        .post(
            "/domains/countdom/segment-definitions/gold",
            json!({
                "DisplayName": "gold",
                "SegmentGroups": one_group(
                    "ALL",
                    "ALL",
                    vec![profile_dimension(json!({
                        "Attributes": { "LoyaltyTier": condition("INCLUSIVE", &["GOLD"]) },
                    }))],
                ),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "seeding the source definition: expected 200, got {status} {defined:?}"
    );

    let cases: Vec<(&str, Value, usize)> = vec![
        (
            "one value on a name member",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
                )],
            ),
            1,
        ),
        (
            "two values on a name member",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "FirstName": condition("INCLUSIVE", &["Ada", "Grace"]) }),
                )],
            ),
            2,
        ),
        (
            "a prefix comparison",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "FirstName": condition("BEGINS_WITH", &["Al"]) }),
                )],
            ),
            2,
        ),
        (
            "a value no profile carries",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "FirstName": condition("INCLUSIVE", &["Nobody"]) }),
                )],
            ),
            0,
        ),
        (
            "a comparison every profile satisfies",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "FirstName": condition("EXCLUSIVE", &["Nobody"]) }),
                )],
            ),
            4,
        ),
        (
            "two conditions in one dimension",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(json!({
                    "FirstName": condition("BEGINS_WITH", &["Al"]),
                    "LastName": condition("INCLUSIVE", &["Turing"]),
                }))],
            ),
            1,
        ),
        (
            "two dimensions combined by ANY",
            one_group(
                "ALL",
                "ANY",
                vec![
                    profile_dimension(json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) })),
                    profile_dimension(json!({ "LastName": condition("INCLUSIVE", &["Church"]) })),
                ],
            ),
            2,
        ),
        (
            "two dimensions combined by ALL that no profile satisfies together",
            one_group(
                "ALL",
                "ALL",
                vec![
                    profile_dimension(json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) })),
                    profile_dimension(json!({ "LastName": condition("INCLUSIVE", &["Church"]) })),
                ],
            ),
            0,
        ),
        (
            "a structure that excludes its group",
            one_group(
                "NONE",
                "ALL",
                vec![profile_dimension(
                    json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
                )],
            ),
            3,
        ),
        (
            "a numeric comparison on an attribute",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(json!({
                    "Attributes": { "LifetimeSpend": condition("GREATER_THAN", &["500"]) },
                }))],
            ),
            2,
        ),
        (
            "a date comparison on the birth date",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "BirthDate": condition("BEFORE", &["1900-01-01"]) }),
                )],
            ),
            1,
        ),
        (
            "a comparison on an address member",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(json!({
                    "Address": { "City": condition("INCLUSIVE", &["London"]) },
                }))],
            ),
            1,
        ),
        (
            "a structure that states no Include",
            json!({
                "Groups": [{
                    "Type": "ALL",
                    "SourceType": "ALL",
                    "Dimensions": [
                        profile_dimension(json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) })),
                    ],
                }],
            }),
            1,
        ),
        (
            "a group whose data is another definition's segment",
            json!({
                "Include": "ALL",
                "Groups": [{
                    "Type": "ALL",
                    "SourceType": "ALL",
                    "SourceSegments": [{ "SegmentDefinitionName": "gold" }],
                }],
            }),
            2,
        ),
    ];

    // Every query is started first and polled afterwards: each is owed its answer by the same
    // clock, so the whole table settles in one span rather than one span per row.
    let mut started = Vec::new();
    for (case, criteria, expected) in &cases {
        let estimate_id = start_estimate(
            &emulator,
            "countdom",
            case,
            json!({ "SegmentQuery": criteria }),
        )
        .await;
        started.push((*case, estimate_id, *expected));
    }

    let mut ids: Vec<&str> = started.iter().map(|(_, id, _)| id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(
        ids.len(),
        started.len(),
        "every create mints its own EstimateId, got {:?}",
        started
            .iter()
            .map(|(_, id, _)| id.clone())
            .collect::<Vec<String>>()
    );

    for (case, estimate_id, expected) in &started {
        let settled = settled_estimate(&emulator, "countdom", case, estimate_id).await;
        assert_eq!(
            settled.get("Status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: criteria this service reads answer a count, got {settled:?}"
        );
        assert_eq!(
            settled.get("Estimate").and_then(Value::as_str),
            Some(expected.to_string().as_str()),
            "case {case:?}: expected Estimate {expected}, got {settled:?}"
        );
        // "The error message if there is any error": a query that counted words none, which
        // this service's documents report as an explicit null rather than by leaving the
        // member out (`crate::service::wire`).
        assert_eq!(
            settled.get("Message"),
            Some(&Value::Null),
            "case {case:?}: a query that counted words no error message, got {settled:?}"
        );
        assert_eq!(
            settled.get("EstimateId").and_then(Value::as_str),
            Some(estimate_id.as_str()),
            "case {case:?}: the read echoes the EstimateId it was addressed by, got {settled:?}"
        );
        assert_eq!(
            settled.get("DomainName").and_then(Value::as_str),
            Some("countdom"),
            "case {case:?}: the read echoes the domain it was addressed to, got {settled:?}"
        );
    }
}

/// A created estimate reports the query as under way until its answer falls due, and reports
/// the same answer from then on however often it is read.
#[tokio::test]
async fn an_estimate_reports_the_query_until_its_answer_falls_due() {
    let emulator = Emulator::new();
    emulator.create_domain("spandom", 90).await;
    seed_profiles(&emulator, "spandom").await;

    let criteria = one_group(
        "ALL",
        "ALL",
        vec![profile_dimension(
            json!({ "FirstName": condition("BEGINS_WITH", &["A"]) }),
        )],
    );
    let estimate_id = start_estimate(
        &emulator,
        "spandom",
        "the span",
        json!({ "SegmentQuery": criteria }),
    )
    .await;

    // The span the service owes is never zero, so the transient state is observable to a
    // caller that reads the estimate back straight away.
    let (status, immediately) = read_estimate(&emulator, "spandom", &estimate_id).await;
    assert_eq!(
        status, 200,
        "case \"straight after the create\": expected 200, got {status} {immediately:?}"
    );
    assert_eq!(
        immediately.get("Status").and_then(Value::as_str),
        Some("RUNNING"),
        "case \"straight after the create\": expected the query under way, got {immediately:?}"
    );
    assert_eq!(
        (immediately.get("Estimate"), immediately.get("Message")),
        (None, Some(&Value::Null)),
        "case \"straight after the create\": a running query reports no count and words no \
         error, got {immediately:?}"
    );

    let settled = settled_estimate(&emulator, "spandom", "the span", &estimate_id).await;
    assert_eq!(
        settled.get("Estimate").and_then(Value::as_str),
        Some("3"),
        "case \"after the span\": expected the three profiles whose first name begins with A, \
         got {settled:?}"
    );

    // The answer is a property of the query, not of the call that read it: reading it again
    // changes nothing a later caller sees.
    let (_, again) = read_estimate(&emulator, "spandom", &estimate_id).await;
    assert_eq!(
        again, settled,
        "case \"read twice\": a read changes nothing, expected {settled:?}, got {again:?}"
    );
}

/// Criteria this service cannot read off a stored profile report the modelled failure with a
/// message, rather than a count nothing computed: a SQL query, which is criteria for an engine
/// this service does not run, and a dimension on a calculated attribute, whose value is an
/// aggregate over the domain's objects.
#[tokio::test]
async fn criteria_the_service_cannot_read_report_a_failed_query() {
    let emulator = Emulator::new();
    emulator.create_domain("faildom", 90).await;
    seed_profiles(&emulator, "faildom").await;

    let cases: Vec<(&str, Value)> = vec![
        (
            "a SQL query",
            json!({ "SegmentSqlQuery": "select count(*) from profile where first_name = 'Ada'" }),
        ),
        (
            "a dimension on a calculated attribute",
            json!({
                "SegmentQuery": {
                    "Include": "ALL",
                    "Groups": [{
                        "Type": "ALL",
                        "SourceType": "ALL",
                        "Dimensions": [{
                            "CalculatedAttributes": {
                                "VisitCount": condition("GREATER_THAN", &["1"]),
                            },
                        }],
                    }],
                },
            }),
        ),
    ];

    let mut started = Vec::new();
    for (case, body) in &cases {
        started.push((
            *case,
            start_estimate(&emulator, "faildom", case, body.clone()).await,
        ));
    }

    for (case, estimate_id) in &started {
        let settled = settled_estimate(&emulator, "faildom", case, estimate_id).await;
        assert_eq!(
            settled.get("Status").and_then(Value::as_str),
            Some("FAILED"),
            "case {case:?}: criteria the service cannot read fail the query, got {settled:?}"
        );
        assert_eq!(
            settled.get("Message").and_then(Value::as_str),
            Some("Segment estimate could not be computed"),
            "case {case:?}: expected the failure to say so, got {settled:?}"
        );
        assert_eq!(
            settled.get("Estimate"),
            None,
            "case {case:?}: a query that counted nothing reports no count, got {settled:?}"
        );
        assert_eq!(
            settled.get("DomainName").and_then(Value::as_str),
            Some("faildom"),
            "case {case:?}: the read echoes the domain it was addressed to, got {settled:?}"
        );
    }
}

/// A create states exactly one segment query: a request carrying neither kind of criteria, and
/// one carrying both, are refused with the modelled `BadRequestException` (400) and nothing is
/// stored for them.
///
/// RULE under test: the refusal of a create that states NO segment query is the service's own
/// FIXED sentence for a missing query — the same text whatever domain the request addressed,
/// because the message interpolates no value of the request or of the store. Driven over
/// domains whose names differ in length and in the characters the `{DomainName}` label
/// admits, asserting both that the sentence is that one text and that no request value leaks
/// into it.
#[tokio::test]
async fn a_create_states_exactly_one_segment_query() {
    /// The service's own sentence for a create that states no segment query.
    const MISSING_QUERY: &str = "Segment query is null";

    let emulator = Emulator::new();

    let criteria = one_group(
        "ALL",
        "ALL",
        vec![profile_dimension(
            json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
        )],
    );

    for domain in ["baddom", "E", "Estimate_domain-0123456789"] {
        emulator.create_domain(domain, 90).await;

        for (case, body) in [("no criteria at all", json!({}))] {
            let (status, refused) = create_estimate(&emulator, domain, body).await;
            assert_eq!(
                status, 400,
                "case {domain:?}/{case:?}: expected HTTP 400, got {status} {refused:?}"
            );
            assert_eq!(
                error_code(&refused),
                "BadRequestException",
                "case {domain:?}/{case:?}: expected the modelled bad-request shape, got \
                 {refused:?}"
            );
            assert_eq!(
                error_message(&refused),
                MISSING_QUERY,
                "case {domain:?}/{case:?}: expected the service's fixed sentence for a missing \
                 query, got {refused:?}"
            );
            assert!(
                !error_message(&refused).contains(domain),
                "case {domain:?}/{case:?}: the refusal interpolates no value of the request, \
                 got {refused:?}"
            );
        }

        // Two queries in one request state no single segment to count: a refusal of its own
        // class, with the sentence this surface words that one with.
        let (status, refused) = create_estimate(
            &emulator,
            domain,
            json!({
                "SegmentQuery": criteria.clone(),
                "SegmentSqlQuery": "select count(*) from profile",
            }),
        )
        .await;
        let both = format!(
            "Must specify only one of SegmentSqlQuery or SegmentQuery. Domain: {domain}"
        );
        assert_eq!(
            status, 400,
            "case {domain:?}/\"both kinds of criteria\": expected HTTP 400, got {status} \
             {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "BadRequestException",
            "case {domain:?}/\"both kinds of criteria\": expected the modelled bad-request \
             shape, got {refused:?}"
        );
        assert_eq!(
            error_message(&refused),
            both,
            "case {domain:?}/\"both kinds of criteria\": expected {both:?}, got {refused:?}"
        );
    }
}

/// An estimate is addressed by the id a create of THAT domain issued: any other id, and a
/// domain that is not stored, are refused with the modelled `ResourceNotFoundException` (404).
#[tokio::test]
async fn an_id_no_create_of_the_domain_issued_is_refused() {
    let emulator = Emulator::new();
    emulator.create_domain("readdom", 90).await;
    emulator.create_domain("otherdom", 90).await;
    seed_profiles(&emulator, "readdom").await;

    let criteria = one_group(
        "ALL",
        "ALL",
        vec![profile_dimension(
            json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
        )],
    );
    let issued = start_estimate(
        &emulator,
        "readdom",
        "the issued id",
        json!({ "SegmentQuery": criteria }),
    )
    .await;

    // The id the create issued resolves in the domain it was issued in, and nowhere else.
    let (status, read) = read_estimate(&emulator, "readdom", &issued).await;
    assert_eq!(
        status, 200,
        "case \"the issued id\": expected 200, got {status} {read:?}"
    );

    let cases: Vec<(&str, &str, &str)> = vec![
        (
            "an id no create issued",
            "readdom",
            "00000000000000000000000000000000",
        ),
        ("an id of another shape", "readdom", "not-an-estimate-id"),
        ("an id issued in another domain", "otherdom", issued.as_str()),
    ];

    for (case, domain, estimate_id) in &cases {
        let (status, refused) = read_estimate(&emulator, domain, estimate_id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found shape, got {refused:?}"
        );
        assert_eq!(
            error_message(&refused),
            format!("Unable to find estimateId or the estimate job has expired: {estimate_id}"),
            "case {case:?}: expected the sentence naming the id, got {refused:?}"
        );
    }

    // A domain that is not stored holds no estimates to create or to read, and each operation
    // words that absence as every other operation of this service does.
    for (case, status, body) in [
        (
            "a create in a domain that is not stored",
            create_estimate(
                &emulator,
                "missingdom",
                json!({
                    "SegmentQuery": one_group(
                        "ALL",
                        "ALL",
                        vec![profile_dimension(
                            json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
                        )],
                    ),
                }),
            )
            .await,
            "Domain missingdom is not found",
        ),
        (
            "a read in a domain that is not stored",
            read_estimate(&emulator, "missingdom", &issued).await,
            "Domain missingdom is not found",
        ),
    ] {
        let (code, refused) = status;
        assert_eq!(
            code, 404,
            "case {case:?}: expected HTTP 404, got {code} {refused:?}"
        );
        assert_eq!(
            error_message(&refused),
            body,
            "case {case:?}: expected {body:?}, got {refused:?}"
        );
    }
}
