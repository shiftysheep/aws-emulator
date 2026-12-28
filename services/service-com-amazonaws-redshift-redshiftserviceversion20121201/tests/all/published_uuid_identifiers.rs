// SPDX-License-Identifier: CC0-1.0

//! Every identifier this service publishes in a position Amazon Redshift fills
//! with a UUID IS a UUID, end to end over the awsQuery wire.
//!
//! Every case drives a real HTTP request through the same `MultiServiceRouter`
//! the production router builds (the harness is shared with
//! [`crate::cluster_lifecycle`]), so each assertion covers the whole walk:
//! form-urlencoded deserialize -> handler -> XML serialize.
//!
//! The RULE the tables assert, rather than one recorded value: a value published
//! where the service publishes a UUID — a cluster's namespace identifier, the
//! producer-namespace segment of a datashare ARN, a reserved node offering, a
//! usage limit, the correlation id a response reports — is a syntactically valid
//! UUID, five lowercase-hex groups of 8-4-4-4-12 whose version and variant
//! nibbles are set, and not hexadecimal grouped to look like one. A client
//! parses such a value, matches it against an ARN pattern or keeps it in a UUID
//! column, so a group of hex that carries no version and no variant is not
//! interchangeable with what AWS published.
//!
//! The rows differ along what the rule generalises over: which operation
//! publishes the value, whether the value is content-addressed from a resource's
//! identity (a namespace, an offering) or minted per call (a usage limit, a
//! request id), and — for the resource-addressed ones — which resource it names.
//!
//! The clock is advanced rather than waited on, so nothing here depends on how
//! fast the host runs.

use crate::cluster_lifecycle::{all_text, element_blocks, Answer, Emulator};
use crate::namespace_registration::{provisioned, register, settle};
use crate::namespace_registration_data_shares::{available_namespace, shares, value};

/// The character count of each group of the form, in order.
const GROUPS: [usize; 5] = [8, 4, 4, 4, 12];

/// The version nibble — the first character of the third group — of a UUID drawn
/// at random, which is what a control plane mints an identifier of a resource it
/// creates as.
const VERSION_NIBBLE: char = '4';

/// The variant nibbles — the first character of the fourth group — a UUID of the
/// RFC 4122 variant is written with.
const VARIANT_NIBBLES: [char; 4] = ['8', '9', 'a', 'b'];

/// Why `candidate` is not a UUID, or `None` when it is one.
fn uuid_problem(candidate: &str) -> Option<String> {
    let groups: Vec<&str> = candidate.split('-').collect();
    if groups.len() != GROUPS.len()
        || groups
            .iter()
            .zip(GROUPS)
            .any(|(group, width)| group.len() != width)
    {
        return Some(format!("expected groups of {GROUPS:?} characters"));
    }
    if !candidate
        .chars()
        .all(|character| character == '-' || character.is_ascii_digit() || ('a'..='f').contains(&character))
    {
        return Some("expected lowercase hexadecimal characters".to_string());
    }
    let version = groups[2].chars().next().unwrap_or_default();
    if version != VERSION_NIBBLE {
        return Some(format!(
            "expected the version nibble {VERSION_NIBBLE:?}, got {version:?}"
        ));
    }
    let variant = groups[3].chars().next().unwrap_or_default();
    if !VARIANT_NIBBLES.contains(&variant) {
        return Some(format!(
            "expected one of the variant nibbles {VARIANT_NIBBLES:?}, got {variant:?}"
        ));
    }
    None
}

/// Hold one published value to the form a UUID is written in.
fn assert_uuid(case: &str, candidate: &str) {
    assert!(
        uuid_problem(candidate).is_none(),
        "case {case}: expected a UUID, got {candidate:?} ({})",
        uuid_problem(candidate).unwrap_or_default()
    );
}

/// The six fields of an ARN: `arn`, the partition, the service, the Region, the
/// account and the resource field, which is the only one that may carry a colon
/// of its own.
fn arn_fields(arn: &str) -> Vec<&str> {
    arn.splitn(6, ':').collect()
}

/// The resource field of `arn` behind `prefix` — the identifier a
/// `<type>:<identifier>` resource field names — asserting the ARN is written the
/// way this service writes one.
fn resource_identifier(case: &str, arn: &str, prefix: &str) -> String {
    let fields = arn_fields(arn);
    assert_eq!(
        fields.len(),
        6,
        "case {case}: expected the six fields of an ARN, got {arn:?}"
    );
    assert_eq!(
        (fields[0], fields[2]),
        ("arn", "redshift"),
        "case {case}: expected an Amazon Redshift ARN, got {arn:?}"
    );
    let Some(identifier) = fields[5].strip_prefix(prefix) else {
        panic!("case {case}: expected a {prefix:?} resource field, got {arn:?}");
    };
    identifier.to_string()
}

/// Read the datashares the namespace `producer_arn` produces.
async fn for_producer(emulator: &Emulator, producer_arn: &str) -> Answer {
    emulator
        .call(
            "DescribeDataSharesForProducer",
            &[("ProducerArn", producer_arn)],
        )
        .await
}

/// A cluster's namespace identifier is a UUID, whichever cluster it belongs to,
/// and the same one every read of that cluster reports.
#[tokio::test]
async fn a_cluster_publishes_its_namespace_as_a_uuid() {
    let emulator = Emulator::new();

    // The rows differ along the cluster the namespace belongs to: the identifier
    // the namespace is derived from varies in length and in the characters it
    // carries, and none of that may change the FORM of the value published.
    let cases: [(&str, &str); 4] = [
        ("a short cluster identifier", "uu1"),
        ("a cluster identifier with digits", "uuid-cluster-42"),
        ("a cluster identifier with hyphens", "a-b-c-d-e-f-cluster"),
        (
            "a long cluster identifier",
            "uuid-identifiers-cluster-with-a-long-name-0123456789",
        ),
    ];

    for (case, cluster_identifier) in cases {
        let namespace_arn = available_namespace(&emulator, cluster_identifier).await;
        let identifier = resource_identifier(case, &namespace_arn, "namespace:");
        assert_uuid(case, &identifier);

        // The namespace identifies the cluster's DATA, so every later read of the
        // cluster reports the same one: a client that correlated on it still
        // resolves it.
        let described = emulator
            .call(
                "DescribeClusters",
                &[("ClusterIdentifier", cluster_identifier)],
            )
            .await;
        assert_eq!(
            described.text("ClusterNamespaceArn").as_deref(),
            Some(namespace_arn.as_str()),
            "case {case}: expected the read to report the namespace the create did, got body {}",
            described.body
        );
    }
}

/// The datashare a namespace registration creates is published under an ARN made
/// of the producer namespace's own partition, Region, account and identifier —
/// the UUID the control plane that owns the namespace publishes — and the
/// datashare's own name.
#[tokio::test]
async fn a_producer_datashare_arn_names_the_namespace_uuid_and_the_share() {
    let emulator = Emulator::new();

    // The rows differ along the namespace that produces the datashare and the
    // consumer account it is registered to.
    let cases: [(&str, &str, &str); 3] = [
        ("one namespace", "uuid-share-one", "111122223333"),
        ("another namespace", "uuid-share-two", "444455556666"),
        (
            "a namespace registered to this account",
            "uuid-share-three",
            "000000000000",
        ),
    ];

    for (case, cluster_identifier, consumer) in cases {
        let producer_arn = available_namespace(&emulator, cluster_identifier).await;
        let namespace_identifier = resource_identifier(case, &producer_arn, "namespace:");

        let registered = register(&emulator, &provisioned(cluster_identifier), consumer).await;
        assert_eq!(
            registered.status, 200,
            "case {case}: expected the registration to answer 200, got {} with body {}",
            registered.status, registered.body
        );
        settle(&emulator);

        let answer = for_producer(&emulator, &producer_arn).await;
        let reported = shares(&answer);
        assert_eq!(
            reported.len(),
            1,
            "case {case}: expected the one datashare the registration created, got body {}",
            answer.body
        );
        let data_share_arn = value(&reported[0], "DataShareArn").unwrap_or_default();

        // Everything before the resource field is the producer namespace's own:
        // the datashare is an object OF that namespace.
        assert_eq!(
            arn_fields(&data_share_arn)[..5],
            arn_fields(&producer_arn)[..5],
            "case {case}: expected the datashare ARN {data_share_arn:?} in the partition, Region \
             and account of {producer_arn:?}"
        );
        let resource = resource_identifier(case, &data_share_arn, "datashare:");
        let (published_namespace, name) = resource
            .split_once('/')
            .unwrap_or_else(|| panic!("case {case}: expected <namespace>/<name>, got {resource:?}"));
        assert_uuid(case, published_namespace);
        assert_eq!(
            published_namespace, namespace_identifier,
            "case {case}: expected the datashare ARN to name the producer namespace the cluster \
             publishes ({namespace_identifier}), got {published_namespace}"
        );
        assert!(
            !name.is_empty(),
            "case {case}: expected the datashare's own name behind the namespace, got \
             {data_share_arn:?}"
        );

        // The ARN is the HANDLE every datashare read and write takes, so it has
        // to resolve to the same share it was published for.
        let by_arn = emulator
            .call("DescribeDataShares", &[("DataShareArn", &data_share_arn)])
            .await;
        assert_eq!(
            (by_arn.status, shares(&by_arn).len()),
            (200, 1),
            "case {case}: expected the published ARN to resolve to its datashare, got {} with \
             body {}",
            by_arn.status,
            by_arn.body
        );
    }
}

/// Every offering of the reserved-node catalog is identified by a UUID.
#[tokio::test]
async fn every_reserved_node_offering_is_identified_by_a_uuid() {
    let emulator = Emulator::new();
    let answer = emulator.call("DescribeReservedNodeOfferings", &[]).await;
    assert_eq!(
        answer.status, 200,
        "case the offering catalog: expected 200, got {} with body {}",
        answer.status, answer.body
    );
    let offerings = all_text(&answer.body, "ReservedNodeOfferingId");
    assert!(
        !offerings.is_empty(),
        "case the offering catalog: expected the catalog to publish offerings, got body {}",
        answer.body
    );
    for (index, offering_id) in offerings.iter().enumerate() {
        assert_uuid(&format!("offering {index} of the catalog"), offering_id);
    }
}

/// An identifier minted PER CALL is a UUID too: a usage limit's own id, and the
/// correlation id a response reports — on the success envelope the framework
/// writes and on the error envelope this service closes.
#[tokio::test]
async fn a_minted_identifier_and_a_request_id_are_uuids() {
    let emulator = Emulator::new();
    let cluster_identifier = "uuid-minted-ids";
    let _ = available_namespace(&emulator, cluster_identifier).await;

    // The rows differ along the feature metered and the amount asked for, so the
    // minted id is read from more than one write.
    let cases: [(&str, &str, &str, &str); 2] = [
        ("a spectrum limit", "spectrum", "data-scanned", "1"),
        (
            "a concurrency-scaling limit",
            "concurrency-scaling",
            "time",
            "120",
        ),
    ];
    let mut minted: Vec<String> = Vec::new();
    for (case, feature_type, limit_type, amount) in cases {
        let created = emulator
            .call(
                "CreateUsageLimit",
                &[
                    ("ClusterIdentifier", cluster_identifier),
                    ("FeatureType", feature_type),
                    ("LimitType", limit_type),
                    ("Amount", amount),
                ],
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case}: expected the usage limit to be created, got {} with body {}",
            created.status, created.body
        );
        let usage_limit_id = created.text("UsageLimitId").unwrap_or_default();
        assert_uuid(case, &usage_limit_id);

        // The id is the handle the limit is read back by, so it resolves.
        let described = emulator
            .call("DescribeUsageLimits", &[("UsageLimitId", &usage_limit_id)])
            .await;
        assert_eq!(
            all_text(&described.body, "UsageLimitId"),
            vec![usage_limit_id.clone()],
            "case {case}: expected the minted id to resolve to its usage limit, got body {}",
            described.body
        );

        // Every response carries its own correlation id, and the success
        // envelope's sits in `ResponseMetadata/RequestId`.
        let metadata = element_blocks(&created.body, "ResponseMetadata");
        let request_id = metadata
            .first()
            .map(|block| all_text(block, "RequestId"))
            .unwrap_or_default();
        assert_eq!(
            request_id.len(),
            1,
            "case {case}: expected one ResponseMetadata/RequestId, got {request_id:?} in body {}",
            created.body
        );
        assert_uuid(&format!("{case}: the success envelope's request id"), &request_id[0]);
        minted.push(usage_limit_id);
    }
    assert_ne!(
        minted[0], minted[1],
        "case two usage limits: expected each write to mint its own id, got {minted:?}"
    );

    // The error envelope closes with a correlation id of the same form: a client
    // correlating a failure reads the same kind of value as on a success.
    let refused = emulator
        .call(
            "ModifyUsageLimit",
            &[
                ("UsageLimitId", "00000000-0000-4000-8000-000000000000"),
                ("Amount", "5"),
            ],
        )
        .await;
    assert!(
        refused.status >= 400,
        "case an unheld usage limit: expected a refusal, got {} with body {}",
        refused.status,
        refused.body
    );
    let request_ids = all_text(&refused.body, "RequestId");
    assert_eq!(
        request_ids.len(),
        1,
        "case an unheld usage limit: expected one RequestId in the error envelope, got \
         {request_ids:?} in body {}",
        refused.body
    );
    assert_uuid("the error envelope's request id", &request_ids[0]);
}
