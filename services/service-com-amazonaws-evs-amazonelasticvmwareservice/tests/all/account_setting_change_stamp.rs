// SPDX-License-Identifier: CC0-1.0

//! When a `PutAccountSettings` call re-dates the setting it names, end to end over
//! awsJson1_0.
//!
//! THE RULE under test: a put is ONE overwrite per setting NAME — "EVS settings included
//! in the request are created or overwritten" (`smithy_query(query="operation",
//! operation="PutAccountSettings")`) — so what the call does to a setting is what the
//! REQUEST AS A WHOLE leaves behind: the stored value becomes the last value the request
//! gives that name, and the instant the setting was last given its value only moves when
//! that net value differs from the value the Region held before the call. The values a
//! name carried twice passes through on the way are observed by nobody, so they date
//! nothing.
//!
//! That instant is not inert: it is the instant the account stated "The total number of
//! VCF license cores ported to Amazon EVS for the account in that Region"
//! (`AccountSetting$name` doc), which is an input of the `KEY_COVERAGE` check —
//! "Verifies that the VCF license key allocates sufficient vCPU cores for all deployed
//! hosts" (`CheckType` doc) — and so dates `Check$impairedSince`, "the time when
//! environment health began to be impaired" (`Check` doc). A call that leaves the stored
//! value as it found it must therefore leave an impairment dated from the put that really
//! stated the count.
//!
//! The rows differ along what the rule generalises over: how many times one name is
//! carried in the request, whether the request's last value for it is the value the Region
//! already held, whether an intermediate value differs from both, and how the last value
//! is spelled (a numeric string with leading zeros is another value, since a setting is
//! reported exactly as it was written).
//!
//! The neighbouring rules and their owners: `tests/all/account_settings.rs` owns which
//! settings a put writes and reports, and `tests/all/check_impairment_onset.rs` owns which
//! fact an impairment is dated from.
//!
//! The harness (`emulator`, `call`, `settle`) is the one `environment_lifecycle` owns, so
//! every test drives the service the way a client does.

use serde_json::{json, Value};

use service_com_amazonaws_evs_amazonelasticvmwareservice::state as evs;

use crate::check_impairment_onset::epoch_ms;
use crate::environment_check_input_recompute::{cores, get_environment, license_info, INSTANCE_TYPE};
use crate::environment_health_checks::check_of;
use crate::environment_lifecycle::{call, emulator, error_type, settle, Emulator, REGION};

/// How far into the past a test plants a stored instant, so an instant a call KEPT is
/// told apart from one it wrote: far longer than any call of this suite takes, and no
/// wall clock is waited on to reach it.
const LONG_AGO_MS: i64 = 60_000;

/// The name of the one setting the model documents, from the service's own catalog of
/// the documented settings.
fn setting_name() -> &'static str {
    evs::VCF_PORTED_CORE_COUNT
}

/// A `PutAccountSettings` body that gives `name` each of `values`, in that order — so a
/// row carrying one name twice is one request with two entries.
fn put_body(name: &str, values: &[String]) -> Value {
    json!({
        "settings": values
            .iter()
            .map(|value| json!({ "name": name, "value": value }))
            .collect::<Vec<Value>>(),
    })
}

/// Call `PutAccountSettings` with `body` and report the (name, value) pairs it answered
/// with, failing the test if it is refused.
async fn put(router: &Emulator, case: &str, body: &Value) -> Vec<(String, String)> {
    let (status, answer) = call(router, "PutAccountSettings", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutAccountSettings {body} expected HTTP 200, got {status} ({}) {answer}",
        error_type(&answer)
    );
    answer["settings"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no settings list in {answer}"))
        .iter()
        .map(|entry| {
            (
                entry["name"].as_str().unwrap_or_default().to_string(),
                entry["value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// What `GetAccountSettings` reports for the Region the tests address.
async fn held(router: &Emulator, case: &str) -> Vec<(String, String)> {
    let (status, answer) = call(router, "GetAccountSettings", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetAccountSettings expected HTTP 200, got {status} ({}) {answer}",
        error_type(&answer)
    );
    answer["settings"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no settings list in {answer}"))
        .iter()
        .map(|entry| {
            (
                entry["name"].as_str().unwrap_or_default().to_string(),
                entry["value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The instant the Region's setting `name` was last given its value, read straight out of
/// the store — the fact the rule is about, and the one `KEY_COVERAGE` reads.
fn stated_at_ms(router: &Emulator, case: &str, name: &str) -> i64 {
    let store = evs::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let store = store.lock();
    store
        .account_settings
        .get(REGION)
        .and_then(|held| held.get(name))
        .unwrap_or_else(|| panic!("case {case:?}: the Region holds the setting {name}"))
        .changed_at_ms
}

/// Plant the instant the Region's setting `name` was last given its value, so a row can
/// tell an instant the call under test KEPT from one it wrote.
fn plant_stated_at_ms(router: &Emulator, case: &str, name: &str, at_ms: i64) {
    let store = evs::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let mut store = store.lock();
    let setting = store
        .account_settings
        .get_mut(REGION)
        .and_then(|held| held.get_mut(name))
        .unwrap_or_else(|| panic!("case {case:?}: the Region holds the setting {name}"));
    setting.changed_at_ms = at_ms;
}

/// One row of the stamp table: the values one request gives the one setting name, the
/// value the Region holds afterwards, and whether the call re-dated the setting.
struct Row {
    case: &'static str,
    /// The values the row's request gives the name, in request order.
    put: Vec<&'static str>,
    /// The value `GetAccountSettings` reports afterwards.
    held: &'static str,
    /// Whether the setting was last GIVEN its value by this call.
    re_dated: bool,
}

/// The value every row's Region holds before the row's own request.
const HELD_FIRST: &str = "100";

#[tokio::test]
async fn a_put_re_dates_a_setting_only_when_the_request_changes_the_value_the_region_holds() {
    let name = setting_name();
    let rows = vec![
        Row {
            case: "the same name twice, ending at the value the Region already holds",
            put: vec!["200", HELD_FIRST],
            held: HELD_FIRST,
            re_dated: false,
        },
        Row {
            case: "the same name three times, ending at the value the Region already holds",
            put: vec!["200", "300", HELD_FIRST],
            held: HELD_FIRST,
            re_dated: false,
        },
        Row {
            case: "the name once, with the value the Region already holds",
            put: vec![HELD_FIRST],
            held: HELD_FIRST,
            re_dated: false,
        },
        Row {
            case: "the same name twice, ending at a value the Region does not hold",
            put: vec!["200", "300"],
            held: "300",
            re_dated: true,
        },
        Row {
            case: "the same name twice, both entries giving the same new value",
            put: vec!["200", "200"],
            held: "200",
            re_dated: true,
        },
        Row {
            case: "the name once, with a value the Region does not hold",
            put: vec!["300"],
            held: "300",
            re_dated: true,
        },
        Row {
            case: "the same name twice, ending at the held value spelled with leading zeros",
            put: vec!["200", "0000100"],
            held: "0000100",
            re_dated: true,
        },
    ];

    for row in rows {
        let Row {
            case,
            put: values,
            held: expected_held,
            re_dated,
        } = row;
        // One emulator per row: a setting is account-wide for the Region, so a row must
        // not read what another row wrote.
        let router = emulator();

        // The value every row starts from, and an instant far enough in the past that an
        // instant this call's successor wrote cannot be mistaken for it.
        let first = vec![HELD_FIRST.to_string()];
        put(&router, case, &put_body(name, &first)).await;
        let planted_ms = evs::now_ms() - LONG_AGO_MS;
        plant_stated_at_ms(&router, case, name, planted_ms);

        let values: Vec<String> = values.iter().map(|value| value.to_string()).collect();
        let answered = put(&router, case, &put_body(name, &values)).await;
        // One entry per name, carrying the last value the request gave it.
        let expected_answer = vec![(name.to_string(), expected_held.to_string())];
        assert_eq!(
            answered, expected_answer,
            "case {case:?}: expected the modified settings {expected_answer:?}, got {answered:?}"
        );
        let actual_held = held(&router, case).await;
        let expected = vec![(name.to_string(), expected_held.to_string())];
        assert_eq!(
            actual_held, expected,
            "case {case:?}: expected the Region to hold {expected:?}, got {actual_held:?}"
        );

        let stamp_ms = stated_at_ms(&router, case, name);
        if re_dated {
            assert!(
                stamp_ms > planted_ms,
                "case {case:?}: the request changed the value the Region holds, so the \
                 setting was last given its value by this call, after {planted_ms}, got \
                 {stamp_ms:?}"
            );
        } else {
            assert_eq!(
                stamp_ms, planted_ms,
                "case {case:?}: the request left the Region holding the value it found, so \
                 the setting keeps the instant {planted_ms} it was last given that value, \
                 got {stamp_ms:?}"
            );
        }
    }
}

/// One row of the impairment table: the values one request gives the ported core count,
/// as deltas from the cores the deployed hosts need, and whether the call re-dated the
/// count.
struct OnsetRow {
    case: &'static str,
    /// Each value the row's request gives the setting, as a delta from the cores the
    /// hosts need: a negative delta is a count that does not cover them.
    put: Vec<i64>,
    re_dated: bool,
}

/// An environment deployed with the minimum host count and one license key, settled, so
/// `KEY_COVERAGE` is decided by the account's ported core count alone.
async fn settled_environment(router: &Emulator, case: &str, name: &str) -> String {
    let mut request = router.create_request(Some(name));
    request["licenseInfo"] = license_info();
    request["hosts"] = (0..evs::MINIMUM_HOST_COUNT)
        .map(|ordinal| {
            json!({
                "hostName": format!("{name}-{ordinal}"),
                "keyName": "evs-key",
                "instanceType": INSTANCE_TYPE,
            })
        })
        .collect();
    let (status, body) = call(router, "CreateEnvironment", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: create {name}: expected HTTP 200, got {status} ({}) {body}",
        error_type(&body)
    );
    let id = body["environment"]["environmentId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: create {name}: no environmentId in {body}"))
        .to_string();
    settle(router);
    id
}

/// Plant the environment's own records at `at_ms`, so the impairment a recomputation
/// dates is dated from the account's setting — the fact of the two that is the later one.
fn plant_environment_records(router: &Emulator, case: &str, environment_id: &str, at_ms: i64) {
    let store = evs::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let mut store = store.lock();
    let environment = store
        .environments
        .get_mut(environment_id)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds the environment"));
    environment.modified_at_ms = at_ms;
    for host in environment.hosts.values_mut() {
        host.modified_at_ms = at_ms;
    }
}

/// Forget the onset the environment has already remembered for `KEY_COVERAGE`, so the
/// next recomputation establishes it from the facts the check reads rather than keeping
/// the one it remembered — the window in which the instant the account stated its core
/// count decides `Check$impairedSince`.
fn forget_onset(router: &Emulator, case: &str, environment_id: &str) {
    let store = evs::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let mut store = store.lock();
    store
        .environments
        .get_mut(environment_id)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds the environment"))
        .impaired_since_ms
        .remove(evs::CHECK_TYPE_KEY_COVERAGE);
}

#[tokio::test]
async fn a_core_coverage_impairment_is_dated_from_the_put_that_stated_the_count() {
    let name = setting_name();
    let rows = vec![
        OnsetRow {
            case: "the same name twice, ending at the count the account already stated",
            put: vec![1, -1],
            re_dated: false,
        },
        OnsetRow {
            case: "the same name three times, ending at the count already stated",
            put: vec![1, -2, -1],
            re_dated: false,
        },
        OnsetRow {
            case: "the name once, with the count already stated",
            put: vec![-1],
            re_dated: false,
        },
        OnsetRow {
            case: "the same name twice, ending at another count short of the hosts",
            put: vec![1, -2],
            re_dated: true,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let OnsetRow {
            case,
            put: deltas,
            re_dated,
        } = row;
        // One emulator per row: the ported core count is account-wide for the Region.
        let router = emulator();
        let environment_name = format!("no-op-put-onset-{index}");
        let environment_id = settled_environment(&router, case, &environment_name).await;
        // The cores the deployed hosts need: what `KEY_COVERAGE` compares the account's
        // ported cores against.
        let required = i64::try_from(cores(INSTANCE_TYPE)).expect("a core count fits")
            * i64::try_from(evs::MINIMUM_HOST_COUNT).expect("a host count fits");
        let value_of = |delta: i64| (required + delta).to_string();

        // The put that really states a count short of what the hosts need: from here the
        // check is impaired, and this is the instant the impairment is dated from.
        put(&router, case, &put_body(name, &[value_of(-1)])).await;
        let after = get_environment(&router, case, &environment_id).await;
        assert_eq!(
            check_of(&after, evs::CHECK_TYPE_KEY_COVERAGE)["result"],
            json!(evs::CHECK_FAILED),
            "case {case:?}: a count short of the {required} the hosts need impairs \
             {}, got {}",
            evs::CHECK_TYPE_KEY_COVERAGE,
            after["checks"]
        );

        // That put recedes into the past: the account stated its count then, and the
        // environment's own records are older still, so the impairment the check reports
        // is dated from the setting.
        let stated_ms = evs::now_ms() - LONG_AGO_MS;
        plant_stated_at_ms(&router, case, name, stated_ms);
        plant_environment_records(&router, case, &environment_id, stated_ms - LONG_AGO_MS);

        let values: Vec<String> = deltas.iter().map(|delta| value_of(*delta)).collect();
        put(&router, case, &put_body(name, &values)).await;

        // The onset the environment remembers is forgotten, so the next read establishes
        // it from the facts the check reads — among them the instant the account stated
        // the core count, as the call under test left it.
        forget_onset(&router, case, &environment_id);
        let after = get_environment(&router, case, &environment_id).await;
        let check = check_of(&after, evs::CHECK_TYPE_KEY_COVERAGE);
        assert_eq!(
            check["result"],
            json!(evs::CHECK_FAILED),
            "case {case:?}: every row leaves a count short of the {required} the hosts \
             need, got {}",
            after["checks"]
        );
        let onset_ms = epoch_ms(case, "impairedSince", &check["impairedSince"]);
        if re_dated {
            assert!(
                onset_ms > stated_ms,
                "case {case:?}: the request stated another count, so the impairment is \
                 dated from this call, after {stated_ms}, got {onset_ms} ({check})"
            );
        } else {
            assert_eq!(
                onset_ms, stated_ms,
                "case {case:?}: the request stated the count the account had already \
                 stated at {stated_ms}, so the impairment is dated from that earlier put, \
                 got {onset_ms} ({check})"
            );
        }
    }
}
