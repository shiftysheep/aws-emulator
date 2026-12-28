// SPDX-License-Identifier: CC0-1.0

//! `ElasticsearchDomainStatus$Created` — the domain creation status, driven as
//! real restJson1 requests through the router.
//!
//! The rule under test, asserted over a table of create requests rather than one
//! recorded call: `Created` reports that the domain's RECORD has been created, so
//! every report of a stored domain carries `Created=true`, starting with the
//! create's own response. How far the cluster behind the record has got is
//! reported by the members computed from the provisioning clock instead —
//! `Processing` is true and `DomainProcessingStatus` is `Creating` for as long as
//! the span the create started is in flight, and a later configuration change
//! re-opens `Processing` without ever reporting a creation again. A create
//! naming a domain the Region already holds is answered from that same record,
//! so it reports the creation too.
//!
//! Every read is also a pure read: what a caller observes is decided by the
//! clock alone, so polling never moves it backwards.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The region the test signs for.
const REGION: &str = "us-west-2";

/// A generous ceiling on how long the look for a settled domain goes on: the
/// wait is on the CONDITION the service owes the clock, so nothing here depends
/// on how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long each look waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

async fn create(router: &MultiServiceRouter, body: &Value) -> Answer {
    call_in(router, REGION, "POST", "/2015-01-01/es/domain", Some(body)).await
}

async fn describe(router: &MultiServiceRouter, name: &str) -> Answer {
    call_in(
        router,
        REGION,
        "GET",
        &format!("/2015-01-01/es/domain/{name}"),
        None,
    )
    .await
}

async fn describe_batch(router: &MultiServiceRouter, names: &[&str]) -> Answer {
    call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/es/domain-info",
        Some(&json!({ "DomainNames": names })),
    )
    .await
}

async fn update_config(router: &MultiServiceRouter, name: &str, body: &Value) -> Answer {
    call_in(
        router,
        REGION,
        "POST",
        &format!("/2015-01-01/es/domain/{name}/config"),
        Some(body),
    )
    .await
}

/// One create request the rule is asserted over.
struct Case {
    label: &'static str,
    name: &'static str,
    request: Value,
}

/// Rows differ along what the rule generalises over — the options a create
/// carries, the engine release line, and the size and shape of the cluster it
/// asks for — because none of them decides whether a creation has finished.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "bare minimum: only the required domain name",
            name: "creating-minimal",
            request: json!({ "DomainName": "creating-minimal" }),
        },
        Case {
            label: "a one-node Elasticsearch domain with EBS storage",
            name: "creating-single-node",
            request: json!({
                "DomainName": "creating-single-node",
                "ElasticsearchVersion": "7.10",
                "ElasticsearchClusterConfig": {
                    "InstanceType": "t3.small.elasticsearch",
                    "InstanceCount": 1
                },
                "EBSOptions": {"EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10}
            }),
        },
        Case {
            label: "a wide cluster with dedicated masters and zone awareness",
            name: "creating-wide",
            request: json!({
                "DomainName": "creating-wide",
                "ElasticsearchVersion": "6.8",
                "ElasticsearchClusterConfig": {
                    "InstanceType": "r5.large.elasticsearch",
                    "InstanceCount": 6,
                    "DedicatedMasterEnabled": true,
                    "DedicatedMasterType": "c5.large.elasticsearch",
                    "DedicatedMasterCount": 3,
                    "ZoneAwarenessEnabled": true,
                    "ZoneAwarenessConfig": {"AvailabilityZoneCount": 3}
                },
                "EBSOptions": {"EBSEnabled": true, "VolumeType": "gp2", "VolumeSize": 100},
                "NodeToNodeEncryptionOptions": {"Enabled": true}
            }),
        },
        Case {
            label: "an OpenSearch-versioned domain with Auto-Tune asked for",
            name: "creating-opensearch",
            request: json!({
                "DomainName": "creating-opensearch",
                "ElasticsearchVersion": "OpenSearch_2.17",
                "ElasticsearchClusterConfig": {
                    "InstanceType": "m5.large.elasticsearch",
                    "InstanceCount": 2
                },
                "AutoTuneOptions": {"DesiredState": "ENABLED"}
            }),
        },
    ]
}

/// The `Created` member of a `DomainStatus`, or a failure naming the case.
fn created_flag(case: &str, where_from: &str, status: &Value) -> bool {
    status["Created"].as_bool().unwrap_or_else(|| {
        panic!("case {case:?}: {where_from} reports no boolean Created, got {status}")
    })
}

/// The invariant every report of one domain satisfies, whenever it is sampled:
/// a stored domain reports `Created=true`, and one whose provisioning has not
/// finished (`DomainProcessingStatus` `Creating`) is `Processing`. Answers
/// whether that provisioning has finished.
fn assert_consistent(case: &str, where_from: &str, status: &Value) -> bool {
    let created = created_flag(case, where_from, status);
    assert!(
        created,
        "case {case:?}: {where_from} reports a stored domain with Created={created}, \
         got {status}"
    );
    let processing_status = status["DomainProcessingStatus"].as_str().unwrap_or_default();
    let provisioned = processing_status != "Creating";
    assert!(
        provisioned || status["Processing"].as_bool() == Some(true),
        "case {case:?}: {where_from} reports a domain still being created that is not \
         Processing, got {status}"
    );
    provisioned
}

/// Look at the domain until its provisioning has finished, and answer that
/// reading.
///
/// Every sample on the way is held to the invariant above, so a caller polling
/// the member never observes a pair the service may not report.
async fn poll_until_provisioned(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let began = Instant::now();
    loop {
        let read = describe(router, name).await;
        let status = read.at(case, "/DomainStatus").clone();
        if assert_consistent(case, "a poll of the describe", &status) {
            return status;
        }
        assert!(
            began.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: the domain never finished being provisioned, last read {status}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the create itself reports the record it created — `Created=true` —
/// while the span it starts is non-zero, so the same status carries
/// `Processing=true` and `DomainProcessingStatus="Creating"` beside it.
#[tokio::test]
async fn a_create_reports_the_record_it_created_while_the_cluster_provisions() {
    for case in cases() {
        let router = router();
        let label = case.label;
        let created = create(&router, &case.request).await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: the create must succeed, got {} {}",
            created.status, created.body
        );
        let status = created.at(label, "/DomainStatus").clone();
        assert_eq!(
            status["Created"],
            json!(true),
            "case {label:?}: the create reports the record it created, got {status}"
        );
        assert_eq!(
            status["Processing"],
            json!(true),
            "case {label:?}: that creation is being provisioned, got {status}"
        );
        assert_eq!(
            status["DomainProcessingStatus"],
            json!("Creating"),
            "case {label:?}: that domain's processing status is Creating, got {status}"
        );

        // Every other report of the same domain agrees with it: the two reads
        // below and the batch describe are the same record, read by the clock.
        for where_from in ["the first describe", "the second describe"] {
            let read = describe(&router, case.name).await;
            assert_consistent(label, where_from, read.at(label, "/DomainStatus"));
        }
        let batch = describe_batch(&router, &[case.name]).await;
        assert_consistent(label, "the batch describe", batch.at(label, "/DomainStatusList/0"));
    }
}

/// RULE: the provisioning finishes by the CLOCK — once the span the create
/// started has fallen due the same reads report `Processing=false` and
/// `DomainProcessingStatus="Active"`, with `Created` standing at true from the
/// create's response through every later read.
#[tokio::test]
async fn provisioning_finishes_by_the_clock_and_created_stands_throughout() {
    for case in cases() {
        let router = router();
        let label = case.label;
        let created = create(&router, &case.request).await;
        assert_eq!(
            created.at(label, "/DomainStatus/Created"),
            &json!(true),
            "case {label:?}: the create reports the record it created, got {}",
            created.body
        );

        let settled = poll_until_provisioned(&router, label, case.name).await;
        assert_eq!(
            settled["Processing"],
            json!(false),
            "case {label:?}: a domain whose provisioning is complete is not Processing, got \
             {settled}"
        );
        assert_eq!(
            settled["DomainProcessingStatus"],
            json!("Active"),
            "case {label:?}: that domain's processing status is Active, got {settled}"
        );

        // A second read is the same answer: reporting the domain does not
        // change what the next caller sees.
        let again = describe(&router, case.name).await;
        assert_eq!(
            again.at(label, "/DomainStatus/Created"),
            &json!(true),
            "case {label:?}: a later read reports the same record, got {}",
            again.body
        );
        let batch = describe_batch(&router, &[case.name]).await;
        assert_eq!(
            batch.at(label, "/DomainStatusList/0/Created"),
            &json!(true),
            "case {label:?}: the batch describe reports the same record, got {}",
            batch.body
        );
    }
}

/// RULE: `Created` reports the stored RECORD, so a create naming a domain the
/// account already holds in this Region — the retry an SDK issues of its own
/// accord after a timeout or a throttle — is answered from that record with
/// `Created=true`, whatever the repeat carries and wherever the provisioning
/// clock stands when it arrives.
#[tokio::test]
async fn a_repeated_create_reports_the_record_it_already_created() {
    let name = "re-created-domain";
    let first_request = json!({
        "DomainName": name,
        "ElasticsearchVersion": "7.10",
        "ElasticsearchClusterConfig": {
            "InstanceType": "m5.large.elasticsearch",
            "InstanceCount": 2
        }
    });
    // The repeats differ in what the second request carries — an SDK resends the
    // first body, a hand-written repeat may carry fewer, more or different
    // options — because none of that decides whether the record exists.
    let repeats: Vec<(&str, Value)> = vec![
        ("the same request resent", first_request.clone()),
        ("only the required domain name", json!({ "DomainName": name })),
        (
            "a differently sized cluster",
            json!({
                "DomainName": name,
                "ElasticsearchClusterConfig": {
                    "InstanceType": "r5.large.elasticsearch",
                    "InstanceCount": 4
                }
            }),
        ),
        (
            "another engine release and options the first create omitted",
            json!({
                "DomainName": name,
                "ElasticsearchVersion": "6.8",
                "EBSOptions": {"EBSEnabled": true, "VolumeType": "gp2", "VolumeSize": 20},
                "NodeToNodeEncryptionOptions": {"Enabled": true}
            }),
        ),
    ];

    // The second axis is where the provisioning clock stands when the repeat
    // arrives: inside the span the first create started, and once it has fallen
    // due.
    for provisioned_first in [false, true] {
        for (repeat, body) in &repeats {
            let when = if provisioned_first {
                "once the first create had been provisioned"
            } else {
                "while the first create was still provisioning"
            };
            let label = format!("{repeat}, {when}");
            let case = label.as_str();

            let router = router();
            let created = create(&router, &first_request).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the first create must succeed, got {} {}",
                created.status, created.body
            );
            let first_status = created.at(case, "/DomainStatus").clone();
            assert_consistent(case, "the first create", &first_status);
            if provisioned_first {
                poll_until_provisioned(&router, case, name).await;
            }

            let again = create(&router, body).await;
            assert_eq!(
                again.status, 200,
                "case {case:?}: a repeated create must answer from the stored record, got {} {}",
                again.status, again.body
            );
            let status = again.at(case, "/DomainStatus").clone();
            assert_eq!(
                status["Created"],
                json!(true),
                "case {case:?}: the repeat reports the record already created, got {status}"
            );
            assert_eq!(
                status["DomainId"], first_status["DomainId"],
                "case {case:?}: the repeat answers from the SAME record, got {status}"
            );
            assert_consistent(case, "the repeated create", &status);
            if provisioned_first {
                // The repeat is not a second creation: it neither re-opens the
                // creation nor re-starts the span that has already fallen due.
                assert_eq!(
                    status["DomainProcessingStatus"],
                    json!("Active"),
                    "case {case:?}: a repeat of a provisioned domain is not a creation, got \
                     {status}"
                );
                assert_eq!(
                    status["Processing"],
                    json!(false),
                    "case {case:?}: a repeat provisions nothing, got {status}"
                );
            }

            // And the describe of the same domain agrees with what the repeat
            // answered: one record, read by the clock.
            let read = describe(&router, name).await;
            assert_eq!(
                read.at(case, "/DomainStatus/Created"),
                &json!(true),
                "case {case:?}: the describe after the repeat reports the same record, got {}",
                read.body
            );
            assert_eq!(
                read.at(case, "/DomainStatus/DomainId"),
                &first_status["DomainId"],
                "case {case:?}: the describe after the repeat reads the same record, got {}",
                read.body
            );
        }
    }
}

/// RULE: only a create is a creation — a configuration change re-opens
/// `Processing` on a domain whose provisioning has finished, and the domain is
/// never reported as being created again while `Created` stays true.
#[tokio::test]
async fn a_later_configuration_change_never_un_creates_the_domain() {
    // The changes differ in what they touch: the cluster, the storage, a map
    // option and a request that touches nothing at all.
    let changes: &[(&str, Value)] = &[
        (
            "a cluster resize",
            json!({"ElasticsearchClusterConfig": {
                "InstanceType": "m5.large.elasticsearch",
                "InstanceCount": 3
            }}),
        ),
        (
            "a storage change",
            json!({"EBSOptions": {"EBSEnabled": true, "VolumeType": "gp2", "VolumeSize": 35}}),
        ),
        (
            "an advanced option",
            json!({"AdvancedOptions": {"rest.action.multi.allow_explicit_index": "true"}}),
        ),
        ("a request carrying no option", json!({})),
    ];
    for (change, body) in changes {
        let router = router();
        let name = "re-provisioned-domain";
        create(&router, &json!({ "DomainName": name })).await;
        poll_until_provisioned(&router, change, name).await;

        let updated = update_config(&router, name, body).await;
        assert_eq!(
            updated.status, 200,
            "case {change:?}: the update must succeed, got {} {}",
            updated.status, updated.body
        );

        // From here the domain may be Modifying or Active depending on where the
        // clock stands, but it is never "being created" again: that is what is
        // asserted on every sample until the change has settled.
        let began = Instant::now();
        loop {
            let read = describe(&router, name).await;
            let status = read.at(change, "/DomainStatus").clone();
            assert_eq!(
                status["Created"],
                json!(true),
                "case {change:?}: a change does not put a created domain back to being \
                 created, got {status}"
            );
            assert_ne!(
                status["DomainProcessingStatus"],
                json!("Creating"),
                "case {change:?}: a change of a created domain is not a creation, got {status}"
            );
            if status["Processing"] == json!(false) {
                break;
            }
            assert!(
                began.elapsed() < SETTLE_DEADLINE,
                "case {change:?}: the change never settled, last read {status}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}
