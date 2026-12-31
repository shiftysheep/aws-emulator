// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHICH principals a cluster's access-entry slice holds.
//!
//! RULE: a cluster's access entries are the ones the account's own calls filed —
//! the bootstrap grant for the creating principal when
//! `accessConfig.bootstrapClusterCreatorAdminPermissions` holds, plus whatever
//! `CreateAccessEntry` wrote afterwards — and, on a cluster that relies ONLY on
//! access entries, the entry Amazon EKS files for the service-linked role it
//! reaches the cluster as
//! (`arn:<partition>:iam::<account>:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS`).
//! A cluster that still authenticates through its `aws-auth` ConfigMap grants the
//! service that access there instead, so its slice holds no entry for the role:
//! `ListAccessEntries` does not enumerate it and `DescribeAccessEntry` answers
//! `ResourceNotFoundException` for it. Either way a client reconciling a cluster's
//! access entries against a desired set sees the same principals it sees on AWS.
//!
//! The rows span what the rule generalises over: each `authenticationMode` that
//! serves the API (`smithy_query(query="shape",shape="AuthenticationMode")`), the
//! cluster-creator bootstrap flag either way beside it, the Region the create is
//! signed for, how many entries the caller created, and HOW the cluster came to
//! serve the API — created in that mode, or moved onto it by `UpdateClusterConfig`.
//! The control half is a cluster that serves no access-entry API at all: its
//! access-entry API is refused rather than answering with any entry.
//!
//! The wire harness is the crate's one copy in `tests/all/wire.rs`, the cluster body
//! comes from `cluster_lifecycle` and the polling helper from
//! `certificate_authority_rotation`: nothing is duplicated here.

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    eks_service_linked_role_arn, ACCESS_ENTRY_AUTHENTICATION_MODES, ACCESS_ENTRY_TYPE_STANDARD,
    API_ONLY_AUTHENTICATION_MODE, EKS_SERVICE_LINKED_ROLE_NAME, EKS_SERVICE_PRINCIPAL,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_authority_rotation::poll_until;
use crate::cluster_lifecycle::{minimal_request, REGION};
use crate::wire::{call, emulator, encode_label, error_code, Answer};

/// The emulator's own canonical account id, which every ARN it mints carries.
const ACCOUNT: &str = "000000000000";

/// The IAM principal every request in this suite speaks for: the account's own
/// published credential belongs to an IAM user of the account, and that user is the
/// identity `sts:GetCallerIdentity` reports for it. Read from the one definition of
/// it rather than written out again.
fn caller_arn() -> String {
    ::service_common::caller_principal::ambient_user_arn()
}

async fn create_cluster_in(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
    access_config: serde_json::Value,
) -> Answer {
    let mut body = minimal_request(name);
    body["accessConfig"] = access_config;
    call(router, region, "POST", "/clusters", &body.to_string()).await
}

async fn list_entries_in(router: &MultiServiceRouter, region: &str, cluster: &str) -> Answer {
    call(
        router,
        region,
        "GET",
        &format!("/clusters/{}/access-entries", encode_label(cluster)),
        "",
    )
    .await
}

async fn describe_entry_in(
    router: &MultiServiceRouter,
    region: &str,
    cluster: &str,
    principal: &str,
) -> Answer {
    call(
        router,
        region,
        "GET",
        &format!(
            "/clusters/{}/access-entries/{}",
            encode_label(cluster),
            encode_label(principal)
        ),
        "",
    )
    .await
}

async fn create_entry_in(
    router: &MultiServiceRouter,
    region: &str,
    cluster: &str,
    principal: &str,
) -> Answer {
    let body = serde_json::json!({ "principalArn": principal });
    call(
        router,
        region,
        "POST",
        &format!("/clusters/{}/access-entries", encode_label(cluster)),
        &body.to_string(),
    )
    .await
}

/// The principal ARNs a `ListAccessEntries` answer reports, in the order returned.
fn listed_principals(answer: &Answer) -> Vec<String> {
    answer.body["accessEntries"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// `principals` as the listing reports them: the sorted principal-ARN order the
/// listing walks its stored entries in.
fn as_listed(principals: &[String]) -> Vec<String> {
    let mut sorted = principals.to_vec();
    sorted.sort();
    sorted
}

// ---------------------------------------------------------------------------
// RULE: the service-linked role's ARN is the one IAM publishes for Amazon EKS —
// the reserved service-linked-role path under the service principal, in this
// account.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_service_linked_role_arn_has_the_published_form() {
    // SOURCE: IAM files a service-linked role under
    // `role/aws-service-role/<service principal>/<role name>`, and the two parts
    // are this service's own published values.
    assert_eq!(
        eks_service_linked_role_arn(),
        format!(
            "arn:aws:iam::{ACCOUNT}:role/aws-service-role/{EKS_SERVICE_PRINCIPAL}/\
             {EKS_SERVICE_LINKED_ROLE_NAME}"
        ),
        "the service-linked role ARN must name the reserved path, the service principal and \
         the published role name, got {:?}",
        eks_service_linked_role_arn()
    );
}

// ---------------------------------------------------------------------------
// RULE: a cluster's access entries are what the account's own calls filed, plus —
// on a cluster that relies ONLY on access entries — the entry Amazon EKS files
// for its own service-linked role; a cluster that still authenticates through its
// `aws-auth` ConfigMap holds no entry for that role.
// ---------------------------------------------------------------------------

/// One row: the access configuration the cluster is created with, the Region it is
/// created in, the principals the caller creates entries for afterwards, and whether
/// the create leaves the creator's own bootstrap grant.
struct Row {
    case: &'static str,
    cluster: &'static str,
    region: &'static str,
    access_config: serde_json::Value,
    created: Vec<String>,
    bootstraps_the_creator: bool,
}

#[tokio::test]
async fn a_cluster_lists_the_entries_the_account_filed_and_the_service_s_own() {
    let router = emulator();
    let service_linked_role = eks_service_linked_role_arn();

    let rows = vec![
        Row {
            case: "API_AND_CONFIG_MAP, the bootstrap entry turned off, no created entries",
            cluster: "slr-api-and-config-map",
            region: REGION,
            access_config: serde_json::json!({
                "authenticationMode": "API_AND_CONFIG_MAP",
                "bootstrapClusterCreatorAdminPermissions": false,
            }),
            created: Vec::new(),
            bootstraps_the_creator: false,
        },
        Row {
            case: "API only, the bootstrap entry turned off",
            cluster: "slr-api-only",
            region: REGION,
            access_config: serde_json::json!({
                "authenticationMode": "API",
                "bootstrapClusterCreatorAdminPermissions": false,
            }),
            created: Vec::new(),
            bootstraps_the_creator: false,
        },
        Row {
            case: "API only with the bootstrap entry left on, so the creator's grant is beside it",
            cluster: "slr-with-bootstrap",
            region: REGION,
            access_config: serde_json::json!({ "authenticationMode": "API" }),
            created: Vec::new(),
            bootstraps_the_creator: true,
        },
        Row {
            case: "API_AND_CONFIG_MAP with the bootstrap entry left on",
            cluster: "slr-bootstrap-and-config-map",
            region: REGION,
            access_config: serde_json::json!({
                "authenticationMode": "API_AND_CONFIG_MAP",
            }),
            created: Vec::new(),
            bootstraps_the_creator: true,
        },
        Row {
            case: "entries the caller created beside the ConfigMap mode",
            cluster: "slr-with-created-entries",
            region: REGION,
            access_config: serde_json::json!({
                "authenticationMode": "API_AND_CONFIG_MAP",
                "bootstrapClusterCreatorAdminPermissions": false,
            }),
            created: vec![
                format!("arn:aws:iam::{ACCOUNT}:role/zeta"),
                format!("arn:aws:iam::{ACCOUNT}:user/analyst"),
            ],
            bootstraps_the_creator: false,
        },
        Row {
            case: "entries the caller created on an API-only cluster",
            cluster: "slr-api-only-with-created-entries",
            region: REGION,
            access_config: serde_json::json!({
                "authenticationMode": "API",
                "bootstrapClusterCreatorAdminPermissions": false,
            }),
            created: vec![
                format!("arn:aws:iam::{ACCOUNT}:role/zeta"),
                format!("arn:aws:iam::{ACCOUNT}:user/analyst"),
            ],
            bootstraps_the_creator: false,
        },
        Row {
            case: "another Region",
            cluster: "slr-elsewhere",
            region: "eu-central-1",
            access_config: serde_json::json!({
                "authenticationMode": "API",
                "bootstrapClusterCreatorAdminPermissions": false,
            }),
            created: vec![format!("arn:aws:iam::{ACCOUNT}:role/elsewhere")],
            bootstraps_the_creator: false,
        },
    ];

    for Row {
        case,
        cluster,
        region,
        access_config,
        created,
        bootstraps_the_creator,
    } in &rows
    {
        let answer = create_cluster_in(&router, region, cluster, access_config.clone()).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: setup CreateCluster expected 200, got {answer:?}"
        );
        // The mode the cluster actually carries is the one the rule turns on, read
        // off the create's own answer rather than assumed.
        let mode = answer.cluster()["accessConfig"]["authenticationMode"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            ACCESS_ENTRY_AUTHENTICATION_MODES.contains(&mode.as_str()),
            "case {case:?}: the fixture must serve the access-entry API, got {mode:?}"
        );
        // Which half of the rule this row is: a cluster that relies only on access
        // entries keeps no `aws-auth` ConfigMap, so the service's own grant is an
        // access entry of it.
        let holds_service_entry = mode == API_ONLY_AUTHENTICATION_MODE;
        for principal in created {
            let answer = create_entry_in(&router, region, cluster, principal).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: setup CreateAccessEntry {principal:?} expected 200, got \
                 {answer:?}"
            );
        }

        let listed = list_entries_in(&router, region, cluster).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: ListAccessEntries expected 200, got {listed:?}"
        );
        let principals = listed_principals(&listed);

        // The bootstrap grant when the flag leaves one, the entries this row
        // created, the service's own on a cluster that relies only on access
        // entries — and nothing else.
        let mut expected: Vec<String> = created.clone();
        if *bootstraps_the_creator {
            expected.push(caller_arn());
        }
        if holds_service_entry {
            expected.push(service_linked_role.clone());
        }
        assert_eq!(
            principals,
            as_listed(&expected),
            "case {case:?}: the listing must report exactly the entries the cluster holds, got \
             {principals:?}"
        );
        assert_eq!(
            principals.contains(&service_linked_role),
            holds_service_entry,
            "case {case:?}: an entry for the service-linked role belongs to a cluster relying \
             only on access entries, got {principals:?}"
        );

        // The reader of one entry agrees with the listing: what the listing reports
        // is readable, and what it does not report is not.
        let described = describe_entry_in(&router, region, cluster, &service_linked_role).await;
        if holds_service_entry {
            assert_eq!(
                described.status, 200,
                "case {case:?}: DescribeAccessEntry must read back the service-linked role's \
                 entry, got {described:?}"
            );
            let entry = &described.body["accessEntry"];
            assert_eq!(
                (
                    entry["principalArn"].as_str(),
                    entry["type"].as_str(),
                    entry["clusterName"].as_str()
                ),
                (
                    Some(service_linked_role.as_str()),
                    Some(ACCESS_ENTRY_TYPE_STANDARD),
                    Some(*cluster)
                ),
                "case {case:?}: the entry must name its principal, type and cluster, got \
                 {described:?}"
            );
        } else {
            assert_eq!(
                (described.status, error_code(&described).as_str()),
                (404, "ResourceNotFoundException"),
                "case {case:?}: DescribeAccessEntry on the service-linked role must report no \
                 such entry, got {described:?}"
            );
        }

        // Listing is a READ: the next caller sees the same set.
        let again = list_entries_in(&router, region, cluster).await;
        assert_eq!(
            listed_principals(&again),
            principals,
            "case {case:?}: a listing must not change what the next caller sees, got \
             {again:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: the service-linked role's entry sorts where the listing's principal-ARN
// order puts it — ahead of a principal under `role/<name>`, because the reserved
// service-linked-role path starts the resource name.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_service_linked_role_entry_is_listed_in_principal_order() {
    let router = emulator();
    let service_linked_role = eks_service_linked_role_arn();
    let cluster = "slr-ordering";
    let created = format!("arn:aws:iam::{ACCOUNT}:role/standard-probe");

    let answer = create_cluster_in(
        &router,
        REGION,
        cluster,
        serde_json::json!({
            "authenticationMode": "API",
            "bootstrapClusterCreatorAdminPermissions": false,
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "setup CreateCluster expected 200, got {answer:?}"
    );
    let entry = create_entry_in(&router, REGION, cluster, &created).await;
    assert_eq!(
        entry.status, 200,
        "setup CreateAccessEntry expected 200, got {entry:?}"
    );

    let listed = list_entries_in(&router, REGION, cluster).await;
    assert_eq!(
        listed_principals(&listed),
        vec![service_linked_role.clone(), created.clone()],
        "the service-linked role's entry sorts ahead of a principal under role/<name>, got \
         {listed:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE: the same holds for a cluster `UpdateClusterConfig` MOVES along the
// authentication-mode ladder: it holds the service's own entry from the moment it
// relies only on access entries, and not before; a cluster that serves no
// access-entry API answers no access-entry call at all.
// ---------------------------------------------------------------------------

/// Ask `UpdateClusterConfig` for `mode` and wait for the cluster to report it: when
/// the clock completes an update is the service's own span, so the move is polled
/// for as a CONDITION.
async fn move_cluster_onto(router: &MultiServiceRouter, cluster: &str, mode: &str) {
    crate::cluster_lifecycle::describe_when_active(router, cluster).await;
    let update = call(
        router,
        REGION,
        "POST",
        &format!("/clusters/{cluster}/update-config"),
        &serde_json::json!({ "accessConfig": { "authenticationMode": mode } }).to_string(),
    )
    .await;
    assert_eq!(
        update.status, 200,
        "UpdateClusterConfig to {mode:?} expected 200, got {update:?}"
    );
    poll_until(
        "the mode change",
        "the cluster reporting the new authentication mode",
        || crate::cluster_lifecycle::describe(router, cluster),
        |answer| answer.cluster()["accessConfig"]["authenticationMode"].as_str() == Some(mode),
    )
    .await;
}

#[tokio::test]
async fn a_cluster_moved_along_the_mode_ladder_files_the_entry_when_it_relies_on_entries() {
    let router = emulator();
    let service_linked_role = eks_service_linked_role_arn();
    let cluster = "slr-mode-change";

    // The control half first: created in the mode that authenticates through the
    // `aws-auth` ConfigMap alone, the cluster serves no access-entry API, so the
    // call that would report an entry is refused rather than answering with one.
    let created = create_cluster_in(
        &router,
        REGION,
        cluster,
        serde_json::json!({ "authenticationMode": "CONFIG_MAP" }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup CreateCluster expected 200, got {created:?}"
    );
    let refused = list_entries_in(&router, REGION, cluster).await;
    assert_eq!(
        (refused.status, error_code(&refused).as_str()),
        (400, "InvalidRequestException"),
        "a cluster authenticating through the ConfigMap alone serves no access-entry API, \
         got {refused:?}"
    );

    // Onto the mode that serves the API while KEEPING the ConfigMap: the service's
    // grant still lives there, so the listing is the creator's own grant alone.
    move_cluster_onto(&router, cluster, "API_AND_CONFIG_MAP").await;
    let listed = list_entries_in(&router, REGION, cluster).await;
    assert_eq!(
        listed.status, 200,
        "a cluster moved onto the API mode serves the access-entry API, got {listed:?}"
    );
    assert_eq!(
        listed_principals(&listed),
        as_listed(&[caller_arn()]),
        "a cluster that still keeps the ConfigMap must report exactly the grants the account \
         made, got {listed:?}"
    );
    let described = describe_entry_in(&router, REGION, cluster, &service_linked_role).await;
    assert_eq!(
        (described.status, error_code(&described).as_str()),
        (404, "ResourceNotFoundException"),
        "no access entry is filed for the service-linked role while the ConfigMap is kept, \
         got {described:?}"
    );

    // And onto the mode that drops the ConfigMap: from there the service's own
    // grant is an access entry of the cluster, beside the creator's.
    move_cluster_onto(&router, cluster, "API").await;
    let listed = list_entries_in(&router, REGION, cluster).await;
    assert_eq!(
        listed_principals(&listed),
        as_listed(&[caller_arn(), service_linked_role.clone()]),
        "a cluster relying only on access entries holds the service-linked role's entry, got \
         {listed:?}"
    );
    let described = describe_entry_in(&router, REGION, cluster, &service_linked_role).await;
    assert_eq!(
        described.status, 200,
        "the service-linked role's entry must read back once the cluster relies only on \
         access entries, got {described:?}"
    );
}
