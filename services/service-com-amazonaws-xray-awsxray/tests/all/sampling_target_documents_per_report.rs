// SPDX-License-Identifier: CC0-1.0

//! What ONE `GetSamplingTargets` call is answered, end to end over the wire
//! (the shared `Xray`/`Answer` harness, driving the same front door the
//! production router does).
//!
//! Four rules, each asserted over a table whose rows differ along what the rule
//! generalises over rather than along the one request that showed it:
//!
//! 1. A `SamplingTargetDocument` allocates to ONE REPORTING SERVICE, so a call
//!    is answered one document per accepted `SamplingStatisticsDocument` — not
//!    one per distinct rule — including several documents naming the same rule,
//!    each of which is answered the allocation the service that reported it
//!    holds. Rows differ in how many documents one call carries (one, a few, the
//!    modelled maximum of 25), how many distinct rules and services they name,
//!    whether a rule is reported for more than once and by the same service
//!    twice, and whether a document naming no configured rule sits beside them.
//!
//! 2. The quota a document reports is the share the rule's DIVIDED pool gave
//!    the reporting service: the share, its expiry and the cadence to come back
//!    for the next one are served together on every document answered out of a
//!    division, a share that comes to nothing included — told as a quota of zero
//!    — while a report that precedes the rule's first cycle carries none of the
//!    three, there being no division to report a share of. Rows differ in the
//!    size of the pool (none, one, several, thousands) and in how many services
//!    share it, so a share lands on both sides of zero.
//!
//! 3. A list longer than its modelled `@length` maximum is refused in AWS's
//!    validation envelope quoting the COLLECTION the request submitted —
//!    `[<element>, …]` over the structures it held, each as
//!    `<ShapeName>(<member>=<value>, …)` — and an INSTANT inside such a
//!    structure is printed as the calendar date the validation layer in front of
//!    the service prints a `Date` with, not in the modelled wire form. Rows
//!    differ in which of the two list members is over its bound, how far past it
//!    the list reaches, and the instants the documents carry (the epoch itself,
//!    midnight, a time of day, a sub-second value).
//!
//! 4. A boost is granted the rate that would have RECORDED EVERY ANOMALY the
//!    report describes: the rule's own `FixedRate` lifted by the factor its
//!    anomalies went unrecorded by (`AnomalyCount` over `SampledAnomalyCount`),
//!    the configured `MaxRate` when none of them was recorded, held between the
//!    rate the rule already serves and that maximum. Rows differ in the two
//!    configured rates and in the three counters, covering every side of the
//!    bound.

use serde_json::{json, Value};

use service_com_amazonaws_xray_awsxray::state::SAMPLING_TARGET_INTERVAL_SECONDS;

use crate::sampling_targets::{
    client_id, create_rule, get_targets, get_targets_with_boost, list, now, statistics, target_for,
};
use crate::xray_wire::{Answer, Xray};

/// The modelled maximum of `SamplingStatisticsDocumentList` and of
/// `SamplingBoostStatisticsDocumentList`, both `@length` 0..25
/// (`smithy_query(query="shape",shape="GetSamplingTargetsRequest")`).
const MAX_DOCUMENTS: usize = 25;

/// The rule names of the target documents an answer carries, in the order they
/// were served.
fn answered_rules(answer: &Answer) -> Vec<String> {
    list(answer, "SamplingTargetDocuments")
        .iter()
        .filter_map(|target| target.get("RuleName").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// One `SamplingBoostStatisticsDocument`.
fn boost_statistics(
    rule_name: &str,
    service_name: &str,
    at: f64,
    anomalies: i64,
    total: i64,
    recorded: i64,
) -> Value {
    json!({
        "RuleName": rule_name,
        "ServiceName": service_name,
        "Timestamp": at,
        "AnomalyCount": anomalies,
        "TotalCount": total,
        "SampledAnomalyCount": recorded,
    })
}

// =============================================================================
// 1. One target document per accepted statistics document
// =============================================================================

/// One row: the rules to create (name, priority, rate, reservoir) and the
/// statistics documents to report as `(rule, client seed)` pairs.
struct ReportCase {
    case: &'static str,
    rules: Vec<(&'static str, i64, f64, i64)>,
    reported: Vec<(&'static str, u32)>,
}

/// The table for rule 1.
fn report_cases() -> Vec<ReportCase> {
    // The recorded class: the modelled maximum of statistics documents, all for
    // one rule, each from a different reporting service.
    let crowd: Vec<(&str, u32)> = (0..MAX_DOCUMENTS)
        .map(|index| {
            (
                "crowded",
                u32::try_from(index).expect("the index fits a u32") + 1,
            )
        })
        .collect();

    vec![
        ReportCase {
            case: "one service reporting one rule",
            rules: vec![("solo", 100, 0.1, 2)],
            reported: vec![("solo", 1)],
        },
        ReportCase {
            case: "the modelled maximum of reports, one rule, 25 services",
            rules: vec![("crowded", 100, 0.05, 10)],
            reported: crowd,
        },
        ReportCase {
            case: "two services reporting one rule twice each",
            rules: vec![("twice", 100, 0.2, 4)],
            reported: vec![("twice", 1), ("twice", 2), ("twice", 1), ("twice", 2)],
        },
        ReportCase {
            case: "one service reporting the same rule twice in one call",
            rules: vec![("repeated", 100, 0.3, 3)],
            reported: vec![("repeated", 7), ("repeated", 7)],
        },
        ReportCase {
            case: "three rules at three priorities, two services each",
            rules: vec![
                ("fastest", 1, 1.0, 5),
                ("middling", 500, 0.5, 2),
                ("slowest", 9999, 0.0, 1),
            ],
            reported: vec![
                ("slowest", 1),
                ("middling", 1),
                ("fastest", 1),
                ("slowest", 2),
                ("middling", 2),
                ("fastest", 2),
            ],
        },
        ReportCase {
            case: "a configured rule reported beside one nothing configures",
            rules: vec![("configured", 100, 0.4, 2)],
            reported: vec![("configured", 1), ("absent", 1), ("configured", 2)],
        },
    ]
}

#[tokio::test]
async fn every_accepted_statistics_document_is_answered_its_own_target_document() {
    for case in report_cases() {
        let xray = Xray::new();
        for (name, priority, fixed_rate, reservoir) in &case.rules {
            let created = create_rule(&xray, name, *priority, *fixed_rate, *reservoir, None).await;
            assert_eq!(
                created.status, 200,
                "case {:?}: CreateSamplingRule must succeed, got {created:?}",
                case.case
            );
        }

        let at = now();
        let documents: Vec<Value> = case
            .reported
            .iter()
            .map(|(rule, seed)| statistics(rule, &client_id(*seed), at, 10, 1, 0))
            .collect();
        let answer = get_targets(&xray, &documents).await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: GetSamplingTargets must succeed, got {answer:?}",
            case.case
        );

        // What the rule says the answer holds: one document for each reported
        // document whose rule the account configures, ordered by the priority of
        // that rule and, within one priority, as the reports were submitted.
        let mut expected: Vec<&str> = case
            .reported
            .iter()
            .filter(|(rule, _)| case.rules.iter().any(|(name, ..)| name == rule))
            .map(|(rule, _)| *rule)
            .collect();
        expected.sort_by_key(|rule| {
            case.rules
                .iter()
                .find(|(name, ..)| name == rule)
                .map_or(i64::MAX, |(_, priority, ..)| *priority)
        });
        let served = answered_rules(&answer);
        assert_eq!(
            served, expected,
            "case {:?}: expected {expected:?} target document(s), got {served:?}",
            case.case
        );

        // Every served document carries the stored rate of the rule it is for,
        // so no document is a placeholder for another's allocation.
        for document in list(&answer, "SamplingTargetDocuments") {
            let name = document
                .get("RuleName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let stored = case
                .rules
                .iter()
                .find(|(rule, ..)| *rule == name)
                .map(|(_, _, fixed_rate, _)| *fixed_rate);
            assert_eq!(
                document.get("FixedRate").and_then(Value::as_f64),
                stored,
                "case {:?}: a document for {name:?} must carry its stored rate {stored:?}, got {document:?}",
                case.case
            );
        }

        // A document naming no configured rule is declined rather than answered.
        let declined: Vec<String> = list(&answer, "UnprocessedStatistics")
            .iter()
            .filter_map(|entry| entry.get("RuleName").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        let unknown: Vec<&str> = case
            .reported
            .iter()
            .filter(|(rule, _)| !case.rules.iter().any(|(name, ..)| name == rule))
            .map(|(rule, _)| *rule)
            .collect();
        assert_eq!(
            declined, unknown,
            "case {:?}: expected {unknown:?} declined, got {declined:?}",
            case.case
        );
    }
}

// =============================================================================
// 2. The quota, its expiry and the interval are served with the division
// =============================================================================

#[tokio::test]
async fn the_quota_its_expiry_and_the_interval_are_served_with_the_divided_pool() {
    // Rows: the pool and the traffic each reporting service claims of it, with
    // the share the division gives each one — written out rather than read off
    // the service.
    let rows: Vec<(&str, i64, Vec<i64>, Vec<i64>)> = vec![
        ("no pool at all", 0, vec![10], vec![0]),
        ("a pool of one nobody's share reaches", 1, vec![90, 10], vec![0, 0]),
        ("a pool of four halved", 4, vec![50, 50], vec![2, 2]),
        ("a pool of thousands, one claimant", 2500, vec![7], vec![2500]),
        (
            "a pool of three between three equal services",
            3,
            vec![1, 1, 1],
            vec![1, 1, 1],
        ),
    ];

    let mut allocating = 0usize;
    let mut allocating_nothing = 0usize;

    for (label, reservoir_size, traffic, shares) in rows {
        let xray = Xray::new();
        let rule = "allocated";
        let created = create_rule(&xray, rule, 100, 0.1, reservoir_size, None).await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: CreateSamplingRule must succeed, got {created:?}"
        );

        let at = now();
        let documents: Vec<Value> = traffic
            .iter()
            .enumerate()
            .map(|(index, count)| {
                let client = client_id(u32::try_from(index).expect("the index fits") + 1);
                statistics(rule, &client, at, *count, 0, 0)
            })
            .collect();
        // The first call records every report and divides the pool; it precedes
        // the rule's first cycle, so none of the three members is served on it.
        let first = get_targets(&xray, &documents).await;
        assert_eq!(
            first.status, 200,
            "case {label:?}: GetSamplingTargets must succeed, got {first:?}"
        );
        for document in list(&first, "SamplingTargetDocuments") {
            for member in ["ReservoirQuota", "ReservoirQuotaTTL", "Interval"] {
                assert!(
                    document.get(member).is_none_or(Value::is_null),
                    "case {label:?}: a report preceding the rule's first cycle has no division to report a share of, so {member} must be absent, got {document:?}"
                );
            }
        }
        // The second is answered the shares that division computed.
        let asked_at = now();
        let answer = get_targets(&xray, &documents).await;
        assert_eq!(
            answer.status, 200,
            "case {label:?}: GetSamplingTargets must succeed, got {answer:?}"
        );

        let served = list(&answer, "SamplingTargetDocuments");
        assert_eq!(
            served.len(),
            traffic.len(),
            "case {label:?}: one document per report, got {served:?}"
        );
        for (index, share) in shares.iter().enumerate() {
            let document = &served[index];
            if *share > 0 {
                allocating += 1;
            } else {
                allocating_nothing += 1;
            }
            assert_eq!(
                document.get("ReservoirQuota").and_then(Value::as_i64),
                Some(*share),
                "case {label:?}: the service reporting {} of the traffic holds {share} of a pool of {reservoir_size}, got {document:?}",
                traffic[index]
            );
            assert_eq!(
                document.get("Interval").and_then(Value::as_i64),
                Some(i64::from(SAMPLING_TARGET_INTERVAL_SECONDS)),
                "case {label:?}: the cadence to come back at is served with the share a document reports, got {document:?}"
            );
            // A reported share expires, in whole epoch seconds, within the span
            // the service was told to come back in.
            let ttl = document.get("ReservoirQuotaTTL").and_then(Value::as_f64);
            let span = f64::from(SAMPLING_TARGET_INTERVAL_SECONDS);
            assert!(
                ttl.is_some_and(|ttl| ttl.fract() == 0.0
                    && ttl > asked_at
                    && ttl - asked_at <= span + 1.0),
                "case {label:?}: a share reported at {asked_at} expires at a whole second within {span}s of it, got {ttl:?}"
            );
        }
    }

    assert!(
        allocating > 0 && allocating_nothing > 0,
        "both sides of the rule must be exercised: {allocating} document(s) allocating a share, {allocating_nothing} allocating nothing"
    );
}

// =============================================================================
// 3. An over-long list is refused quoting the documents it submitted
// =============================================================================

/// AWS's one-error validation envelope over a `@length` MAXIMUM clause.
///
/// Spelled here rather than read off the service, so the test pins the text
/// instead of restating whatever the service produced.
fn too_long_clause(value: &str, member_path: &str, max: usize) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member_path}' failed to satisfy \
         constraint: Member must have length less than or equal to {max}"
    )
}

/// One instant the documents below carry: the epoch seconds it travels as on the
/// wire, and the calendar date a clause prints it as.
///
/// Written out rather than derived, from the form a Java validation layer prints
/// a `Date` in (`EEE MMM dd HH:mm:ss zzz yyyy`): the weekday, the month, the day
/// of the month, the time of day in UTC and the year. The sub-second row shows
/// that form carries no fraction.
const INSTANTS: &[(f64, &str)] = &[
    // The epoch itself, a Thursday.
    (0.0, "Thu Jan 01 00:00:00 UTC 1970"),
    // Midnight of the first of a month.
    (1_764_547_200.0, "Mon Dec 01 00:00:00 UTC 2025"),
    // A time of day on that same date.
    (1_764_550_861.0, "Mon Dec 01 01:01:01 UTC 2025"),
    // The first of the following January.
    (1_767_225_600.0, "Thu Jan 01 00:00:00 UTC 2026"),
    // A sub-second instant, printed as the second it falls in.
    (1_764_547_200.5, "Mon Dec 01 00:00:00 UTC 2025"),
];

/// Which list a row sends past its bound.
#[derive(Debug, Clone, Copy)]
enum OverLong {
    /// `SamplingStatisticsDocuments`.
    Statistics,
    /// `SamplingBoostStatisticsDocuments`, the statistics list staying inside
    /// its own bound.
    BoostStatistics,
}

#[tokio::test]
async fn a_list_past_its_maximum_is_refused_quoting_the_documents_it_submitted() {
    let xray = Xray::new();

    for (over, sent) in [
        (OverLong::Statistics, MAX_DOCUMENTS + 1),
        (OverLong::Statistics, MAX_DOCUMENTS + 5),
        (OverLong::BoostStatistics, MAX_DOCUMENTS + 1),
        (OverLong::BoostStatistics, MAX_DOCUMENTS + 3),
    ] {
        let label = format!("{over:?} with {sent} documents");
        // Every document carries one of the instants above in turn, so one
        // message states several printed dates.
        let instants: Vec<(f64, &str)> = (0..sent)
            .map(|index| INSTANTS[index % INSTANTS.len()])
            .collect();

        let statistics_documents: Vec<Value> = match over {
            OverLong::Statistics => instants
                .iter()
                .enumerate()
                .map(|(index, (at, _))| {
                    statistics(
                        "over-long",
                        &client_id(u32::try_from(index).expect("the index fits") + 1),
                        *at,
                        3,
                        1,
                        0,
                    )
                })
                .collect(),
            OverLong::BoostStatistics => vec![statistics("over-long", &client_id(1), 0.0, 3, 1, 0)],
        };
        let boost_documents: Vec<Value> = match over {
            OverLong::Statistics => Vec::new(),
            OverLong::BoostStatistics => instants
                .iter()
                .enumerate()
                .map(|(index, (at, _))| {
                    boost_statistics("over-long", &format!("service-{index}"), *at, 2, 6, 1)
                })
                .collect(),
        };

        let refused = xray
            .call(
                "/SamplingTargets",
                &json!({
                    "SamplingStatisticsDocuments": statistics_documents,
                    "SamplingBoostStatisticsDocuments": boost_documents,
                }),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {label:?}: expected 400 ValidationException, got {refused:?}"
        );

        // The collection the clause quotes, element for element, as the request
        // submitted it.
        let rendered: Vec<String> = match over {
            OverLong::Statistics => instants
                .iter()
                .enumerate()
                .map(|(index, (_, printed))| {
                    format!(
                        "SamplingStatisticsDocument(ruleName=over-long, clientID={}, \
                         timestamp={printed}, requestCount=3, sampledCount=1, borrowCount=0)",
                        client_id(u32::try_from(index).expect("the index fits") + 1)
                    )
                })
                .collect(),
            OverLong::BoostStatistics => instants
                .iter()
                .enumerate()
                .map(|(index, (_, printed))| {
                    format!(
                        "SamplingBoostStatisticsDocument(ruleName=over-long, \
                         serviceName=service-{index}, timestamp={printed}, anomalyCount=2, \
                         totalCount=6, sampledAnomalyCount=1)"
                    )
                })
                .collect(),
        };
        let member_path = match over {
            OverLong::Statistics => "samplingStatisticsDocuments",
            OverLong::BoostStatistics => "samplingBoostStatisticsDocuments",
        };
        let expected = too_long_clause(
            &format!("[{}]", rendered.join(", ")),
            member_path,
            MAX_DOCUMENTS,
        );
        let said = refused.message().unwrap_or_default();
        assert_eq!(
            said, expected,
            "case {label:?}: expected {expected:?}, got {said:?}"
        );
    }
}

#[tokio::test]
async fn a_list_at_its_maximum_is_accepted() {
    // The bound itself is served, so the rows above refuse the SIZE of the list
    // and not the member.
    let xray = Xray::new();
    let created = create_rule(&xray, "at-the-bound", 100, 0.1, 5, Some((0.5, 5))).await;
    assert_eq!(
        created.status, 200,
        "CreateSamplingRule must succeed, got {created:?}"
    );
    let at = now();
    let documents: Vec<Value> = (0..MAX_DOCUMENTS)
        .map(|index| {
            statistics(
                "at-the-bound",
                &client_id(u32::try_from(index).expect("the index fits") + 1),
                at,
                10,
                1,
                0,
            )
        })
        .collect();
    let boosts: Vec<Value> = (0..MAX_DOCUMENTS)
        .map(|index| boost_statistics("at-the-bound", &format!("service-{index}"), at, 2, 6, 1))
        .collect();
    let answer = get_targets_with_boost(&xray, &documents, &boosts).await;
    assert_eq!(
        answer.status, 200,
        "a call at both bounds must be served, got {answer:?}"
    );
    assert_eq!(
        answered_rules(&answer).len(),
        MAX_DOCUMENTS,
        "every one of the {MAX_DOCUMENTS} reports is answered, got {answer:?}"
    );
}

// =============================================================================
// 4. A boost grants the rate that would have recorded every anomaly
// =============================================================================

/// One boost row: the rule's configuration, the counters reported and the rate
/// the grant must carry.
struct BoostRow {
    case: &'static str,
    fixed_rate: f64,
    max_rate: f64,
    anomalies: i64,
    total: i64,
    recorded: i64,
    expected: Option<f64>,
}

#[tokio::test]
async fn a_boost_grants_the_rate_that_would_have_recorded_every_anomaly() {
    let rows = vec![
        BoostRow {
            case: "half the anomalies recorded, so twice the rule's rate",
            fixed_rate: 0.2,
            max_rate: 0.6,
            anomalies: 2,
            total: 6,
            recorded: 1,
            expected: Some(0.4),
        },
        BoostRow {
            case: "every anomaly already recorded, so the rate the rule serves",
            fixed_rate: 0.1,
            max_rate: 0.4,
            anomalies: 10,
            total: 100,
            recorded: 10,
            expected: Some(0.1),
        },
        BoostRow {
            case: "a tenth of the anomalies recorded, held back by the maximum",
            fixed_rate: 0.1,
            max_rate: 0.25,
            anomalies: 90,
            total: 100,
            recorded: 9,
            expected: Some(0.25),
        },
        BoostRow {
            case: "none of the anomalies recorded, so the configured maximum",
            fixed_rate: 0.3,
            max_rate: 1.0,
            anomalies: 50,
            total: 50,
            recorded: 0,
            expected: Some(1.0),
        },
        BoostRow {
            case: "more anomalies recorded than there were, never below the rule's rate",
            fixed_rate: 0.2,
            max_rate: 0.6,
            anomalies: 2,
            total: 6,
            recorded: 4,
            expected: Some(0.2),
        },
        BoostRow {
            case: "a rule that records nothing has no rate to lift",
            fixed_rate: 0.0,
            max_rate: 0.5,
            anomalies: 1,
            total: 10,
            recorded: 1,
            expected: Some(0.0),
        },
        BoostRow {
            case: "no anomaly reported, so no boost at all",
            fixed_rate: 0.2,
            max_rate: 0.6,
            anomalies: 0,
            total: 6,
            recorded: 0,
            expected: None,
        },
        BoostRow {
            case: "no traffic reported, so no boost at all",
            fixed_rate: 0.2,
            max_rate: 0.6,
            anomalies: 0,
            total: 0,
            recorded: 0,
            expected: None,
        },
    ];

    for row in rows {
        let label = row.case;
        let xray = Xray::new();
        let rule = "boost-rate";
        let created = create_rule(
            &xray,
            rule,
            100,
            row.fixed_rate,
            2,
            Some((row.max_rate, 5)),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: CreateSamplingRule must succeed, got {created:?}"
        );

        let at = now();
        let answer = get_targets_with_boost(
            &xray,
            &[statistics(rule, &client_id(1), at, row.total, 1, 0)],
            &[boost_statistics(
                rule,
                "checkout",
                at,
                row.anomalies,
                row.total,
                row.recorded,
            )],
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {label:?}: GetSamplingTargets must succeed, got {answer:?}"
        );
        let target = target_for(&answer, rule)
            .unwrap_or_else(|| panic!("case {label:?}: the rule must be served, got {answer:?}"));
        let granted = target
            .get("SamplingBoost")
            .and_then(|boost| boost.get("BoostRate"))
            .and_then(Value::as_f64);
        assert_eq!(
            granted, row.expected,
            "case {label:?}: expected a boost rate of {:?}, got {target:?}",
            row.expected
        );
        if let Some(rate) = granted {
            assert!(
                rate <= row.max_rate,
                "case {label:?}: a granted boost is never more than the configured maximum {}, got {rate}",
                row.max_rate
            );
            // The boost expires at an instant, in the whole epoch seconds the
            // member publishes, and in the future.
            let ttl = target
                .get("SamplingBoost")
                .and_then(|boost| boost.get("BoostRateTTL"))
                .and_then(Value::as_f64);
            assert!(
                ttl.is_some_and(|ttl| ttl.fract() == 0.0 && ttl > at),
                "case {label:?}: a granted boost expires at a whole second after the call at {at}, got {ttl:?}"
            );
        }
    }
}
