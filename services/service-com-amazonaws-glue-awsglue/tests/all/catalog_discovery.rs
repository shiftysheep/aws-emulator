// SPDX-License-Identifier: CC0-1.0

//! The Data Catalog's CATALOG DISCOVERY mode: `PutCatalogDiscovery` and
//! `GetCatalogDiscovery`.
//!
//! The rule under test: the catalog discovery mode is one ACCOUNT-LEVEL setting of the Data
//! Catalog, so a read reports the mode the last write of it set — whichever of the modelled
//! values that was, however many writes came before — and an account no write has reached
//! reports the mode the feature is off in, because "Set `Mode` to `OPTED_IN` to turn it on,
//! or to `OPTED_OUT` to turn it off" (`PutCatalogDiscovery`) makes being turned on something
//! a call does. The read reports and never writes, a write of the mode already set has no
//! effect, and a refused write changes nothing; the problems list both surfaces report is
//! empty, because a change this emulator makes leaves no background work behind to fail.
//!
//! A write that carries NO mode is refused with the requirement Glue states itself — the
//! member and the values it accepts, with nothing of the request in it — while a mode the
//! request DID carry that is outside the modelled value set breaks a modelled constraint and
//! keeps the validator's own clause about that set. Both are HTTP 400
//! `InvalidInputException`, and neither changes the setting.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: which of the
//! modelled modes is written, how many writes a read follows, whether a write repeats the
//! mode already set or flips it, and — for the refusals — in what way a submitted mode is
//! outside the modelled value set, or in what form the request carries no mode at all. The
//! recorded case, a read of the setting with no write before it, is a row among them.
//!
//! The modelled value set is the generated `CATALOG_DISCOVERY_MODE_VALUES`
//! (`smithy_query shape=CatalogDiscoveryMode`), so no suite here writes the enumerated values
//! out by hand. Every call goes over the wire through the shared [`crate::wire`] harness.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_glue_awsglue::ops::types::CATALOG_DISCOVERY_MODE_VALUES;
use service_com_amazonaws_glue_awsglue::state::{
    CATALOG_DISCOVERY_OPTED_IN, CATALOG_DISCOVERY_OPTED_OUT,
};

use crate::wire::{call, emulator, error_code, error_message, ok};

/// Read the setting and assert the two things that hold of EVERY answer of either surface:
/// a mode from the modelled value set, and an empty problems list. Answers the mode.
fn asserted_setting(case: &str, answer: &Value) -> String {
    let mode = answer["Mode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a Mode member, got {answer}"))
        .to_string();
    assert!(
        CATALOG_DISCOVERY_MODE_VALUES.contains(&mode.as_str()),
        "case {case}: expected one of {CATALOG_DISCOVERY_MODE_VALUES:?}, got {mode:?}"
    );
    assert_eq!(
        answer["Errors"],
        json!([]),
        "case {case}: nothing failed, so the problems list is the empty one, got {answer}"
    );
    mode
}

/// The mode `GetCatalogDiscovery` reports.
async fn read_mode(router: &MultiServiceRouter, case: &str) -> String {
    let answer = ok(router, "GetCatalogDiscovery", &json!({})).await;
    asserted_setting(case, &answer)
}

/// Set the mode with `PutCatalogDiscovery` and answer the mode the write reports.
async fn write_mode(router: &MultiServiceRouter, case: &str, mode: &str) -> String {
    let answer = ok(router, "PutCatalogDiscovery", &json!({ "Mode": mode })).await;
    asserted_setting(case, &answer)
}

/// An account no write has reached reports the mode the feature is off in, and the read
/// reports rather than writes: reading again, and reading after other catalog work, answers
/// the same thing.
#[tokio::test]
async fn a_read_before_any_write_reports_the_mode_the_feature_is_off_in() {
    let router = emulator();

    // (case, what runs between the two reads)
    let cases: Vec<(&str, Option<(&str, Value)>)> = vec![
        // The recorded case: the setting read with nothing written before it.
        ("read twice with nothing between", None),
        (
            "read across a database create",
            Some((
                "CreateDatabase",
                json!({ "DatabaseInput": { "Name": "catalog_discovery_db" } }),
            )),
        ),
    ];

    for (case, between) in &cases {
        let first = read_mode(&router, case).await;
        assert_eq!(
            first, CATALOG_DISCOVERY_OPTED_OUT,
            "case {case}: an account no write has reached is opted out, got {first:?}"
        );
        if let Some((operation, body)) = between {
            ok(&router, operation, body).await;
        }
        let second = read_mode(&router, case).await;
        assert_eq!(
            second, first,
            "case {case}: a read must not change what a later read sees; got {first:?} then \
             {second:?}"
        );
    }
}

/// Every modelled mode a write sets is what every later read reports, however long the
/// sequence of writes before it: the setting holds the mode LAST written, a repeat of the
/// mode already set leaves it alone, and each write reports the mode it set.
#[tokio::test]
async fn a_read_reports_the_mode_the_last_write_set() {
    // (case, the modes written in order) — the expected mode is the last of them.
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("turned on", vec![CATALOG_DISCOVERY_OPTED_IN]),
        ("turned off", vec![CATALOG_DISCOVERY_OPTED_OUT]),
        (
            "turned on twice, the second write a repeat",
            vec![CATALOG_DISCOVERY_OPTED_IN, CATALOG_DISCOVERY_OPTED_IN],
        ),
        (
            "turned on then off",
            vec![CATALOG_DISCOVERY_OPTED_IN, CATALOG_DISCOVERY_OPTED_OUT],
        ),
        (
            "turned off then on",
            vec![CATALOG_DISCOVERY_OPTED_OUT, CATALOG_DISCOVERY_OPTED_IN],
        ),
        (
            "flipped three times",
            vec![
                CATALOG_DISCOVERY_OPTED_IN,
                CATALOG_DISCOVERY_OPTED_OUT,
                CATALOG_DISCOVERY_OPTED_IN,
            ],
        ),
    ];

    for (case, written) in &cases {
        let router = emulator();
        for mode in written {
            let reported = write_mode(&router, case, mode).await;
            assert_eq!(
                &reported, mode,
                "case {case}: a write reports the mode it set, got {reported:?}"
            );
            // Read back through the other surface after each write: the setting a write made
            // is the one a read answers, at every step of the sequence.
            let read = read_mode(&router, case).await;
            assert_eq!(
                &read, mode,
                "case {case}: expected the mode just written, got {read:?}"
            );
        }

        let expected = written.last().expect("each case writes at least one mode");
        let settled = read_mode(&router, case).await;
        assert_eq!(
            &settled, expected,
            "case {case}: the setting holds the mode last written, got {settled:?}"
        );
    }
}

/// The setting is the ACCOUNT's own and not a per-store accident: two emulators carry their
/// own setting, so a write against one is invisible to the other, which still reports the
/// mode an account no write has reached is in.
#[tokio::test]
async fn one_accounts_setting_is_not_anothers() {
    let written = emulator();
    let untouched = emulator();

    write_mode(&written, "the written account", CATALOG_DISCOVERY_OPTED_IN).await;

    let elsewhere = read_mode(&untouched, "the untouched account").await;
    assert_eq!(
        elsewhere, CATALOG_DISCOVERY_OPTED_OUT,
        "case the untouched account: a write elsewhere must not reach it, got {elsewhere:?}"
    );
    let here = read_mode(&written, "the written account").await;
    assert_eq!(
        here, CATALOG_DISCOVERY_OPTED_IN,
        "case the written account: its own write still stands, got {here:?}"
    );
}

/// AWS's own sentence for a write that carries no catalog discovery mode at all: the member
/// as this API spells it and the values the mode may take ("The catalog discovery mode to
/// set. Valid values are OPTED_IN and OPTED_OUT. This field is required.",
/// `smithy_query(query="operation",operation="PutCatalogDiscovery")`), fixed text with
/// nothing of the request in it. Written out here, so the suite pins the WORDING rather than
/// whatever the service happens to build.
const MODE_REQUIRED: &str = "Mode must be OPTED_IN or OPTED_OUT.";

/// Refuse `body` and answer the refusal's message, having asserted the class every refusal of
/// this write shares — HTTP 400 `InvalidInputException` — and that the setting already stored
/// is untouched by it, so a refusal is never a change.
async fn refusal_message(router: &MultiServiceRouter, case: &str, body: &Value) -> String {
    let (status, refusal) = call(router, "PutCatalogDiscovery", body).await;
    assert_eq!(
        status, 400,
        "case {case}: expected the write to answer 400, got {status} with {refusal}"
    );
    assert!(
        error_code(&refusal).contains("InvalidInputException"),
        "case {case}: expected InvalidInputException, got {refusal}"
    );
    let after = read_mode(router, case).await;
    assert_eq!(
        after, CATALOG_DISCOVERY_OPTED_IN,
        "case {case}: a refused write must leave the setting as it was, got {after:?}"
    );
    error_message(&refusal)
}

/// A write that carries NO mode is refused with the requirement Glue states itself: the member
/// and the values it accepts, and nothing of the request — the same sentence however the
/// request manages to carry no value.
#[tokio::test]
async fn a_write_carrying_no_mode_is_refused_with_glues_own_requirement() {
    // (case, the request body) — the member left out of an otherwise empty request, and left
    // out of one carrying another member instead: two forms of carrying no mode, one
    // requirement. (A `Mode` supplied as JSON null never reaches this layer: the request is
    // refused while it is being READ, which is a different class of refusal and another
    // issue's.)
    let cases: Vec<(&str, Value)> = vec![
        ("absent", json!({})),
        ("another member only", json!({ "CatalogId": "123456789012" })),
    ];

    for (case, body) in &cases {
        let router = emulator();
        // A known mode is stored first, so the refusal is shown to leave a SET mode alone and
        // not merely the default.
        write_mode(&router, case, CATALOG_DISCOVERY_OPTED_IN).await;

        let message = refusal_message(&router, case, body).await;
        assert_eq!(
            message, MODE_REQUIRED,
            "case {case}: expected Glue's own requirement {MODE_REQUIRED:?}, got {message:?}"
        );
    }
}

/// A `Mode` the request DID carry that is outside the modelled value set broke a MODELLED
/// constraint, so it keeps the validator's own clause about that set — naming the member at
/// the path that walk spells and listing every modelled value — and is never answered with the
/// requirement a request carrying no mode earns.
#[tokio::test]
async fn a_mode_outside_the_modelled_set_is_refused_and_changes_nothing() {
    // (case, the request body) — a mode in the wrong case, one spelled with the wrong
    // separator, an empty one, and one outside the set entirely.
    let cases: Vec<(&str, Value)> = vec![
        ("lower case", json!({ "Mode": "opted_in" })),
        ("hyphenated", json!({ "Mode": "OPTED-IN" })),
        ("empty", json!({ "Mode": "" })),
        ("outside the set", json!({ "Mode": "OPTED_MAYBE" })),
    ];

    for (case, body) in &cases {
        let router = emulator();
        write_mode(&router, case, CATALOG_DISCOVERY_OPTED_IN).await;

        let message = refusal_message(&router, case, body).await;
        assert!(
            message.contains("'mode'"),
            "case {case}: the clause names the member it judged, got {message:?}"
        );
        for admitted in CATALOG_DISCOVERY_MODE_VALUES {
            assert!(
                message.contains(admitted),
                "case {case}: the clause states the value set it had to come from, so it names \
                 {admitted}, got {message:?}"
            );
        }
        assert_ne!(
            message, MODE_REQUIRED,
            "case {case}: a value outside the set is a modelled constraint, not the \
             requirement a request carrying no mode earns"
        );
    }
}
