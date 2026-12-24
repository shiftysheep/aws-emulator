// SPDX-License-Identifier: CC0-1.0

//! The two AWS-global reference catalogs this service answers from, asserted to be COMPLETE
//! over the prefix each projects — the gap this suite is about is a member MISSING from one of
//! them, which no read of a member that IS carried can show.
//!
//! RULE: an enumeration of a prefix of AWS's own managed-policy namespace
//! (`arn:aws:iam::aws:policy/…`) reports EVERY policy AWS publishes under that prefix —
//! membership is the ARN AWS publishes, which is its path together with its friendly name —
//! and each member carries that policy's own `PolicyId`, `DefaultVersionId`, `CreateDate` and
//! `UpdateDate`, the values published for that ARN in every account. The same holds of the
//! service catalogue a last-accessed report projects: it enumerates EVERY service namespace
//! the published catalog reports data for, ascending by namespace, so the namespace and the
//! name at each position are the ones AWS reports there and no namespace is skipped — a
//! skipped one moves every later entry and makes a positional read name the wrong service.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the path AWS
//! files the policy under, whether AWS reserves it for the service-linked role it was written
//! for, how long ago it was published and how many times it has been revised, and — for the
//! namespace catalogue — whether a namespace is one of a run of adjacent ones or stands alone.
//!
//! What the sibling suites own and this one does not repeat: the per-entry publication data a
//! read reports (`tests/all/published_catalog_revision_data.rs`), the catalog's ids and
//! instants as constants (`tests/all/published_catalog_constants.rs`), and the report's paging
//! (`tests/all/service_last_accessed_details.rs`).
//!
//! The awsQuery harness (`router`, `call`, `element`, `await_completed_report`,
//! `read_report_page`) is the one `tests/all/user_lifecycle.rs` owns, and the page walk is
//! `tests/all/published_policy_families.rs`'s.

use std::collections::BTreeSet;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::published_policy_families::walk_policies;
use crate::user_lifecycle::{await_completed_report, call, element, read_report_page, router};

/// Members of the published catalog this suite reads back, as `(path, name)`.
///
/// SOURCE: the AWS Managed Policy Reference, which publishes each of these at this path under
/// this friendly name. The rows span every path AWS files its managed policies under,
/// policies it reserves for a service-linked role and policies it does not, names in the
/// `AWS…`, `Amazon…` and service-named forms, and policies published years apart — and they
/// include members no report cited, so the rule is asserted beyond the examples.
const PUBLISHED_MEMBERS: &[(&str, &str)] = &[
    ("/", "AmazonS3FullAccess"),
    ("/aws-service-role/", "APIGatewayServiceRolePolicy"),
    ("/aws-service-role/", "AWSAppMeshPreviewServiceRolePolicy"),
    ("/aws-service-role/", "AWSEC2SpotServiceRolePolicy"),
    ("/aws-service-role/", "AmazonElasticsearchServiceRolePolicy"),
    ("/aws-service-role/", "ElasticLoadBalancingServiceRolePolicy"),
    ("/aws-service-role/", "WAFV2LoggingServiceRolePolicy"),
    ("/job-function/", "DataScientist"),
    ("/root-task/", "S3UnlockBucketPolicy"),
    ("/service-role/", "AWSLambdaRole"),
    ("/service-role/", "AWSIoTRuleActions"),
    (
        "/service-role/",
        "AWSElasticDisasterRecoveryStagingAccountPolicy_v2",
    ),
    (
        "/service-role/",
        "AmazonSageMakerServiceCatalogProductsLambdaServiceRolePolicy",
    ),
    ("/service-role/", "VMImportExportRoleForAWSConnector"),
];

/// Service namespaces a last-accessed report enumerates NEXT TO EACH OTHER, with the name the
/// report publishes for each.
///
/// SOURCE: the Service Authorization Reference, which `ServiceLastAccessed$ServiceNamespace`
/// points at for a service's prefix, and the name last-accessed data reports that prefix
/// under. A run rather than single rows because the defect a missing namespace causes is
/// POSITIONAL: the run is reported with nothing between its members, so a namespace left out
/// of the catalog shows up as a gap here.
const ADJACENT_NAMESPACES: &[(&str, &str)] = &[
    ("bedrock", "Amazon Bedrock"),
    ("bedrock-agentcore", "Amazon Bedrock Agentcore"),
    ("bedrock-mantle", "Amazon Bedrock Powered by AWS Mantle"),
    ("billing", "AWS Billing"),
    ("billingconductor", "AWS Billing Conductor"),
];

/// Service namespaces the report enumerates somewhere, with the name it publishes for each —
/// rows away from the run above, so the table spans the catalogue rather than one of its
/// neighbourhoods. SOURCE: as [`ADJACENT_NAMESPACES`].
const REPORTED_NAMESPACES: &[(&str, &str)] = &[
    ("a4b", "Alexa for Business"),
    ("batch", "AWS Batch"),
    ("braket", "Amazon Braket"),
    ("cassandra", "Amazon Keyspaces (for Apache Cassandra)"),
    ("execute-api", "Amazon API Gateway"),
];

/// The version number AWS publishes a policy at that it has never revised, whose two instants
/// are therefore one instant (`Policy$UpdateDate`).
const FIRST_VERSION: &str = "v1";

/// The ARN AWS publishes a managed policy under: `arn:aws:iam::aws:policy<path><name>`.
fn published_arn(path: &str, policy_name: &str) -> String {
    format!("arn:aws:iam::aws:policy{path}{policy_name}")
}

/// Every ARN the catalog carries under `path`, ascending — what an enumeration of that prefix
/// has to report, taken from the catalog itself so a policy added later is covered too.
fn carried_under(path: &str) -> Vec<String> {
    let mut arns: Vec<String> = state::AWS_MANAGED_POLICIES
        .iter()
        .filter(|entry| entry.path == path)
        .map(|entry| entry.arn())
        .collect();
    arns.sort();
    arns
}

/// What `GetPolicy` reports for `arn`, which must resolve.
async fn read_policy(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
    let (status, body) = call(router, "GetPolicy", &[("PolicyArn", arn)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the published namespace must resolve this ARN, got {status}: {body}"
    );
    body
}

/// RULE: every ARN AWS publishes in its managed-policy namespace resolves, and the enumeration
/// of the path it is published at reports it — so a client that asserts on a managed policy's
/// existence, or resolves one by ARN, gets the same answer AWS gives.
#[tokio::test]
async fn every_published_member_resolves_and_is_enumerated_under_its_path() {
    let router = router();

    let mut ids: BTreeSet<String> = BTreeSet::new();
    for (path, policy_name) in PUBLISHED_MEMBERS {
        let arn = published_arn(path, policy_name);
        let case = arn.clone();

        let body = read_policy(&router, &case, &arn).await;
        assert_eq!(
            (
                element(&body, "Arn"),
                element(&body, "PolicyName"),
                element(&body, "Path"),
            ),
            (
                arn.clone(),
                (*policy_name).to_string(),
                (*path).to_string(),
            ),
            "case {case:?}: expected the identity its published ARN spells, got {body}"
        );

        // The publication data is this policy's own: an id out of the published id space that
        // names it and no other member, a version number, and two instants that agree about
        // whether the policy has been revised.
        let policy_id = element(&body, "PolicyId");
        crate::aws_reference_catalog_metadata::assert_published_policy_id(&case, &policy_id);
        assert!(
            ids.insert(policy_id.clone()),
            "case {case:?}: a PolicyId names ONE policy, but {policy_id:?} repeats"
        );
        let version = element(&body, "DefaultVersionId");
        let created = element(&body, "CreateDate");
        let updated = element(&body, "UpdateDate");
        if version == FIRST_VERSION {
            assert_eq!(
                created, updated,
                "case {case:?}: a policy at {FIRST_VERSION} reports one instant for both \
                 members, got {created:?} and {updated:?}"
            );
        } else {
            assert!(
                created < updated,
                "case {case:?}: a revised policy was revised after it was published, got \
                 {created:?} and {updated:?}"
            );
        }

        // And the enumeration of its prefix reports it, which is how a client discovers it
        // without knowing its name.
        let enumerated = walk_policies(
            &router,
            &case,
            &[("Scope", "AWS"), ("PathPrefix", path), ("MaxItems", "100")],
            "Arn",
        )
        .await;
        assert!(
            enumerated.contains(&arn),
            "case {case:?}: the enumeration of {path:?} must report this policy, got {} \
             members without it",
            enumerated.len()
        );
    }
}

/// RULE: the enumeration of a path reports EVERY policy the published namespace holds there
/// and nothing else, ascending by ARN — asserted over every path the catalog carries rather
/// than the two this report was filed about.
#[tokio::test]
async fn an_enumeration_of_a_path_reports_the_whole_namespace_under_it() {
    let router = router();

    let mut paths: Vec<&'static str> = state::AWS_MANAGED_POLICIES
        .iter()
        .map(|entry| entry.path)
        .collect();
    paths.sort_unstable();
    paths.dedup();
    assert!(
        paths.len() >= 2,
        "AWS publishes its managed policies under more than one path, got {paths:?}"
    );

    for path in paths {
        let case = format!("the enumeration of {path}");
        let enumerated = walk_policies(
            &router,
            &case,
            &[("Scope", "AWS"), ("PathPrefix", path), ("MaxItems", "100")],
            "Arn",
        )
        .await;
        // A prefix admits the paths below it as well, which only the account root has here.
        let expected = if path == "/" {
            let mut every: Vec<String> = state::AWS_MANAGED_POLICIES
                .iter()
                .map(|entry| entry.arn())
                .collect();
            every.sort();
            every
        } else {
            carried_under(path)
        };
        assert_eq!(
            enumerated, expected,
            "case {case:?}: expected every policy the namespace holds under it, in ARN order"
        );
    }
}

/// RULE: a service-last-accessed report enumerates every service namespace the published
/// catalog reports data for, ascending, so a run of adjacent namespaces is reported with
/// nothing between its members and each carries the name AWS reports it under.
#[tokio::test]
async fn the_report_enumerates_adjacent_namespaces_without_a_gap() {
    let router = router();
    let case = "the namespace catalogue";
    let user_name = "namespace-catalogue-user";

    let (status, body) = call(&router, "CreateUser", &[("UserName", user_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture CreateUser must succeed, got {status}: {body}"
    );
    let user_arn = element(&body, "Arn");
    let (status, body) = call(
        &router,
        "PutUserPolicy",
        &[
            ("UserName", user_name),
            ("PolicyName", "reaches-every-service"),
            (
                "PolicyDocument",
                r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#,
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture PutUserPolicy must succeed, got {status}: {body}"
    );

    let (status, body) = call(
        &router,
        "GenerateServiceLastAccessedDetails",
        &[("Arn", user_arn.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GenerateServiceLastAccessedDetails must succeed, got {status}: {body}"
    );
    let job_id = element(&body, "JobId");
    await_completed_report(&router, case, &job_id).await;

    // One page as wide as `maxItemsType` admits, so the whole catalogue is read at once and a
    // position in it is a position in the report.
    let read = read_report_page(&router, case, &job_id, Some(1_000), None).await;
    assert!(
        !read.is_truncated && read.marker.is_none(),
        "case {case:?}: a page that wide leaves nothing remaining, got truncated={} \
         marker={:?}",
        read.is_truncated,
        read.marker
    );
    assert_eq!(
        read.namespaces.len(),
        state::last_accessed_services().count(),
        "case {case:?}: expected one entry per service the published catalog reports data \
         for, got {} entries",
        read.namespaces.len()
    );
    for pair in read.namespaces.windows(2) {
        assert!(
            pair[0] < pair[1],
            "case {case:?}: the report ascends by namespace, got {:?} before {:?}",
            pair[0],
            pair[1]
        );
    }

    // The run: each member is reported at the position after the one before it, so nothing
    // AWS reports between them is missing from the catalogue.
    let mut previous: Option<(usize, &str)> = None;
    for (namespace, service_name) in ADJACENT_NAMESPACES {
        let position = read
            .namespaces
            .iter()
            .position(|reported| reported == namespace)
            .unwrap_or_else(|| {
                panic!("case {namespace:?}: the report must enumerate this namespace")
            });
        assert_eq!(
            read.names[position], *service_name,
            "case {namespace:?}: expected the name the report publishes for it, got {:?}",
            read.names[position]
        );
        if let Some((before, earlier)) = previous {
            assert_eq!(
                position,
                before + 1,
                "case {namespace:?}: expected it reported straight after {earlier:?}, got {:?} \
                 between them",
                &read.namespaces[before + 1..position]
            );
        }
        previous = Some((position, namespace));
    }

    // And rows away from that run, so the table spans the catalogue: each is enumerated under
    // the name the report publishes for it.
    for (namespace, service_name) in REPORTED_NAMESPACES {
        let position = read
            .namespaces
            .iter()
            .position(|reported| reported == namespace)
            .unwrap_or_else(|| {
                panic!("case {namespace:?}: the report must enumerate this namespace")
            });
        assert_eq!(
            read.names[position], *service_name,
            "case {namespace:?}: expected the name the report publishes for it, got {:?}",
            read.names[position]
        );
    }
}
