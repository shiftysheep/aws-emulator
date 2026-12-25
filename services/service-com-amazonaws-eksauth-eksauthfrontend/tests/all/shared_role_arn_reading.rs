// SPDX-License-Identifier: CC0-1.0

//! THE ONE READING OF A POD IDENTITY ASSOCIATION'S `roleArn`: the six fields of the value
//! an association binds are read through the workspace's one ARN parse,
//! `::service_common::arn::parse_of`, on BOTH paths this crate reads that value on — the
//! eligibility gate that decides whether the association may be recorded at all, which
//! split the value itself before this test, and the session-vending path, which already
//! asked the shared parse — so the two cannot come to disagree about what an ARN is.
//!
//! RULE: a `roleArn` names an IAM role exactly when the shared parse reads a well-formed
//! ARN of the `iam` vendor out of it (six fields, a literal `arn` head, a non-empty
//! partition) and it satisfies what EKS requires on top of that — no Region (IAM is
//! partition-global), an account id in the account field, and a resource field naming the
//! `role` type followed by a `/`-written path and name that is not empty, does not end in
//! `/` and carries no colon.
//!
//! The rows span what that reading generalises over: the head, the field count, the
//! partition, the vendor (including its case), the Region field, the account field (its
//! length, its digits, and its absence), and the resource field (the entity type it names,
//! the separator after that type, a nested path, a path with no name, a name carrying a
//! colon). Every row is driven through `AssumeRoleForPodIdentity`: an admitted one is
//! served a session of the role the ARN names, with the assumed-role identity shaped from
//! the partition, the account and the role name the SECOND reading takes off that same
//! value, and a refused one is never recorded, so the exchange is the modelled not-found.

use service_com_amazonaws_eksauth_eksauthfrontend::state::{
    service_state, AssociationRefusal, ServiceAccountTokenRequest, DEFAULT_REGION,
};

use crate::assume_role_for_pod_identity::Harness;
use crate::assumed_role_user_id::session_name_of;

/// The cluster these rows are registered into — its own, so the shared harness's seeded
/// clusters are left exactly as they were.
const CLUSTER: &str = "shared-role-arn-cluster";

/// The Kubernetes namespace every row's service account lives in.
const NAMESPACE: &str = "default";

/// One candidate `roleArn` and whether the one reading admits it as the ARN of an IAM role.
#[derive(Debug, Clone)]
struct Row {
    case: &'static str,
    role_arn: String,
    admitted: bool,
}

fn row(case: &'static str, role_arn: &str, admitted: bool) -> Row {
    Row {
        case,
        role_arn: role_arn.to_string(),
        admitted,
    }
}

/// The service account this row's association binds, one per row so a cluster can hold
/// every admitted row at once.
fn service_account(index: usize) -> String {
    format!("shared-role-arn-sa-{index}")
}

/// The candidate values, spanning the fields the shared parse reads and the requirements
/// EKS puts on top of them.
fn rows() -> Vec<Row> {
    let account = engine::emulator_account_id();
    vec![
        // Admitted: the forms an IAM role ARN takes.
        row(
            "a role at the root of the account",
            &format!("arn:aws:iam::{account}:role/shared-parse-root-role"),
            true,
        ),
        row(
            "a role under a nested path",
            &format!("arn:aws:iam::{account}:role/team/platform/shared-parse-path-role"),
            true,
        ),
        row(
            // The characters IAM admits in a role name, from the `RoleName` pattern the
            // IAM model states for the member: `[\w+=,.@-]+`.
            "a role name of every character IAM admits in one",
            &format!("arn:aws:iam::{account}:role/shared.parse+role=one,two@three_four-5"),
            true,
        ),
        row(
            "a role of another partition",
            &format!("arn:aws-us-gov:iam::{account}:role/shared-parse-gov-role"),
            true,
        ),
        row(
            "a role of another twelve-digit account",
            "arn:aws:iam::123456789012:role/shared-parse-other-account-role",
            true,
        ),
        // Refused: the value is no ARN, or no ARN of an IAM role.
        row("an empty value", "", false),
        row(
            "a value that is no ARN at all",
            "shared-parse-not-an-arn",
            false,
        ),
        row(
            "a head that is not the literal `arn`",
            &format!("xrn:aws:iam::{account}:role/shared-parse-head-role"),
            false,
        ),
        row(
            "fewer than six fields",
            &format!("arn:aws:iam::{account}"),
            false,
        ),
        row(
            "an empty partition",
            &format!("arn::iam::{account}:role/shared-parse-partitionless-role"),
            false,
        ),
        row(
            "the vendor of another service",
            &format!("arn:aws:sts::{account}:assumed-role/shared-parse-role/a-session"),
            false,
        ),
        row(
            "the vendor in upper case",
            &format!("arn:aws:IAM::{account}:role/shared-parse-upper-vendor-role"),
            false,
        ),
        row(
            "a Region in the Region field",
            &format!("arn:aws:iam:us-west-2:{account}:role/shared-parse-regioned-role"),
            false,
        ),
        row(
            "an account of thirteen digits",
            "arn:aws:iam::0000000000000:role/shared-parse-long-account-role",
            false,
        ),
        row(
            "an account carrying a character that is no digit",
            "arn:aws:iam::00000000000a:role/shared-parse-alpha-account-role",
            false,
        ),
        row(
            "no account at all",
            "arn:aws:iam:::role/shared-parse-accountless-role",
            false,
        ),
        row(
            "another IAM entity type",
            &format!("arn:aws:iam::{account}:group/shared-parse-group"),
            false,
        ),
        row(
            "the role type and nothing after it",
            &format!("arn:aws:iam::{account}:role"),
            false,
        ),
        row(
            "a path with no role name after it",
            &format!("arn:aws:iam::{account}:role/shared-parse-path/"),
            false,
        ),
        row(
            "a colon where the separator after the type belongs",
            &format!("arn:aws:iam::{account}:role:shared-parse-colon-separated-role"),
            false,
        ),
        row(
            "a role name carrying a colon",
            &format!("arn:aws:iam::{account}:role/shared-parse:colon-role"),
            false,
        ),
    ]
}

/// THE RULE, driven through the operation: the eligibility gate admits exactly the values
/// the shared parse reads an IAM role ARN out of, and the session the exchange then vends
/// names the role by the partition, the account and the role name read off that very same
/// value.
#[tokio::test]
async fn the_role_arn_is_read_through_the_shared_parse_on_both_paths() {
    let harness = Harness::seeded();
    let state = service_state(&*harness.engine).expect("the in-memory engine carries this state");
    state
        .lock()
        .register_cluster(CLUSTER, DEFAULT_REGION)
        .expect("the cluster name is one EKS accepts");

    for (index, row) in rows().iter().enumerate() {
        let subject = service_account(index);

        // No row the SHARED parse reads no ARN of an IAM role out of may be admitted: the
        // gate's own requirements only narrow that reading.
        let shared =
            ::service_common::arn::parse_of(&row.role_arn, ::service_common::arn::IAM_ROLE.vendor);
        assert!(
            shared.is_some() || !row.admitted,
            "case {:?}: the shared parse reads no ARN of the IAM vendor out of {:?}, so the \
             rule cannot admit it",
            row.case,
            row.role_arn
        );

        // Path one: the eligibility gate, which decides whether the association exists.
        let refusal = state
            .lock()
            .associate_pod_identity(CLUSTER, NAMESPACE, &subject, &row.role_arn)
            .map(|association| association.association_id.clone())
            .err();
        let expected = (!row.admitted).then_some(AssociationRefusal::RoleArn);
        assert_eq!(
            refusal, expected,
            "case {:?}: expected the registration seam to answer {expected:?} for {:?}, got \
             {refusal:?}",
            row.case, row.role_arn
        );

        // Path two: the exchange, which reads the same value to name the session it vends.
        let token = harness.token_request(
            CLUSTER,
            ServiceAccountTokenRequest::for_pod(NAMESPACE, &subject, "shared-role-arn-pod"),
        );
        let (status, body) = harness.assume(CLUSTER, &token).await;
        if !row.admitted {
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
                "case {:?}: a refused value must leave the cluster holding no association \
                 for the pair",
                row.case
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {:?}: expected the exchange to be served for {:?}, got {status} {body}",
            row.case, row.role_arn
        );
        assert!(
            body["podIdentityAssociation"]["associationId"]
                .as_str()
                .is_some(),
            "case {:?}: the exchange reports the association it resolved, got {}",
            row.case,
            body["podIdentityAssociation"]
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
        // The second reading of the same value, asked of the shared writing of a session's
        // ARN — which takes the partition, the account and the role NAME off the role's own
        // ARN through that same shared parse.
        let expected_arn =
            ::service_common::iam_role::assumed_role_session_arn(&row.role_arn, session_name);
        let reported = body["assumedRoleUser"]["arn"].as_str().unwrap_or_default();
        assert_eq!(
            reported, expected_arn,
            "case {:?}: expected the session of {:?} to be reported as {expected_arn:?}, got \
             {reported:?}",
            row.case, row.role_arn
        );
        let parsed = shared.expect("an admitted value is one the shared parse reads");
        assert!(
            reported.contains(&format!(":{}:", parsed.account)),
            "case {:?}: the session names the account the role ARN carries ({:?}), got \
             {reported:?}",
            row.case,
            parsed.account
        );
    }
}
