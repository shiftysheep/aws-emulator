// SPDX-License-Identifier: CC0-1.0

//! What the FOUR answers that carry a whole domain configuration report of the configuration
//! the SERVICE — rather than the caller — put in the domain, driven over the real wire path:
//! a `restJson1` request through the multi-service router into the mounted service, so what
//! is asserted is what a client sees.
//!
//! Two rules:
//!
//! > 1. an option container the service provisions a domain with is part of the stored
//! >    domain, so every descriptor of it reports that one value: `DomainStatus` reports the
//! >    container itself and `DomainConfig` reports it wrapped in its own `*Status` beside the
//! >    option's revision — a container the request carried exactly as it came, and one it did
//! >    not at the value the service sets. The domain's integration with a data catalog and
//! >    the off-peak maintenance window it is given are two such containers, and
//! >    `DescribeDomain`, `DescribeDomains`, `DescribeDomainConfig` and the
//! >    `UpdateDomainConfig` that answers a further change cannot report one domain
//! >    differently.
//! > 2. the call that ACCEPTS a configuration change reports it accepted and not yet begun
//! >    (`Pending`): the service records the change and answers, and the deployment applying
//! >    it is taken up afterwards.
//!
//! `smithy_query(query="shape",shape="com.amazonaws.opensearch#CatalogOptions")` declares
//! that container as a required `Enabled` ("whether the domain publishes data to the
//! catalog") beside an optional `Catalog` ("the catalog that the domain publishes to"), so a
//! domain nobody asked an integration of publishes to none and names no catalog; the hour the
//! service assigns a domain that named no window is the one the recorded answers of this API
//! report for such a domain ([`crate::domain_descriptor_projection`] states it beside every
//! window a caller can ask for, and [`crate::domain_server_defaults`] beside every other
//! block the service fills in). `WindowStartTime` declares `Hours` `@range(min: 0, max: 23)`
//! and `Minutes` `@range(min: 0, max: 59)`, which is what the rows that name a window of their
//! own sit at.
//!
//! The rows span what the create CARRIES of the two containers — neither, every option
//! container the baseline sends, a catalog integration, and a window at each bound of the
//! hours a day has — because what the rule generalises over is which of the configuration
//! came from the caller.
//!
//! The harness, the baseline create body and the settle poll come from
//! [`crate::domain_lifecycle`] and the batch read from [`crate::domain_batch_describe`]; this
//! suite adds no second copy of either.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::service::domain_configuration::CONFIG_CHANGE_PENDING;

use crate::domain_batch_describe::describe_domains;
use crate::domain_lifecycle::{baseline_create, settled_domain, Emulator};

/// The data-catalog container every reader reports for a domain whose create named none:
/// publication off, naming no catalog.
fn service_default_catalog() -> Value {
    json!({ "Enabled": false })
}

/// The off-peak window start such a domain is given, as `(Hours, Minutes)` — ten at night
/// of the Region the domain lives in, read as a time of the UTC day, which
/// [`crate::domain_descriptor_projection`] states beside every window a caller can ask for
/// and [`crate::off_peak_window_default`] holds across Regions. This harness signs every
/// request for `crate::domain_lifecycle::REGION`, so it is ten at night of the place that
/// Region is in, read at the instant of the case
/// (`crate::domain_lifecycle::region_window_start`).
fn service_window_start() -> (i64, i64) {
    crate::domain_lifecycle::region_window_start()
}

/// One domain to read: the name a failure reports the case by, the domain it mints, the
/// `CreateDomain` body it sends, and what every reader of that domain has to report for the
/// two containers.
struct Row {
    case: &'static str,
    domain: &'static str,
    body: Value,
    catalog: Value,
    window_start: (i64, i64),
}

/// The rows, differing along which of the two containers the create carries.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a create that names nothing but the domain",
            domain: "provisioned-bare",
            body: json!({}),
            catalog: service_default_catalog(),
            window_start: service_window_start(),
        },
        Row {
            case: "a create carrying every option container the baseline sends",
            domain: "provisioned-baseline",
            body: baseline_create("provisioned-baseline"),
            catalog: service_default_catalog(),
            window_start: service_window_start(),
        },
        Row {
            case: "a create that asks for a catalog integration",
            domain: "provisioned-catalog",
            body: json!({
                "CatalogOptions": {
                    "Enabled": true,
                    "Catalog": { "ServiceManagedS3Tables": {} },
                },
            }),
            catalog: json!({
                "Enabled": true,
                "Catalog": { "ServiceManagedS3Tables": {} },
            }),
            window_start: service_window_start(),
        },
        Row {
            case: "a create that names the first hour of the day as its window",
            domain: "provisioned-window-low",
            body: json!({
                "OffPeakWindowOptions": {
                    "OffPeakWindow": { "WindowStartTime": { "Hours": 0, "Minutes": 0 } },
                },
            }),
            catalog: service_default_catalog(),
            window_start: (0, 0),
        },
        Row {
            case: "a create that names the last hour and minute of the day as its window",
            domain: "provisioned-window-high",
            body: json!({
                "OffPeakWindowOptions": {
                    "OffPeakWindow": { "WindowStartTime": { "Hours": 23, "Minutes": 59 } },
                },
            }),
            catalog: service_default_catalog(),
            window_start: (23, 59),
        },
    ]
}

/// The window start a `DomainStatus`-shaped `OffPeakWindowOptions` container reports, as
/// `(Hours, Minutes)` — `None` for a container that reports no start time at all.
fn window_start(options: &Value) -> Option<(i64, i64)> {
    let start = &options["OffPeakWindow"]["WindowStartTime"];
    Some((start["Hours"].as_i64()?, start["Minutes"].as_i64()?))
}

/// Hold one reader's answer against the row: the two containers the service provisioned the
/// domain with, read off a `DomainStatus` (`wrapped` false) or off a `DomainConfig`, where
/// each container sits inside its own `*Status` (`wrapped` true).
fn assert_reports(row: &Row, reader: &str, body: &Value, wrapped: bool) {
    let case = row.case;
    let (catalog, off_peak) = if wrapped {
        (
            &body["CatalogOptions"]["Options"],
            &body["OffPeakWindowOptions"]["Options"],
        )
    } else {
        (&body["CatalogOptions"], &body["OffPeakWindowOptions"])
    };
    assert_eq!(
        catalog, &row.catalog,
        "case {case:?} ({reader}): expected the catalog integration the domain holds {:?}, got \
         {catalog:?}",
        row.catalog
    );
    let reported = window_start(off_peak);
    assert_eq!(
        reported,
        Some(row.window_start),
        "case {case:?} ({reader}): expected the off-peak window start the domain holds {:?}, got \
         {reported:?} from {off_peak:?}",
        row.window_start
    );
    if wrapped {
        for option in ["CatalogOptions", "OffPeakWindowOptions"] {
            let version = body[option]["Status"]["UpdateVersion"].as_u64();
            assert!(
                version.is_some_and(|version| version >= 1),
                "case {case:?} ({reader}, {option}): expected the option's own revision, got {:?}",
                body[option]["Status"]
            );
        }
    }
}

/// RULE 1: every descriptor of a provisioned domain reports the containers the service
/// provisioned it with, and RULE 2: the `UpdateDomainConfig` that accepts a further change
/// reports that change accepted and not yet begun.
#[tokio::test]
async fn every_domain_reader_reports_the_configuration_the_service_provisioned() {
    let emulator = Emulator::new();

    for row in rows() {
        let case = row.case;
        let mut body = row.body.clone();
        body["DomainName"] = json!(row.domain);
        let created = emulator.create(body).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateDomain, got {} with {:?}",
            created.status, created.body
        );
        assert_reports(&row, "CreateDomain", &created.body["DomainStatus"], false);

        let described = emulator.describe(row.domain).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected 200 from DescribeDomain, got {} with {:?}",
            described.status, described.body
        );
        assert_reports(&row, "DescribeDomain", &described.body["DomainStatus"], false);

        let listed = describe_domains(&emulator, &[row.domain]).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected 200 from DescribeDomains, got {} with {:?}",
            listed.status, listed.body
        );
        assert_reports(
            &row,
            "DescribeDomains",
            &listed.body["DomainStatusList"][0],
            false,
        );

        let configured = emulator.describe_config(row.domain).await;
        assert_eq!(
            configured.status, 200,
            "case {case:?}: expected 200 from DescribeDomainConfig, got {} with {:?}",
            configured.status, configured.body
        );
        assert_reports(
            &row,
            "DescribeDomainConfig",
            &configured.body["DomainConfig"],
            true,
        );

        // A further change is applied to a SETTLED domain — the condition a client polls for,
        // never a fixed wait — and it names neither container, so the answer it carries
        // reports the two the service provisioned, unchanged.
        settled_domain(&emulator, row.domain).await;
        let updated = emulator
            .update_config(
                row.domain,
                json!({ "SnapshotOptions": { "AutomatedSnapshotStartHour": 4 } }),
            )
            .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected 200 from UpdateDomainConfig, got {} with {:?}",
            updated.status, updated.body
        );
        assert_reports(
            &row,
            "UpdateDomainConfig",
            &updated.body["DomainConfig"],
            true,
        );

        // And the change that answer carries is the change this call ACCEPTED, which the
        // service has not begun applying.
        let accepted = updated.body["DomainConfig"]["ChangeProgressDetails"].clone();
        assert_eq!(
            accepted["ConfigChangeStatus"].as_str(),
            Some(CONFIG_CHANGE_PENDING),
            "case {case:?} (UpdateDomainConfig): expected the change the call accepted, got {accepted:?}"
        );
    }
}
