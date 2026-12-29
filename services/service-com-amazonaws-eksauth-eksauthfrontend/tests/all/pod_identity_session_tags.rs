// SPDX-License-Identifier: CC0-1.0

//! THE SESSION TAGS a pod identity credential exchange puts on the credentials it vends.
//!
//! RULE: the ONE session `AssumeRoleForPodIdentity` mints carries the pre-defined pod
//! identity session tags — "EKS Pod Identity adds a pre-defined set of session tags when it
//! assumes the role", every value read off the cluster's record and the token the cluster
//! issued — and the only state in which it carries none is the association turning them off
//! ("the state of the automatic sessions tags. The value of true disables these tags",
//! `PodIdentityAssociation$disableSessionTags`). Whether the association chains into a
//! target role ("this role is assumed by using the EKS Pod Identity association role, then
//! the credentials for this role are injected into the Pod",
//! `PodIdentityAssociation$targetRoleArn`) decides WHICH role the vended session is a
//! session of, and nothing about its tags: the pod is handed exactly one credential, so an
//! ABAC policy conditioned on `aws:PrincipalTag/kubernetes-namespace` decides a pod whose
//! association chains exactly as it decides one whose association does not.
//!
//! The rows span what the rule generalises over: whether the association chains into a
//! target role (and, where it does, whether the target's trust policy conditions on the
//! external id the control plane generated for the chain), what
//! `disableSessionTags` carries (unset, `false`, `true`), and which tags the token the
//! cluster issued can fill at all (a token projected into a pod with a `metadata.uid`, one
//! projected into a pod without one, and a plain service account token bound to no pod),
//! over more than one Kubernetes namespace and service account.
//!
//! The expected tag keys are written out here rather than read from the crate: they are the
//! six Amazon EKS documents EKS Pod Identity as adding (`smithy_query doc
//! shape=PodIdentityAssociation member=disableSessionTags`, "By default, EKS Pod Identity
//! attaches six tags, including tags for cluster name, namespace, and service account
//! name"), so a suite that read them from the code under test would pin nothing.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_eksauth_eksauthfrontend::state::{
    service_state, ProgrammedAssociation, ServiceAccountTokenRequest, DEFAULT_REGION,
    PODS_AUDIENCE,
};
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;

use crate::assume_role_for_pod_identity::Harness;
use crate::assumed_role_user_id::{create_role, harness_with_iam, open_trust_policy, role_arn};

/// The cluster these rows run in — its own, so the shared harness's seeded clusters are
/// left exactly as they were.
const CLUSTER: &str = "pod-identity-session-tags-cluster";

/// The role every row's association binds its service account to: for a chaining row, the
/// role the chain assumes FROM.
const ASSOCIATION_ROLE: &str = "tags-association-role";

/// The target role a chain ends at, admitting the association's role with no condition.
const OPEN_TARGET_ROLE: &str = "tags-open-target-role";

/// A target role that admits the association's role only with the external id the control
/// plane generated for the chain.
const EXTERNAL_ID_TARGET_ROLE: &str = "tags-external-id-target-role";

/// That external id, as the control plane generated it for the association.
const EXTERNAL_ID: &str = "11111111111111";

/// The six session tag keys Amazon EKS documents EKS Pod Identity as adding (see the module
/// doc for where this catalog comes from).
const CLUSTER_ARN_TAG: &str = "eks-cluster-arn";
const CLUSTER_NAME_TAG: &str = "eks-cluster-name";
const NAMESPACE_TAG: &str = "kubernetes-namespace";
const SERVICE_ACCOUNT_TAG: &str = "kubernetes-service-account";
const POD_NAME_TAG: &str = "kubernetes-pod-name";
const POD_UID_TAG: &str = "kubernetes-pod-uid";

/// One row: the association the control plane published, and the token the cluster issued.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    namespace: &'static str,
    service_account: &'static str,
    /// The pod the token is projected into, `None` for a plain service account token.
    pod: Option<&'static str>,
    /// The `metadata.uid` of that pod, where the token is bound to the Pod object.
    pod_uid: Option<&'static str>,
    /// The target role the association chains into, where it names one.
    target_role: Option<&'static str>,
    /// The external id the control plane generated for that chain.
    external_id: Option<&'static str>,
    /// `PodIdentityAssociation$disableSessionTags`, as the control plane published it.
    disable_session_tags: Option<bool>,
    /// Rows that differ ONLY in whether the association chains share a group, which is how
    /// [`chaining_decides_the_role_and_not_the_tags`] pairs them up.
    group: &'static str,
}

/// The rows, as pairs that differ only in whether the association chains.
const ROWS: &[Row] = &[
    Row {
        case: "no chain, tags on, a token projected into a pod with a uid",
        namespace: "default",
        service_account: "tags-direct-sa",
        pod: Some("tags-direct-sa-pod"),
        pod_uid: Some("1f9f0a84-0e13-4a7d-9f4a-2c4f0f4b6a11"),
        target_role: None,
        external_id: None,
        disable_session_tags: None,
        group: "pod with a uid, tags on",
    },
    Row {
        case: "chains into a target role, tags on, a token projected into a pod with a uid",
        namespace: "default",
        service_account: "tags-chain-sa",
        pod: Some("tags-chain-sa-pod"),
        pod_uid: Some("2a7c1b95-1f24-4b8e-8e5b-3d5a1f5c7b22"),
        target_role: Some(OPEN_TARGET_ROLE),
        external_id: None,
        disable_session_tags: None,
        group: "pod with a uid, tags on",
    },
    Row {
        case: "chains into a target role that conditions on the association's external id",
        namespace: "team-a",
        service_account: "tags-chain-external-id-sa",
        pod: Some("tags-chain-external-id-sa-pod"),
        pod_uid: None,
        target_role: Some(EXTERNAL_ID_TARGET_ROLE),
        external_id: Some(EXTERNAL_ID),
        disable_session_tags: None,
        group: "pod without a uid, tags on",
    },
    Row {
        case: "no chain, tags on, a token projected into a pod without a uid",
        namespace: "team-a",
        service_account: "tags-direct-no-uid-sa",
        pod: Some("tags-direct-no-uid-sa-pod"),
        pod_uid: None,
        target_role: None,
        external_id: None,
        disable_session_tags: None,
        group: "pod without a uid, tags on",
    },
    Row {
        case: "no chain, tags on, a token bound to no pod at all",
        namespace: "kube-system",
        service_account: "tags-direct-no-pod-sa",
        pod: None,
        pod_uid: None,
        target_role: None,
        external_id: None,
        disable_session_tags: None,
        group: "no pod, tags on",
    },
    Row {
        case: "chains into a target role, tags on, a token bound to no pod at all",
        namespace: "kube-system",
        service_account: "tags-chain-no-pod-sa",
        pod: None,
        pod_uid: None,
        target_role: Some(OPEN_TARGET_ROLE),
        external_id: None,
        disable_session_tags: None,
        group: "no pod, tags on",
    },
    Row {
        case: "no chain, disableSessionTags published as false",
        namespace: "default",
        service_account: "tags-direct-enabled-sa",
        pod: Some("tags-direct-enabled-sa-pod"),
        pod_uid: Some("3b8d2ca6-2035-4c9f-9f6c-4e6b2a6d8c33"),
        target_role: None,
        external_id: None,
        disable_session_tags: Some(false),
        group: "pod with a uid, tags published as on",
    },
    Row {
        case: "chains into a target role, disableSessionTags published as false",
        namespace: "default",
        service_account: "tags-chain-enabled-sa",
        pod: Some("tags-chain-enabled-sa-pod"),
        pod_uid: Some("4c9e3db7-3146-4da0-a07d-5f7c3b7e9d44"),
        target_role: Some(OPEN_TARGET_ROLE),
        external_id: None,
        disable_session_tags: Some(false),
        group: "pod with a uid, tags published as on",
    },
    Row {
        case: "no chain, disableSessionTags turns the tags off",
        namespace: "default",
        service_account: "tags-direct-disabled-sa",
        pod: Some("tags-direct-disabled-sa-pod"),
        pod_uid: Some("5da04ec8-4257-4eb1-b18e-607d4c8f0e55"),
        target_role: None,
        external_id: None,
        disable_session_tags: Some(true),
        group: "pod with a uid, tags off",
    },
    Row {
        case: "chains into a target role, disableSessionTags turns the tags off",
        namespace: "default",
        service_account: "tags-chain-disabled-sa",
        pod: Some("tags-chain-disabled-sa-pod"),
        pod_uid: Some("6eb15fd9-5368-4fc2-c29f-718e5d900f66"),
        target_role: Some(OPEN_TARGET_ROLE),
        external_id: None,
        disable_session_tags: Some(true),
        group: "pod with a uid, tags off",
    },
];

impl Row {
    /// The ARN of the role the vended session must be a session OF: the target role where
    /// the association chains into one, and the association's own role otherwise.
    fn vended_role_arn(&self) -> String {
        role_arn(self.target_role.unwrap_or(ASSOCIATION_ROLE))
    }

    /// The tags the vended session must carry, composed here from the cluster's record and
    /// the token this row's cluster issued.
    fn expected_tags(&self, cluster_arn: &str) -> BTreeSet<(String, String)> {
        if self.disable_session_tags == Some(true) {
            return BTreeSet::new();
        }
        let mut tags = BTreeSet::from([
            (CLUSTER_ARN_TAG.to_string(), cluster_arn.to_string()),
            (CLUSTER_NAME_TAG.to_string(), CLUSTER.to_string()),
            (NAMESPACE_TAG.to_string(), self.namespace.to_string()),
            (
                SERVICE_ACCOUNT_TAG.to_string(),
                self.service_account.to_string(),
            ),
        ]);
        // A tag whose value the token does not carry is left off rather than carried empty.
        if let Some(pod) = self.pod {
            tags.insert((POD_NAME_TAG.to_string(), pod.to_string()));
        }
        if let Some(pod_uid) = self.pod_uid {
            tags.insert((POD_UID_TAG.to_string(), pod_uid.to_string()));
        }
        tags
    }

    /// The token this row's cluster issues: projected into its pod where it has one, and a
    /// plain service account token otherwise.
    fn token_request(&self) -> ServiceAccountTokenRequest {
        let request = match self.pod {
            Some(pod) => {
                ServiceAccountTokenRequest::for_pod(self.namespace, self.service_account, pod)
            }
            None => {
                let now = SystemTime::now();
                ServiceAccountTokenRequest {
                    namespace: self.namespace.to_string(),
                    service_account: self.service_account.to_string(),
                    pod_name: None,
                    pod_uid: None,
                    service_account_uid: None,
                    audience: vec![PODS_AUDIENCE.to_string()],
                    issued_at: now,
                    expires_at: now + Duration::from_secs(60 * 60),
                }
            }
        };
        match self.pod_uid {
            Some(pod_uid) => request.bound_to_pod_uid(pod_uid),
            None => request,
        }
    }
}

/// A trust policy admitting `sts:AssumeRole` to `principal`, narrowed to one external id
/// where `external_id` names one — the condition key the external id the control plane
/// generates for a pod identity chain is answered for.
fn chain_trust_policy(principal: &str, external_id: &str) -> String {
    serde_json::json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": principal },
            "Action": "sts:AssumeRole",
            "Condition": { "StringEquals": { "sts:ExternalId": external_id } },
        }],
    })
    .to_string()
}

/// The world every test here starts from: the three roles IAM holds, and [`CLUSTER`] with
/// one association per row.
async fn given_the_cluster(harness: &Harness) {
    let root = format!("arn:aws:iam::{}:root", engine::emulator_account_id());
    create_role(harness, ASSOCIATION_ROLE, &open_trust_policy(&root)).await;
    let association_role_arn = role_arn(ASSOCIATION_ROLE);
    create_role(
        harness,
        OPEN_TARGET_ROLE,
        &open_trust_policy(&association_role_arn),
    )
    .await;
    create_role(
        harness,
        EXTERNAL_ID_TARGET_ROLE,
        &chain_trust_policy(&association_role_arn, EXTERNAL_ID),
    )
    .await;

    let account = engine::emulator_account_id();
    let associations: Vec<ProgrammedAssociation> = ROWS
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let association_id = format!("a-sesstags{index:04}");
            ProgrammedAssociation {
                association_arn: format!(
                    "arn:aws:eks:{DEFAULT_REGION}:{account}:podidentityassociation/{CLUSTER}\
                     /{association_id}"
                ),
                association_id,
                namespace: row.namespace.to_string(),
                service_account: row.service_account.to_string(),
                role_arn: association_role_arn.clone(),
                policy: None,
                target_role_arn: row.target_role.map(role_arn),
                external_id: row.external_id.map(str::to_string),
                disable_session_tags: row.disable_session_tags,
                workload_identity_provider_arn: None,
            }
        })
        .collect();
    let state = service_state(&*harness.engine).expect("the in-memory engine carries this state");
    let count = state
        .lock()
        .program_pod_identity_associations(CLUSTER, DEFAULT_REGION, &associations);
    assert_eq!(
        count,
        associations.len(),
        "setup: every association must be programmed, got {count}"
    );
}

/// The ARN the cluster's own record carries, which the cluster ARN tag names.
fn cluster_arn(harness: &Harness) -> String {
    let state = service_state(&*harness.engine).expect("the in-memory engine carries this state");
    let guard = state.lock();
    guard
        .cluster(CLUSTER)
        .expect("programming the associations registered the cluster")
        .arn
        .clone()
}

/// Exchange a token [`CLUSTER`] issued for `row`, and answer the session the credential was
/// minted as, read from the token service's own registry.
async fn vended_session(harness: &Harness, row: &Row) -> sts_store::Session {
    let token = harness.token_request(CLUSTER, row.token_request());
    let (status, body) = harness.assume(CLUSTER, &token).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected the exchange to be served, got {status} {body}",
        row.case
    );
    let access_key_id = body["credentials"]["accessKeyId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: a served exchange carries an access key id, got {body}",
                row.case
            )
        })
        .to_string();
    let sessions = sts_store::service_state(&*harness.engine)
        .expect("the shared engine carries the token service's session registry");
    let guard = sessions.lock();
    guard
        .session(&access_key_id)
        .cloned()
        .unwrap_or_else(|| panic!("case {:?}: the vended credential names a session", row.case))
}

/// The tags a session carries, as a set, so the comparison is over WHICH tags they are.
fn tag_set(session: &sts_store::Session) -> BTreeSet<(String, String)> {
    session.tags.iter().cloned().collect()
}

/// THE RULE: the session the exchange vends carries the pod identity session tags the
/// cluster's record and the token fill, whether or not the association chains into a target
/// role — and carries none only where `disableSessionTags` turns them off.
#[tokio::test]
async fn the_vended_session_carries_the_pod_identity_session_tags() {
    let harness = harness_with_iam();
    given_the_cluster(&harness).await;
    let cluster_arn = cluster_arn(&harness);

    for row in ROWS {
        let session = vended_session(&harness, row).await;
        // The session really is the one at the end of the chain, so a chaining row is read
        // off the chained path rather than quietly off the direct one.
        assert_eq!(
            session.role_arn.as_deref(),
            Some(row.vended_role_arn().as_str()),
            "case {:?}: expected a session of {:?}, got {:?}",
            row.case,
            row.vended_role_arn(),
            session.role_arn
        );
        let expected = row.expected_tags(&cluster_arn);
        let held = tag_set(&session);
        assert_eq!(
            held, expected,
            "case {:?}: expected the session tags {expected:?}, got {held:?}",
            row.case
        );
    }
}

/// THE INVARIANT the defect broke: chaining decides WHICH role the vended session is a
/// session of and nothing about its tags, so two associations that differ only in whether
/// they chain vend sessions carrying the same tag KEYS — and the same values for every tag
/// that does not name the identity itself.
#[tokio::test]
async fn chaining_decides_the_role_and_not_the_tags() {
    let harness = harness_with_iam();
    given_the_cluster(&harness).await;

    let groups: BTreeSet<&str> = ROWS.iter().map(|row| row.group).collect();
    for group in groups {
        let mut direct = None;
        let mut chained = None;
        for row in ROWS.iter().filter(|row| row.group == group) {
            let session = vended_session(&harness, row).await;
            let keys: BTreeSet<String> = session.tags.iter().map(|(key, _)| key.clone()).collect();
            if row.target_role.is_some() {
                chained = Some((row, keys, session));
            } else {
                direct = Some((row, keys, session));
            }
        }
        let (direct_row, direct_keys, direct_session) =
            direct.unwrap_or_else(|| panic!("group {group:?} carries a non-chaining row"));
        let (chained_row, chained_keys, chained_session) =
            chained.unwrap_or_else(|| panic!("group {group:?} carries a chaining row"));

        assert_eq!(
            chained_keys, direct_keys,
            "group {group:?}: the chaining row {:?} must carry the same tag keys as {:?}, got \
             {chained_keys:?} against {direct_keys:?}",
            chained_row.case, direct_row.case
        );
        // The tags that name the cluster rather than the pod are identical in value too.
        for key in [CLUSTER_ARN_TAG, CLUSTER_NAME_TAG] {
            let value_of = |session: &sts_store::Session| {
                session
                    .tags
                    .iter()
                    .find(|(held, _)| held == key)
                    .map(|(_, value)| value.clone())
            };
            assert_eq!(
                value_of(&chained_session),
                value_of(&direct_session),
                "group {group:?}: {key} must name the same cluster on both rows"
            );
        }
        // What chaining DOES decide: the role the session speaks for.
        assert_eq!(
            (
                chained_session.role_arn.as_deref(),
                direct_session.role_arn.as_deref()
            ),
            (
                Some(chained_row.vended_role_arn().as_str()),
                Some(direct_row.vended_role_arn().as_str())
            ),
            "group {group:?}: the chaining row must be a session of its target role and the \
             other of the association's own"
        );
    }
}
