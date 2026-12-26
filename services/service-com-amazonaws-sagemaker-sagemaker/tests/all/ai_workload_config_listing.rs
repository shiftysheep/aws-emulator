// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker AI's `ListAIWorkloadConfigs`.
//!
//! Every case goes over the wire (`POST /` with
//! `X-Amz-Target: SageMaker.ListAIWorkloadConfigs`, `awsJson1_1`) through the same
//! `MultiServiceRouter` the production router uses, so what these tests exercise is what a
//! real SDK client gets. The harness is the shared one from
//! `inference_deployment_lifecycle`.
//!
//! The tests assert RULES over TABLES of inputs rather than one recorded call: every
//! documented `SortBy`/`SortOrder` pair and both documented defaults, the tie-break, the
//! name-substring filter, both inclusive sides of the creation-time window, the page sizes
//! from one entry to past the published `MaxResults` bound, the refusal of a `NextToken`
//! the listing cannot resolve, and the members each listed entry replays against
//! `DescribeAIWorkloadConfig`.
//!
//! The records are created through `CreateAIWorkloadConfig`, and the stored
//! `CreationTime` of each is then restamped to an instant this suite CHOSE (see
//! [`stamp_created`]), so the ordering and bound rows are decided by those instants rather
//! than by how fast the host ran the creates — no case waits for the clock.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::ops::types::{
    LIST_A_I_WORKLOAD_CONFIGS_SORT_BY_VALUES, SORT_ORDER_VALUES,
};
use service_com_amazonaws_sagemaker_sagemaker::state::{MAX_PAGE_SIZE, STALE_PAGE_TOKEN};
use service_com_amazonaws_sagemaker_sagemaker::ComAmazonawsSagemakerSagemakerState;

use crate::inference_deployment_lifecycle::{error_code, f64_field, message, str_field, Emulator};

/// The instant the seeded records' stamped timestamps are measured from: a fixed point, so
/// every expectation below is the same on every host and in every run. Whole seconds, which
/// the epoch-seconds `Timestamp` of the awsJson protocols carries without loss, so a bound
/// sent back as a stored instant compares equal to it.
const BASE_EPOCH_SECONDS: u64 = 1_767_225_600;

/// The seeded configurations: name and `CreationTime` offset in seconds from
/// [`BASE_EPOCH_SECONDS`].
///
/// The two orders the model's `ListAIWorkloadConfigsSortBy` names are deliberately
/// DIFFERENT here — the names are not in creation order — so a sort cannot pass by
/// accidentally agreeing with the other key.
const SEEDED: [(&str, u64); 5] = [
    ("mango", 0),
    ("apple", 60),
    ("cherry", 120),
    ("banana", 180),
    ("date-fruit", 240),
];

/// The service's own server-side page ceiling, read from the service rather than restated,
/// so changing it does not fail this test for an unrelated reason.
const PAGE_CEILING: usize = MAX_PAGE_SIZE as usize;

/// `BASE_EPOCH_SECONDS` plus `offset` seconds, as an instant.
fn at(offset: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(BASE_EPOCH_SECONDS + offset)
}

/// See [`at`]: the same instant as the epoch-seconds number the wire carries.
fn wire_instant(offset: u64) -> f64 {
    (BASE_EPOCH_SECONDS + offset) as f64
}

/// Restamp one stored configuration's `CreationTime` to the chosen instant.
///
/// The record itself is created through `CreateAIWorkloadConfig`; only the instant the
/// SERVICE assigns — the one part of a record no request can choose — is replaced, which is
/// what lets the ordering and bound rows below be exact instead of racing the clock.
fn stamp_created(emulator: &Emulator, name: &str, created: SystemTime) {
    let state = emulator
        .engine
        .state::<ComAmazonawsSagemakerSagemakerState>();
    let mut store = state.lock();
    let config = store
        .ai_workload_configs
        .get_mut(name)
        .unwrap_or_else(|| panic!("expected a stored AIWorkloadConfig named {name}"));
    config.creation_time = created;
}

/// One input data channel naming `channel` and `uri`.
fn channel(channel: &str, uri: &str) -> Value {
    json!({ "ChannelName": channel, "DataSource": { "S3DataSource": { "S3Uri": uri } } })
}

/// Create one configuration per [`SEEDED`] row and stamp its instant.
async fn seed(emulator: &Emulator) {
    for (index, (name, created)) in SEEDED.iter().enumerate() {
        emulator
            .ok(
                "CreateAIWorkloadConfig",
                &json!({
                    "AIWorkloadConfigName": name,
                    "DatasetConfig": {
                        "InputDataConfig": [channel(
                            &format!("channel{index}"),
                            &format!("s3://bucket/{name}/"),
                        )],
                    },
                    "Tags": [{ "Key": "fruit", "Value": name }],
                }),
            )
            .await;
        stamp_created(emulator, name, at(*created));
    }
}

/// The `AIWorkloadConfigName`s a response lists, in response order.
fn listed_names(body: &Value) -> Vec<String> {
    body.get("AIWorkloadConfigs")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an AIWorkloadConfigs list in {body}"))
        .iter()
        .map(|config| str_field(config, "AIWorkloadConfigName"))
        .collect()
}

/// The order [`SEEDED`] takes under `sort_by` ascending. No two records share a sort key,
/// so the descending order is this one reversed and the name tie-break never decides a row
/// here ([`ai_workload_config_listing_ties_are_broken_by_name_in_both_directions`] covers
/// the tie).
fn ascending_order(sort_by: &str) -> Vec<&'static str> {
    match sort_by {
        "Name" => vec!["apple", "banana", "cherry", "date-fruit", "mango"],
        // The remaining member is `CreationTime`, this listing's documented default.
        _ => vec!["mango", "apple", "cherry", "banana", "date-fruit"],
    }
}

/// See [`ascending_order`].
fn expected_order(sort_by: &str, sort_order: &str) -> Vec<String> {
    let mut order: Vec<String> = ascending_order(sort_by)
        .into_iter()
        .map(str::to_string)
        .collect();
    if sort_order == "Descending" {
        order.reverse();
    }
    order
}

/// RULE: `ListAIWorkloadConfigs` reports the stored configurations ordered by the requested
/// `SortBy` key in the requested `SortOrder`, defaulting to `CreationTime` / `Descending`
/// as both members' model docs state.
#[tokio::test]
async fn ai_workload_config_listing_honours_every_documented_sort_key_and_order() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // Rows: every pair of the two modelled enums
    // (`LIST_A_I_WORKLOAD_CONFIGS_SORT_BY_VALUES` x `SORT_ORDER_VALUES`, the generated
    // member lists), so no documented value is untested.
    for sort_by in LIST_A_I_WORKLOAD_CONFIGS_SORT_BY_VALUES {
        for sort_order in SORT_ORDER_VALUES {
            let case = format!("SortBy={sort_by} SortOrder={sort_order}");
            let listed = emulator
                .ok(
                    "ListAIWorkloadConfigs",
                    &json!({ "SortBy": sort_by, "SortOrder": sort_order }),
                )
                .await;
            assert_eq!(
                listed_names(&listed),
                expected_order(sort_by, sort_order),
                "case {case}: listed order, got {listed:?}"
            );
            assert!(
                listed.get("NextToken").is_none(),
                "case {case}: a complete page must carry no NextToken, got {listed:?}"
            );
        }
    }

    // Rows: each member sent alone, so each default is observed where the other is
    // explicit, and both absent.
    let defaults: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "both-absent",
            json!({}),
            expected_order("CreationTime", "Descending"),
        ),
        (
            "sort-by-absent",
            json!({ "SortOrder": "Ascending" }),
            expected_order("CreationTime", "Ascending"),
        ),
        (
            "sort-order-absent",
            json!({ "SortBy": "Name" }),
            expected_order("Name", "Descending"),
        ),
    ];
    for (case, body, expected) in defaults {
        let listed = emulator.ok("ListAIWorkloadConfigs", &body).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: the documented default must apply, got {listed:?}"
        );
    }
}

/// RULE: the sort key alone is reversed by `SortOrder`; configurations sharing a sort key
/// keep one order — their name ascending — whichever way the page is sorted.
#[tokio::test]
async fn ai_workload_config_listing_ties_are_broken_by_name_in_both_directions() {
    let emulator = Emulator::new();
    seed(&emulator).await;
    // Three records share one creation instant, the other two keep their own, so the tie is
    // decided inside a larger ordered result rather than on its own.
    for name in ["cherry", "mango", "banana"] {
        stamp_created(&emulator, name, at(120));
    }

    let cases: Vec<(&str, Vec<&str>)> = vec![
        // Ascending: the shared instant sits between `apple` (60) and `date-fruit` (240),
        // and inside it the three names run ascending.
        (
            "Ascending",
            vec!["apple", "banana", "cherry", "mango", "date-fruit"],
        ),
        // Descending: the groups reverse, the names inside the tie do NOT.
        (
            "Descending",
            vec!["date-fruit", "banana", "cherry", "mango", "apple"],
        ),
    ];
    for (sort_order, expected) in cases {
        let listed = emulator
            .ok(
                "ListAIWorkloadConfigs",
                &json!({ "SortBy": "CreationTime", "SortOrder": sort_order }),
            )
            .await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case SortOrder={sort_order}: the tie-break must stay the name ascending, \
             got {listed:?}"
        );
    }
}

/// RULE: `NameContains` selects the configurations whose name CONTAINS the value, matched
/// anywhere in the name and byte for byte.
#[tokio::test]
async fn ai_workload_config_listing_filters_on_a_name_substring() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // Rows differ along where the needle matches (whole name, prefix, infix, suffix), how
    // many it selects, its case, and whether it selects nothing at all. Every needle stays
    // inside the member's published pattern (`^[a-zA-Z0-9\-]+$`, from
    // smithy_query(query="operation",operation="ListAIWorkloadConfigs")).
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("an", vec!["mango", "banana"]),
        ("mango", vec!["mango"]),
        ("a", vec!["mango", "apple", "banana", "date-fruit"]),
        ("fruit", vec!["date-fruit"]),
        ("date-", vec!["date-fruit"]),
        ("e", vec!["apple", "cherry", "date-fruit"]),
        ("Mango", vec![]),
        ("nosuchthing", vec![]),
    ];
    for (needle, selected) in cases {
        let listed = emulator
            .ok(
                "ListAIWorkloadConfigs",
                &json!({
                    "NameContains": needle,
                    "SortBy": "CreationTime",
                    "SortOrder": "Ascending",
                }),
            )
            .await;
        let expected: Vec<String> = ascending_order("CreationTime")
            .into_iter()
            .filter(|name| selected.contains(name))
            .map(str::to_string)
            .collect();
        assert_eq!(
            listed_names(&listed),
            expected,
            "case NameContains={needle}: selection, got {listed:?}"
        );
    }
}

/// RULE: each creation-time bound selects the configurations on its side of the instant,
/// every bound INCLUSIVE of a configuration carrying exactly that instant, and the bounds
/// compose with each other and with the name filter.
#[tokio::test]
async fn ai_workload_config_listing_filters_on_the_creation_time_window() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // Rows differ along which bound is used, which side it selects, whether it sits exactly
    // on a stored instant (inclusive) or between two, how many bounds compose, and whether
    // the selection is everything or nothing.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "after-on-a-stored-instant-is-inclusive",
            json!({ "CreationTimeAfter": wire_instant(120) }),
            vec!["cherry", "banana", "date-fruit"],
        ),
        (
            "before-on-a-stored-instant-is-inclusive",
            json!({ "CreationTimeBefore": wire_instant(120) }),
            vec!["mango", "apple", "cherry"],
        ),
        (
            "after-between-two-instants",
            json!({ "CreationTimeAfter": wire_instant(90) }),
            vec!["cherry", "banana", "date-fruit"],
        ),
        (
            "bounds-around-one-configuration",
            json!({
                "CreationTimeAfter": wire_instant(90),
                "CreationTimeBefore": wire_instant(150),
            }),
            vec!["cherry"],
        ),
        (
            "before-the-first-instant-selects-nothing",
            json!({ "CreationTimeBefore": wire_instant(0) - 1.0 }),
            vec![],
        ),
        (
            "after-past-the-last-instant-selects-nothing",
            json!({ "CreationTimeAfter": wire_instant(240) + 1.0 }),
            vec![],
        ),
        (
            "bounds-spanning-every-instant",
            json!({
                "CreationTimeAfter": wire_instant(0),
                "CreationTimeBefore": wire_instant(240),
            }),
            vec!["mango", "apple", "cherry", "banana", "date-fruit"],
        ),
        (
            "a-bound-and-the-name-filter-compose",
            json!({
                "CreationTimeAfter": wire_instant(60),
                "NameContains": "an",
            }),
            vec!["banana"],
        ),
        (
            "bounds-that-cross-select-nothing",
            json!({
                "CreationTimeAfter": wire_instant(240),
                "CreationTimeBefore": wire_instant(0),
            }),
            vec![],
        ),
    ];
    for (case, filters, selected) in cases {
        let mut body = json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" });
        for (member, value) in filters.as_object().expect("the filters are an object") {
            body[member] = value.clone();
        }
        let listed = emulator.ok("ListAIWorkloadConfigs", &body).await;
        let expected: Vec<String> = ascending_order("CreationTime")
            .into_iter()
            .filter(|name| selected.contains(name))
            .map(str::to_string)
            .collect();
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: selection, got {listed:?}"
        );
    }
}

/// RULE: paging walks the whole ordered result exactly once — each page holds at most the
/// effective page size, a `NextToken` is present only while more remain, and feeding it back
/// resumes immediately after the previous page. The effective size is `MaxResults` where the
/// caller sends one (capped by the service's own ceiling) and, this operation documenting no
/// default, that ceiling where it does not.
#[tokio::test]
async fn ai_workload_config_listing_paging_walks_the_whole_result_exactly_once() {
    let emulator = Emulator::new();
    // More configurations than the smallest page sizes below, so a page boundary really
    // falls inside the result set.
    let names: Vec<String> = (0..12).map(|index| format!("cfg-{index:02}")).collect();
    for name in &names {
        emulator
            .ok(
                "CreateAIWorkloadConfig",
                &json!({ "AIWorkloadConfigName": name }),
            )
            .await;
    }

    // Rows: every page size from one entry up to past the end of the result set, plus the
    // published upper bound of `MaxResults` (`range 1..100`, from
    // smithy_query(query="operation",operation="ListAIWorkloadConfigs")).
    for page_size in [1_usize, 2, 5, 11, 12, 13, 100] {
        let case = format!("MaxResults={page_size}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut body = json!({
                "MaxResults": page_size,
                "SortBy": "Name",
                "SortOrder": "Ascending",
            });
            if let Some(ref value) = token {
                body["NextToken"] = Value::String(value.clone());
            }
            let listed = emulator.ok("ListAIWorkloadConfigs", &body).await;
            let page = listed_names(&listed);
            let cap = page_size.min(PAGE_CEILING);
            assert!(
                page.len() <= cap,
                "case {case}: a page must hold at most {cap} entries, got {page:?}"
            );
            seen.extend(page);
            token = listed
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            pages += 1;
            assert!(
                pages <= names.len() + 1,
                "case {case}: paging must terminate, got {seen:?}"
            );
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen, names,
            "case {case}: paging must walk the whole ordered result exactly once"
        );
    }

    // No `MaxResults`: this operation documents no default, so the page is the service's own
    // ceiling, which holds the whole result set here and therefore carries no token.
    let whole = emulator
        .ok(
            "ListAIWorkloadConfigs",
            &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_names(&whole),
        names,
        "case no-MaxResults: the page must hold the whole result set, got {whole:?}"
    );
    assert!(
        whole.get("NextToken").is_none(),
        "case no-MaxResults: a complete page must carry no NextToken, got {whole:?}"
    );
}

/// RULE: a `NextToken` this listing cannot resolve against the current result set — one it
/// never issued, and one whose boundary the set no longer holds — is refused with HTTP 400
/// `ValidationException` rather than silently restarting the walk.
#[tokio::test]
async fn ai_workload_config_listing_refuses_a_page_token_it_cannot_resolve() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    let first = emulator
        .ok(
            "ListAIWorkloadConfigs",
            &json!({ "MaxResults": 2, "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    let token = str_field(&first, "NextToken");
    // The boundary the token names is removed, so the token no longer resolves.
    emulator
        .ok(
            "DeleteAIWorkloadConfig",
            &json!({ "AIWorkloadConfigName": "banana" }),
        )
        .await;

    // Rows: a token this service never minted, a hex token naming no stored record, and a
    // token it DID mint whose boundary has since been deleted.
    for (case, value) in [
        ("never-minted", "not-a-token".to_string()),
        ("names-no-record", hex::encode("absent")),
        ("boundary-deleted", token),
    ] {
        let (status, refusal) = emulator
            .call(
                "ListAIWorkloadConfigs",
                &json!({ "NextToken": value, "SortBy": "Name", "SortOrder": "Ascending" }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400 for an unusable NextToken, got {status} \
             with {refusal}"
        );
        assert_eq!(
            error_code(&refusal),
            "ValidationException",
            "case {case}: expected a ValidationException, got {refusal:?}"
        );
        assert_eq!(
            message(&refusal),
            STALE_PAGE_TOKEN,
            "case {case}: refusal message, got {refusal:?}"
        );
    }
}

/// RULE: a listed entry replays the configuration the store holds — the same name, ARN and
/// creation instant `DescribeAIWorkloadConfig` reports — and listing is a report, so it
/// leaves the store exactly as it found it.
#[tokio::test]
async fn each_listed_ai_workload_config_replays_what_the_store_holds() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    let listed = emulator
        .ok(
            "ListAIWorkloadConfigs",
            &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    let entries = listed
        .get("AIWorkloadConfigs")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an AIWorkloadConfigs list in {listed}"))
        .clone();
    assert_eq!(
        entries.len(),
        SEEDED.len(),
        "case every-record: the listing must report every stored configuration, \
         got {listed:?}"
    );

    for entry in &entries {
        let name = str_field(entry, "AIWorkloadConfigName");
        let described = emulator
            .ok(
                "DescribeAIWorkloadConfig",
                &json!({ "AIWorkloadConfigName": name }),
            )
            .await;
        for member in ["AIWorkloadConfigName", "AIWorkloadConfigArn"] {
            assert_eq!(
                entry.get(member),
                described.get(member),
                "case {name}: listed {member} must be what the read reports, got {entry:?}"
            );
        }
        assert_eq!(
            f64_field(entry, "CreationTime"),
            f64_field(&described, "CreationTime"),
            "case {name}: listed CreationTime must be what the read reports, got {entry:?}"
        );
    }

    // Reading again — and reading a filtered, paged slice in between — reports the same
    // records, so no listing consumed or moved anything a later caller sees.
    emulator
        .ok(
            "ListAIWorkloadConfigs",
            &json!({ "MaxResults": 1, "NameContains": "an" }),
        )
        .await;
    let again = emulator
        .ok(
            "ListAIWorkloadConfigs",
            &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        again.get("AIWorkloadConfigs"),
        listed.get("AIWorkloadConfigs"),
        "case repeated-read: a listing must leave the store as it found it, got {again:?}"
    );
}
