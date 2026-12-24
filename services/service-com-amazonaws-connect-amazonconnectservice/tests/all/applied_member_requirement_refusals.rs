// SPDX-License-Identifier: CC0-1.0

//! WHERE a refusal of a request MEMBER states its sentence, and WHEN it is stated, driven over
//! HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test, in two halves:
//!
//! * THE MEMBER THE SENTENCE TRAVELS IN: a constraint refusal of the v1 metric endpoints is
//!   answered under one of the operation's OWN modelled errors, so its text travels under the
//!   member that error shape declares (`Message`) and never under the lowercase key the layer
//!   that found the value writes its own synthetic shape's text in — otherwise the document names
//!   a modelled shape and carries no member that shape declares, and a client reading it finds no
//!   sentence at all. The clause for the ORDER member quotes the criteria the request carried, as
//!   the layer in front of that endpoint prints them.
//! * VALIDATION BEFORE THE LOOKUP: the requirements the test-case plane APPLIES to a request's
//!   members — beyond the ones those members publish — are stated ahead of every resource it
//!   resolves, so a request that is BOTH malformed and names an instance this account does not
//!   hold is the 400 the request shape earns and never the 404 the instance would. One request is
//!   refused ONCE, however many requirements of however many members it broke: every clause
//!   travels in one envelope. The page size of the metric endpoints is judged the same way, each
//!   end of its range in the sentence that family carries for that end.
//!
//! Each suite is driven over a TABLE spanning what its rule generalises over — the number of
//! entries a collection carries and both sides of its bound, the members an entry sets and leaves
//! unset, which member of a request is refused, which endpoint of the plane answers, and an
//! instance this account holds beside one it does not — rather than over the one recorded row.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::{
    self as connect_state, CLIENT_TOKEN_APPLIED_MAX_LENGTH, CLIENT_TOKEN_APPLIED_MIN_LENGTH,
    CLIENT_TOKEN_APPLIED_PATTERN, CLIENT_TOKEN_PARAMETER, CURRENT_METRIC_SORT_CRITERIA_MAXIMUM,
    SORT_CRITERIA_MEMBER_PATH, SPECIFIED_RESOURCE_NOT_FOUND_MESSAGE,
    TEST_CASE_ID_APPLIED_MAX_LENGTH, TEST_CASE_ID_PARAMETER,
};

use super::harness::{connect_managed, Answer, Connect, ABSENT_ID};

/// The modelled error the v1 metric endpoints state a request-validation refusal under, which is
/// what their recorded refusals name.
const INVALID_PARAMETER_SHAPE: &str = "InvalidParameterException";

/// The error type the layer in front of the test-case plane's handlers names when it refuses a
/// value in the validation envelope: that layer's own validation shape, in the form it names a
/// shape in — the name, then the locator of the namespace that declares it.
const VALIDATION_ERROR_TYPE: &str =
    "ValidationException:http://internal.amazon.com/coral/com.amazon.coral.validate/";

/// The envelope every clause below is stated in, spelled out here rather than read off the
/// implementation so the suite pins the text itself: the number of clauses it carries, the count
/// word inflected for it, and the clauses separated as the envelope separates two of them.
fn envelope(clauses: &[String]) -> String {
    let word = if clauses.len() == 1 { "error" } else { "errors" };
    format!(
        "{} validation {word} detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// One clause stating the member path and the rule, with no value half — how this service states
/// every constraint refusal but the one the metric plane quotes.
fn clause(member: &str, rule: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {rule}")
}

/// One clause QUOTING the value the request carried, which the metric plane's order member is
/// refused with.
fn quoted_clause(member: &str, value: &str, rule: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {rule}")
}

/// The `Message` member the model declares an error's text under, which is where the metric
/// plane's refusals carry it.
fn modelled_message(answer: &Answer) -> String {
    answer.body["Message"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The text of a refusal under whichever of the two keys this service's stacks carry it in — for
/// the rows whose point is the SENTENCE rather than the key.
fn sentence_of(answer: &Answer) -> String {
    answer
        .body
        .get("message")
        .or_else(|| answer.body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One sort criterion, as the request carries it: a metric to order by, and the order, either of
/// which a caller may leave out.
fn criterion(metric: Option<&str>, order: Option<&str>) -> Value {
    let mut entry = json!({});
    if let Some(metric) = metric {
        entry["SortByMetric"] = json!(metric);
    }
    if let Some(order) = order {
        entry["SortOrder"] = json!(order);
    }
    entry
}

/// The same criterion as the layer in front of the real-time endpoint PRINTS it, with a member the
/// request left unset printed as `null`.
fn printed_criterion(metric: Option<&str>, order: Option<&str>) -> String {
    format!(
        "SortField(sortBy={}, sortOrder={})",
        metric.unwrap_or("null"),
        order.unwrap_or("null")
    )
}

impl Connect {
    /// `GetCurrentMetricData`: `POST /metrics/current/{InstanceId}`, ordered by `criteria`.
    async fn current_metric_data_ordered_by(
        &self,
        instance_id: &str,
        queue_id: &str,
        criteria: Option<Value>,
    ) -> Answer {
        let mut body = json!({
            "Filters": { "Queues": [queue_id] },
            "CurrentMetrics": [{ "Name": "AGENTS_ONLINE", "Unit": "COUNT" }],
        });
        if let Some(criteria) = criteria {
            body["SortCriteria"] = criteria;
        }
        self.send_answer(
            "POST",
            &format!("/metrics/current/{instance_id}"),
            Some(body),
        )
        .await
    }

    /// `StartTestCaseExecution`: `PUT /test-cases/{InstanceId}/{TestCaseId}/start-execution`.
    async fn start_test_case_execution(
        &self,
        instance_id: &str,
        test_case_id: &str,
        client_token: Option<&str>,
    ) -> Answer {
        let mut body = json!({});
        if let Some(token) = client_token {
            body["ClientToken"] = json!(token);
        }
        self.send_answer(
            "PUT",
            &format!("/test-cases/{instance_id}/{test_case_id}/start-execution"),
            Some(body),
        )
        .await
    }

    /// `GetCurrentMetricData` asking for a page of `max_results` results.
    async fn paged_current_metric_data(
        &self,
        instance_id: &str,
        queue_id: &str,
        max_results: i32,
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!("/metrics/current/{instance_id}"),
            Some(json!({
                "Filters": { "Queues": [queue_id] },
                "CurrentMetrics": [{ "Name": "AGENTS_ONLINE", "Unit": "COUNT" }],
                "MaxResults": max_results,
            })),
        )
        .await
    }

    /// `GetMetricData` asking for a page of `max_results` results.
    async fn paged_metric_data(&self, instance_id: &str, max_results: i32) -> Answer {
        self.send_answer(
            "POST",
            &format!("/metrics/historical/{instance_id}"),
            Some(json!({
                "StartTime": 1_700_000_000,
                "EndTime": 1_700_003_600,
                "Filters": { "Queues": [ABSENT_ID] },
                "HistoricalMetrics": [{
                    "Name": "CONTACTS_HANDLED",
                    "Statistic": "SUM",
                    "Unit": "COUNT",
                }],
                "MaxResults": max_results,
            })),
        )
        .await
    }
}

/// RULE: a real-time report asked for in more orders than its own member admits is refused 400
/// under that endpoint's modelled parameter error, with the validation envelope in the member the
/// model declares that error's text under — naming the member path, the modelled maximum, and the
/// criteria the request carried as the layer in front of the endpoint prints them.
///
/// The rows span the number of entries the list carried (at the bound, one past it and far past
/// it), which members each entry set, and an instance this account holds beside one it does not.
#[tokio::test]
async fn an_order_past_its_bound_quotes_the_criteria_under_the_modelled_member() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("sort-bound")).await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;
    let rule = format!(
        "Member must have length less than or equal to {CURRENT_METRIC_SORT_CRITERIA_MAXIMUM}"
    );

    // (case, the instance addressed, the criteria the request carried)
    type Row = (&'static str, String, Vec<(Option<&'static str>, Option<&'static str>)>);
    let rows: Vec<Row> = vec![
        (
            "two complete criteria",
            instance_id.clone(),
            vec![
                (Some("AGENTS_ONLINE"), Some("ASCENDING")),
                (Some("CONTACTS_IN_QUEUE"), Some("DESCENDING")),
            ],
        ),
        (
            "three complete criteria",
            instance_id.clone(),
            vec![
                (Some("CONTACTS_IN_QUEUE"), Some("DESCENDING")),
                (Some("AGENTS_AVAILABLE"), Some("ASCENDING")),
                (Some("OLDEST_CONTACT_AGE"), Some("DESCENDING")),
            ],
        ),
        (
            "two criteria, the second naming no order",
            instance_id.clone(),
            vec![
                (Some("AGENTS_ONLINE"), Some("DESCENDING")),
                (Some("CONTACTS_IN_QUEUE"), None),
            ],
        ),
        (
            "two criteria, the first naming no metric",
            instance_id.clone(),
            vec![(None, Some("ASCENDING")), (Some("AGENTS_ONLINE"), None)],
        ),
        (
            "two criteria of an instance this account does not hold",
            ABSENT_ID.to_string(),
            vec![
                (Some("AGENTS_ONLINE"), Some("ASCENDING")),
                (Some("CONTACTS_IN_QUEUE"), Some("DESCENDING")),
            ],
        ),
    ];

    for (case, instance, criteria) in rows {
        let sent: Vec<Value> = criteria
            .iter()
            .map(|(metric, order)| criterion(*metric, *order))
            .collect();
        let printed: Vec<String> = criteria
            .iter()
            .map(|(metric, order)| printed_criterion(*metric, *order))
            .collect();
        let expected = envelope(&[quoted_clause(
            SORT_CRITERIA_MEMBER_PATH,
            &format!("[{}]", printed.join(", ")),
            &rule,
        )]);
        let answer = connect
            .current_metric_data_ordered_by(&instance, &queue_id, Some(Value::Array(sent)))
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, INVALID_PARAMETER_SHAPE),
            "case {case:?}: expected HTTP 400 {INVALID_PARAMETER_SHAPE}, got {} {} {}",
            answer.status,
            answer.error_code,
            answer.body
        );
        let actual = modelled_message(&answer);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            answer.body.get("message").is_none(),
            "case {case:?}: the text travels under the modelled member alone, got {}",
            answer.body
        );
    }

    // A list too large to QUOTE keeps the clause and drops the value half, so what one request can
    // make this service render and answer is bounded by the tree's own ceiling rather than by the
    // number of entries the caller sent.
    let many: Vec<Value> = (0..600)
        .map(|_| criterion(Some("AGENTS_ONLINE"), Some("ASCENDING")))
        .collect();
    let answer = connect
        .current_metric_data_ordered_by(&instance_id, &queue_id, Some(Value::Array(many)))
        .await;
    let expected = envelope(&[clause(SORT_CRITERIA_MEMBER_PATH, &rule)]);
    let actual = modelled_message(&answer);
    assert_eq!(
        (answer.status, actual.as_str()),
        (400, expected.as_str()),
        "case a list past the quoting ceiling: expected {expected:?}, got {} {}",
        answer.status,
        answer.body
    );

    // A list the member DOES admit is no constraint refusal at all: the request reaches the
    // report, which is what an instance this account holds earns.
    for (case, criteria) in [
        ("no order at all", None),
        ("the empty list", Some(json!([]))),
        (
            "one criterion, at the bound",
            Some(json!([criterion(Some("AGENTS_ONLINE"), Some("ASCENDING"))])),
        ),
        (
            "one criterion naming no order",
            Some(json!([criterion(Some("CONTACTS_IN_QUEUE"), None)])),
        ),
    ] {
        let answer = connect
            .current_metric_data_ordered_by(&instance_id, &queue_id, criteria)
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: an order the member admits is reported, got {} {}",
            answer.status, answer.body
        );
    }
}

/// RULE (the same half, on the members the model itself rules out): dropping the bound the ORDER
/// member publishes from the request boundary does not drop the value sets its entries' own
/// members declare — a metric or an order outside them is still the body the gateway in front of
/// this endpoint could not read.
#[tokio::test]
async fn a_criterion_outside_the_modelled_sets_is_still_the_body_rejection() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("sort-sets")).await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;

    // (case, the criteria, the value the refusal must not reflect back)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a metric outside the set its member declares",
            json!([criterion(Some("NOT_A_METRIC"), Some("ASCENDING"))]),
            "NOT_A_METRIC",
        ),
        (
            "an order outside the set its member declares",
            json!([criterion(Some("AGENTS_ONLINE"), Some("SIDEWAYS"))]),
            "SIDEWAYS",
        ),
        (
            "a metric outside the set, in a list past the bound as well",
            json!([
                criterion(Some("AGENTS_ONLINE"), Some("ASCENDING")),
                criterion(Some("NOT_A_METRIC"), Some("ASCENDING")),
            ]),
            "NOT_A_METRIC",
        ),
    ];

    for (case, criteria, withheld) in rows {
        let answer = connect
            .current_metric_data_ordered_by(&instance_id, &queue_id, Some(criteria))
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, service_common::front_door::BAD_REQUEST_EXCEPTION),
            "case {case:?}: expected the gateway's body rejection, got {} {} {}",
            answer.status,
            answer.error_code,
            answer.body
        );
        let rendered = answer.body.to_string();
        assert!(
            !rendered.contains(withheld),
            "case {case:?}: the refusal reflects nothing the caller sent, got {rendered}"
        );
    }
}

/// RULE (the member the sentence travels in, over the whole plane): every constraint refusal of
/// the v1 metric endpoints carries its text under the member the model declares, whichever member
/// of the request was refused and whichever of the two endpoints answered.
#[tokio::test]
async fn every_metric_plane_constraint_refusal_states_the_modelled_member() {
    let connect = Connect::new();
    let over_long = "k".repeat(connect_state::INSTANCE_ID_MAX_LENGTH + 1);
    let one_queue = json!({ "Queues": [ABSENT_ID] });

    // (case, method, uri, body, what the envelope names)
    let rows: Vec<(&str, String, Value, [&str; 2])> = vec![
        (
            "a page size below the range's minimum, on the real-time endpoint",
            format!("/metrics/current/{ABSENT_ID}"),
            json!({
                "Filters": one_queue.clone(),
                "CurrentMetrics": [{ "Name": "AGENTS_ONLINE", "Unit": "COUNT" }],
                "MaxResults": 0,
            }),
            ["maxResults", "greater than or equal to 1"],
        ),
        (
            "a page size below the range's minimum, on the historical endpoint",
            format!("/metrics/historical/{ABSENT_ID}"),
            json!({
                "StartTime": 1_700_000_000,
                "EndTime": 1_700_003_600,
                "Filters": one_queue.clone(),
                "HistoricalMetrics": [{
                    "Name": "CONTACTS_HANDLED",
                    "Statistic": "SUM",
                    "Unit": "COUNT",
                }],
                "MaxResults": -9,
            }),
            ["maxResults", "greater than or equal to 1"],
        ),
        (
            "an instance label past its bound, on the real-time endpoint",
            format!("/metrics/current/{over_long}"),
            json!({
                "Filters": one_queue.clone(),
                "CurrentMetrics": [{ "Name": "AGENTS_ONLINE", "Unit": "COUNT" }],
            }),
            ["instanceId", "less than or equal to 100"],
        ),
        (
            "an instance label past its bound, on the historical endpoint",
            format!("/metrics/historical/{over_long}"),
            json!({
                "StartTime": 1_700_000_000,
                "EndTime": 1_700_003_600,
                "Filters": one_queue.clone(),
                "HistoricalMetrics": [{
                    "Name": "CONTACTS_HANDLED",
                    "Statistic": "SUM",
                    "Unit": "COUNT",
                }],
            }),
            ["instanceId", "less than or equal to 100"],
        ),
    ];

    for (case, uri, body, named) in rows {
        let answer = connect.send_answer("POST", &uri, Some(body)).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, INVALID_PARAMETER_SHAPE),
            "case {case:?}: expected HTTP 400 {INVALID_PARAMETER_SHAPE}, got {} {} {}",
            answer.status,
            answer.error_code,
            answer.body
        );
        let actual = modelled_message(&answer);
        for part in named {
            assert!(
                actual.contains(part),
                "case {case:?}: the envelope states {part:?} under the modelled member, got \
                 {actual:?} in {}",
                answer.body
            );
        }
        assert!(
            answer.body.get("message").is_none(),
            "case {case:?}: the text travels under the modelled member alone, got {}",
            answer.body
        );
    }
}

/// RULE: the page size a v1 metric report is cut at is held to its member's own modelled range
/// ahead of every lookup, and each END of that range is stated in the sentence this metric family
/// carries for it — the family's own published sentence past the ceiling, the validation envelope
/// below the floor — both under the endpoint's modelled parameter error.
///
/// The rows span both ends of the range and one and far past each, over both endpoints of the
/// family, against an instance this account does not hold (so the refusal is shown to precede the
/// lookup) and the accepted bounds against one it does.
#[tokio::test]
async fn the_metric_page_size_is_refused_in_the_sentence_each_end_carries() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("page-size")).await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;
    // Both ends are the member's own modelled `@range`
    // (`smithy_query(query="shape",shape="MaxResult100")` -> range min 1 max 100).
    let floor = connect_state::MAX_RESULT_100_MINIMUM;
    let ceiling = connect_state::MAX_RESULT_100_MAXIMUM;
    let above = format!("Requesting maxResults is breaching the upper limit: {ceiling}");
    let below = envelope(&[clause(
        "maxResults",
        &format!("Member must have value greater than or equal to {floor}"),
    )]);

    // (case, the page size asked for, the sentence it earns)
    let rows: Vec<(&str, i32, &str)> = vec![
        ("one past the ceiling", ceiling + 1, above.as_str()),
        ("far past the ceiling", ceiling * 9, above.as_str()),
        ("one below the floor", floor - 1, below.as_str()),
        ("far below the floor", -9, below.as_str()),
    ];

    for (case, requested, expected) in rows {
        for (endpoint, answer) in [
            (
                "the real-time endpoint",
                connect
                    .paged_current_metric_data(ABSENT_ID, &queue_id, requested)
                    .await,
            ),
            (
                "the historical endpoint",
                connect.paged_metric_data(ABSENT_ID, requested).await,
            ),
        ] {
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (400, INVALID_PARAMETER_SHAPE),
                "case {case:?} on {endpoint}: expected HTTP 400 {INVALID_PARAMETER_SHAPE} ahead of \
                 the lookup, got {} {} {}",
                answer.status,
                answer.error_code,
                answer.body
            );
            let actual = modelled_message(&answer);
            assert_eq!(
                actual, expected,
                "case {case:?} on {endpoint}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    // A page size the member admits is no refusal at all: the request reaches the report.
    for (case, requested) in [
        ("the floor", floor),
        ("a page size inside the range", 25),
        ("the ceiling", ceiling),
    ] {
        let answer = connect
            .paged_current_metric_data(&instance_id, &queue_id, requested)
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a page size the member admits is reported, got {} {}",
            answer.status, answer.body
        );
    }
}

/// RULE: the requirements the test-case plane applies to a START's members are stated ahead of
/// every lookup, so a request that is both malformed and names an instance this account does not
/// hold is refused 400 for its shape; every clause one request broke travels in ONE envelope; and
/// a request whose members the plane admits still reaches the lookup.
///
/// The rows span the member refused, the number of clauses one request earns, a token the plane
/// admits beside the one it does not, a request carrying no token at all, and an instance this
/// account holds beside one it does not.
#[tokio::test]
async fn the_applied_member_requirements_are_stated_before_the_lookup() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("token-first")).await;
    let token_length = clause(
        CLIENT_TOKEN_PARAMETER,
        &format!("Member must have length greater than or equal to {CLIENT_TOKEN_APPLIED_MIN_LENGTH}"),
    );
    let token_ceiling = clause(
        CLIENT_TOKEN_PARAMETER,
        &format!("Member must have length less than or equal to {CLIENT_TOKEN_APPLIED_MAX_LENGTH}"),
    );
    let token_pattern = clause(
        CLIENT_TOKEN_PARAMETER,
        &format!("Member must satisfy regular expression pattern: {CLIENT_TOKEN_APPLIED_PATTERN}"),
    );
    let id_bound = clause(
        TEST_CASE_ID_PARAMETER,
        &format!("Member must have length less than or equal to {TEST_CASE_ID_APPLIED_MAX_LENGTH}"),
    );
    let past_the_bound = "t".repeat(TEST_CASE_ID_APPLIED_MAX_LENGTH + 1);
    // One past the bound this plane applies to the token, and one past the WIDER maximum its
    // member publishes (`smithy_query(query="shape",shape="ClientToken")` -> length min 0 max 500),
    // which the applied bound stands in front of.
    let long_token = "c".repeat(CLIENT_TOKEN_APPLIED_MAX_LENGTH + 1);
    let longer_token = "c".repeat(501);

    // (case, the instance addressed, the test case addressed, the token, the clauses it earns)
    type Row = (&'static str, String, String, Option<String>, Vec<String>);
    let rows: Vec<Row> = vec![
        (
            "an empty token, of an instance this account does not hold",
            ABSENT_ID.to_string(),
            ABSENT_ID.to_string(),
            Some(String::new()),
            vec![token_length.clone(), token_pattern.clone()],
        ),
        (
            "an empty token, of an instance this account holds",
            instance_id.clone(),
            ABSENT_ID.to_string(),
            Some(String::new()),
            vec![token_length.clone(), token_pattern.clone()],
        ),
        (
            "no token at all, of an instance this account does not hold",
            ABSENT_ID.to_string(),
            ABSENT_ID.to_string(),
            None,
            vec![token_length.clone(), token_pattern.clone()],
        ),
        (
            "no token at all, of an instance this account holds",
            instance_id.clone(),
            ABSENT_ID.to_string(),
            None,
            vec![token_length.clone(), token_pattern.clone()],
        ),
        (
            "a token one past the bound this plane applies",
            ABSENT_ID.to_string(),
            ABSENT_ID.to_string(),
            Some(long_token.clone()),
            vec![token_ceiling.clone()],
        ),
        (
            "a token past the maximum its member publishes, of an instance held",
            instance_id.clone(),
            ABSENT_ID.to_string(),
            Some(longer_token.clone()),
            vec![token_ceiling.clone()],
        ),
        (
            "an empty token beside a test case past the applied bound",
            ABSENT_ID.to_string(),
            past_the_bound.clone(),
            Some(String::new()),
            vec![id_bound.clone(), token_length.clone(), token_pattern.clone()],
        ),
        (
            "a test case past the applied bound, with a token the plane admits",
            instance_id.clone(),
            past_the_bound.clone(),
            Some("idem-1".to_string()),
            vec![id_bound.clone()],
        ),
    ];

    for (case, instance, test_case, token, clauses) in rows {
        let expected = envelope(&clauses);
        let answer = connect
            .start_test_case_execution(&instance, &test_case, token.as_deref())
            .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code, VALIDATION_ERROR_TYPE,
            "case {case:?}: expected {VALIDATION_ERROR_TYPE:?}, got {:?} {}",
            answer.error_code, answer.body
        );
        let actual = sentence_of(&answer);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            !answer.body.to_string().contains("tttt") && !answer.body.to_string().contains("cccc"),
            "case {case:?}: no refusal quotes the value it refused, got {}",
            answer.body
        );
    }

    // A token the plane admits reaches the lookup: the answer is the not-found this plane states
    // for the resource it could not resolve.
    for (case, instance, token) in [
        ("a one-character token", ABSENT_ID, "a"),
        ("a token of only a space", ABSENT_ID, " "),
        (
            "a token of the form an SDK fills in",
            ABSENT_ID,
            "11111111-2222-3333-4444-555555555555",
        ),
        (
            "a token the plane admits, of an instance this account holds",
            instance_id.as_str(),
            "idem-2",
        ),
    ] {
        let answer = connect
            .start_test_case_execution(instance, ABSENT_ID, Some(token))
            .await;
        let actual = sentence_of(&answer);
        assert_eq!(
            (answer.status, actual.as_str()),
            (404, SPECIFIED_RESOURCE_NOT_FOUND_MESSAGE),
            "case {case:?}: expected the plane's not-found, got {} {}",
            answer.status,
            answer.body
        );
    }

    // The token AT each end of the bound this plane applies is one it admits, so neither end is
    // refused: the bound is one past, never at.
    for (case, token) in [
        ("a token at the applied minimum", "c".repeat(CLIENT_TOKEN_APPLIED_MIN_LENGTH)),
        ("a token at the applied maximum", "c".repeat(CLIENT_TOKEN_APPLIED_MAX_LENGTH)),
    ] {
        let answer = connect
            .start_test_case_execution(ABSENT_ID, ABSENT_ID, Some(&token))
            .await;
        assert_eq!(
            answer.status, 404,
            "case {case:?}: a token at the bound is admitted, got {} {}",
            answer.status, answer.body
        );
    }
}
