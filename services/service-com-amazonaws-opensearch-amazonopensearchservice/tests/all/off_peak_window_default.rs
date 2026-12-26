// SPDX-License-Identifier: CC0-1.0

//! The off-peak maintenance window a domain comes up with when its create named no start
//! time, as every read of that domain reports it.
//!
//! RULE: `OffPeakWindow` states that "if you don't specify a window start time, it defaults
//! to 10:00 P.M. local time", and `WindowStartTime` carries that start as a time of the UTC
//! day — `Hours` is "the start hour of the window in Coordinated Universal Time (UTC), using
//! 24-hour time" (`@range(min: 0, max: 23)`) and `Minutes` "the start minute of the window,
//! in UTC" (`@range(min: 0, max: 59)`), both required
//! (`smithy_query(query="shape",shape="com.amazonaws.opensearch#WindowStartTime")`). So the
//! window a domain that asked for none is given opens at ten at night of the place the
//! REGION the domain lives in is in, read as a time of the UTC day — which is one
//! derivation, not one hour, and not even one hour per Region: a place that shifts its
//! clocks twice a year is at a different offset on either side of the shift, so each row
//! below states BOTH windows its place can give and the case holds the domain to the one
//! the published time-zone database puts in force at the instant of the case.
//!
//! Beside it, the container the same reads report for a domain nobody asked a data-catalog
//! integration of: `CatalogOptions` declares a required `Enabled` ("whether the domain
//! publishes data to the catalog") beside an optional `Catalog` ("the catalog that the
//! domain publishes to")
//! (`smithy_query(query="shape",shape="com.amazonaws.opensearch#CatalogOptions")`), so such
//! a domain reports publication off and names no catalog rather than omitting the member —
//! a client that reads `Enabled` back has a value to read.
//!
//! The rows span the Regions the rule generalises over: Regions at several offsets behind
//! UTC, Regions ahead of it, Regions whose places keep a daylight-saving period and Regions
//! whose places keep none, one whose offset has a half hour in it, and one far enough ahead
//! that the window opens earlier the same UTC day. Each row also drives
//! a domain whose create NAMES a window, which no Region's rule may move. The derivation
//! itself is held in the crate's own unit tests
//! (`src/service/domain_configuration/off_peak_window.rs`); these cases drive the real wire
//! path — a `restJson1` request through the multi-service router into the mounted service —
//! so what is asserted is what a client sees.
//!
//! The harness is this crate's one test harness ([`crate::domain_lifecycle`]), reached
//! through its own Region-signing seam (`Emulator::call_in_region`), because each row has to
//! be signed for its own Region: the sibling suites' `describe`/`describe_domains` helpers
//! sign for the harness's one Region, so the two requests here are built from the harness's
//! seam rather than from a second copy of its dispatch.

use ::chrono_tz::Tz;
use serde_json::{json, Value};

use crate::domain_lifecycle::{window_start_in, Answer, Emulator, PREFIX};

/// One Region to create a domain in: the name a failure reports the case by, the Region, the
/// time zone whose clocks the place that Region is in keeps, and the time of the UTC day ten
/// at night there falls at on either side of that place's clock change — the same time twice
/// for a place that never changes them.
struct Row {
    case: &'static str,
    region: &'static str,
    zone: Tz,
    in_january: (i64, i64),
    in_july: (i64, i64),
}

/// The table. Each Region's place is its published location, and each pair of windows is the
/// documented local hour read in UTC at that place's two offsets — never a number lifted
/// from one answer.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "Oregon, eight hours behind UTC and seven in its daylight-saving period",
            region: "us-west-2",
            zone: Tz::America__Los_Angeles,
            in_january: (6, 0),
            in_july: (5, 0),
        },
        Row {
            case: "N. Virginia, five hours behind UTC and four in its daylight-saving period",
            region: "us-east-1",
            zone: Tz::America__New_York,
            in_january: (3, 0),
            in_july: (2, 0),
        },
        Row {
            case: "Calgary, seven hours behind UTC and six in its daylight-saving period",
            region: "ca-west-1",
            zone: Tz::America__Edmonton,
            in_january: (5, 0),
            in_july: (4, 0),
        },
        Row {
            case: "Sao Paulo, three hours behind UTC, which keeps no daylight-saving period",
            region: "sa-east-1",
            zone: Tz::America__Sao_Paulo,
            in_january: (1, 0),
            in_july: (1, 0),
        },
        Row {
            case: "Ireland, at UTC and an hour ahead in its daylight-saving period",
            region: "eu-west-1",
            zone: Tz::Europe__Dublin,
            in_january: (22, 0),
            in_july: (21, 0),
        },
        Row {
            case: "Frankfurt, an hour ahead of UTC and two in its daylight-saving period",
            region: "eu-central-1",
            zone: Tz::Europe__Berlin,
            in_january: (21, 0),
            in_july: (20, 0),
        },
        Row {
            case: "Mumbai, five and a half hours ahead of UTC, which keeps no daylight-saving \
                   period",
            region: "ap-south-1",
            zone: Tz::Asia__Kolkata,
            in_january: (16, 30),
            in_july: (16, 30),
        },
        Row {
            case: "Singapore, eight hours ahead of UTC, which keeps no daylight-saving period",
            region: "ap-southeast-1",
            zone: Tz::Asia__Singapore,
            in_january: (14, 0),
            in_july: (14, 0),
        },
        Row {
            case: "Tokyo, nine hours ahead of UTC, which keeps no daylight-saving period",
            region: "ap-northeast-1",
            zone: Tz::Asia__Tokyo,
            in_january: (13, 0),
            in_july: (13, 0),
        },
        Row {
            case: "Sydney, ten hours ahead of UTC and eleven in its daylight-saving period, \
                   which falls in the other half of the year",
            region: "ap-southeast-2",
            zone: Tz::Australia__Sydney,
            in_january: (11, 0),
            in_july: (12, 0),
        },
    ]
}

/// The window `row`'s Region is expected to report for a domain created right now: the one
/// of the row's two windows that the row's own place is at this half of the year.
fn expected_now(row: &Row) -> (i64, i64) {
    let expected = window_start_in(row.zone, ::std::time::SystemTime::now());
    assert!(
        expected == row.in_january || expected == row.in_july,
        "case {:?}: the place {} is in gives {expected:?} right now, which is neither of the \
         Region's published windows {:?} and {:?}",
        row.case,
        row.region,
        row.in_january,
        row.in_july
    );
    expected
}

/// The window start a `DomainStatus`'s `OffPeakWindowOptions` reports, as
/// `(Hours, Minutes)` — `None` for a container that reports no start time at all.
fn window_start(status: &Value) -> Option<(i64, i64)> {
    let start = &status["OffPeakWindowOptions"]["OffPeakWindow"]["WindowStartTime"];
    Some((start["Hours"].as_i64()?, start["Minutes"].as_i64()?))
}

/// `CreateDomain` for `name` in `region`, carrying `extra` on top of the domain name,
/// asserting it was accepted.
async fn created(emulator: &Emulator, region: &str, name: &str, extra: Value) -> Value {
    let mut body = extra;
    body["DomainName"] = json!(name);
    let answer = emulator
        .call_in_region(
            region,
            "POST",
            &format!("{PREFIX}/opensearch/domain"),
            Some(body.clone()),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case CreateDomain({region}, {body}): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["DomainStatus"].clone()
}

/// `DescribeDomain` for `name`, signed for `region`.
async fn described(emulator: &Emulator, region: &str, name: &str) -> Answer {
    emulator
        .call_in_region(
            region,
            "GET",
            &format!("{PREFIX}/opensearch/domain/{name}"),
            None,
        )
        .await
}

/// `DescribeDomains` for `name` alone, signed for `region`.
async fn batch_described(emulator: &Emulator, region: &str, name: &str) -> Answer {
    emulator
        .call_in_region(
            region,
            "POST",
            &format!("{PREFIX}/opensearch/domain-info"),
            Some(json!({ "DomainNames": [name] })),
        )
        .await
}

/// RULE: a domain created without a window start opens its off-peak window at ten at night
/// of its own Region, reported as a time of the UTC day, and every read path reports the
/// same one.
#[tokio::test]
async fn an_unspecified_off_peak_window_opens_at_ten_at_night_region_local() {
    let emulator = Emulator::new();

    for row in rows() {
        let case = row.case;
        let region = row.region;
        let name = format!("window-{region}");
        let (hours, minutes) = expected_now(&row);
        let expected = Some((hours, minutes));

        let created = created(&emulator, region, &name, json!({})).await;

        let single = described(&emulator, region, &name).await;
        assert_eq!(
            single.status, 200,
            "case {case:?}: expected 200 from DescribeDomain, got {} with {:?}",
            single.status, single.body
        );
        let batch = batch_described(&emulator, region, &name).await;
        assert_eq!(
            batch.status, 200,
            "case {case:?}: expected 200 from DescribeDomains, got {} with {:?}",
            batch.status, batch.body
        );

        for (reader, status) in [
            ("CreateDomain", &created),
            ("DescribeDomain", &single.body["DomainStatus"]),
            ("DescribeDomains", &batch.body["DomainStatusList"][0]),
        ] {
            let reported = window_start(status);
            assert_eq!(
                reported, expected,
                "case {case:?} ({reader}): expected the window to open at \
                 {hours:02}:{minutes:02} UTC, got {reported:?} from {:?}",
                status["OffPeakWindowOptions"]
            );
            assert_eq!(
                status["OffPeakWindowOptions"]["Enabled"].as_bool(),
                Some(true),
                "case {case:?} ({reader}): expected the domain to have an off-peak window, \
                 got {:?}",
                status["OffPeakWindowOptions"]
            );
        }
    }
}

/// RULE, the other half: a create that NAMES a window start is reported as it came,
/// whatever Region the domain lives in — the derivation fills a member in, it does not
/// overwrite one.
#[tokio::test]
async fn a_named_off_peak_window_is_reported_as_the_caller_named_it() {
    let emulator = Emulator::new();

    // The bounds `WindowStartTime` publishes, and a start between them.
    let named = [("low", 0, 0), ("mid", 2, 30), ("high", 23, 59)];

    for row in rows() {
        for (label, hours, minutes) in named {
            let case = format!("{} naming {hours:02}:{minutes:02}", row.case);
            let name = format!("named-{label}-{}", row.region);
            let body = json!({
                "OffPeakWindowOptions": {
                    "OffPeakWindow": { "WindowStartTime": { "Hours": hours, "Minutes": minutes } },
                },
            });
            let created = created(&emulator, row.region, &name, body).await;
            let single = described(&emulator, row.region, &name).await;
            let batch = batch_described(&emulator, row.region, &name).await;

            for (reader, status) in [
                ("CreateDomain", &created),
                ("DescribeDomain", &single.body["DomainStatus"]),
                ("DescribeDomains", &batch.body["DomainStatusList"][0]),
            ] {
                let reported = window_start(status);
                assert_eq!(
                    reported,
                    Some((hours, minutes)),
                    "case {case:?} ({reader}): expected the window the create named, got \
                     {reported:?} from {:?}",
                    status["OffPeakWindowOptions"]
                );
            }
        }
    }
}

/// RULE: a domain nobody asked a data-catalog integration of reports the container with
/// publication off and no catalog named, on both read paths — never an absent member.
#[tokio::test]
async fn a_domain_with_no_catalog_integration_reports_publication_off() {
    let emulator = Emulator::new();
    let expected = json!({ "Enabled": false });

    for row in rows() {
        let case = row.case;
        let name = format!("catalog-{}", row.region);
        let created = created(&emulator, row.region, &name, json!({})).await;
        let single = described(&emulator, row.region, &name).await;
        let batch = batch_described(&emulator, row.region, &name).await;

        for (reader, status) in [
            ("CreateDomain", &created),
            ("DescribeDomain", &single.body["DomainStatus"]),
            ("DescribeDomains", &batch.body["DomainStatusList"][0]),
        ] {
            assert_eq!(
                &status["CatalogOptions"], &expected,
                "case {case:?} ({reader}): expected publication off and no catalog named, got \
                 {:?}",
                status["CatalogOptions"]
            );
        }
    }
}
