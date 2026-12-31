// SPDX-License-Identifier: CC0-1.0

//! The per-policy FACTS a read of a policy in AWS's own namespace reports: the id AWS
//! assigned it, the version it is currently published at, the two instants of its
//! publication history, and the description AWS publishes for it.
//!
//! RULE: an `arn:aws:iam::aws:policy/…` policy is published by AWS rather than created by
//! an account, so `GetPolicy` reports that policy's OWN published data — its `PolicyId`
//! ("the stable and unique string identifying the policy"), its `DefaultVersionId` ("the
//! identifier for the version of the policy that is set as the default version"), its
//! `CreateDate`, its `UpdateDate`, and its `Description` ("a friendly description of the
//! policy. This element is included in the response to the GetPolicy operation") whenever
//! AWS publishes one — never a value this emulator minted, defaulted or left out.
//!
//! The rows differ along what the rule generalises over: the path the policy is published
//! under, how far AWS has revised it (a policy still at its first version, one revised a
//! handful of times, one revised dozens of times), whether the two instants are one
//! instant, the length and punctuation of the published description, and whether the
//! policy has a published description this project has read at all. Rows the recorded
//! traces this suite was written for never read are in the table beside the ones they do.
//!
//! What the sibling suites own and this one does not repeat: that the data is one constant
//! per ARN across Regions and instances (`tests/all/published_catalog_constants.rs`), the
//! catalog's MEMBERSHIP (`tests/all/published_catalog_membership.rs`), the stored LAYOUT of
//! a served document (`tests/all/published_catalog_read_fidelity.rs`) and the catalog's
//! internal consistency (`tests/all/aws_managed_policy_catalog.rs`).
//!
//! The awsQuery harness (`router`, `call`, `element`) is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares; `optional` is
//! `tests/all/role_lifecycle.rs`'s reader of a member a response may omit.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::role_lifecycle::optional;
use crate::user_lifecycle::{call, element, router};

/// The data AWS publishes for one policy of its own catalog.
struct PublishedFacts {
    /// The path AWS files the policy under, beginning and ending with `/`.
    path: &'static str,
    /// The friendly name AWS publishes it under.
    policy_name: &'static str,
    /// `Policy$PolicyId` as AWS publishes it.
    policy_id: &'static str,
    /// `Policy$DefaultVersionId` as AWS publishes it.
    default_version_id: &'static str,
    /// `Policy$CreateDate` as AWS publishes it.
    create_date: &'static str,
    /// `Policy$UpdateDate` as AWS publishes it.
    update_date: &'static str,
    /// `Policy$Description` as AWS publishes it, or `None` for a policy whose description
    /// this project has not read.
    description: Option<&'static str>,
}

/// The description AWS publishes for the grant an Amazon EKS cluster's own service role
/// carries — the longest sentence in this table, so the row spans a description of several
/// sentences as well as the short ones.
const EKS_CLUSTER_DESCRIPTION: &str = "This policy provides Kubernetes the permissions it \
                                       requires to manage resources on your behalf. \
                                       Kubernetes requires Ec2:CreateTags permissions to \
                                       place identifying information on EC2 resources \
                                       including but not limited to Instances, Security \
                                       Groups, and Elastic Network Interfaces.";

/// The description AWS publishes for the Amazon SageMaker full-access policy — a sentence
/// carrying parenthesised prose, so the row spans punctuation a reader must reproduce.
const SAGEMAKER_DESCRIPTION: &str = "Provides full access to Amazon SageMaker via the AWS \
                                     Management Console and SDK. Also provides select \
                                     access to related services (e.g., S3, ECR, CloudWatch \
                                     Logs).";

/// What AWS publishes for each of these policies, written out here rather than read off the
/// catalog, so a catalog entry that drifts from the published data fails this suite.
///
/// SOURCE: the AWS Managed Policy Reference (the per-policy pages of the IAM User Guide),
/// which publishes each policy's id, default version, creation and revision instants and
/// description beside its document.
const PUBLISHED: &[PublishedFacts] = &[
    PublishedFacts {
        path: "/",
        policy_name: "PowerUserAccess",
        policy_id: "ANPAJYRXTHIB4FOVS3ZXS",
        default_version_id: "v12",
        create_date: "2015-02-06T18:39:47Z",
        update_date: "2026-02-12T17:59:14Z",
        description: Some(
            "Provides full access to AWS services and resources, but does not allow \
             management of Users and groups.",
        ),
    },
    PublishedFacts {
        path: "/",
        policy_name: "AmazonS3ReadOnlyAccess",
        policy_id: "ANPAIZTJ4DXE7G6AGAE6M",
        default_version_id: "v3",
        create_date: "2015-02-06T18:40:59Z",
        update_date: "2023-08-10T21:31:39Z",
        description: Some("Provides read only access to all buckets via the AWS Management Console."),
    },
    PublishedFacts {
        path: "/",
        policy_name: "AmazonEKSClusterPolicy",
        policy_id: "ANPAIBTLDQMIC6UOIGFWA",
        default_version_id: "v10",
        create_date: "2018-05-27T21:06:14Z",
        update_date: "2026-02-12T17:58:15Z",
        description: Some(EKS_CLUSTER_DESCRIPTION),
    },
    PublishedFacts {
        path: "/",
        policy_name: "AmazonEKSWorkerNodePolicy",
        policy_id: "ANPAIBVMOY52IPQ6HD3PO",
        default_version_id: "v3",
        create_date: "2018-05-27T21:09:01Z",
        update_date: "2023-11-27T00:06:13Z",
        description: Some(
            "This policy allows Amazon EKS worker nodes to connect to Amazon EKS Clusters.",
        ),
    },
    PublishedFacts {
        path: "/",
        policy_name: "CloudWatchLogsFullAccess",
        policy_id: "ANPAJ3ZGNWK2R5HW5BQFO",
        default_version_id: "v8",
        create_date: "2015-02-06T18:40:02Z",
        update_date: "2026-02-12T18:00:33Z",
        // A description AWS writes without a closing period.
        description: Some("Provides full access to CloudWatch Logs"),
    },
    PublishedFacts {
        path: "/",
        policy_name: "CloudWatchAgentServerPolicy",
        policy_id: "ANPAIGOPKN7KRDAKTLG4I",
        default_version_id: "v4",
        create_date: "2018-03-07T01:06:44Z",
        update_date: "2026-11-03T13:57:08Z",
        description: Some("Permissions required to use AmazonCloudWatchAgent on servers"),
    },
    // Still at the version AWS first published it at, so its two instants are one instant.
    PublishedFacts {
        path: "/",
        policy_name: "AmazonSQSFullAccess",
        policy_id: "ANPAI65L554VRJ33ECQS6",
        default_version_id: "v1",
        create_date: "2015-02-06T18:41:07Z",
        update_date: "2015-02-06T18:41:07Z",
        description: Some("Provides full access to Amazon SQS via the AWS Management Console."),
    },
    // Revised once since AWS published it, so it stands at its SECOND version and its two
    // instants are two instants — and described in the shortest sentence of the table.
    PublishedFacts {
        path: "/",
        policy_name: "AWSDenyAll",
        policy_id: "ANPAZKAPJZG4P43IUQ5E5",
        default_version_id: "v2",
        create_date: "2019-05-01T22:36:14Z",
        update_date: "2023-12-18T16:42:05Z",
        description: Some("Deny all access."),
    },
    // Revised dozens of times over, so its version number is far past the handful the rest
    // of the table carries.
    PublishedFacts {
        path: "/",
        policy_name: "AmazonSageMakerFullAccess",
        policy_id: "ANPAJZ5IWYMXO5QDB4QOG",
        default_version_id: "v29",
        create_date: "2017-11-29T13:07:59Z",
        update_date: "2026-02-12T17:58:32Z",
        description: Some(SAGEMAKER_DESCRIPTION),
    },
    PublishedFacts {
        path: "/service-role/",
        policy_name: "AmazonECSTaskExecutionRolePolicy",
        policy_id: "ANPAJG4T4G4PV56DE72PY",
        default_version_id: "v1",
        create_date: "2017-11-16T18:48:22Z",
        update_date: "2017-11-16T18:48:22Z",
        description: Some(
            "Provides access to other AWS service resources that are required to run Amazon \
             ECS tasks",
        ),
    },
    // Rows no recorded trace this suite was written for reads: the account-wide grant, the
    // Systems Manager node policy, and a Lambda execution role policy AWS files under its
    // service-role path.
    PublishedFacts {
        path: "/",
        policy_name: "AdministratorAccess",
        policy_id: "ANPAIWMBCKSKIEE64ZLYK",
        default_version_id: "v1",
        create_date: "2015-02-06T18:39:46Z",
        update_date: "2015-02-06T18:39:46Z",
        description: Some("Provides full access to AWS services and resources."),
    },
    PublishedFacts {
        path: "/",
        policy_name: "AmazonSSMManagedInstanceCore",
        policy_id: "ANPAIXSHM2BNB2D3AXXRU",
        default_version_id: "v2",
        create_date: "2019-03-15T17:22:12Z",
        update_date: "2019-05-23T16:54:21Z",
        description: Some(
            "The policy for Amazon EC2 Role to enable AWS Systems Manager service core \
             functionality.",
        ),
    },
    PublishedFacts {
        path: "/service-role/",
        policy_name: "AWSLambdaBasicExecutionRole",
        policy_id: "ANPAJNCQGXC42545SKXIK",
        default_version_id: "v1",
        create_date: "2015-04-09T15:03:43Z",
        update_date: "2015-04-09T15:03:43Z",
        description: Some("Provides write permissions to CloudWatch Logs."),
    },
    // A policy whose revision is recent while its publication is a decade old, so the two
    // instants are decades apart.
    PublishedFacts {
        path: "/",
        policy_name: "AmazonAthenaFullAccess",
        policy_id: "ANPAIPJMLMD4C7RYZ6XCK",
        default_version_id: "v16",
        create_date: "2016-11-30T16:46:01Z",
        update_date: "2026-11-26T00:07:07Z",
        description: Some(ATHENA_DESCRIPTION),
    },
];

/// Catalog policies whose published DESCRIPTION this project has not read, spanning both
/// path depths — the other half of "whenever AWS publishes one": the member is absent
/// rather than carrying prose invented for the policy.
const UNDESCRIBED: &[(&str, &str)] = &[
    ("/", "AmazonAPIGatewayAdministrator"),
    ("/service-role/", "AmazonEFSCSIDriverPolicy"),
];

/// The description AWS publishes for the Amazon Athena full-access policy — a sentence AWS
/// opens with a bare verb and sets a list inside, so the row spans prose written differently
/// from the `Provides …` sentences the table above carries.
const ATHENA_DESCRIPTION: &str = "Provide full access to Amazon Athena and scoped access to \
                                  the dependencies needed to enable querying, writing \
                                  results, and data management.";

/// What AWS publishes for a policy whose id, published version and publication instant have
/// been read from AWS and whose REVISION instant has not — its description read or not.
///
/// SOURCE: a read of the policy itself, which is what settles a catalog datum the model says
/// nothing about. The rule is [`PublishedFacts`]' — a read reports the policy's own published
/// values — and these are the members of it that have been read for such a policy; its
/// `UpdateDate` is asserted only for the invariant every entry holds to (a revision no earlier
/// than the publication), because an instant that has not been read is not a value to pin.
struct FactsWithoutReadRevision {
    /// The path AWS files the policy under, beginning and ending with `/`.
    path: &'static str,
    /// The friendly name AWS publishes it under.
    policy_name: &'static str,
    /// `Policy$PolicyId` as AWS publishes it.
    policy_id: &'static str,
    /// `Policy$DefaultVersionId` as AWS publishes it.
    default_version_id: &'static str,
    /// `Policy$CreateDate` as AWS publishes it.
    create_date: &'static str,
    /// `Policy$Description` as AWS publishes it, or `None` for a policy whose description this
    /// project has not read.
    description: Option<&'static str>,
}

/// The policies read that far: the CloudWatch read-only grant, whose published version number
/// runs to two digits while the instant that version was published has not been read.
const PUBLISHED_WITHOUT_READ_REVISION: &[FactsWithoutReadRevision] = &[FactsWithoutReadRevision {
    path: "/",
    policy_name: "CloudWatchReadOnlyAccess",
    policy_id: "ANPA3QZJVMWTKLPHR9YN7",
    default_version_id: "v29",
    create_date: "2015-02-06T18:40:41Z",
    description: None,
}];

/// The ARN AWS publishes a managed policy under: `arn:aws:iam::aws:policy<path><name>`.
fn published_arn(path: &str, policy_name: &str) -> String {
    format!("arn:aws:iam::aws:policy{path}{policy_name}")
}

/// `GetPolicy` for `arn`, which must resolve.
async fn get_policy(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
    let (status, body) = call(router, "GetPolicy", &[("PolicyArn", arn)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetPolicy must serve a published policy, got {status}: {body}"
    );
    body
}

/// The four publication members and the description one answer reports.
fn reported_facts(body: &str) -> (String, String, String, String, Option<String>) {
    (
        element(body, "PolicyId"),
        element(body, "DefaultVersionId"),
        element(body, "CreateDate"),
        element(body, "UpdateDate"),
        optional(body, "Description"),
    )
}

/// RULE: every publication member `GetPolicy` reports for a policy AWS owns is the value
/// AWS publishes for that policy — its id, its default version, its two instants and its
/// description — and the version it names is the one a reader of the policy's content
/// serves.
#[tokio::test]
async fn a_published_policy_reports_the_facts_aws_publishes_for_it() {
    let router = router();

    for facts in PUBLISHED {
        let arn = published_arn(facts.path, facts.policy_name);
        let case = arn.clone();
        assert!(
            state::aws_managed_policy(&arn).is_some(),
            "case {case:?}: the catalog must publish this policy for the row to say anything \
             about a read of it"
        );

        let body = get_policy(&router, &case, &arn).await;
        let (policy_id, default_version_id, create_date, update_date, description) =
            reported_facts(&body);
        let actual = (
            policy_id.as_str(),
            default_version_id.as_str(),
            create_date.as_str(),
            update_date.as_str(),
            description.as_deref(),
        );
        let expected = (
            facts.policy_id,
            facts.default_version_id,
            facts.create_date,
            facts.update_date,
            facts.description,
        );
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the data AWS publishes for this policy, got {actual:?}"
        );

        // The version the policy names is the one a reader of its content serves, so a
        // client that passes the reported `DefaultVersionId` to `GetPolicyVersion` reads
        // the version in force rather than one the catalog no longer holds.
        let (status, version) = call(
            &router,
            "GetPolicyVersion",
            &[("PolicyArn", arn.as_str()), ("VersionId", facts.default_version_id)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicyVersion must serve the version GetPolicy named ({}), got \
             {status}: {version}",
            facts.default_version_id
        );
        assert_eq!(
            element(&version, "VersionId"),
            facts.default_version_id,
            "case {case:?}: expected the version asked for, got {version}"
        );
        assert_eq!(
            element(&version, "IsDefaultVersion"),
            "true",
            "case {case:?}: the version GetPolicy names is the policy's default, got {version}"
        );

        // A read changes nothing a later caller sees: the second read reports the first.
        let again = get_policy(&router, &case, &arn).await;
        assert_eq!(
            reported_facts(&again),
            reported_facts(&body),
            "case {case:?}: a read must report what the read before it did"
        );
    }
}

/// RULE: a policy whose published description this project has not read reports no
/// `Description` member at all, rather than prose invented for it.
#[tokio::test]
async fn a_policy_with_no_carried_description_reports_none() {
    let router = router();

    for (path, policy_name) in UNDESCRIBED {
        let arn = published_arn(path, policy_name);
        let case = arn.clone();
        assert!(
            state::aws_managed_policy(&arn).is_some(),
            "case {case:?}: the catalog must publish this policy"
        );
        let body = get_policy(&router, &case, &arn).await;
        let reported = optional(&body, "Description");
        assert_eq!(
            reported, None,
            "case {case:?}: expected no Description member, got {reported:?}"
        );
    }
}

/// RULE, for the members of it that have been read: a published policy reports the id, the
/// default version, the publication instant and the description AWS publishes for that ARN —
/// and the revision instant it reports, read or not, is no earlier than the publication it
/// revises.
#[tokio::test]
async fn a_published_policy_reports_every_value_read_for_it() {
    let router = router();

    for facts in PUBLISHED_WITHOUT_READ_REVISION {
        let arn = published_arn(facts.path, facts.policy_name);
        let case = arn.clone();
        assert!(
            state::aws_managed_policy(&arn).is_some(),
            "case {case:?}: the catalog must publish this policy for the row to say anything \
             about a read of it"
        );

        let body = get_policy(&router, &case, &arn).await;
        let (reported_id, reported_version, reported_created, reported_updated, reported_text) =
            reported_facts(&body);
        let actual = (
            reported_id.as_str(),
            reported_version.as_str(),
            reported_created.as_str(),
            reported_text.as_deref(),
        );
        let expected = (
            facts.policy_id,
            facts.default_version_id,
            facts.create_date,
            facts.description,
        );
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the values AWS publishes for this policy, got {actual:?}"
        );
        // Both instants are written in the one ISO 8601 form this service reports dates in, so
        // comparing them as text compares them as instants.
        assert!(
            reported_updated >= reported_created,
            "case {case:?}: a policy is revised no earlier than it is published, got \
             {reported_created:?} and {reported_updated:?}"
        );

        // The version it names is the one a reader of its content serves, as for every other
        // published policy.
        let (status, version) = call(
            &router,
            "GetPolicyVersion",
            &[
                ("PolicyArn", arn.as_str()),
                ("VersionId", facts.default_version_id),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicyVersion must serve the version GetPolicy named ({}), got \
             {status}: {version}",
            facts.default_version_id
        );
        assert_eq!(
            element(&version, "IsDefaultVersion"),
            "true",
            "case {case:?}: the version GetPolicy names is the policy's default, got {version}"
        );

        // A read changes nothing a later caller sees.
        let again = get_policy(&router, &case, &arn).await;
        assert_eq!(
            reported_facts(&again),
            reported_facts(&body),
            "case {case:?}: a read must report what the read before it did"
        );
    }
}

/// RULE: these are each policy's OWN facts, not one template's values stamped across the
/// catalog — so the table's ids are distinct, and its versions, instants and descriptions
/// differ between policies.
#[tokio::test]
async fn the_published_facts_are_per_policy_and_not_one_template() {
    let ids: BTreeSet<&str> = PUBLISHED.iter().map(|facts| facts.policy_id).collect();
    assert_eq!(
        ids.len(),
        PUBLISHED.len(),
        "case \"PolicyId\": a PolicyId identifies ONE policy, so the table carries {} distinct \
         ids, got {}",
        PUBLISHED.len(),
        ids.len()
    );

    for (member, values) in [
        (
            "DefaultVersionId",
            PUBLISHED
                .iter()
                .map(|facts| facts.default_version_id)
                .collect::<BTreeSet<&str>>(),
        ),
        (
            "CreateDate",
            PUBLISHED.iter().map(|facts| facts.create_date).collect(),
        ),
        (
            "UpdateDate",
            PUBLISHED.iter().map(|facts| facts.update_date).collect(),
        ),
        (
            "Description",
            PUBLISHED.iter().filter_map(|facts| facts.description).collect(),
        ),
    ] {
        assert!(
            values.len() > 1,
            "case {member:?}: expected each policy's own value, got {} distinct values across \
             {} policies",
            values.len(),
            PUBLISHED.len()
        );
    }

    // And the catalog agrees with the table on every row, so the values a reader serves come
    // from the entry rather than from this suite.
    for facts in PUBLISHED {
        let arn = published_arn(facts.path, facts.policy_name);
        let case = arn.clone();
        let entry = state::aws_managed_policy(&arn)
            .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish this policy"));
        let actual = (
            entry.policy_id,
            entry.default_version_id,
            entry.published,
            entry.revised,
            entry.description(),
        );
        let expected = (
            facts.policy_id,
            facts.default_version_id,
            facts.create_date,
            facts.update_date,
            facts.description,
        );
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the catalog to carry the published data, got {actual:?}"
        );
    }
}
