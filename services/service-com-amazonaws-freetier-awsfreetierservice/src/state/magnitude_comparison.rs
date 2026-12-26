// SPDX-License-Identifier: CC0-1.0

//! ONE notion of magnitude equality behind both options that compare magnitudes,
//! asserted on [`super::DimensionValue::matches`] and then over the wire through
//! `GetFreeTierUsage`.
//!
//! RULE: a magnitude comparison compares the two numbers themselves — `EQUALS`
//! selects a record whose value IS the number the filter value names, and
//! `GREATER_THAN_OR_EQUAL` selects one whose value is that number or larger —
//! so neither option widens the comparison by any tolerance, distinct numbers
//! are never equated however close they lie, and the option that ORDERS
//! magnitudes selects every record the option that EQUATES them selects.
//!
//! The rule is written out HERE — `==` and `>=` over the percentage each stored
//! row holds — rather than asked of the function under test, so the function is
//! held to the rule and not to itself. The rows differ along what the rule
//! generalises over: where the magnitude compared lies (below one percent, at
//! the shares the seeded rows hold, zero, a hundred, negative), and how far the
//! filter value lies from a record's own magnitude (on it, one representable
//! step above it, one step below it). The step at a magnitude under 1.0 is
//! SMALLER than the step at 1.0 and larger above it, so those neighbours are
//! what tells the numbers themselves from any fixed difference around them.

use std::collections::BTreeSet;

use ::serde_json::{json, Value};
use ::smithy_server_runtime::MultiServiceRouter;

use super::test_harness::{harness, ok};
use super::{
    caller_account_id, ComAmazonawsFreetierAwsfreetierserviceState, DimensionValue, UsageRecord,
    MATCH_EQUALS, MATCH_GREATER_THAN_OR_EQUAL,
};

/// The one `Dimension` whose record value is a number, and so the one compared
/// by magnitude (`smithy_query(query="shape",shape="Dimension")`).
const USAGE_PERCENTAGE: &str = "USAGE_PERCENTAGE";

/// The longest `Value` a filter may carry — `Values`' member is
/// `@length(min: 1, max: 20)`
/// (`smithy_query(query="shape",shape="Values")`) — and the characters its
/// pattern `^[ a-zA-Z0-9\-\:\.\_\/\,\$\(\)]*$` admits, which a probe spelling
/// has to fit to be a value this service compares at all.
const MAX_VALUE_LENGTH: usize = 20;
const VALUE_PUNCTUATION: &str = " -:._/,$()";

/// Usage rows whose share of their limit falls BELOW one percent, staged beside
/// the seeded rows (whose shares run from 13 to 90 percent).
///
/// Where a magnitude lies is what tells one notion of magnitude equality from
/// another: below 1.0 the representable step is smaller than the step at 1.0,
/// above it larger, so a comparison deciding equality by a fixed absolute
/// difference equates distinct numbers on these rows while distinguishing them
/// on the seeded ones.
const SMALL_SHARE_ROWS: [(&str, f64, f64); 3] = [
    // (usage type, actualUsageAmount, limit)
    ("probe-half-a-percent", 1.0, 200.0),
    ("probe-eighth-of-a-percent", 1.0, 800.0),
    ("probe-fraction-of-a-percent", 1.0, 128.0),
];

/// The service and Region every staged row carries, which with its usage type is
/// the identity [`usage_key`] reports it under.
const PROBE_SERVICE: &str = "ProbeService";
const PROBE_REGION: &str = "us-east-1";

/// One staged row as a stored record.
fn probe_record(usage_type: &str, actual: f64, limit: f64) -> UsageRecord {
    UsageRecord {
        service: PROBE_SERVICE.to_string(),
        operation: "ProbeUsage".to_string(),
        usage_type: usage_type.to_string(),
        region: PROBE_REGION.to_string(),
        actual_usage_amount: actual,
        forecasted_usage_amount: actual,
        limit,
        unit: "Hrs".to_string(),
        description: "an offer whose share of its limit is a fraction of a percent".to_string(),
        free_tier_type: "Always Free".to_string(),
    }
}

/// Put the staged rows in the account's store and answer every row it then
/// holds.
fn staged(engine: &::engine::InMemoryEngine) -> Vec<UsageRecord> {
    let state = engine.state::<ComAmazonawsFreetierAwsfreetierserviceState>();
    let mut store = state.lock();
    let rows = store
        .usages
        .entry(caller_account_id().to_string())
        .or_default();
    for (usage_type, actual, limit) in SMALL_SHARE_ROWS {
        rows.push(probe_record(usage_type, actual, limit));
    }
    rows.clone()
}

/// A stored record's identity, as the response reports it.
fn stored_key(record: &UsageRecord) -> String {
    format!(
        "{}|{}|{}",
        record.service, record.usage_type, record.region
    )
}

/// A reported record's identity.
fn usage_key(record: &Value) -> String {
    let member = |name: &str| {
        record[name]
            .as_str()
            .unwrap_or_else(|| panic!("expected a string at {name}, got {record}"))
            .to_string()
    };
    format!(
        "{}|{}|{}",
        member("service"),
        member("usageType"),
        member("region")
    )
}

/// The records `GetFreeTierUsage` selects under one magnitude comparison, by
/// identity.
async fn selected(router: &MultiServiceRouter, option: &str, spelling: &str) -> BTreeSet<String> {
    let payload = ok(
        router,
        "GetFreeTierUsage",
        &json!({
            "maxResults": 1000,
            "filter": {
                "Dimensions": {
                    "Key": USAGE_PERCENTAGE,
                    "Values": [spelling],
                    "MatchOptions": [option],
                }
            }
        }),
    )
    .await;
    payload["freeTierUsages"]
        .as_array()
        .expect("freeTierUsages is a list")
        .iter()
        .map(usage_key)
        .collect()
}

/// The double one representable step above `magnitude`, and the one a step
/// below — the nearest numbers to it that are not it.
///
/// Adjacent positive doubles are adjacent bit patterns, so a step is taken on
/// the pattern; the step is a property of the magnitude, which is the point of
/// comparing against these two.
fn neighbours(magnitude: f64) -> [f64; 2] {
    assert!(
        magnitude > 0.0 && magnitude.is_finite(),
        "case {magnitude}: a neighbour is taken only of a positive finite magnitude"
    );
    [
        f64::from_bits(magnitude.to_bits() + 1),
        f64::from_bits(magnitude.to_bits() - 1),
    ]
}

/// Whether `spelling` is a value a filter may carry, and one that names exactly
/// the magnitude it was spelled from — the probes a row can be compared with at
/// all.
fn usable_spelling(spelling: &str, magnitude: f64) -> bool {
    let admitted = (1..=MAX_VALUE_LENGTH).contains(&spelling.chars().count())
        && spelling
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || VALUE_PUNCTUATION.contains(c));
    admitted
        && spelling
            .parse::<f64>()
            .is_ok_and(|read| read.to_bits() == magnitude.to_bits())
}

/// The rule, on the one function that states the comparison: `EQUALS` answers
/// whether the two numbers are one number and `GREATER_THAN_OR_EQUAL` whether
/// the record's is that number or larger, so the two options agree about
/// equality and neither admits a near miss.
///
/// The pairs differ along what the rule generalises over: where the magnitudes
/// lie (under one, at one, far above one, zero, negative, at the ends of the
/// double range), on which side the filter value falls, and how far apart they
/// are — the two closest distinct doubles at each of those magnitudes, which
/// below 1.0 lie nearer to each other than the step at 1.0 and above it lie
/// farther.
#[test]
fn both_magnitude_options_compare_the_numbers_themselves() {
    let mut pairs: Vec<(f64, f64)> = vec![
        (0.0, 0.0),
        (0.0, f64::from_bits(1)),
        (100.0, 100.0),
        (-12.5, -12.5),
        (-12.5, 0.0),
        (50.0, 100.0),
        (100.0, 50.0),
    ];
    for magnitude in [
        f64::from_bits(1),
        1.0e-10,
        0.125,
        0.5,
        1.0,
        13.333_333_333_333_334,
        46.666_666_666_666_664,
        100.0,
        1.0e308,
    ] {
        pairs.push((magnitude, magnitude));
        for neighbour in neighbours(magnitude) {
            pairs.push((magnitude, neighbour));
            pairs.push((neighbour, magnitude));
        }
    }

    for (value, wanted) in pairs {
        let case = format!("{value:e} against {wanted:e}");
        let held = DimensionValue::Number(value);
        let probe = DimensionValue::Number(wanted);

        let equals = held.matches(&probe, MATCH_EQUALS);
        assert_eq!(
            equals,
            value == wanted,
            "case {case}: EQUALS holds exactly when the two numbers are one number, expected \
             {}, got {equals}",
            value == wanted
        );

        let at_least = held.matches(&probe, MATCH_GREATER_THAN_OR_EQUAL);
        assert_eq!(
            at_least,
            value >= wanted,
            "case {case}: GREATER_THAN_OR_EQUAL holds exactly when the held number is the \
             wanted one or larger, expected {}, got {at_least}",
            value >= wanted
        );

        assert!(
            !equals || at_least,
            "case {case}: an option that includes equality must hold wherever the option that \
             equates magnitudes holds, got EQUALS {equals} and GREATER_THAN_OR_EQUAL {at_least}"
        );
    }
}

/// The same rule over the wire: `GetFreeTierUsage` selects, under each option,
/// exactly the records the rule names — computed here from each stored row's own
/// share of its limit with `==` and `>=` — for filter values on a row's
/// magnitude and one representable step to either side of it.
#[tokio::test]
async fn a_magnitude_filter_selects_the_records_the_two_options_name() {
    let (router, engine) = harness();
    let rows = staged(&engine);
    assert!(
        rows.len() > SMALL_SHARE_ROWS.len(),
        "case setup: the account must hold the seeded rows beside the staged ones, got {}",
        rows.len()
    );

    // The report is the rows the store holds, so a selection can be compared by
    // identity against expectations computed from those rows.
    let reported: BTreeSet<String> = ok(&router, "GetFreeTierUsage", &json!({"maxResults": 1000}))
        .await["freeTierUsages"]
        .as_array()
        .expect("freeTierUsages is a list")
        .iter()
        .map(usage_key)
        .collect();
    let held: BTreeSet<String> = rows.iter().map(stored_key).collect();
    assert_eq!(
        reported, held,
        "case setup: the unfiltered report must be the stored rows, expected {held:?}, got \
         {reported:?}"
    );

    // The magnitudes compared against: zero, a hundred, a negative, and for
    // every share a row holds that share and the two doubles adjacent to it.
    let mut magnitudes: Vec<f64> = vec![0.0, 100.0, -12.5];
    for row in &rows {
        let share = row.usage_percentage();
        magnitudes.push(share);
        if share > 0.0 {
            magnitudes.extend(neighbours(share));
        }
    }

    // A neighbour of a share BELOW one percent lies nearer to it than the step
    // at 1.0: these are the probes that tell the numbers themselves from a
    // fixed difference, so the table must keep some.
    let mut near_misses_under_one_percent = 0_usize;
    let mut compared = 0_usize;

    for magnitude in magnitudes {
        let spelling = format!("{magnitude}");
        if !usable_spelling(&spelling, magnitude) {
            continue;
        }
        compared += 1;

        let mut expected_equals: BTreeSet<String> = BTreeSet::new();
        let mut expected_at_least: BTreeSet<String> = BTreeSet::new();
        for row in &rows {
            let share = row.usage_percentage();
            if share == magnitude {
                expected_equals.insert(stored_key(row));
            }
            if share >= magnitude {
                expected_at_least.insert(stored_key(row));
            }
            if share < 1.0 && share != magnitude && (share - magnitude).abs() < f64::EPSILON {
                near_misses_under_one_percent += 1;
            }
        }
        assert!(
            expected_equals.is_subset(&expected_at_least),
            "case {spelling}: every record the two numbers are equal for is one the held \
             number is at least, expected {expected_equals:?} inside {expected_at_least:?}"
        );

        let got_equals = selected(&router, MATCH_EQUALS, &spelling).await;
        assert_eq!(
            got_equals, expected_equals,
            "case EQUALS {spelling}: expected {expected_equals:?}, got {got_equals:?}"
        );

        let got_at_least = selected(&router, MATCH_GREATER_THAN_OR_EQUAL, &spelling).await;
        assert_eq!(
            got_at_least, expected_at_least,
            "case GREATER_THAN_OR_EQUAL {spelling}: expected {expected_at_least:?}, got \
             {got_at_least:?}"
        );

        assert!(
            got_equals.is_subset(&got_at_least),
            "case {spelling}: the option that orders magnitudes must select every record the \
             option that equates them selects, got {got_equals:?} and {got_at_least:?}"
        );
    }

    assert!(
        compared > SMALL_SHARE_ROWS.len(),
        "case setup: several magnitudes must be spellable inside the modelled Value bounds, \
         got {compared}"
    );
    assert!(
        near_misses_under_one_percent > 0,
        "case setup: the table must hold a filter value that lies nearer to a row's share than \
         the step at 1.0, got {near_misses_under_one_percent}"
    );
}
