// SPDX-License-Identifier: CC0-1.0

//! The CREATE-AND-WAIT PREFIX every Amazon EKS flow starts with, driven on the assembled
//! emulator where the services a create resolves its inputs against are really mounted.
//!
//! RULE 1 (the prefix is terminal): a `CreateCluster` whose `roleArn` names a role this
//! account HOLDS and whose `resourcesVpcConfig.subnetIds` name subnets Amazon EC2 resolves
//! in two Availability Zones is ACCEPTED — answered 200 with a `CREATING` cluster, never
//! `InvalidParameterException` — on its FIRST attempt, with no retry loop; the control
//! plane then walks to `ACTIVE` on its own, observable through `DescribeCluster` with no
//! further prompting. A create a client has to resend because the service keeps refusing a
//! role that exists would make the prefix consume the session a client reserved for the
//! work AFTER the cluster is up; this suite is what says it does not.
//!
//! RULE 2 (the cluster is usable in the SAME session): once that cluster reports `ACTIVE`,
//! the operations a client drives on it answer their own modelled contract — the EKS Pod
//! Identity listing pages at the size asked for and refuses one outside its `@range`
//! (`maxResults` is a `ListPodIdentityAssociationsMaxResults`, `@range {min: 1, max: 100}`)
//! with the sentence that family states, and a repeated `UpdateAccessEntry` carrying the
//! SAME `@idempotencyToken` is APPLIED again, keeping `createdAt` and the groups while
//! `modifiedAt` moves forward.
//!
//! Why here rather than in the EKS crate: the prefix is cross-service by construction — IAM
//! holds the role, and Amazon EC2 holds the subnets and reports the zones they sit in — so
//! a single-service router has nothing to resolve those inputs against. What an add-on's
//! `configurationValues` then do to the workload the dialled cluster runs is the subject of the
//! owning crate's `tests/all/addon_configuration_reaches_the_workload.rs` and is not driven
//! again here: this one test target links every service crate of the workspace, so a second copy
//! of a chain already pinned is reach spent twice.
//!
//! The rows of RULE 1 differ along what the rule generalises over: the path the role sits
//! under (IAM addresses a role by NAME, so a role under a path of its own is a different
//! lookup), whether a managed policy is attached to it, how many subnets the request names
//! across those two zones, and whether the create bootstraps the creator's admin access
//! entry.
//!
//! Nothing here waits a span out or asserts on elapsed time: every settled state is reached
//! by LOOKING AGAIN through the shared [`crate::eks_service_endpoints::read_until`], whose
//! wait is taken on the runtime the emulator is served by.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use aws_emulator_router::{build_router, InMemoryEngine};

use crate::eks_service_endpoints::{look_again, read_until, BOOT_STACK_SIZE};
use crate::eks_wire::{ec2, eks, iam, Answer, REGION};
use crate::query_wire::{element, form_encode, is_minted_uuid, opt_element};

/// The bounds every `maxResults` of this API declares (`smithy_query(query="operation",
/// operation="ListPodIdentityAssociations")` reports `@range {min: 1, max: 100}`). The
/// sentence below is the one the access-management and EKS Pod Identity reads refuse a page
/// size outside them with, written out here rather than imported so a wrong constant in the
/// implementation cannot make this suite pass: everything but the two bounds is fixed text.
const MIN_MAX_RESULTS: i64 = 1;
/// See [`MIN_MAX_RESULTS`].
const MAX_MAX_RESULTS: i64 = 100;

/// The sentence those reads state for a page size outside the bounds above.
fn page_size_sentence() -> String {
    format!("maxResults must be a number between {MIN_MAX_RESULTS} and {MAX_MAX_RESULTS}.")
}

/// The trust policy the cluster role carries: Amazon EKS is the principal that assumes the
/// role a cluster hands it.
///
/// Written with no `&`, `=`, `+` or `%`, so it travels in an `awsQuery` form body as
/// written.
const CLUSTER_ROLE_TRUST: &str = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
     \"Principal\":{\"Service\":\"eks.amazonaws.com\"},\"Action\":\"sts:AssumeRole\"}]}";

/// The trust policy the principal an access entry names carries — an Amazon EC2 role of
/// this account, which is what a role an access entry maps into the cluster looks like.
const EC2_ROLE_TRUST: &str = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
     \"Principal\":{\"Service\":\"ec2.amazonaws.com\"},\"Action\":\"sts:AssumeRole\"}]}";

/// The managed policy a cluster role is given in the documented setup, which one row
/// attaches — so a role carrying an attached policy is covered beside a bare one.
const CLUSTER_POLICY_ARN: &str = "arn:aws:iam::aws:policy/AmazonEKSClusterPolicy";

/// The emulator every test below drives: the whole assembled router, on a runtime carrying
/// the IO driver a cluster's own Kubernetes API listener is opened on.
fn emulator() -> (MultiServiceRouter, tokio::runtime::Runtime) {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = build_router(engine);
    // These rows exercise handler behaviour, not request signing.
    router.set_request_authentication(false);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("a runtime with the IO driver");
    (router, runtime)
}

/// The network a control plane is placed in: one VPC with `subnets` subnets, one in each of
/// two Availability Zones and any further one sharing a zone — created through Amazon EC2
/// itself, so the zones a create is judged on are the ones EC2 reports.
fn network(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    subnets: usize,
) -> Vec<String> {
    let created = ec2(router, runtime, "CreateVpc", &[("CidrBlock", "10.12.0.0/16")]);
    assert_eq!(
        created.status, 200,
        "setup: CreateVpc must succeed, got {created:?}"
    );
    let vpc_id = opt_element(&created.text, "vpcId")
        .unwrap_or_else(|| panic!("setup: no <vpcId> in {}", created.text));
    let zones = [format!("{REGION}a"), format!("{REGION}b")];
    let mut ids = Vec::new();
    for index in 0..subnets {
        let cidr = format!("10.12.{}.0/24", index + 1);
        // The first two subnets sit in DIFFERENT zones; a third shares the second zone, so
        // a longer list still describes exactly the two zones a control plane needs.
        let zone = &zones[index.min(1)];
        let answer = ec2(
            router,
            runtime,
            "CreateSubnet",
            &[
                ("VpcId", vpc_id.as_str()),
                ("CidrBlock", cidr.as_str()),
                ("AvailabilityZone", zone.as_str()),
            ],
        );
        assert_eq!(
            answer.status, 200,
            "setup: CreateSubnet {cidr} must succeed, got {answer:?}"
        );
        ids.push(
            opt_element(&answer.text, "subnetId")
                .unwrap_or_else(|| panic!("setup: no <subnetId> in {}", answer.text)),
        );
    }
    ids
}

/// Create the IAM role `name` under `path` with `trust`, and attach `policy` when the
/// caller names one. Answers the ARN IAM reports for it, which is the value a create hands
/// Amazon EKS.
fn create_role(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    name: &str,
    path: Option<&str>,
    trust: &str,
    policy: Option<&str>,
) -> String {
    let mut params = vec![("RoleName", name), ("AssumeRolePolicyDocument", trust)];
    if let Some(path) = path {
        params.push(("Path", path));
    }
    let created = iam(router, runtime, "CreateRole", &params);
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateRole {name} must succeed, got {created:?}"
    );
    if let Some(policy) = policy {
        let attached = iam(
            router,
            runtime,
            "AttachRolePolicy",
            &[("RoleName", name), ("PolicyArn", policy)],
        );
        assert_eq!(
            attached.status, 200,
            "case {case:?}: AttachRolePolicy on {name} must succeed, got {attached:?}"
        );
    }
    // The ARN IAM itself reports, rather than one composed here: the role the create names
    // is the role IAM holds.
    element(&created.text, "Arn")
}

/// `DescribeCluster` until the cluster reports `ACTIVE`, answered as that read.
///
/// The wait is on the CONDITION: it looks again until the status the clock owes the cluster
/// is there, so a loaded host only makes it slower rather than failing it.
fn active_cluster(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    cluster: &str,
) -> Answer {
    read_until(
        runtime,
        &format!(
            "case {case:?}: the clock to owe {cluster} ACTIVE with no further prompting"
        ),
        || eks(router, runtime, "GET", &format!("/clusters/{cluster}"), None),
        |answer| answer.status == 200 && answer.body["cluster"]["status"] == json!("ACTIVE"),
    )
}

/// One row of RULE 1's table.
struct Row {
    case: &'static str,
    /// The role's own name, unique per row so one row's IAM state is not another's.
    role_name: &'static str,
    /// The path the role is created under, `None` for IAM's default path.
    path: Option<&'static str>,
    /// Whether the documented managed policy is attached to it.
    attach_policy: bool,
    /// How many subnets the create names, across the two zones the network has.
    subnets: usize,
    /// What `accessConfig.bootstrapClusterCreatorAdminPermissions` the create carries,
    /// `None` for a create that leaves the member out.
    bootstrap_admin: Option<bool>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a role at IAM's default path, two subnets, creator admin asked for",
            role_name: "prefixClusterRole",
            path: None,
            attach_policy: false,
            subnets: 2,
            bootstrap_admin: Some(true),
        },
        Row {
            case: "a role under a path of its own with the cluster policy attached, three \
                   subnets, creator admin off",
            role_name: "prefixPathedClusterRole",
            path: Some("/service-role/"),
            attach_policy: true,
            subnets: 3,
            bootstrap_admin: Some(false),
        },
        Row {
            case: "a bare role and a create that leaves the creator-admin member out",
            role_name: "prefixBareClusterRole",
            path: None,
            attach_policy: false,
            subnets: 2,
            bootstrap_admin: None,
        },
    ]
}

/// The `CreateCluster` body a row sends.
fn create_body(row: &Row, name: &str, role: &str, subnets: &[String]) -> Value {
    let mut body = json!({
        "name": name,
        "roleArn": role,
        "resourcesVpcConfig": {
            "subnetIds": &subnets[..row.subnets],
            "endpointPublicAccess": true,
        },
    });
    let mut access = json!({ "authenticationMode": "API" });
    if let Some(bootstrap) = row.bootstrap_admin {
        access["bootstrapClusterCreatorAdminPermissions"] = json!(bootstrap);
    }
    body["accessConfig"] = access;
    body
}

#[test]
fn the_create_and_wait_prefix_is_accepted_on_its_first_attempt_and_settles_active() {
    std::thread::Builder::new()
        .name("eks-prefix-terminal".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let (router, runtime) = emulator();
            let subnets = network(&router, &runtime, 3);

            for (index, row) in rows().iter().enumerate() {
                let case = row.case;
                let role = create_role(
                    &router,
                    &runtime,
                    case,
                    row.role_name,
                    row.path,
                    CLUSTER_ROLE_TRUST,
                    row.attach_policy.then_some(CLUSTER_POLICY_ARN),
                );
                let name = format!("prefix-terminal-{index}");

                // ONE attempt: the create is sent exactly once, and what it answers is what
                // a client that retries only `InvalidParameterException` would branch on.
                let created = eks(
                    &router,
                    &runtime,
                    "POST",
                    "/clusters",
                    Some(create_body(row, &name, &role, &subnets)),
                );
                assert_ne!(
                    created.error_type.as_deref(),
                    Some("InvalidParameterException"),
                    "case {case:?}: a role this account holds is not a bad parameter, got {}",
                    created.text
                );
                assert_eq!(
                    created.status, 200,
                    "case {case:?}: the first attempt must be accepted, got {created:?}"
                );
                assert_eq!(
                    created.body["cluster"]["status"],
                    json!("CREATING"),
                    "case {case:?}: an accepted create answers a CREATING cluster, got {}",
                    created.text
                );
                assert_eq!(
                    created.body["cluster"]["roleArn"],
                    json!(role),
                    "case {case:?}: the create echoes the role it was given, got {}",
                    created.text
                );

                // And the control plane walks to ACTIVE on its own: nothing below prompts
                // it, and no second create is sent.
                let active = active_cluster(&router, &runtime, case, &name);
                assert_eq!(
                    active.body["cluster"]["roleArn"],
                    json!(role),
                    "case {case:?}: the settled cluster still carries that role, got {}",
                    active.text
                );
                assert!(
                    active.body["cluster"]["endpoint"].is_string(),
                    "case {case:?}: an ACTIVE cluster publishes the address of its API \
                     server, got {}",
                    active.text
                );
            }
        })
        .expect("spawn the suite's thread")
        .join()
        .expect("the suite runs to completion");
}

/// `ListPodIdentityAssociations` with the query string `query`.
fn list_associations(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    cluster: &str,
    query: &str,
) -> Answer {
    eks(
        router,
        runtime,
        "GET",
        &format!("/clusters/{cluster}/pod-identity-associations?{query}"),
        None,
    )
}

/// The association ids one page reports, in the order it reports them.
fn listed_ids(answer: &Answer) -> Vec<String> {
    answer.body["associations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|summary| summary["associationId"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn an_active_clusters_graded_operations_are_reachable_in_the_same_session() {
    std::thread::Builder::new()
        .name("eks-prefix-session".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let (router, runtime) = emulator();
            // The network is built for the row this test drives, so the row decides how many
            // subnets there are rather than the two numbers agreeing by coincidence.
            let table = rows();
            let row = &table[0];
            let subnets = network(&router, &runtime, row.subnets);
            let case = "the operations a client drives after the cluster is ACTIVE";
            let role = create_role(
                &router,
                &runtime,
                case,
                "sessionClusterRole",
                None,
                CLUSTER_ROLE_TRUST,
                Some(CLUSTER_POLICY_ARN),
            );
            let pod_role = create_role(
                &router,
                &runtime,
                case,
                "sessionPodRole",
                None,
                "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
                 \"Principal\":{\"Service\":\"pods.eks.amazonaws.com\"},\
                 \"Action\":[\"sts:AssumeRole\",\"sts:TagSession\"]}]}",
                None,
            );
            let principal = create_role(
                &router,
                &runtime,
                case,
                "sessionAccessPrincipal",
                None,
                EC2_ROLE_TRUST,
                None,
            );

            let cluster = "prefix-session";
            let created = eks(
                &router,
                &runtime,
                "POST",
                "/clusters",
                Some(create_body(row, cluster, &role, &subnets)),
            );
            assert_eq!(
                created.status, 200,
                "case {case:?}: the cluster must be created on its first attempt, got \
                 {created:?}"
            );
            active_cluster(&router, &runtime, case, cluster);

            // ------------------------------------------------------------------
            // The EKS Pod Identity listing: it pages at the size asked for, and
            // refuses one outside the bounds its member declares.
            // ------------------------------------------------------------------
            let mut created_ids = Vec::new();
            for service_account in ["sim2real-one", "sim2real-two"] {
                let association = eks(
                    &router,
                    &runtime,
                    "POST",
                    &format!("/clusters/{cluster}/pod-identity-associations"),
                    Some(json!({
                        "namespace": "default",
                        "serviceAccount": service_account,
                        "roleArn": pod_role,
                    })),
                );
                assert_eq!(
                    association.status, 200,
                    "case {case:?}: CreatePodIdentityAssociation for {service_account} must \
                     answer 200, got {association:?}"
                );
                created_ids.push(
                    association.body["association"]["associationId"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                );
            }
            created_ids.sort();

            let whole = list_associations(&router, &runtime, cluster, "maxResults=100");
            assert_eq!(
                whole.status, 200,
                "case {case:?}: a page size at the maximum must be served, got {whole:?}"
            );
            let mut whole_ids = listed_ids(&whole);
            whole_ids.sort();
            assert_eq!(
                whole_ids, created_ids,
                "case {case:?}: a page of 100 lists every association, got {}",
                whole.text
            );
            assert!(
                whole.body["nextToken"].is_null(),
                "case {case:?}: a page that held everything carries no nextToken, got {}",
                whole.text
            );

            let first = list_associations(&router, &runtime, cluster, "maxResults=1");
            assert_eq!(
                first.status, 200,
                "case {case:?}: a page size of one must be served, got {first:?}"
            );
            assert_eq!(
                listed_ids(&first).len(),
                1,
                "case {case:?}: a page of one lists one association, got {}",
                first.text
            );
            let token = first.body["nextToken"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: a partial page carries a nextToken, got {}",
                        first.text
                    )
                })
                .to_string();
            let second = list_associations(
                &router,
                &runtime,
                cluster,
                &format!("maxResults=1&nextToken={}", form_encode(&token)),
            );
            assert_eq!(
                second.status, 200,
                "case {case:?}: the next page must be served, got {second:?}"
            );
            let mut walked = listed_ids(&first);
            walked.extend(listed_ids(&second));
            walked.sort();
            assert_eq!(
                walked, created_ids,
                "case {case:?}: the walk completes the set, got {} then {}",
                first.text, second.text
            );

            // Each published bound is served, and one past it on either side is refused with
            // this family's own sentence.
            for asked in [MIN_MAX_RESULTS, MAX_MAX_RESULTS] {
                let served =
                    list_associations(&router, &runtime, cluster, &format!("maxResults={asked}"));
                assert_eq!(
                    served.status, 200,
                    "case {case:?}: maxResults={asked} is inside the published bounds, got \
                     {served:?}"
                );
            }
            for asked in [MIN_MAX_RESULTS - 1, MAX_MAX_RESULTS + 1] {
                let refused =
                    list_associations(&router, &runtime, cluster, &format!("maxResults={asked}"));
                assert_eq!(
                    (refused.status, refused.error_type.as_deref()),
                    (400, Some("InvalidParameterException")),
                    "case {case:?}: maxResults={asked} must be refused 400 \
                     InvalidParameterException, got {refused:?}"
                );
                assert_eq!(
                    refused.message(),
                    page_size_sentence(),
                    "case {case:?}: maxResults={asked} must carry this family's sentence, got {}",
                    refused.text
                );
            }
            // A refusal changes nothing about what the listing holds.
            let again = list_associations(&router, &runtime, cluster, "maxResults=100");
            let mut again_ids = listed_ids(&again);
            again_ids.sort();
            assert_eq!(
                again_ids, created_ids,
                "case {case:?}: the refusals left the listing untouched, got {}",
                again.text
            );

            // ------------------------------------------------------------------
            // The access entry: a repeated update carrying the SAME idempotency
            // token is applied again.
            // ------------------------------------------------------------------
            let label = form_encode(&principal);
            let entry = eks(
                &router,
                &runtime,
                "POST",
                &format!("/clusters/{cluster}/access-entries"),
                Some(json!({
                    "principalArn": principal,
                    "kubernetesGroups": ["sim2real-readers"],
                    "type": "STANDARD",
                })),
            );
            assert_eq!(
                entry.status, 200,
                "case {case:?}: CreateAccessEntry must answer 200, got {entry:?}"
            );
            assert_eq!(
                entry.body["accessEntry"]["principalArn"],
                json!(principal),
                "case {case:?}: the create echoes the principal it was given, got {}",
                entry.text
            );
            assert_eq!(
                entry.body["accessEntry"]["kubernetesGroups"],
                json!(["sim2real-readers"]),
                "case {case:?}: the create echoes the groups it was given, got {}",
                entry.text
            );
            // The ARN form an access entry carries: the partition, Region, account, cluster
            // and principal segments are this run's values; everything else is fixed.
            let arn = entry.body["accessEntry"]["accessEntryArn"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let prefix = format!(
                "arn:aws:eks:{REGION}:{}:access-entry/{cluster}/role/",
                engine::emulator_account_id()
            );
            assert!(
                arn.starts_with(&prefix),
                "case {case:?}: the access entry ARN must be of the form {prefix}<…>, got {arn:?}"
            );
            let last = arn.rsplit('/').next().unwrap_or_default();
            assert!(
                is_minted_uuid(last),
                "case {case:?}: the ARN's last segment must be the entry's own id, got {arn:?}"
            );
            let created_at = entry.body["accessEntry"]["createdAt"].clone();

            let groups = json!(["sim2real-writers", "sim2real-auditors"]);
            let update = json!({
                "kubernetesGroups": groups,
                "clientRequestToken": "4f1a6d5e-6f0b-4f7a-9c21-4a1d2e3f4b5c",
            });
            let first_update = eks(
                &router,
                &runtime,
                "POST",
                &format!("/clusters/{cluster}/access-entries/{label}"),
                Some(update.clone()),
            );
            assert_eq!(
                first_update.status, 200,
                "case {case:?}: UpdateAccessEntry must answer 200, got {first_update:?}"
            );
            assert_eq!(
                first_update.body["accessEntry"]["kubernetesGroups"], groups,
                "case {case:?}: the update writes the groups it was given, got {}",
                first_update.text
            );
            let first_modified = first_update.body["accessEntry"]["modifiedAt"]
                .as_f64()
                .unwrap_or_default();
            assert!(
                first_modified >= created_at.as_f64().unwrap_or_default(),
                "case {case:?}: the update's modifiedAt is at or after createdAt, got {}",
                first_update.text
            );

            // The SAME request, resent under the SAME token, is applied again — with a
            // later stamp. The clock is given a look to move in first ([`look_again`], taken
            // on the runtime the emulator is served by), so what the row reads is the
            // re-stamping rather than how coarse this host's clock is.
            look_again(&runtime);
            let resent = eks(
                &router,
                &runtime,
                "POST",
                &format!("/clusters/{cluster}/access-entries/{label}"),
                Some(update),
            );
            assert_eq!(
                resent.status, 200,
                "case {case:?}: the resent update must answer 200, got {resent:?}"
            );
            assert_eq!(
                resent.body["accessEntry"]["kubernetesGroups"], groups,
                "case {case:?}: the resend keeps the groups, got {}",
                resent.text
            );
            assert_eq!(
                resent.body["accessEntry"]["createdAt"], created_at,
                "case {case:?}: the resend keeps the original createdAt, got {}",
                resent.text
            );
            let resent_modified = resent.body["accessEntry"]["modifiedAt"]
                .as_f64()
                .unwrap_or_default();
            assert!(
                resent_modified > first_modified,
                "case {case:?}: the resend re-stamps modifiedAt ({resent_modified} must be \
                 later than {first_modified}), got {}",
                resent.text
            );

            let described = eks(
                &router,
                &runtime,
                "GET",
                &format!("/clusters/{cluster}/access-entries/{label}"),
                None,
            );
            assert_eq!(
                described.status, 200,
                "case {case:?}: DescribeAccessEntry must answer 200, got {described:?}"
            );
            assert_eq!(
                described.body["accessEntry"]["modifiedAt"],
                resent.body["accessEntry"]["modifiedAt"],
                "case {case:?}: the read converges on the stamp the resend wrote, got {}",
                described.text
            );
            assert_eq!(
                described.body["accessEntry"]["kubernetesGroups"], groups,
                "case {case:?}: the read converges on those groups, got {}",
                described.text
            );
        })
        .expect("spawn the suite's thread")
        .join()
        .expect("the suite runs to completion");
}
