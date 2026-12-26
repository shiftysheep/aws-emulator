// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a CLUSTER-SCOPED call of this API answers, and in whose words,
//! driven end to end over the same `MultiServiceRouter` the emulator serves from
//! (the shared `kafka_harness`).
//!
//! Every operation here addresses a cluster in its URI, and every one of them models
//! both `BadRequestException` (400) and `NotFoundException` (404) — so WHICH it
//! answers, and which sentence it states, is what tells a caller whether to fix its
//! request or to go looking for a resource. Four rules, each asserted over a table:
//!
//! 1. A value the request SUBMITS for a member is judged by that member's own rule,
//!    wherever the member is carried and whatever the URI addresses — so the refusal
//!    names the member and states its rule even when the cluster the call names does
//!    not exist. The empty string is a submitted value, not the omission that asks
//!    the service to decide the member itself.
//! 2. An absence is stated in the words of the SURFACE that refused, and names the
//!    resource that SURFACE is about, since every absence these calls report is the
//!    same `NotFoundException`: the assessment create states that the cluster the
//!    request specified does not exist, the topic-reassignment readers NAME the
//!    cluster, and the findings listing reports the assessment it was asked for —
//!    whose ARN carries its cluster's own id, so neither resolving is that
//!    assessment not existing — in the service's one fixed sentence.
//! 3. A page size the listing does not serve is answered from the REQUEST alone:
//!    `ListAssessmentFindings` states the interval its member declares before
//!    anything the request names is resolved.
//! 4. A storage mode is judged FIRST: `UpdateStorage` sets one storage mode, so a
//!    request naming another is refused on that member before the cluster it
//!    addresses is resolved.
//!
//! The rules and their sentences are this crate's own, imported rather than spelled
//! twice, so an assertion cannot agree with a constant that is wrong.

use serde_json::{json, Value};
use service_com_amazonaws_kafka_kafka::ops::types::LIST_ASSESSMENT_FINDINGS_INPUT_SCHEMA;
use service_com_amazonaws_kafka_kafka::state::{
    cluster_not_found_message, page_size_range_message, submitted_page_size,
    update_storage_mode_violation, PageSizeAdmission, SubmittedPageSize,
    ASSESSED_CLUSTER_NOT_FOUND_MESSAGE, INVALID_TARGET_INSTANCE_TYPE_MESSAGE,
    RESOURCE_NOT_FOUND_MESSAGE, UPDATED_STORAGE_MODE,
};

use crate::kafka_harness::{
    pct, poll_until_active, poll_until_read, ClusterRequest, Emulator, Reply, ACCOUNT, REGION,
};

/// The identifier form a provisioned cluster's ARN carries after its name, so a
/// reference to a cluster nothing created is well formed in every part.
const PROVISIONED_ID: &str = "11111111-2222-4333-8444-555555555555-1";

/// The id segment a SERVERLESS create mints instead, which is the other form a
/// well-formed own-account cluster reference takes.
const SERVERLESS_ID: &str = "11111111-2222-4333-8444-555555555555-s2";

/// A cluster name long enough to defeat any truncation a refusal could do.
const LONG_NAME: &str = "a-cluster-name-long-enough-to-exceed-any-alias-truncation-this-service-does";

/// A `CurrentVersion` of the shape this service mints, so a storage update quoting
/// one is answered about its body rather than about that member's form.
const VERSION_TOKEN: &str = "K3AEGXETSR30VB";

fn cluster_arn(name: &str, id: &str) -> String {
    format!("arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/{name}/{id}")
}

/// A well-formed assessment reference under `cluster_arn` naming no assessment: the
/// shape `CreateAssessment` mints, with an id nothing filed.
fn assessment_arn(cluster_arn: &str) -> String {
    let id = cluster_arn.rsplit('/').next().unwrap_or_default();
    format!("arn:aws:kafka:{REGION}:{ACCOUNT}:assessment/{id}/22222222-3333-4444-8555-666666666666")
}

/// A well-formed reassignment-operation reference under `cluster_arn` naming no
/// operation.
fn reassignment_arn(cluster_arn: &str) -> String {
    let tail = cluster_arn
        .split_once(":cluster/")
        .map(|(_, tail)| tail.to_string())
        .unwrap_or_default();
    format!("arn:aws:kafka:{REGION}:{ACCOUNT}:topic-reassignment/{tail}/absent")
}

async fn create_assessment(emulator: &Emulator, cluster: &str, body: Value) -> Reply {
    emulator
        .call(
            "POST",
            &format!("/v1/clusters/{}/assessments", pct(cluster)),
            Some(body),
        )
        .await
}

async fn list_findings(emulator: &Emulator, cluster: &str, assessment: &str, query: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!(
                "/v1/clusters/{}/assessments/{}/findings{query}",
                pct(cluster),
                pct(assessment)
            ),
            None,
        )
        .await
}

async fn update_storage(emulator: &Emulator, cluster: &str, body: Value) -> Reply {
    emulator
        .call(
            "PUT",
            &format!("/v1/clusters/{}/storage", pct(cluster)),
            Some(body),
        )
        .await
}

async fn describe_reassignment(emulator: &Emulator, cluster: &str, operation: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!(
                "/v1/clusters/{}/topic-reassignments/{}",
                pct(cluster),
                pct(operation)
            ),
            None,
        )
        .await
}

/// What a refusal is, for an assertion: the status, the wire error code, the
/// sentence, and the member it blames.
fn refusal(reply: &Reply) -> (u16, String, String, Option<String>) {
    (
        reply.status,
        reply.error_code().to_string(),
        reply.error_message().to_string(),
        reply
            .at("/invalidParameter")
            .as_str()
            .map(str::to_string),
    )
}

/// RULE 1: a `TargetInstanceType` the request CARRIES is judged by that member's own
/// rule — naming the member and stating its fixed sentence — before the cluster the
/// call addresses is resolved, so the same refusal is answered whether or not that
/// cluster exists; and a request that carries a target the service CAN assess against
/// is answered about the cluster instead.
///
/// The rows differ along what the rule generalises over: the form of the submitted
/// value (a Standard broker type, an Express size the catalog does not offer, a legal
/// Express type in the wrong case, text naming no broker type at all, the empty
/// string) and whether the cluster addressed exists.
#[tokio::test]
async fn a_submitted_target_instance_type_is_judged_before_the_cluster() {
    let emulator = Emulator::new();
    let live = emulator
        .create_ok(&ClusterRequest::named("refusal-classes-target"))
        .await;
    poll_until_active(&emulator, &live, "target-instance-type").await;
    let absent = cluster_arn("refusal-classes-absent", PROVISIONED_ID);

    // Values the member's rule refuses: every one of them a value the request
    // submitted, the empty string included.
    let refused = [
        "kafka.m5.large",
        "express.m7g.32xlarge",
        "EXPRESS.M7G.LARGE",
        "not-a-broker-type",
        "",
    ];
    for target in refused {
        for (where_case, cluster) in [("an existing cluster", &live), ("no cluster", &absent)] {
            let case = format!("{target:?} against {where_case}");
            let reply = create_assessment(
                &emulator,
                cluster,
                json!({
                    "assessmentType": "UPDATE_BROKER_TYPE",
                    "assessmentParameters": { "targetInstanceType": target },
                }),
            )
            .await;
            assert_eq!(
                refusal(&reply),
                (
                    400,
                    "BadRequestException".to_string(),
                    INVALID_TARGET_INSTANCE_TYPE_MESSAGE.to_string(),
                    Some("targetInstanceType".to_string()),
                ),
                "case {case}: expected the member's own refusal, got {} {}",
                reply.status,
                reply.body
            );
        }
    }

    // The control: a target the service CAN assess against leaves the call to be
    // answered about the cluster it addresses — which is how the order above is
    // visible at all.
    let assessable = create_assessment(
        &emulator,
        &absent,
        json!({
            "assessmentType": "UPDATE_BROKER_TYPE",
            "assessmentParameters": { "targetInstanceType": "express.m7g.large" },
        }),
    )
    .await;
    assert_eq!(
        refusal(&assessable),
        (
            404,
            "NotFoundException".to_string(),
            ASSESSED_CLUSTER_NOT_FOUND_MESSAGE.to_string(),
            Some("clusterArn".to_string()),
        ),
        "case an assessable target against no cluster: expected the cluster refusal, got {} {}",
        assessable.status,
        assessable.body
    );
}

/// RULE 2: the sentence an absence is stated in is the SURFACE's, and the member it
/// names is the resource that surface is about — the assessment create states that
/// the cluster the request specified does not exist, the reassignment reader names
/// the cluster, and the findings listing reports the ASSESSMENT it was asked for,
/// whether it is that assessment or its cluster that this endpoint does not hold.
///
/// The rows differ along which well-formed own-account reference names the missing
/// cluster: a name no create asked for, the serverless id segment this service also
/// mints, a name long enough to defeat truncation, and the name of a cluster the
/// registry does hold under an id it does not carry.
#[tokio::test]
async fn an_absence_is_stated_in_the_words_of_the_surface_that_refused() {
    let emulator = Emulator::new();
    let held = emulator
        .create_ok(&ClusterRequest::named("refusal-classes-held"))
        .await;
    poll_until_active(&emulator, &held, "absent-cluster-wording").await;

    let absent = [
        ("a name no create asked for", cluster_arn("refusal-classes-gone", PROVISIONED_ID)),
        (
            "the same name under the serverless id segment",
            cluster_arn("refusal-classes-gone", SERVERLESS_ID),
        ),
        ("a long cluster name", cluster_arn(LONG_NAME, PROVISIONED_ID)),
        (
            "the held cluster's name under an id it does not carry",
            cluster_arn("refusal-classes-held", PROVISIONED_ID),
        ),
    ];

    for (case, arn) in &absent {
        let created = create_assessment(
            &emulator,
            arn,
            json!({ "assessmentType": "UPDATE_BROKER_TYPE" }),
        )
        .await;
        assert_eq!(
            refusal(&created),
            (
                404,
                "NotFoundException".to_string(),
                ASSESSED_CLUSTER_NOT_FOUND_MESSAGE.to_string(),
                Some("clusterArn".to_string()),
            ),
            "case {case}/CreateAssessment: expected the create's own sentence, got {} {}",
            created.status,
            created.body
        );
        assert!(
            !created.error_message().contains(arn.as_str()),
            "case {case}/CreateAssessment: that sentence names no ARN, got {:?}",
            created.error_message()
        );

        let described = describe_reassignment(&emulator, arn, &reassignment_arn(arn)).await;
        assert_eq!(
            refusal(&described),
            (
                404,
                "NotFoundException".to_string(),
                cluster_not_found_message(arn),
                Some("clusterArn".to_string()),
            ),
            "case {case}/DescribeTopicReassignment: expected the cluster to be named, got {} {}",
            described.status,
            described.body
        );
    }

    // The two controls on a cluster this endpoint DOES hold: a reassignment operation
    // it never filed, and an assessment it never minted, are the service's one fixed
    // sentence — naming nothing of the request, which is what tells the absences apart.
    let unknown_operation = describe_reassignment(&emulator, &held, &reassignment_arn(&held)).await;
    assert_eq!(
        refusal(&unknown_operation),
        (
            404,
            "NotFoundException".to_string(),
            RESOURCE_NOT_FOUND_MESSAGE.to_string(),
            Some("topicReassignmentOperationArn".to_string()),
        ),
        "case an unknown operation of a held cluster: expected the fixed sentence, got {} {}",
        unknown_operation.status,
        unknown_operation.body
    );
    let unknown_assessment = list_findings(&emulator, &held, &assessment_arn(&held), "").await;
    assert_eq!(
        refusal(&unknown_assessment),
        (
            404,
            "NotFoundException".to_string(),
            RESOURCE_NOT_FOUND_MESSAGE.to_string(),
            Some("assessmentArn".to_string()),
        ),
        "case an unknown assessment of a held cluster: expected the fixed sentence, got {} {}",
        unknown_assessment.status,
        unknown_assessment.body
    );
}

/// RULE 3: `ListAssessmentFindings` states the interval its own `MaxResults`
/// declares for every value bound to that member that is not a page size within it —
/// one past either bound, and text that is no page size at all — naming that member,
/// and states it before anything the request names is resolved, so the answer is the
/// same whether or not the cluster and the assessment the URI addresses exist. An
/// absence names the resource the findings were asked for.
///
/// The rows differ along what the request bound as its page size (past each bound, far
/// past the maximum, past the member's own type, text that is no page size, nothing at
/// all, zero, each published bound and a size between them) and which of the two
/// resources the URI addresses is missing. The interval itself comes from the member's
/// model, through the one rule the service reads a page size by.
#[tokio::test]
async fn a_findings_page_size_is_answered_from_the_request_alone() {
    let emulator = Emulator::new();
    let held = emulator
        .create_ok(&ClusterRequest::named("refusal-classes-findings"))
        .await;
    poll_until_active(&emulator, &held, "findings-page-size").await;
    let created = create_assessment(
        &emulator,
        &held,
        json!({ "assessmentType": "UPDATE_BROKER_TYPE" }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: expected CreateAssessment to answer 200, got {} {}",
        created.status, created.body
    );
    let assessment = created
        .at("/assessmentArn")
        .as_str()
        .unwrap_or_else(|| panic!("setup: the create must report an assessmentArn: {}", created.body))
        .to_string();
    // The scan's completion is one the CLOCK owes the record, and findings are served
    // for a COMPLETE assessment, so this looks again until it is reported rather than
    // waiting out a span.
    poll_until_read(
        &emulator,
        "findings-page-size",
        "the assessment never reported COMPLETE",
        &format!(
            "/v1/clusters/{}/assessments/{}",
            pct(&held),
            pct(&assessment)
        ),
        |read| read.at("/status").as_str() == Some("COMPLETE"),
    )
    .await;

    let absent_cluster = cluster_arn("refusal-classes-no-findings", PROVISIONED_ID);
    let absent_assessment = assessment_arn(&held);

    // The sentence the member's declared interval states, read through the same rule
    // the handler judges a page size by, so no bound is spelled in this suite.
    let stated = page_size_range_message("1", "500");
    let refused_sizes = ["501", "100000", "2147483648", "-1", "0", "abc", ""];
    for page_size in refused_sizes {
        assert_eq!(
            submitted_page_size(
                Some(&format!("maxResults={page_size}")),
                LIST_ASSESSMENT_FINDINGS_INPUT_SCHEMA,
                PageSizeAdmission::TheStatedInterval,
            ),
            SubmittedPageSize::Refused(stated.clone()),
            "case maxResults={page_size}: the interval stated must be the one the member declares"
        );
    }

    // A page size the listing does not serve: the same refusal whatever the URI
    // addresses, since the answer does not wait on resolving any of it.
    for page_size in refused_sizes {
        let query = format!("?maxResults={page_size}");
        for (case, cluster, assessment_ref) in [
            ("both resources held", held.clone(), assessment.clone()),
            (
                "no cluster",
                absent_cluster.clone(),
                assessment_arn(&absent_cluster),
            ),
            ("no assessment", held.clone(), absent_assessment.clone()),
        ] {
            let refused = list_findings(&emulator, &cluster, &assessment_ref, &query).await;
            assert_eq!(
                refusal(&refused),
                (
                    400,
                    "BadRequestException".to_string(),
                    stated.clone(),
                    Some("maxResults".to_string()),
                ),
                "case maxResults={page_size} with {case}: expected the interval to be stated, got \
                 {} {}",
                refused.status,
                refused.body
            );
        }
    }

    // A page size the listing DOES serve leaves the absence to be reported: the
    // assessment the cluster does not hold.
    let no_assessment = list_findings(&emulator, &held, &absent_assessment, "?maxResults=10").await;
    assert_eq!(
        refusal(&no_assessment),
        (
            404,
            "NotFoundException".to_string(),
            RESOURCE_NOT_FOUND_MESSAGE.to_string(),
            Some("assessmentArn".to_string()),
        ),
        "case a served page size with no assessment: expected the resource refusal, got {} {}",
        no_assessment.status,
        no_assessment.body
    );

    // Every page size the listing DOES serve is served: both published bounds of the
    // declared interval, one between them, and none at all.
    for query in ["?maxResults=1", "?maxResults=500", "?maxResults=250", ""] {
        let served = list_findings(&emulator, &held, &assessment, query).await;
        assert_eq!(
            served.status, 200,
            "case {query:?}: a page size the listing serves must be served, got {} {}",
            served.status, served.body
        );
        assert!(
            served.at("/findings").is_array(),
            "case {query:?}: a served page carries its findings list, got {}",
            served.body
        );
    }
}

/// RULE 4: `UpdateStorage` sets ONE storage mode, so a request naming another is
/// refused naming `storageMode` and stating that the storage it asked for is not
/// supported — decided from the request alone, before the cluster it addresses is
/// resolved, so the same refusal is answered whether or not that cluster exists.
///
/// The rows differ along the mode asked for, whether the cluster addressed exists,
/// and what else the body names, with the mode the update does set as the control.
#[tokio::test]
async fn an_unsupported_storage_mode_is_refused_before_the_cluster() {
    let emulator = Emulator::new();
    let live = emulator
        .create_ok(&ClusterRequest::named("refusal-classes-storage"))
        .await;
    let version = poll_until_active(&emulator, &live, "storage-mode").await;
    let absent = cluster_arn("refusal-classes-no-storage", PROVISIONED_ID);

    // The modes the update does not apply, read through the rule it judges one by, so
    // no sentence is spelled in this suite.
    let unsupported = "LOCAL";
    let reason = update_storage_mode_violation(unsupported)
        .expect("the local tier is a mode this update does not apply");
    assert!(
        update_storage_mode_violation(UPDATED_STORAGE_MODE).is_none(),
        "the mode the update does set must not be refused"
    );

    for (case, cluster, body) in [
        (
            "no cluster",
            absent.clone(),
            json!({ "currentVersion": VERSION_TOKEN, "storageMode": unsupported }),
        ),
        (
            "an existing cluster",
            live.clone(),
            json!({ "currentVersion": version, "storageMode": unsupported }),
        ),
        (
            "an existing cluster, beside the other storage members",
            live.clone(),
            json!({
                "currentVersion": version,
                "storageMode": unsupported,
                "volumeSizeGB": 2000,
                "provisionedThroughput": { "enabled": true, "volumeThroughput": 250 },
            }),
        ),
    ] {
        let reply = update_storage(&emulator, &cluster, body).await;
        assert_eq!(
            refusal(&reply),
            (
                400,
                "BadRequestException".to_string(),
                reason.clone(),
                Some("storageMode".to_string()),
            ),
            "case {case}: expected the storage-mode refusal, got {} {}",
            reply.status,
            reply.body
        );
    }

    // The control: the mode this update DOES set is accepted on the cluster it
    // addresses, and still refused as a missing resource on one that does not exist —
    // so the refusal above is about the mode and not about the call.
    let accepted = update_storage(
        &emulator,
        &live,
        json!({ "currentVersion": version, "storageMode": UPDATED_STORAGE_MODE }),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "case the supported mode on an existing cluster: expected 200, got {} {}",
        accepted.status, accepted.body
    );
    let missing = update_storage(
        &emulator,
        &absent,
        json!({ "currentVersion": VERSION_TOKEN, "storageMode": UPDATED_STORAGE_MODE }),
    )
    .await;
    assert_eq!(
        (missing.status, missing.error_code()),
        (404, "NotFoundException"),
        "case the supported mode on no cluster: expected the resource refusal, got {} {}",
        missing.status,
        missing.body
    );
}
