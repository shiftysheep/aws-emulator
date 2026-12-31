// SPDX-License-Identifier: CC0-1.0

//! How a destination that indexes into an Amazon OpenSearch Service domain has to ADDRESS
//! that domain, over the real `awsJson1_1` wire.
//!
//! The rule under test: a destination configuration of either Amazon OpenSearch Service kind
//! addresses its domain by one of two alternative members — "Specify either this
//! `ClusterEndpoint` or the `DomainARN` field"
//! (`smithy_query(query="shape",shape="AmazonopensearchserviceDestinationConfiguration")`,
//! and the same sentence on `ElasticsearchDestinationConfiguration`) — so a configuration
//! carrying NEITHER names no domain at all and is refused `InvalidArgumentException`
//! (HTTP 400) while the configuration is being submitted, leaving no stream of that name
//! registered; one carrying either is served, and the member it carried is what every later
//! read of the destination reports, with the alternative absent.
//!
//! Each table row is one input the rule generalises over — which of the two kinds declares
//! the pair, which of the two members the configuration names, and what else it carries
//! beside them (buffering hints, a rotation period, a backup mode, a type name, an enabled
//! CloudWatch logging channel) — and the recorded case is one of those rows.
//!
//! The UPDATE path cannot break the rule and is therefore not a row here: an update merges
//! member by member, so it can only ADD an address to the configuration in force, and a
//! stream cannot be switched into or out of a search destination at all
//! (`crate::control_plane_refusal_templates` asserts that switch's own refusal).
//!
//! The last case drives the whole SEQUENCE a client follows: it creates a domain of the
//! owning service mounted on the same engine, waits for that domain to report itself settled,
//! and configures the destination with each address that descriptor published — the cluster
//! endpoint and the domain's own ARN — so the acceptance, what a later read of the stream
//! reports and the refusal are asserted over addresses a client really obtains.
//!
//! The harness is the lifecycle suite's, and the multi-service one of
//! `crate::destination_delivery` for that last case.

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::{
    error_code, error_message, s3_configuration, Emulator, ROLE_ARN,
};

/// What Firehose states over a search destination addressing no domain. Wholly fixed text:
/// the fault is that neither member is there, so there is no value of the request to quote.
const DOMAIN_ADDRESS_REQUIRED: &str =
    "Provide either the Elasticsearch cluster endpoint or domain arn. Must specify cluster \
     endpoint for cross account Elasticsearch cluster.";

/// A domain ARN satisfying the modelled `DomainARN` pattern of both kinds.
const DOMAIN_ARN: &str = "arn:aws:es:us-west-2:000000000000:domain/readings-domain";

/// An endpoint satisfying the modelled `ClusterEndpoint` pattern of both kinds (`^https:`),
/// as the host a domain publishes is handed to Firehose.
const CLUSTER_ENDPOINT: &str =
    "https://search-readings-domain-7h3xample.us-west-2.es.amazonaws.com";

/// The two `CreateDeliveryStream` members a search destination travels at: the current Amazon
/// OpenSearch Service offering and the same offering under its legacy Elasticsearch name.
/// Both declare the `DomainARN` / `ClusterEndpoint` pair with the same sentence, so the rule
/// holds for both.
const SEARCH_MEMBERS: [(&str, &str); 2] = [
    (
        "AmazonopensearchserviceDestinationConfiguration",
        "AmazonopensearchserviceDestinationDescription",
    ),
    (
        "ElasticsearchDestinationConfiguration",
        "ElasticsearchDestinationDescription",
    ),
];

/// A search destination carrying its required members plus `extra`.
fn search_destination(extra: Value) -> Value {
    let mut config = json!({
        "RoleARN": ROLE_ARN,
        "IndexName": "readings",
        "S3Configuration": s3_configuration(),
    });
    if let Some(members) = extra.as_object() {
        for (key, value) in members {
            config[key.as_str()] = value.clone();
        }
    }
    config
}

/// One create the rule judges: the destination member it travels at, the configuration, and
/// the refusal it earns (`None` for a configuration Firehose holds).
struct Case {
    case: String,
    /// The `CreateDeliveryStream` member the destination is declared under.
    member: &'static str,
    config: Value,
    refused: bool,
}

/// The table: for each of the two kinds, the configurations that address no domain and the
/// ones that address it by either member.
fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for (member, _) in SEARCH_MEMBERS {
        let kind = member
            .strip_suffix("DestinationConfiguration")
            .unwrap_or(member);
        for (what, extra, refused) in [
            // --- addressing no domain, whatever else the configuration carries ---
            ("only its required members, addressing no domain", json!({}), true),
            (
                "buffering, rotation and backup mode but no domain address",
                json!({
                    "BufferingHints": { "SizeInMBs": 5, "IntervalInSeconds": 60 },
                    "IndexRotationPeriod": "OneDay",
                    "S3BackupMode": "FailedDocumentsOnly",
                }),
                true,
            ),
            (
                "a type name and an enabled logging channel but no domain address",
                json!({
                    "TypeName": "_doc",
                    "CloudWatchLoggingOptions": {
                        "Enabled": true,
                        "LogGroupName": "/aws/kinesisfirehose/readings",
                        "LogStreamName": "OpenSearchDelivery",
                    },
                }),
                true,
            ),
            (
                "an empty document, which is no address either",
                json!({ "DocumentIdOptions": { "DefaultDocumentIdFormat": "NO_DOCUMENT_ID" } }),
                true,
            ),
            // --- addressing it by either member ---
            (
                "the cluster endpoint alone",
                json!({ "ClusterEndpoint": CLUSTER_ENDPOINT }),
                false,
            ),
            (
                "the domain ARN alone",
                json!({ "DomainARN": DOMAIN_ARN }),
                false,
            ),
            (
                "the cluster endpoint beside buffering hints",
                json!({
                    "ClusterEndpoint": CLUSTER_ENDPOINT,
                    "BufferingHints": { "SizeInMBs": 100, "IntervalInSeconds": 60 },
                    "S3BackupMode": "FailedDocumentsOnly",
                }),
                false,
            ),
        ] {
            cases.push(Case {
                case: format!("{kind}: {what}"),
                member,
                config: search_destination(extra),
                refused,
            });
        }
    }
    cases
}

/// That the name `stream` is registered nowhere: the describe of it resolves no stream and no
/// listing carries it.
async fn registers_nothing(emulator: &Emulator, stream: &str, case: &str) {
    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(
        (status, error_code(&described).as_str()),
        (400, "ResourceNotFoundException"),
        "case {case:?}: a refused create must register nothing, got {described:?}"
    );
    let (status, listed) = emulator.call("ListDeliveryStreams", json!({})).await;
    assert_eq!(status, 200, "case {case:?}: the listing got {listed:?}");
    let names = listed["DeliveryStreamNames"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        !names.contains(&json!(stream)),
        "case {case:?}: {stream:?} must be in no listing, got {names:?}"
    );
}

/// RULE: see the module docs — a search destination carrying neither `DomainARN` nor
/// `ClusterEndpoint` addresses no domain, so the create is refused and registers nothing;
/// one carrying either is served.
#[tokio::test]
async fn a_search_destination_addresses_its_domain_by_one_of_the_two_members() {
    let emulator = Emulator::new();
    for (ordinal, case) in cases().into_iter().enumerate() {
        let stream = format!("search-address-{ordinal}");
        let mut request = json!({
            "DeliveryStreamName": &stream,
            "DeliveryStreamType": "DirectPut",
        });
        request[case.member] = case.config;
        let (status, answered) = emulator.call("CreateDeliveryStream", request).await;
        if case.refused {
            assert_eq!(
                status, 400,
                "case {:?}: the create must be refused, got {answered:?}",
                case.case
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "InvalidArgumentException",
                "case {:?}: expected InvalidArgumentException, got {code:?} in {answered:?}",
                case.case
            );
            let message = error_message(&answered);
            assert_eq!(
                message, DOMAIN_ADDRESS_REQUIRED,
                "case {:?}: expected {DOMAIN_ADDRESS_REQUIRED:?}, got {message:?}",
                case.case
            );
            registers_nothing(&emulator, &stream, &case.case).await;
        } else {
            assert_eq!(
                status, 200,
                "case {:?}: the create must be served, got {answered:?}",
                case.case
            );
        }
    }
}

/// RULE: the address a served create supplied is the one every later read of the destination
/// reports, and the alternative member it did not supply is absent — the stream carries the
/// address its client configured it with and no second one invented for it.
#[tokio::test]
async fn a_served_search_destination_reports_back_the_address_it_was_given() {
    let emulator = Emulator::new();
    for (config_member, description_member) in SEARCH_MEMBERS {
        for (case, supplied, reported, absent) in [
            (
                "the cluster endpoint",
                json!({ "ClusterEndpoint": CLUSTER_ENDPOINT }),
                ("ClusterEndpoint", CLUSTER_ENDPOINT),
                "DomainARN",
            ),
            (
                "the domain ARN",
                json!({ "DomainARN": DOMAIN_ARN }),
                ("DomainARN", DOMAIN_ARN),
                "ClusterEndpoint",
            ),
        ] {
            let case = format!("{config_member} addressed by {case}");
            let stream = format!(
                "search-echo-{}-{}",
                if config_member.starts_with("Elasticsearch") {
                    "es"
                } else {
                    "aos"
                },
                reported.0.to_lowercase()
            );
            let mut request = json!({
                "DeliveryStreamName": &stream,
                "DeliveryStreamType": "DirectPut",
            });
            request[config_member] = search_destination(supplied);
            let (status, created) = emulator.call("CreateDeliveryStream", request).await;
            assert_eq!(status, 200, "case {case:?}: the create got {created:?}");

            // The stream reaches the status the clock owes a created one before it is read:
            // a client configures its destination and then waits for the stream to be
            // served, which is the condition this wait is on.
            emulator.await_active(&stream).await;

            let (status, described) = emulator
                .call(
                    "DescribeDeliveryStream",
                    json!({ "DeliveryStreamName": &stream }),
                )
                .await;
            assert_eq!(status, 200, "case {case:?}: the describe got {described:?}");
            let destination = described["DeliveryStreamDescription"]["Destinations"][0]
                [description_member]
                .clone();
            let (member, value) = reported;
            assert_eq!(
                destination[member],
                json!(value),
                "case {case:?}: expected {member} to read back {value:?}, got {destination:?}"
            );
            assert_eq!(
                destination[absent],
                Value::Null,
                "case {case:?}: expected no {absent} member, got {destination:?}"
            );
        }
    }
}

/// The domain the end-to-end case below creates and hands to Firehose.
const DOMAIN: &str = "readings-domain";

/// The Amazon S3 bucket that domain's destination backs failed documents up to.
const BACKUP_BUCKET: &str = "readings-backup";

/// How long the domain's own provisioning is waited for before the case fails: generous, since
/// the case is not testing how long the owning service takes over it — it waits for the
/// CONDITION, and this is only the point at which waiting is called a failure.
const DOMAIN_DEADLINE: std::time::Duration = std::time::Duration::from_secs(120);

/// How long the case waits between two looks at the domain.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

/// Create the domain a client then configures its stream with, as such a client creates one:
/// a single-node cluster on general-purpose storage, reached over HTTPS only.
async fn create_domain(emulator: &crate::destination_delivery::Emulator) {
    let request = json!({
        "DomainName": DOMAIN,
        "EngineVersion": "OpenSearch_2.19",
        "ClusterConfig": {
            "InstanceType": "t3.small.search",
            "InstanceCount": 1,
            "DedicatedMasterEnabled": false,
            "ZoneAwarenessEnabled": false,
        },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
        "DomainEndpointOptions": { "EnforceHTTPS": true },
    });
    let answer = emulator
        .signed(
            "es",
            "POST",
            "/2021-01-01/opensearch/domain",
            &serde_json::to_vec(&request).expect("the request body serializes"),
        )
        .await;
    assert_eq!(
        answer.status,
        200,
        "create domain {DOMAIN}: got {}",
        String::from_utf8_lossy(&answer.body)
    );
}

/// Wait until the domain reports itself settled WITH an endpoint published — the condition a
/// client polls before it can hand either of its addresses to another service — and answer the
/// `DomainStatus` that reported it, which is where BOTH addresses a search destination can be
/// configured with are read from.
///
/// Polls the CONDITION rather than sleeping for the owning service's provisioning span, so
/// the case cannot depend on how fast the host runs.
async fn settled_domain(emulator: &crate::destination_delivery::Emulator) -> Value {
    let deadline = std::time::Instant::now() + DOMAIN_DEADLINE;
    loop {
        let answer = emulator
            .signed(
                "es",
                "GET",
                &format!("/2021-01-01/opensearch/domain/{DOMAIN}"),
                &[],
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "describe domain {DOMAIN}: got {}",
            String::from_utf8_lossy(&answer.body)
        );
        let answered: Value = serde_json::from_slice(&answer.body).expect("the answer is JSON");
        let status = answered["DomainStatus"].clone();
        let settled = status["Created"].as_bool() == Some(true)
            && status["Processing"].as_bool() == Some(false);
        if let (true, Some(endpoint)) = (settled, status["Endpoint"].as_str()) {
            assert!(
                !endpoint.is_empty(),
                "case the domain's readiness: a published Endpoint names a host, got \
                 {status:?}"
            );
            return status;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case the domain's readiness: expected the domain to report itself settled with an \
             Endpoint published, last read {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The ARN form the owning service documents for a domain —
/// `arn:aws:es:<region>:<account>:domain/<name>` — as the fields an ARN a client reads off a
/// settled descriptor has to carry: the partition's `aws`, the service's own `es` namespace,
/// and the domain resource named by the domain itself. The Region and the account are the
/// emulator's own, so they are only required to be there.
fn names_the_domain(arn: &str) -> bool {
    let fields: Vec<&str> = arn.split(':').collect();
    fields.len() == 6
        && fields[0] == "arn"
        && fields[1] == "aws"
        && fields[2] == "es"
        && !fields[3].is_empty()
        && !fields[4].is_empty()
        && fields[5] == format!("domain/{DOMAIN}")
}

/// RULE: the same rule along the SEQUENCE a client actually follows — create a domain, wait
/// for it to report itself settled, then configure a Firehose stream with an address that
/// descriptor published — so the refusal and the acceptance are asserted over addresses this
/// emulator itself published rather than over ones the test wrote down.
///
/// The rows are the two members the rule generalises over, each taken from the SAME settled
/// descriptor: the cluster endpoint the domain publishes (`DomainStatus$Endpoint`, the
/// "domain-specific endpoint used to submit index, search, and data upload requests", as the
/// `^https:` value its member is modelled to carry) and the domain's own ARN
/// (`DomainStatus$ARN`).
///
/// Both services are mounted on one engine, exactly as the router mounts them.
#[tokio::test]
async fn a_stream_is_configured_with_an_address_a_created_domain_published() {
    let emulator = crate::destination_delivery::Emulator::new();
    emulator.create_bucket(BACKUP_BUCKET).await;
    create_domain(&emulator).await;
    let settled = settled_domain(&emulator).await;
    let endpoint = format!(
        "https://{}",
        settled["Endpoint"]
            .as_str()
            .expect("the settled descriptor publishes an endpoint")
    );
    let arn = settled["ARN"]
        .as_str()
        .expect("the settled descriptor publishes the domain's ARN")
        .to_string();
    assert!(
        names_the_domain(&arn),
        "case the domain's readiness: expected an ARN naming the domain, got {arn:?}"
    );
    let backup = json!({
        "RoleARN": ROLE_ARN,
        "BucketARN": format!("arn:aws:s3:::{BACKUP_BUCKET}"),
    });

    // Each address the descriptor published is served, reaches ACTIVE and reads back at the
    // member it was supplied at, with the alternative member absent.
    for (case, member, address, absent) in [
        (
            "the cluster endpoint the domain published",
            "ClusterEndpoint",
            endpoint.clone(),
            "DomainARN",
        ),
        (
            "the ARN the domain published",
            "DomainARN",
            arn.clone(),
            "ClusterEndpoint",
        ),
    ] {
        let stream = format!("readings-by-{}", member.to_lowercase());
        let mut destination_config = json!({
            "RoleARN": ROLE_ARN,
            "IndexName": "readings",
            "S3BackupMode": "FailedDocumentsOnly",
            "S3Configuration": backup.clone(),
        });
        destination_config[member] = json!(&address);
        let (status, created) = emulator
            .firehose(
                "CreateDeliveryStream",
                json!({
                    "DeliveryStreamName": &stream,
                    "DeliveryStreamType": "DirectPut",
                    "AmazonopensearchserviceDestinationConfiguration": destination_config,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create must be served, got {created:?}"
        );
        emulator.await_active(&stream).await;
        let described = emulator
            .firehose_ok(
                "DescribeDeliveryStream",
                json!({ "DeliveryStreamName": &stream }),
            )
            .await;
        let description = described["DeliveryStreamDescription"].clone();
        assert_eq!(
            description["DeliveryStreamStatus"],
            json!("ACTIVE"),
            "case {case:?}: expected the stream to reach ACTIVE, got {description:?}"
        );
        let destination =
            description["Destinations"][0]["AmazonopensearchserviceDestinationDescription"].clone();
        assert_eq!(
            destination[member],
            json!(&address),
            "case {case:?}: expected {member} to read back {address:?}, got {destination:?}"
        );
        assert_eq!(
            destination[absent],
            Value::Null,
            "case {case:?}: expected no {absent} member, got {destination:?}"
        );
    }

    // The twin that addresses the domain by neither member is refused, and nothing of that
    // name is registered.
    let refused_name = "readings-no-address";
    let (status, refused) = emulator
        .firehose(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": refused_name,
                "DeliveryStreamType": "DirectPut",
                "AmazonopensearchserviceDestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "IndexName": "readings",
                    "S3BackupMode": "FailedDocumentsOnly",
                    "S3Configuration": backup,
                },
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case no address: the create must be refused, got {refused:?}"
    );
    let code = error_code(&refused);
    assert_eq!(
        code, "InvalidArgumentException",
        "case no address: expected InvalidArgumentException, got {code:?} in {refused:?}"
    );
    let message = error_message(&refused);
    assert_eq!(
        message, DOMAIN_ADDRESS_REQUIRED,
        "case no address: expected {DOMAIN_ADDRESS_REQUIRED:?}, got {message:?}"
    );
    let (status, listed) = emulator.firehose("ListDeliveryStreams", json!({})).await;
    assert_eq!(status, 200, "case no address: the listing got {listed:?}");
    let names = listed["DeliveryStreamNames"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        !names.contains(&json!(refused_name)),
        "case no address: {refused_name:?} must be in no listing, got {names:?}"
    );
    // And the streams the two addresses were accepted for ARE listed: a refused create
    // registers nothing, while a served one registers the stream every listing reports.
    for member in ["ClusterEndpoint", "DomainARN"] {
        let stream = format!("readings-by-{}", member.to_lowercase());
        assert!(
            names.contains(&json!(&stream)),
            "case {member}: {stream:?} must be listed, got {names:?}"
        );
    }
}
