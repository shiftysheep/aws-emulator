// SPDX-License-Identifier: CC0-1.0

//! WHICH layer judges how many resources a v1 metric filter names, and in whose words — driven
//! over HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test: how many resources of one kind a `Filters` structure may name, and that it
//! has to name one at all, are limits the v1 metric endpoints state in their OWN sentences, so
//! those two members' modelled `@length` is kept off the request-boundary constraint walk and the
//! HANDLER judges them: a list one past the maximum is refused 400 `InvalidParameterException`
//! naming the KIND of resource over the limit and the limit itself, a list that arrived empty is
//! refused in the sentence that endpoint publishes for the resources it narrows by, a list at the
//! maximum is served — and none of those answers is the member-path envelope the boundary walk
//! states for a bound it applies itself. The limit the sentence spells is the bound the snapshot
//! declares for that list, so the answer at the bound moves with the model rather than with a
//! number kept beside it.
//!
//! Why this is a suite of its own. The arrangement that makes the rule hold sits on a GENERATED
//! type (`Filters` in `src/ops/types/shared_types.rs`), which a model refresh rewrites: a refresh
//! that drops it leaves both bounds judged at the boundary, which answers a request Connect
//! answers in its own words with a different sentence under a different error shape — passing
//! every compile and changing what the emulator answers. The rows below fail there instead.
//!
//! The rows span what the rule generalises over: both resource lists a filter names resources in,
//! both ends of each list's modelled bound (a list that arrived empty, one at the maximum and one
//! past it), both v1 metric endpoints, and what else the filter carries beside the list.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::{
    constraint_violation, length_at_least_rule, length_at_most_rule, resource_over_maximum,
    FILTER_RESOURCE_MAXIMUM, INVALID_REQUEST_BODY_MESSAGE,
    QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE, QUEUE_REQUIRED_MESSAGE, QUEUE_RESOURCE_KIND,
    ROUTING_PROFILE_RESOURCE_KIND,
};

use super::harness::{connect_managed, Answer, Connect};

/// The modelled 400 both v1 endpoints answer a filter they cannot act on with.
const INVALID_PARAMETER_SHAPE: &str = "InvalidParameterException";

/// How many resources of one kind the endpoints' own sentences ask a filter to name at least —
/// one ("You must include at least one QueueId when you include a Filter in your request.") — so
/// the minimum the snapshot declares for those lists is the minimum the handler judges them by.
const RESOURCES_THE_RULE_ASKS_FOR: i64 = 1;

/// Which of the two v1 metric endpoints a row is driven against.
#[derive(Debug, Clone, Copy)]
enum Endpoint {
    /// `GetCurrentMetricData`: `POST /metrics/current/{InstanceId}`.
    RealTime,
    /// `GetMetricData`: `POST /metrics/historical/{InstanceId}`.
    Historical,
}

/// The instant a historical window is anchored to: the newest five-minute boundary that is not in
/// the future, the interval that endpoint's own window members publish — so no row depends on
/// when it runs.
fn anchor() -> u64 {
    let interval = 5 * 60;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs();
    now / interval * interval
}

/// The body each endpoint takes around `filters`, with metrics of the model's own vocabulary
/// (`smithy_query(query="shape",shape="CurrentMetricName,HistoricalMetricName,Statistic,Unit")`).
fn body(endpoint: Endpoint, filters: Value) -> Value {
    match endpoint {
        Endpoint::RealTime => json!({
            "Filters": filters,
            "CurrentMetrics": [{ "Name": "CONTACTS_IN_QUEUE", "Unit": "COUNT" }],
        }),
        Endpoint::Historical => {
            let anchor = anchor();
            json!({
                "StartTime": anchor - 5 * 60,
                "EndTime": anchor,
                "Filters": filters,
                "HistoricalMetrics": [
                    { "Name": "CONTACTS_QUEUED", "Unit": "COUNT", "Statistic": "SUM" },
                ],
            })
        }
    }
}

/// The path the endpoint serves a report of `instance_id` on.
fn path(endpoint: Endpoint, instance_id: &str) -> String {
    match endpoint {
        Endpoint::RealTime => format!("/metrics/current/{instance_id}"),
        Endpoint::Historical => format!("/metrics/historical/{instance_id}"),
    }
}

/// One report, asked of `endpoint` with `filters`.
async fn report(
    connect: &Connect,
    endpoint: Endpoint,
    instance_id: &str,
    filters: Value,
) -> Answer {
    connect
        .send_answer("POST", &path(endpoint, instance_id), Some(body(endpoint, filters)))
        .await
}

/// The `Message` member this model declares the text of these operations' refusals under.
fn message(answer: &Answer) -> String {
    answer.body["Message"].as_str().unwrap_or_default().to_string()
}

/// `count` resource identifiers of the form this service mints, none of them naming anything —
/// so a row's only departure from a request every rule admits is the LENGTH of the list.
fn fillers(count: usize) -> Vec<String> {
    (0..count)
        .map(|slot| format!("11111111-2222-3333-4444-{slot:012}"))
        .collect()
}

/// A queue list of exactly `count` entries whose FIRST entry is the queue the instance holds, so
/// a list at a bound still names a queue the report can be narrowed by.
fn queues(queue_id: &str, count: usize) -> Value {
    let mut list = vec![queue_id.to_string()];
    list.extend(fillers(count.saturating_sub(1)));
    json!(list)
}

/// The envelopes the request-boundary walk WOULD state for these two members, had their bounds
/// been left to it: the member path and the rule, in the layer's own words. No answer below may
/// be one of them — that is what "the handler judges this bound" means on the wire.
fn boundary_envelopes() -> Vec<String> {
    let minimum = usize::try_from(RESOURCES_THE_RULE_ASKS_FOR).expect("a minimum is a count");
    let mut envelopes = Vec::new();
    for member in ["filters.queues", "filters.routingProfiles"] {
        envelopes.push(constraint_violation(
            member,
            &length_at_most_rule(FILTER_RESOURCE_MAXIMUM),
        ));
        envelopes.push(constraint_violation(member, &length_at_least_rule(minimum)));
    }
    envelopes
}

/// RULE: each v1 metric endpoint judges its filter's resource lists ITSELF, answering the
/// sentence it publishes for the limit broken rather than the envelope the boundary walk states
/// or the fixed sentence the gateway in front of it answers an unreadable body with.
#[tokio::test]
async fn each_v1_endpoint_judges_its_filters_resource_lists_itself() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("filter-resource-bounds"))
        .await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;

    let over_queues = resource_over_maximum(QUEUE_RESOURCE_KIND, FILTER_RESOURCE_MAXIMUM)
        .message
        .expect("the refusal states its sentence");
    let over_profiles =
        resource_over_maximum(ROUTING_PROFILE_RESOURCE_KIND, FILTER_RESOURCE_MAXIMUM)
            .message
            .expect("the refusal states its sentence");

    // (case, endpoint, the filter, the sentence that endpoint states, or `None` when it serves
    // the report). The real-time endpoint narrows by a queue OR a routing profile and refuses a
    // filter naming both, so its rows name one list at a time; the historical endpoint requires
    // the queue, so its routing-profile rows name the queue they narrow within.
    let rows: Vec<(&str, Endpoint, Value, Option<&str>)> = vec![
        (
            "a queue list at the maximum, in real time",
            Endpoint::RealTime,
            json!({ "Queues": queues(&queue_id, FILTER_RESOURCE_MAXIMUM) }),
            None,
        ),
        (
            "a queue list one past the maximum, in real time",
            Endpoint::RealTime,
            json!({ "Queues": queues(&queue_id, FILTER_RESOURCE_MAXIMUM + 1) }),
            Some(over_queues.as_str()),
        ),
        (
            "a queue list that arrived empty, in real time",
            Endpoint::RealTime,
            json!({ "Queues": [] }),
            Some(QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE),
        ),
        (
            "a routing-profile list at the maximum, in real time",
            Endpoint::RealTime,
            json!({ "RoutingProfiles": fillers(FILTER_RESOURCE_MAXIMUM) }),
            None,
        ),
        (
            "a routing-profile list one past the maximum, in real time",
            Endpoint::RealTime,
            json!({ "RoutingProfiles": fillers(FILTER_RESOURCE_MAXIMUM + 1) }),
            Some(over_profiles.as_str()),
        ),
        (
            "a routing-profile list that arrived empty beside a channel, in real time",
            Endpoint::RealTime,
            json!({ "RoutingProfiles": [], "Channels": ["CHAT"] }),
            Some(QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE),
        ),
        (
            "a queue list at the maximum, historically",
            Endpoint::Historical,
            json!({ "Queues": queues(&queue_id, FILTER_RESOURCE_MAXIMUM) }),
            None,
        ),
        (
            "a queue list one past the maximum, historically",
            Endpoint::Historical,
            json!({ "Queues": queues(&queue_id, FILTER_RESOURCE_MAXIMUM + 1) }),
            Some(over_queues.as_str()),
        ),
        (
            "a queue list that arrived empty, historically",
            Endpoint::Historical,
            json!({ "Queues": [] }),
            Some(QUEUE_REQUIRED_MESSAGE),
        ),
        (
            "a routing-profile list at the maximum beside its queue, historically",
            Endpoint::Historical,
            json!({
                "Queues": [queue_id.clone()],
                "RoutingProfiles": fillers(FILTER_RESOURCE_MAXIMUM),
            }),
            None,
        ),
        (
            "a routing-profile list one past the maximum beside its queue, historically",
            Endpoint::Historical,
            json!({
                "Queues": [queue_id.clone()],
                "RoutingProfiles": fillers(FILTER_RESOURCE_MAXIMUM + 1),
            }),
            Some(over_profiles.as_str()),
        ),
        (
            "a routing-profile list that arrived empty beside its queue, historically",
            Endpoint::Historical,
            json!({ "Queues": [queue_id.clone()], "RoutingProfiles": [] }),
            None,
        ),
    ];

    let envelopes = boundary_envelopes();

    for (case, endpoint, filters, sentence) in rows {
        let answer = report(&connect, endpoint, &instance_id, filters).await;
        let actual = message(&answer);
        match sentence {
            Some(expected) => {
                assert_eq!(
                    (answer.status, answer.error_code.as_str()),
                    (400, INVALID_PARAMETER_SHAPE),
                    "case {case:?}: expected HTTP 400 {INVALID_PARAMETER_SHAPE}, got {} {}",
                    answer.status,
                    answer.body
                );
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected {expected:?}, got {actual:?}"
                );
                assert_ne!(
                    actual, INVALID_REQUEST_BODY_MESSAGE,
                    "case {case:?}: a body this endpoint READ is not refused as unreadable, got \
                     {actual:?}"
                );
                for envelope in &envelopes {
                    assert_ne!(
                        &actual, envelope,
                        "case {case:?}: this bound is the endpoint's own sentence, not the \
                         boundary walk's envelope, got {actual:?}"
                    );
                }
                // The sentence states the kind of resource and the limit, never the request's
                // own values or how many of them it carried.
                let rendered = answer.body.to_string();
                for needle in [
                    queue_id.as_str(),
                    &(FILTER_RESOURCE_MAXIMUM + 1).to_string(),
                ] {
                    assert!(
                        !rendered.contains(needle),
                        "case {case:?}: the sentence quotes nothing the request carried, got \
                         {rendered}"
                    );
                }
            }
            None => assert_eq!(
                answer.status, 200,
                "case {case:?}: a filter inside every bound is served, got {} {}",
                answer.status, answer.body
            ),
        }
    }
}

/// RULE: the limit those sentences spell is the bound the snapshot declares for that list, at
/// both of its ends — so a refreshed snapshot that moves either end moves what the endpoints
/// answer with it.
#[test]
fn the_filters_resource_limits_are_the_snapshots_own_bounds() {
    let shapes = snapshot();
    let published =
        i64::try_from(FILTER_RESOURCE_MAXIMUM).expect("the published maximum is an integer");

    // Both lists a v1 filter names resources in, each read out of the snapshot at run time.
    for shape in ["Queues", "RoutingProfiles"] {
        assert_eq!(
            length_bound(&shapes, shape, "max"),
            published,
            "case {shape:?}: this service publishes {published} as the maximum, while the \
             snapshot declares {}",
            length_bound(&shapes, shape, "max")
        );
        assert_eq!(
            length_bound(&shapes, shape, "min"),
            RESOURCES_THE_RULE_ASKS_FOR,
            "case {shape:?}: the endpoints ask for {RESOURCES_THE_RULE_ASKS_FOR} resource at \
             least, while the snapshot declares a minimum of {}",
            length_bound(&shapes, shape, "min")
        );
    }
}

/// The published snapshot this crate's wire shapes are generated from, read at run time so no
/// bound above is taken from a copy of it.
fn snapshot() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-connect-amazonconnectservice.json"
    );
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("the model snapshot reads back: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("the model snapshot parses: {error}"))
}

/// One end of `shape`'s own `@length`. The constraint traits of this model sit on the SHAPE a
/// member targets rather than on the member, so one lookup serves every member that targets it.
fn length_bound(model: &Value, shape: &str, end: &str) -> i64 {
    let shape_id = format!("com.amazonaws.connect#{shape}");
    model["shapes"][shape_id.as_str()]["traits"]["smithy.api#length"][end]
        .as_i64()
        .unwrap_or_else(|| panic!("{shape} declares a @length {end} in the snapshot"))
}
