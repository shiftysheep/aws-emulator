// SPDX-License-Identifier: CC0-1.0

//! How the MSK configuration family answers a reference to a configuration that
//! is GONE, driven end to end over the wire through the same `MultiServiceRouter`
//! the emulator serves from (the shared `kafka_harness`).
//!
//! Two rules, both about which of the service's two answers a reference that does
//! not resolve earns, asserted over tables rather than one recorded request:
//!
//! 1. An ARN this endpoint minted and retired whose NAME a newer configuration
//!    now holds has been SUPERSEDED: it names a resource that was replaced, so
//!    every operation that ADDRESSES a configuration by `Arn` answers HTTP 404
//!    `NotFoundException` with the service's fixed not-found sentence. While the
//!    name it held is still free the same ARN is merely absent from the ARN-keyed
//!    store, which is the family's unresolvable-reference HTTP 400
//!    `BadRequestException`. So a client that retires a handle on "gone" and
//!    raises a caller error on "bad input" does the right one of the two.
//! 2. `ListConfigurationRevisions` is the one operation of the family that
//!    reports the configuration whose history was asked for as a missing
//!    resource for EVERY `Arn` it cannot resolve — superseded or merely absent —
//!    while on the SAME ARN the readers and the update answer the bad request.
//!
//! The rows differ along what the rules generalise over: which operation answers,
//! how many revisions the retired configuration held, what the re-creating
//! request carries, the signing region, and — for the second rule — every way an
//! `Arn` can resolve to nothing.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::kafka_harness::{
    assert_configuration_arn_resolves_to_nothing, assert_configuration_reference_is_gone, pct,
    ConfigurationRequest, Emulator, Reply, ACCOUNT, REGION,
};

/// How long the polls below wait for a removal the clock owes to fall due, and how
/// often they look again. Generous against the span this service owes that
/// transition, so neither says anything about how fast the host runs.
const REMOVAL_DEADLINE: Duration = Duration::from_secs(60);
/// See [`REMOVAL_DEADLINE`].
const REMOVAL_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Every operation that ADDRESSES one configuration by `Arn`, as
/// `(name, method, uri suffix, body)` — each bound as the model binds it under
/// `/v1/configurations/{Arn}`
/// (`smithy_query(query="digest")`: DescribeConfiguration `GET`,
/// DescribeConfigurationRevision `GET .../revisions/{Revision}`,
/// UpdateConfiguration `PUT`, DeleteConfiguration `DELETE`).
fn addressing_operations() -> Vec<(&'static str, &'static str, &'static str, Option<Value>)> {
    vec![
        ("DescribeConfiguration", "GET", "", None),
        ("DescribeConfigurationRevision", "GET", "/revisions/1", None),
        (
            "UpdateConfiguration",
            "PUT",
            "",
            Some(json!({
                "serverProperties": ::aws_smithy_types::base64::encode(b"num.partitions=7\n"),
            })),
        ),
        ("DeleteConfiguration", "DELETE", "", None),
    ]
}

/// `ListConfigurationRevisions`, which the model binds to
/// `GET /v1/configurations/{Arn}/revisions`.
const REVISION_LISTING: (&str, &str, &str, Option<Value>) =
    ("ListConfigurationRevisions", "GET", "/revisions", None);

/// Call one operation of the family on `arn` at `region`'s endpoint.
async fn call(
    emulator: &Emulator,
    region: &str,
    operation: &(&str, &str, &str, Option<Value>),
    arn: &str,
) -> Reply {
    let (_, method, suffix, body) = operation;
    emulator
        .call_in(
            region,
            method,
            &format!("/v1/configurations/{}{suffix}", pct(arn)),
            body.clone(),
        )
        .await
}

/// `DescribeConfiguration` as an endpoint for `region` serves it.
async fn describe_in(emulator: &Emulator, region: &str, arn: &str) -> Reply {
    emulator
        .call_in(
            region,
            "GET",
            &format!("/v1/configurations/{}", pct(arn)),
            None,
        )
        .await
}

/// Delete the configuration `arn` names at `region`'s endpoint and wait until that
/// endpoint no longer resolves it.
///
/// `DeleteConfiguration` is asynchronous: it answers `DELETING` and the
/// configuration stays resolvable until the clock owes its removal, so this waits
/// for the CONDITION — the reader no longer serving the ARN — rather than for a
/// span.
async fn delete_and_wait_until_gone(emulator: &Emulator, region: &str, arn: &str, case: &str) {
    let accepted = emulator
        .call_in(
            region,
            "DELETE",
            &format!("/v1/configurations/{}", pct(arn)),
            None,
        )
        .await;
    assert_eq!(
        accepted.status, 200,
        "case {case}: expected DeleteConfiguration to be accepted, got {} {}",
        accepted.status, accepted.body
    );
    let deadline = Instant::now() + REMOVAL_DEADLINE;
    loop {
        let read = describe_in(emulator, region, arn).await;
        if read.status != 200 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the deleted configuration never stopped resolving, last read {} {}",
            read.status,
            read.body
        );
        std::thread::sleep(REMOVAL_POLL_INTERVAL);
    }
}

/// One row of the supersession table: how many revisions the configuration that
/// gets retired holds, and what the request that takes its name over carries.
struct Reuse {
    case: &'static str,
    /// Bodies the create's revision 1 is followed by, so the retired
    /// configuration's history length varies between rows.
    extra_revisions: Vec<Vec<u8>>,
    /// The description the RE-CREATING request carries, so the new holder of the
    /// name differs from the old one in more than its ARN.
    description: Option<&'static str>,
    kafka_versions: Vec<&'static str>,
}

/// The rows: a configuration retired on its first revision and ones retired with a
/// longer history, re-created by a request carrying nothing optional, a
/// description, and several Kafka versions.
fn reuse_rows() -> Vec<Reuse> {
    vec![
        Reuse {
            case: "one-revision",
            extra_revisions: Vec::new(),
            description: None,
            kafka_versions: Vec::new(),
        },
        Reuse {
            case: "two-revisions",
            extra_revisions: vec![b"message.max.bytes=2097164\n".to_vec()],
            description: Some("the second taker of the name"),
            kafka_versions: vec!["3.6.0"],
        },
        Reuse {
            case: "five-revisions",
            extra_revisions: vec![
                b"num.partitions=2\n".to_vec(),
                b"num.partitions=3\n".to_vec(),
                b"num.partitions=4\n".to_vec(),
                b"num.partitions=5\n".to_vec(),
            ],
            description: Some("héllo — ünicode"),
            kafka_versions: vec!["3.4.0", "3.5.1", "3.6.0"],
        },
    ]
}

/// RULE: a configuration ARN this endpoint retired whose NAME a newer
/// configuration now holds names a resource that was replaced, so every operation
/// that addresses a configuration by `Arn` answers it as a missing resource (404)
/// — while the same ARN, before that name was taken over, is the family's
/// unresolvable-reference bad request (400).
#[tokio::test]
async fn a_superseded_configuration_arn_is_answered_as_a_missing_resource() {
    let emulator = Emulator::new();

    for row in reuse_rows() {
        let name = format!("superseded-{}", row.case);
        let retired = emulator
            .create_configuration_row_ok_in(
                REGION,
                &ConfigurationRequest {
                    extra_revisions: row.extra_revisions.clone(),
                    ..ConfigurationRequest::named(&name)
                },
            )
            .await;
        delete_and_wait_until_gone(&emulator, REGION, &retired, row.case).await;

        // BEFORE the name is taken over the ARN is merely absent from the
        // ARN-keyed store, which every addressing operation reports as the
        // reference the request got wrong.
        for operation in addressing_operations() {
            let reply = call(&emulator, REGION, &operation, &retired).await;
            assert_configuration_arn_resolves_to_nothing(
                &reply,
                &format!("{}/before-reuse/{}", row.case, operation.0),
                &retired,
                REGION,
            );
        }

        // The name is free, so a create takes it over: a DIFFERENT resource, with
        // its own ARN and its own revision history.
        let successor = emulator
            .create_configuration_row_ok_in(
                REGION,
                &ConfigurationRequest {
                    description: row.description.map(str::to_string),
                    kafka_versions: row
                        .kafka_versions
                        .iter()
                        .map(|version| (*version).to_string())
                        .collect(),
                    server_properties: b"num.partitions=5\nlog.retention.hours=12\n".to_vec(),
                    ..ConfigurationRequest::named(&name)
                },
            )
            .await;
        assert_ne!(
            successor, retired,
            "case {}: the re-created configuration must get its own ARN",
            row.case
        );

        // AFTER the takeover the retired ARN names a resource that was replaced.
        for operation in addressing_operations() {
            let reply = call(&emulator, REGION, &operation, &retired).await;
            assert_configuration_reference_is_gone(
                &reply,
                &format!("{}/after-reuse/{}", row.case, operation.0),
                &retired,
                REGION,
            );
        }

        // Nothing above touched the configuration that now holds the name: it is
        // served, on its own first revision, and its own revisions still list.
        let described = emulator.describe_configuration(&successor).await;
        assert_eq!(
            (
                described.status,
                described.at("/latestRevision/revision").as_i64()
            ),
            (200, Some(1)),
            "case {}: the successor must be served on revision 1, got {} {}",
            row.case,
            described.status,
            described.body
        );
        let listed = call(&emulator, REGION, &REVISION_LISTING, &successor).await;
        assert_eq!(
            (listed.status, listed.at("/revisions").as_array().map(Vec::len)),
            (200, Some(1)),
            "case {}: the successor's own revisions must list, got {} {}",
            row.case,
            listed.status,
            listed.body
        );
    }
}

/// RULE: supersession is read off the registry's own record of what it HELD, so an
/// ARN this endpoint never minted is never superseded — however much it looks like
/// one, including an ARN whose name segment is the name of a configuration this
/// endpoint serves right now.
#[tokio::test]
async fn an_arn_this_endpoint_never_minted_is_not_superseded() {
    let emulator = Emulator::new();

    let held = emulator
        .create_configuration_row_ok_in(REGION, &ConfigurationRequest::named("still-held"))
        .await;

    // Each row is an ARN this registry never minted: one spelling out the NAME of
    // the configuration above with a different id segment, one naming a name
    // nothing was ever created under, and the held ARN carried into another
    // account.
    let rows: Vec<(&str, String)> = vec![
        (
            "the held name with another id segment",
            format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:configuration/still-held/\
                 11111111-2222-4333-8444-555555555555-9"
            ),
        ),
        (
            "a name nothing was created under",
            format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:configuration/never-minted/\
                 11111111-2222-4333-8444-555555555555-1"
            ),
        ),
        ("another account", held.replace(ACCOUNT, "123456789012")),
    ];

    for (case, arn) in &rows {
        for operation in addressing_operations() {
            let reply = call(&emulator, REGION, &operation, arn).await;
            assert_configuration_arn_resolves_to_nothing(
                &reply,
                &format!("{case}/{}", operation.0),
                arn,
                REGION,
            );
        }
    }

    // The control: the configuration this endpoint holds is still served.
    let described = emulator.describe_configuration(&held).await;
    assert_eq!(
        described.status, 200,
        "case control: the held configuration must still be served, got {} {}",
        described.status, described.body
    );
}

/// RULE: a retired ARN is superseded only in the Region that minted it and only
/// while its name really belongs to another configuration, and the rule holds
/// whichever Region's endpoint answers.
#[tokio::test]
async fn supersession_is_scoped_to_the_region_that_held_the_name() {
    let emulator = Emulator::new();

    // Each Region mints, retires and re-creates the SAME configuration name, so a
    // Region answering from another Region's removals would be caught.
    for region in [REGION, "eu-central-1", "ap-southeast-2"] {
        let retired = emulator
            .create_configuration_row_ok_in(region, &ConfigurationRequest::named("regional-reuse"))
            .await;
        delete_and_wait_until_gone(&emulator, region, &retired, region).await;
        let successor = emulator
            .create_configuration_row_ok_in(region, &ConfigurationRequest::named("regional-reuse"))
            .await;
        assert_ne!(
            successor, retired,
            "case {region}: the re-created configuration must get its own ARN"
        );

        let reply = describe_in(&emulator, region, &retired).await;
        assert_configuration_reference_is_gone(
            &reply,
            &format!("{region}/superseded-here"),
            &retired,
            region,
        );
    }
}

/// RULE: `ListConfigurationRevisions` reports the configuration whose history was
/// asked for as a MISSING RESOURCE for every `Arn` it cannot resolve, while on the
/// SAME ARN the readers and the update answer the unresolvable-reference bad
/// request — the per-operation split, over every way an `Arn` resolves to nothing.
#[tokio::test]
async fn the_revision_listing_reports_an_unresolvable_arn_as_a_missing_resource() {
    let emulator = Emulator::new();

    let held = emulator
        .create_configuration_row_ok_in(REGION, &ConfigurationRequest::named("listed-here"))
        .await;
    let retired = emulator
        .create_configuration_row_ok_in(
            REGION,
            &ConfigurationRequest {
                extra_revisions: vec![b"message.max.bytes=2097164\n".to_vec()],
                ..ConfigurationRequest::named("listed-then-deleted")
            },
        )
        .await;
    // Revision 2 lists while the configuration is held, so the refusal below is
    // the delete's doing rather than a listing that never worked.
    let before = call(&emulator, REGION, &REVISION_LISTING, &retired).await;
    assert_eq!(
        (before.status, before.at("/revisions").as_array().map(Vec::len)),
        (200, Some(2)),
        "case held: the stored history must list, got {} {}",
        before.status,
        before.body
    );
    delete_and_wait_until_gone(&emulator, REGION, &retired, "listed-then-deleted").await;

    // Every way an `Arn` of this endpoint's region can resolve to nothing.
    let rows: Vec<(&str, String)> = vec![
        ("deleted-and-gone", retired.clone()),
        (
            "never-minted",
            format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:configuration/never-minted/\
                 11111111-2222-4333-8444-555555555555-1"
            ),
        ),
        ("another-account", held.replace(ACCOUNT, "123456789012")),
        (
            "another-service-namespace",
            held.replace(":kafka:", ":kafka-cluster:"),
        ),
        (
            "another-resource-kind",
            format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/a-cluster/\
                 11111111-2222-4333-8444-555555555555-2"
            ),
        ),
        ("not-an-arn", "not-an-arn".to_string()),
        ("truncated-arn", "arn:aws:kafka".to_string()),
    ];

    for (case, arn) in &rows {
        let listed = call(&emulator, REGION, &REVISION_LISTING, arn).await;
        assert_configuration_reference_is_gone(
            &listed,
            &format!("{case}/ListConfigurationRevisions"),
            arn,
            REGION,
        );
        // The same ARN, on the operations that ADDRESS a configuration: the bad
        // request, because none of these ARNs has had a name taken over.
        for operation in addressing_operations() {
            let reply = call(&emulator, REGION, &operation, arn).await;
            assert_configuration_arn_resolves_to_nothing(
                &reply,
                &format!("{case}/{}", operation.0),
                arn,
                REGION,
            );
        }
    }

    // The control: the held configuration's own revisions still list.
    let listed = call(&emulator, REGION, &REVISION_LISTING, &held).await;
    assert_eq!(
        (listed.status, listed.at("/revisions").as_array().map(Vec::len)),
        (200, Some(1)),
        "case control: the held configuration's revisions must list, got {} {}",
        listed.status,
        listed.body
    );
}
