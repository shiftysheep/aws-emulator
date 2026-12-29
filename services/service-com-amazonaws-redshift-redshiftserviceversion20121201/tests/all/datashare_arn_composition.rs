// SPDX-License-Identifier: CC0-1.0

//! The SCOPE a datashare's ARN is written in: the partition, the Region and the
//! account of the namespace that PRODUCES the share.
//!
//! The rule, rather than one recorded request: a datashare is an object of the
//! producer namespace, so the ARN it is published under is written in that
//! namespace's own scope — every one of its partition, Region and account read
//! off the producing namespace's ARN, never off the identity of the account that
//! asked or of the Region the call was signed for — under this API's datashare
//! resource type, naming the producer's namespace token and then the share's own
//! name. That ARN is the handle every later datashare call carries
//! (`DescribeDataShares`, `AuthorizeDataShare` and the other four writes all take
//! a `DataShareArn`), which is what the round trip at the end of each end-to-end
//! case drives.
//!
//! The first table drives the composition itself over producer namespaces of
//! every form the two control planes publish — both resource spellings
//! (`namespace:` and `namespace/`), three partitions, several Regions and
//! accounts — and over share names of the forms a datashare carries. The second
//! drives it END TO END over the awsQuery wire: a cluster created in one Region,
//! registered with a Data Catalog consumer from ANOTHER, whose share must still
//! be published in the cluster namespace's Region rather than the caller's.
//!
//! The clock is advanced rather than waited on, so no case here depends on how
//! fast the host runs.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::Emulator;
use crate::namespace_registration::{provisioned, register, settle};
use crate::namespace_registration_data_shares::{only_share, value};

/// One row of the composition table: the producer namespace's ARN, the share's
/// name, and the ARN the share must be published under.
struct Row {
    case: &'static str,
    producer_arn: &'static str,
    name: &'static str,
    expected: &'static str,
}

/// The composition rule, over every form of producer namespace ARN and share
/// name.
///
/// The rows differ along what the rule generalises over: the partition, the
/// Region and the account the producing namespace belongs to, which control
/// plane published it (the provisioned arm writes `namespace:<token>`, Amazon
/// Redshift Serverless writes `namespace/<token>`), and the form of the share's
/// own name.
#[test]
fn a_datashare_is_published_in_the_scope_of_the_namespace_that_produces_it() {
    let rows = [
        Row {
            case: "a provisioned cluster's namespace",
            producer_arn: "arn:aws:redshift:us-west-2:000000000000:namespace:3fd3f0cf-11bd-4fd0-9c4b-1c0f2c4b1a4f",
            name: "sales",
            expected: "arn:aws:redshift:us-west-2:000000000000:datashare:3fd3f0cf-11bd-4fd0-9c4b-1c0f2c4b1a4f/sales",
        },
        Row {
            case: "a namespace of another account, in another Region",
            producer_arn: "arn:aws:redshift:eu-central-1:111122223333:namespace:8c3f6a21-0d44-4b7e-9a10-72f0b6f3d511",
            name: "marketing_share",
            expected: "arn:aws:redshift:eu-central-1:111122223333:datashare:8c3f6a21-0d44-4b7e-9a10-72f0b6f3d511/marketing_share",
        },
        Row {
            case: "a serverless namespace, whose resource is spelled with a slash",
            producer_arn: "arn:aws:redshift-serverless:ap-southeast-2:444455556666:namespace/9a4e7b02-5f61-4c88-b2d3-18ab5c9e7d40",
            name: "orders-2026",
            expected: "arn:aws:redshift:ap-southeast-2:444455556666:datashare:9a4e7b02-5f61-4c88-b2d3-18ab5c9e7d40/orders-2026",
        },
        Row {
            case: "a namespace in the China partition",
            producer_arn: "arn:aws-cn:redshift:cn-north-1:222233334444:namespace:5b1d8e33-7c02-4a95-8f6b-0c47d2a91e68",
            name: "finance",
            expected: "arn:aws-cn:redshift:cn-north-1:222233334444:datashare:5b1d8e33-7c02-4a95-8f6b-0c47d2a91e68/finance",
        },
        Row {
            case: "a serverless namespace in the GovCloud partition",
            producer_arn: "arn:aws-us-gov:redshift-serverless:us-gov-west-1:777788889999:namespace/6e2a1c90-3b85-4d27-9ec4-5a83f1b02d77",
            name: "audit_2026_q1",
            expected: "arn:aws-us-gov:redshift:us-gov-west-1:777788889999:datashare:6e2a1c90-3b85-4d27-9ec4-5a83f1b02d77/audit_2026_q1",
        },
    ];

    for row in &rows {
        let published = state::data_share_arn(row.producer_arn, row.name);
        assert_eq!(
            published, row.expected,
            "case {}: expected {:?}, got {published:?}",
            row.case, row.expected
        );
    }

    // And the datashare one namespace registration mints, whose name this
    // service mints itself rather than taking it from a caller: it is written in
    // exactly the same scope, under the same resource type and the same producer
    // namespace token.
    for row in &rows {
        let published = state::namespace_data_share_arn(row.producer_arn);
        let scope = row
            .expected
            .rsplit_once('/')
            .map(|(scope, _name)| format!("{scope}/"))
            .unwrap_or_default();
        assert!(
            published.starts_with(&scope),
            "case {}: expected the registration's own share under {scope:?}, got {published:?}",
            row.case
        );
        assert!(
            published.len() > scope.len(),
            "case {}: expected the registration's own share to carry a name, got {published:?}",
            row.case
        );
    }
}

/// A producer that is no ARN at all names no scope, so the share stays in this
/// emulator's own account and partition rather than in a scope read out of a
/// value that holds none.
#[test]
fn a_producer_that_names_no_scope_leaves_the_share_in_this_account() {
    let cases = [
        ("a bare namespace name", "a-namespace-name"),
        ("an ARN cut short of its resource", "arn:aws:redshift:us-west-2"),
        ("a value introduced by something else", "urn:aws:redshift:us-west-2:111122223333:namespace:9a4e7b02"),
    ];
    for (case, producer) in cases {
        let published = state::data_share_arn(producer, "sales");
        let own_account = format!(":{}:", ::engine::emulator_account_id());
        assert!(
            published.starts_with("arn:aws:redshift:"),
            "case {case}: expected a datashare ARN of this emulator's own partition, got {published:?}"
        );
        assert!(
            published.contains(&own_account),
            "case {case}: expected the share to stay in this account ({own_account}), got {published:?}"
        );
        assert!(
            published.contains(":datashare:") && published.ends_with("/sales"),
            "case {case}: expected the datashare resource type and the share's name, got {published:?}"
        );
    }
}

/// Create a cluster in `region`, leave it long enough to be available, and
/// answer the namespace ARN that cluster publishes.
async fn available_namespace_in(
    emulator: &Emulator,
    region: &str,
    cluster_identifier: &str,
) -> String {
    let created = emulator
        .call_in_region(
            region,
            "CreateCluster",
            &[
                ("ClusterIdentifier", cluster_identifier),
                ("NodeType", "ra3.xlplus"),
                ("MasterUsername", "admin"),
                ("MasterUserPassword", "Probe-Passw0rd"),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case seed {cluster_identifier} in {region}: expected 200, got {} with body {}",
        created.status, created.body
    );
    settle(emulator);
    let namespace = created.text("ClusterNamespaceArn").unwrap_or_default();
    assert!(
        !namespace.is_empty(),
        "case seed {cluster_identifier} in {region}: expected a namespace ARN, got body {}",
        created.body
    );
    namespace
}

/// End to end over the wire: the datashare a namespace registration mints is
/// published in the REGISTERED NAMESPACE's scope, whatever Region the caller
/// reads it from, and the ARN that read publishes is the handle a later read of
/// that one share resolves.
///
/// The rows differ along the Region the producing cluster was created in and the
/// consumer account its namespace is registered to.
#[tokio::test]
async fn the_registration_datashare_is_published_in_the_registered_namespaces_scope() {
    let emulator = Emulator::new();

    let cases = [
        ("a cluster of this Region", "us-west-2", "111122223333"),
        ("a cluster of another Region", "eu-central-1", "444455556666"),
        (
            "a cluster of a third Region, registered to this account",
            "ap-southeast-2",
            "000000000000",
        ),
    ];

    for (index, (case, region, consumer)) in cases.iter().enumerate() {
        let cluster_identifier = format!("dsarn-{index}");
        let producer_arn = available_namespace_in(&emulator, region, &cluster_identifier).await;
        // Registered and read from the DEFAULT Region, so what decides the
        // share's scope can only be the namespace's own.
        let registered = register(&emulator, &provisioned(&cluster_identifier), consumer).await;
        assert_eq!(
            registered.status, 200,
            "case {case}: expected the registration to answer 200, got {} with body {}",
            registered.status, registered.body
        );
        settle(&emulator);

        let produced = emulator
            .call(
                "DescribeDataSharesForProducer",
                &[("ProducerArn", &producer_arn)],
            )
            .await;
        let share = only_share(case, &produced, &producer_arn);
        let published = value(&share, "DataShareArn").unwrap_or_default();

        // Field for field against the producing namespace's own ARN: same
        // partition, same Region, same account; this API's datashare resource
        // type; and the namespace's own token in front of the share's name.
        let namespace_fields: Vec<&str> = producer_arn.splitn(6, ':').collect();
        let share_fields: Vec<&str> = published.splitn(6, ':').collect();
        assert_eq!(
            share_fields.len(),
            6,
            "case {case}: expected an ARN of six fields, got {published:?}"
        );
        for (field, position) in [("partition", 1usize), ("Region", 3), ("account", 4)] {
            assert_eq!(
                share_fields.get(position),
                namespace_fields.get(position),
                "case {case}: expected the share's {field} to be the namespace's {:?}, got {:?} in {published:?}",
                namespace_fields.get(position),
                share_fields.get(position)
            );
        }
        let token = namespace_fields[5]
            .strip_prefix("namespace:")
            .or_else(|| namespace_fields[5].strip_prefix("namespace/"))
            .unwrap_or_default();
        assert!(
            !token.is_empty(),
            "case {case}: expected the namespace ARN to carry a token, got {producer_arn:?}"
        );
        assert!(
            share_fields[5].starts_with(&format!("datashare:{token}/")),
            "case {case}: expected the share's resource to name the producer namespace {token:?}, got {:?}",
            share_fields[5]
        );
        assert_eq!(
            published,
            state::namespace_data_share_arn(&producer_arn),
            "case {case}: expected the ARN the registration rule mints"
        );

        // And that ARN is the handle: the read by it resolves this one share.
        let by_arn = emulator
            .call("DescribeDataShares", &[("DataShareArn", &published)])
            .await;
        assert_eq!(
            value(
                &only_share(
                    &format!("{case}, read by its ARN"),
                    &by_arn,
                    &producer_arn
                ),
                "DataShareArn"
            ),
            Some(published.clone()),
            "case {case}: expected the read by ARN to resolve the share the producer read published"
        );
    }
}
