// SPDX-License-Identifier: CC0-1.0

//! ONE READING OF THE ROLE AN ASSOCIATION'S `roleArn` NAMES, on both paths this crate reads
//! that value on: the eligibility gate that decides whether a pod identity association may
//! be recorded at all, and the session-vending path that names the session the exchange
//! mints from the same value.
//!
//! RULE: a `roleArn` names an IAM role exactly when it is a well-formed ARN of the `iam`
//! vendor whose resource field names the `role` resource type followed by a `/`-written
//! path and name — the vendor and the resource type being the ones the workspace's shared
//! requirement for "the ARN of an IAM role" fixes (`::service_common::arn::IAM_ROLE`) — and
//! the session vended for such a value is a session of the role that value itself names:
//! the partition, the account and the LAST `/`-separated segment of its resource.
//!
//! The rows span what that reading generalises over: the entity type the resource names
//! (including a type whose text merely opens with the role type), the separator after that
//! type, the depth of the path before the name, a path with no name after it, a name
//! carrying a colon, and the ARN's own vendor. Each row is driven through BOTH paths —
//! registered through the seam that gates it, then exchanged through
//! `AssumeRoleForPodIdentity` — so a reading that admitted a value on one path and not on
//! the other would fail here.

use service_com_amazonaws_eksauth_eksauthfrontend::state::{
    service_state, AssociationRefusal, ServiceAccountTokenRequest, DEFAULT_REGION,
};

use crate::assume_role_for_pod_identity::Harness;
use crate::assumed_role_user_id::session_name_of;

/// The cluster these rows are registered into — its own, so the shared harness's seeded
/// clusters are left exactly as they were.
const CLUSTER: &str = "role-resource-reading-cluster";

/// The Kubernetes namespace every row's service account lives in.
const NAMESPACE: &str = "default";

/// The pod every row's token is projected into.
const POD: &str = "role-resource-reading-pod";

/// The identity a session of the role a value names is reported as — read off that very
/// value rather than from the request or from state.
#[derive(Debug, Clone)]
struct NamedRole {
    partition: &'static str,
    account: String,
    /// The last `/`-separated segment of the resource field: IAM addresses a role by its
    /// name, so the path it sits under is not part of the session's identity.
    role_name: &'static str,
}

/// One candidate `roleArn`, and the role it names when it names one at all.
#[derive(Debug, Clone)]
struct Row {
    case: &'static str,
    role_arn: String,
    names_role: Option<NamedRole>,
}

fn names_a_role(
    case: &'static str,
    role_arn: String,
    partition: &'static str,
    account: &str,
    role_name: &'static str,
) -> Row {
    Row {
        case,
        role_arn,
        names_role: Some(NamedRole {
            partition,
            account: account.to_string(),
            role_name,
        }),
    }
}

fn names_no_role(case: &'static str, role_arn: String) -> Row {
    Row {
        case,
        role_arn,
        names_role: None,
    }
}

/// The candidate values, spanning the resource field's forms and the ARN's vendor.
fn rows() -> Vec<Row> {
    let account = engine::emulator_account_id();
    vec![
        names_a_role(
            "the role type and a bare name",
            format!("arn:aws:iam::{account}:role/resource-reading-plain"),
            "aws",
            account,
            "resource-reading-plain",
        ),
        names_a_role(
            "the role type and one path segment before the name",
            format!("arn:aws:iam::{account}:role/service-role/resource-reading-pathed"),
            "aws",
            account,
            "resource-reading-pathed",
        ),
        names_a_role(
            "a path of several segments before the name",
            format!("arn:aws:iam::{account}:role/team/platform/resource-reading-deep"),
            "aws",
            account,
            "resource-reading-deep",
        ),
        names_a_role(
            "a path segment spelled like the resource type itself",
            format!("arn:aws:iam::{account}:role/role/resource-reading-nested"),
            "aws",
            account,
            "resource-reading-nested",
        ),
        names_a_role(
            "a role name whose own text opens with the resource type",
            format!("arn:aws:iam::{account}:role/rolesmith"),
            "aws",
            account,
            "rolesmith",
        ),
        names_a_role(
            "a role of another partition and another twelve-digit account",
            "arn:aws-us-gov:iam::123456789012:role/gov/resource-reading-gov".to_string(),
            "aws-us-gov",
            "123456789012",
            "resource-reading-gov",
        ),
        names_no_role(
            "a resource type whose text merely opens with the role type",
            format!("arn:aws:iam::{account}:rolesmith/resource-reading-prefix"),
        ),
        names_no_role(
            "another IAM entity type",
            format!("arn:aws:iam::{account}:user/resource-reading-user"),
        ),
        names_no_role(
            "the role type and nothing after it",
            format!("arn:aws:iam::{account}:role"),
        ),
        names_no_role(
            "the role type and nothing after the separator",
            format!("arn:aws:iam::{account}:role/"),
        ),
        names_no_role(
            "a path with no name after it",
            format!("arn:aws:iam::{account}:role/resource-reading-path/"),
        ),
        names_no_role(
            "a colon where the separator after the type belongs",
            format!("arn:aws:iam::{account}:role:resource-reading-colon"),
        ),
        names_no_role(
            "a role name carrying a colon",
            format!("arn:aws:iam::{account}:role/resource-reading:colon"),
        ),
        names_no_role(
            "the role resource type under another vendor",
            format!("arn:aws:eks:us-east-1:{account}:role/resource-reading-eks"),
        ),
    ]
}

/// THE RULE, driven through both readings: the gate admits exactly the values that name an
/// IAM role, and the session the exchange then vends for an admitted value names the role
/// that value itself names.
#[tokio::test]
async fn the_role_an_arn_names_is_read_the_same_way_on_both_paths() {
    let harness = Harness::seeded();
    let state = service_state(&*harness.engine).expect("the in-memory engine carries this state");
    state
        .lock()
        .register_cluster(CLUSTER, DEFAULT_REGION)
        .expect("the cluster name is one EKS accepts");

    for (index, row) in rows().iter().enumerate() {
        let subject = format!("resource-reading-sa-{index}");

        // Path one: the eligibility gate, which decides whether the association exists.
        let refusal = state
            .lock()
            .associate_pod_identity(CLUSTER, NAMESPACE, &subject, &row.role_arn)
            .map(|association| association.association_id.clone())
            .err();
        let expected = row
            .names_role
            .is_none()
            .then_some(AssociationRefusal::RoleArn);
        assert_eq!(
            refusal, expected,
            "case {:?}: expected the registration seam to answer {expected:?} for {:?}, got \
             {refusal:?}",
            row.case, row.role_arn
        );

        // Path two: the exchange, which reads the same value to name the session it vends.
        let token = harness.token_request(
            CLUSTER,
            ServiceAccountTokenRequest::for_pod(NAMESPACE, &subject, POD),
        );
        let (status, body) = harness.assume(CLUSTER, &token).await;

        let Some(named) = row.names_role.as_ref() else {
            assert_eq!(
                status, 404,
                "case {:?}: expected the modelled not-found for a pair no association was \
                 recorded for, got {status} {body}",
                row.case
            );
            let held = state.lock().cluster(CLUSTER).is_some_and(|cluster| {
                cluster.association_for(NAMESPACE, &subject).is_some()
            });
            assert!(
                !held,
                "case {:?}: a value naming no role must leave the cluster holding no \
                 association for the pair",
                row.case
            );
            continue;
        };

        assert_eq!(
            status, 200,
            "case {:?}: expected the exchange to be served for {:?}, got {status} {body}",
            row.case, row.role_arn
        );
        let assume_role_id = body["assumedRoleUser"]["assumeRoleId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let session_name = session_name_of(&assume_role_id);
        assert!(
            !session_name.is_empty(),
            "case {:?}: the exchange reports the session it minted, got {assume_role_id:?}",
            row.case
        );
        let expected_arn = format!(
            "arn:{}:sts::{}:assumed-role/{}/{session_name}",
            named.partition, named.account, named.role_name
        );
        let reported = body["assumedRoleUser"]["arn"].as_str().unwrap_or_default();
        assert_eq!(
            reported, expected_arn,
            "case {:?}: expected the session of {:?} to be reported as {expected_arn:?}, got \
             {reported:?}",
            row.case, row.role_arn
        );
        let reported_role = body["podIdentityAssociation"]["associationId"]
            .as_str()
            .unwrap_or_default();
        assert!(
            !reported_role.is_empty(),
            "case {:?}: the exchange reports the association it resolved, got {}",
            row.case,
            body["podIdentityAssociation"]
        );
    }
}
