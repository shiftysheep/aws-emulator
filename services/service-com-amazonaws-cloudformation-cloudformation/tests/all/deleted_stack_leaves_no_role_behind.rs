// SPDX-License-Identifier: CC0-1.0

//! What a DELETED stack leaves behind in IAM: nothing it owned.
//!
//! RULE: a stack's deletion asks the service that OWNS each resource whose `DeletionPolicy` is
//! the default `Delete` to delete it, so once the stack reports `DELETE_COMPLETE` that service
//! no longer resolves the resource. For an `AWS::IAM::Role` that is IAM's own answer: `GetRole`
//! for the name reports the modelled absent-entity failure — `NoSuchEntity`, HTTP 404 — and
//! `ListRoles` no longer lists it. It holds however many policies the role still carries when
//! the deletion starts, because "you must delete the policies that are associated with the
//! role" is the deleting side's work and not the caller's: an attached managed policy is
//! detached and an embedded document deleted before the role goes, whether the TEMPLATE
//! declared it or a client put it there afterwards. The one resource a deletion leaves is the
//! one the template asked it to keep (`DeletionPolicy: Retain`), which the stack RELEASES
//! rather than deletes — so the rule is driven by the policy each resource carries, not by the
//! type.
//!
//! A gap here is invisible while the stack exists and ruinous afterwards: a client reads
//! `DELETE_COMPLETE` as "nothing was left behind", and a role that outlives its stack refuses
//! the next deployment that declares the same name (`EntityAlreadyExists`) over a principal no
//! stack owns any more, so repeated create/destroy cycles never converge.
//!
//! The rows differ along what the rule generalises over: how many documents are EMBEDDED in
//! the role when the deletion starts (none, one, two), how many managed policies are ATTACHED
//! to it (none, one, two, at two published paths), where the embedded document came from (the
//! template, and a client's own `PutRolePolicy` after the deployment), and which deletion
//! policy the resource carries (the default, and `Retain`). Several roles live in ONE stack, so
//! each is judged per resource rather than per stack, and each name is composed the way a
//! deployment toolkit's bootstrap stack composes it.
//!
//! `tests/all/toolkit_bootstrap_roles_carry_published_policies.rs` asserts what that same role
//! set carries once it is CREATED, and
//! `tests/all/provisioned_resources.rs::deleting_a_stack_deletes_the_resources_it_created` owns
//! the bare case — one role with nothing hanging off it, gone with its stack. What is added
//! here is the rest of the class: the policies a role still holds when the deletion starts,
//! wherever they came from, IAM's own listing, and the resource the deletion must LEAVE. The
//! awsQuery harness, the IAM caller and the stack waiter are this target's shared ones
//! (`tests/all/harness.rs`, re-exported through `tests/all/stack_lifecycle.rs`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, iam, member, router, settled_stack, xml_text, xml_texts,
    ACCOUNT_ID, REGION,
};

/// The stack this suite deploys and then deletes.
const STACK_NAME: &str = "bootstrap-roles-teardown";

/// The qualifier the deployment supplies, which every role name carries — the value a toolkit
/// bootstrap distinguishes one installation of its stack from another by.
const QUALIFIER: &str = "hnb659fds";

/// Managed policies AWS publishes, as the ARNs a declaration names them by.
///
/// SOURCE: the AWS Managed Policy Reference, which files each of these at the path its ARN
/// spells — two at the account root and two under a deeper published path, so the rows span the
/// path depth as well as the count.
const CLOUDFORMATION_READ_ONLY: &str = "arn:aws:iam::aws:policy/AWSCloudFormationReadOnlyAccess";
const READ_ONLY: &str = "arn:aws:iam::aws:policy/ReadOnlyAccess";
const LAMBDA_BASIC_EXECUTION: &str =
    "arn:aws:iam::aws:policy/service-role/AWSLambdaBasicExecutionRole";
const VIEW_ONLY: &str = "arn:aws:iam::aws:policy/job-function/ViewOnlyAccess";

/// One role of the stack: what it is declared carrying, what a client adds to it afterwards,
/// and whether the stack's deletion must leave it behind.
struct Row {
    case: &'static str,
    logical_id: &'static str,
    /// The purpose segment of the role's name, as a bootstrap composes it.
    suffix: &'static str,
    /// The inline policies the declaration embeds in the role.
    declared_policies: &'static [&'static str],
    /// The published managed policies the declaration attaches to it.
    managed_policies: &'static [&'static str],
    /// An inline policy a CLIENT embeds after the deployment, outside the template.
    embedded_by_a_client: Option<&'static str>,
    /// `DeletionPolicy: Retain`, which the deletion must honour by leaving the role alone.
    retained: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the deployment action role: one declared inline policy and one attached policy",
        logical_id: "DeploymentActionRole",
        suffix: "deploy-role",
        declared_policies: &["default"],
        managed_policies: &[CLOUDFORMATION_READ_ONLY],
        embedded_by_a_client: None,
        retained: false,
    },
    Row {
        case: "the lookup role: two attached policies at two published paths, nothing embedded",
        logical_id: "LookupRole",
        suffix: "lookup-role",
        declared_policies: &[],
        managed_policies: &[READ_ONLY, VIEW_ONLY],
        embedded_by_a_client: None,
        retained: false,
    },
    Row {
        case: "the execution role: nothing but a trust policy",
        logical_id: "CloudFormationExecutionRole",
        suffix: "cfn-exec-role",
        declared_policies: &[],
        managed_policies: &[],
        embedded_by_a_client: None,
        retained: false,
    },
    Row {
        case: "the file publishing role: two declared inline policies",
        logical_id: "FilePublishingRole",
        suffix: "file-publishing-role",
        declared_policies: &["default", "assets"],
        managed_policies: &[],
        embedded_by_a_client: None,
        retained: false,
    },
    Row {
        case: "the image publishing role: a policy a client embedded after the deployment",
        logical_id: "ImagePublishingRole",
        suffix: "image-publishing-role",
        declared_policies: &["default"],
        managed_policies: &[LAMBDA_BASIC_EXECUTION],
        embedded_by_a_client: Some("granted-later"),
        retained: false,
    },
    Row {
        case: "the role the template asks CloudFormation to keep",
        logical_id: "RetainedRole",
        suffix: "retained-role",
        declared_policies: &["default"],
        managed_policies: &[],
        embedded_by_a_client: None,
        retained: true,
    },
];

/// The name one row's role carries: what its `Fn::Sub` resolves to, with the qualifier the
/// deployment supplied and the account and Region the stack was deployed in.
fn role_name(row: &Row) -> String {
    format!("cdk-{QUALIFIER}-{}-{ACCOUNT_ID}-{REGION}", row.suffix)
}

/// The trust policy every role of the stack is declared with: the one `AWS::IAM::Role` and
/// IAM's own `CreateRole` both require.
fn trust_policy() -> Value {
    json!({"Version": "2012-10-17", "Statement": [{
        "Effect": "Allow",
        "Principal": {"Service": "cloudformation.amazonaws.com"},
        "Action": "sts:AssumeRole"}]})
}

/// The document one inline policy carries, named after the policy so two policies of one role
/// are two distinct documents.
fn inline_document(policy_name: &str) -> Value {
    json!({"Version": "2012-10-17", "Statement": [{
        "Effect": "Allow",
        "Action": ["s3:GetObject"],
        "Resource": [format!("arn:aws:s3:::cdk-{QUALIFIER}-assets/{policy_name}/*")]}]})
}

/// The template the stack installs: one `AWS::IAM::Role` per row, carrying what that row
/// declares.
fn template() -> String {
    let mut resources = serde_json::Map::new();
    for row in ROWS {
        let mut properties = json!({
            "RoleName": {"Fn::Sub": format!(
                "cdk-${{Qualifier}}-{}-${{AWS::AccountId}}-${{AWS::Region}}",
                row.suffix
            )},
            "AssumeRolePolicyDocument": trust_policy(),
        });
        let members = properties
            .as_object_mut()
            .expect("the properties are an object");
        if !row.declared_policies.is_empty() {
            members.insert(
                "Policies".to_string(),
                Value::Array(
                    row.declared_policies
                        .iter()
                        .map(|name| {
                            json!({"PolicyName": name, "PolicyDocument": inline_document(name)})
                        })
                        .collect(),
                ),
            );
        }
        if !row.managed_policies.is_empty() {
            members.insert("ManagedPolicyArns".to_string(), json!(row.managed_policies));
        }
        let mut resource = json!({"Type": "AWS::IAM::Role", "Properties": properties});
        if row.retained {
            resource
                .as_object_mut()
                .expect("the resource is an object")
                .insert("DeletionPolicy".to_string(), json!("Retain"));
        }
        resources.insert(row.logical_id.to_string(), resource);
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {"Qualifier": {"Type": "String"}},
        "Resources": Value::Object(resources),
    })
    .to_string()
}

/// The role names IAM lists, read back through its own `ListRoles`.
async fn listed_role_names(router: &MultiServiceRouter, when: &str) -> Vec<String> {
    let (http_status, body) = iam(router, "ListRoles", &[]).await;
    assert_eq!(
        http_status, 200,
        "{when}: ListRoles must answer 200, got {http_status} {body}"
    );
    xml_texts(&body, "RoleName")
}

/// RULE: once a stack reports `DELETE_COMPLETE`, IAM holds none of the roles it created — each
/// one's `GetRole` answers `NoSuchEntity` with HTTP 404 and `ListRoles` no longer lists it,
/// whatever policies the role carried — and holds exactly the one the template asked it to
/// keep.
#[tokio::test]
async fn a_deleted_stack_leaves_no_role_it_created() {
    let router = router();
    let extra = acknowledging_iam(&[
        member("Parameters.member.1.ParameterKey", "Qualifier"),
        member("Parameters.member.1.ParameterValue", QUALIFIER),
    ]);
    let (http_status, created) = create_stack(&router, STACK_NAME, &template(), &extra).await;
    assert_eq!(
        http_status, 200,
        "CreateStack must answer 200, got {http_status} {created}"
    );
    let stack_id = xml_text(&created, "StackId").unwrap_or_default();
    assert!(
        !stack_id.is_empty(),
        "CreateStack must report the stack's id, got {created}"
    );

    let described = settled_stack(&router, "the deployed role set", STACK_NAME).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "the role set must reach CREATE_COMPLETE, got {described}"
    );

    // Every role the stack declared resolves in IAM before the deletion: that is what makes
    // its absence afterwards the deletion's doing.
    let listed = listed_role_names(&router, "before the deletion").await;
    for row in ROWS {
        let case = row.case;
        let name = role_name(row);
        let (http_status, fetched) = iam(&router, "GetRole", &[("RoleName", name.as_str())]).await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: GetRole({name}) must answer 200 before the deletion, got \
             {http_status} {fetched}"
        );
        assert!(
            listed.contains(&name),
            "case {case:?}: ListRoles must list {name} before the deletion, got {listed:?}"
        );
    }

    // What a CLIENT embedded in one of those roles after the deployment: a document the
    // template never declared, which blocks `DeleteRole` exactly as a declared one does.
    for row in ROWS {
        let Some(policy_name) = row.embedded_by_a_client else {
            continue;
        };
        let case = row.case;
        let name = role_name(row);
        let document = inline_document(policy_name).to_string();
        let (http_status, body) = iam(
            &router,
            "PutRolePolicy",
            &[
                ("RoleName", name.as_str()),
                ("PolicyName", policy_name),
                ("PolicyDocument", document.as_str()),
            ],
        )
        .await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: PutRolePolicy({name}, {policy_name}) must answer 200, got \
             {http_status} {body}"
        );
    }

    let (http_status, body) = call(&router, "DeleteStack", &[member("StackName", STACK_NAME)]).await;
    assert_eq!(
        http_status, 200,
        "DeleteStack must answer 200, got {http_status} {body}"
    );

    // The stack is read back by its ID, which is how a client reads a stack whose deletion
    // completed, and the wait is for the STATUS rather than for any span of time.
    let described = settled_stack(&router, "the deleted role set", &stack_id).await;
    let (http_status, events) = call(
        &router,
        "DescribeStackEvents",
        &[member("StackName", &stack_id)],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "DescribeStackEvents must answer 200, got {http_status} {events}"
    );
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::DELETE_COMPLETE),
        "the deletion must reach DELETE_COMPLETE, got {described}; events {events}"
    );

    // Every owning service has let the stack's resources go as of the instant the stack
    // reported the deletion complete, so the reads below take no second look.
    let listed = listed_role_names(&router, "after the deletion").await;
    for row in ROWS {
        let case = row.case;
        let name = role_name(row);
        let (http_status, fetched) = iam(&router, "GetRole", &[("RoleName", name.as_str())]).await;
        if row.retained {
            assert_eq!(
                http_status, 200,
                "case {case:?}: GetRole({name}) must still answer 200 for a retained role, got \
                 {http_status} {fetched}; events {events}"
            );
            assert!(
                listed.contains(&name),
                "case {case:?}: ListRoles must still list the retained {name}, got {listed:?}"
            );
            continue;
        }
        assert_eq!(
            http_status, 404,
            "case {case:?}: GetRole({name}) must answer 404 once the stack is deleted, got \
             {http_status} {fetched}; events {events}"
        );
        let codes = xml_texts(&fetched, "Code");
        assert!(
            codes.iter().any(|code| code == "NoSuchEntity"),
            "case {case:?}: expected IAM's own absent-entity code for {name}, got {codes:?} in \
             {fetched}"
        );
        assert!(
            !listed.contains(&name),
            "case {case:?}: ListRoles must not list {name} once the stack is deleted, got \
             {listed:?}"
        );
    }
}
