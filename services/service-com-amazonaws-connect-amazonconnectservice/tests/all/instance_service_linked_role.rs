// SPDX-License-Identifier: CC0-1.0

//! The service-linked role an Amazon Connect instance reports, and the form it has to take
//! for a caller to name it as a principal somewhere else.
//!
//! RULE under test: every reader of an instance (`DescribeInstance`, `ListInstances`)
//! reports `ServiceRole` as the account's IAM ARN of Amazon Connect's own service-linked
//! role for THAT instance — the global IAM ARN (empty region segment) of a role filed under
//! the reserved service-linked path for the service principal, whose name is the published
//! base name, an underscore, and a per-instance suffix that is a single WORD (letters,
//! digits and `_`, no separators). The value is derived from the instance, so it is unique
//! per instance, stable across reads, and the same whichever reader projects it.
//!
//! Why the form matters: a caller reads the role out of `DescribeInstance` and writes it
//! into a KMS key policy, a `kms:CreateGrant` condition or a `ListGrants` filter as the
//! principal Amazon Connect presents for the instance. A value outside the form names no
//! principal at all, so the role has to be a role ARN of the account and its name a role
//! name, not a lookalike.
//!
//! Asserted over a TABLE spanning what the value is derived over — every modelled
//! `DirectoryType`, an alias and none, and three regions — plus the whole-store row that
//! the suffix tells instances apart.

use std::collections::BTreeSet;

use engine::EMULATOR_ACCOUNT_ID;
use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::ops::types::DIRECTORY_TYPE_VALUES;
use service_com_amazonaws_connect_amazonconnectservice::state::instance_service_role;

use super::harness::{ids_of, query, Connect};

/// Amazon Connect's own service principal — the directory a service-linked role of the
/// service is filed under. The service states it beside the role itself, so this asks the
/// crate rather than keeping a second copy.
use service_com_amazonaws_connect_amazonconnectservice::state::CONNECT_SERVICE_PRINCIPAL;

/// The published base name of the role, before its per-instance suffix.
const ROLE_BASE_NAME: &str = "AWSServiceRoleForAmazonConnect";

/// IAM's published maximum length of a role NAME: `smithy_query(query="shape",
/// shape="roleNameType", model_path="services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json")`
/// -> length min 1 max 64. A minted role name longer than this could not be a role of the
/// account at all, so the per-instance suffix has to fit beside the base name.
const ROLE_NAME_MAXIMUM: usize = 64;

/// One created instance: the region its request is signed for, its identity management
/// type, and its alias (or none).
#[derive(Debug, Clone, Copy)]
struct Case {
    name: &'static str,
    region: &'static str,
    /// A member of the model's `DirectoryType` catalog, which
    /// [`every_case_names_a_modelled_directory_type`] checks this table against.
    directory_type: &'static str,
    alias: Option<&'static str>,
}

/// The table every suite below is driven over.
const CASES: &[Case] = &[
    Case {
        name: "connect-managed, aliased",
        region: "us-east-1",
        directory_type: "CONNECT_MANAGED",
        alias: Some("slr-one"),
    },
    Case {
        name: "connect-managed, no alias",
        region: "us-east-1",
        directory_type: "CONNECT_MANAGED",
        alias: None,
    },
    Case {
        name: "saml, aliased, another region",
        region: "eu-west-2",
        directory_type: "SAML",
        alias: Some("slr-two"),
    },
    Case {
        name: "existing directory, no alias, a third region",
        region: "ap-southeast-1",
        directory_type: "EXISTING_DIRECTORY",
        alias: None,
    },
];

/// `DescribeInstance`: `GET /instance/{InstanceId}`.
async fn instance_of(connect: &Connect, instance_id: &str) -> (u16, Value) {
    connect
        .send("GET", &format!("/instance/{instance_id}"), None)
        .await
}

/// `ListInstances`: `GET /instance[?maxResults=…]`.
async fn instance_page(connect: &Connect, max_results: i32) -> (u16, Value) {
    connect
        .send(
            "GET",
            &format!("/instance{}", query(Some(max_results), None, "", &[])),
            None,
        )
        .await
}

/// `CreateInstance` of an instance with `directory_type` and `alias`, handing back its id.
async fn create_with(connect: &Connect, directory_type: &str, alias: Option<&str>) -> String {
    let mut body = json!({
        "IdentityManagementType": directory_type,
        "InboundCallsEnabled": true,
        "OutboundCallsEnabled": true,
    });
    if let Some(alias) = alias {
        body["InstanceAlias"] = json!(alias);
    }
    let (id, _arn) = connect.create_instance(body).await;
    id
}

/// `CreateInstance` for `case`, handing back the instance id.
async fn create(connect: &Connect, case: Case) -> String {
    create_with(connect, case.directory_type, case.alias).await
}

/// The prefix every instance's service-linked role ARN carries: the account's IAM ARN of the
/// reserved path a service-linked role of Amazon Connect is filed under, up to and including
/// the `_` the per-instance suffix follows.
fn role_arn_prefix() -> String {
    format!(
        "arn:aws:iam::{EMULATOR_ACCOUNT_ID}:role/aws-service-role/\
         {CONNECT_SERVICE_PRINCIPAL}/{ROLE_BASE_NAME}_"
    )
}

/// The per-instance suffix of `role`, or `None` when `role` is not a service-linked role ARN
/// of this account in the published form: the prefix above, then a non-empty run of WORD
/// characters and nothing else.
fn role_suffix(role: &str) -> Option<&str> {
    let suffix = role.strip_prefix(&role_arn_prefix())?;
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    (!suffix.is_empty() && suffix.chars().all(is_word)).then_some(suffix)
}

/// The table is written by hand, so it is pinned to the model's own value list: a row naming
/// anything else is a stale table, not a failing emulator.
#[test]
fn every_case_names_a_modelled_directory_type() {
    for case in CASES {
        assert!(
            DIRECTORY_TYPE_VALUES.contains(&case.directory_type),
            "case {case:?}: DirectoryType does not name {}",
            case.directory_type
        );
    }
}

/// RULE: `DescribeInstance` reports the instance's service-linked role as a role ARN of the
/// account, filed under the reserved service-linked path of Amazon Connect's own service
/// principal, named for the published base name plus a one-word per-instance suffix.
#[tokio::test]
async fn describe_instance_reports_the_accounts_connect_service_linked_role() {
    for case in CASES.iter().copied() {
        let connect = Connect::in_region(case.region);
        let id = create(&connect, case).await;

        let (status, body) = instance_of(&connect, &id).await;
        assert_eq!(
            status, 200,
            "case {:?}: DescribeInstance got {status} {body}",
            case.name
        );
        let role = body["Instance"]["ServiceRole"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no ServiceRole in {body}", case.name))
            .to_string();

        let suffix = role_suffix(&role).unwrap_or_else(|| {
            panic!(
                "case {:?}: expected a ServiceRole of the form {}<word>, got {role}",
                case.name,
                role_arn_prefix()
            )
        });
        // IAM is global: the role ARN carries no region, whichever region the instance's
        // own ARN was minted in.
        assert_eq!(
            role.split(':').nth(3),
            Some(""),
            "case {:?}: an IAM ARN carries no region, got {role}",
            case.name
        );
        let role_name = format!("{ROLE_BASE_NAME}_{suffix}");
        assert!(
            role_name.len() <= ROLE_NAME_MAXIMUM,
            "case {:?}: expected a role name within {ROLE_NAME_MAXIMUM} characters, got {} ({})",
            case.name,
            role_name.len(),
            role_name
        );

        // The value is stored, not re-derived per call: a second read reports it again.
        let (_, again) = instance_of(&connect, &id).await;
        assert_eq!(
            again["Instance"]["ServiceRole"],
            json!(role),
            "case {:?}: ServiceRole must be stable across reads, got {}",
            case.name,
            again["Instance"]["ServiceRole"]
        );

        // And the crate's own minter agrees with what the wire reports, so another service
        // naming the same principal names the same role.
        assert_eq!(
            instance_service_role(&id),
            role,
            "case {:?}: the minted role and the reported role must agree, got {role}",
            case.name
        );
    }
}

/// RULE: `ListInstances` projects the same stored value `DescribeInstance` does — the two
/// readers of one instance never disagree about the principal it presents.
#[tokio::test]
async fn list_instances_reports_the_same_service_role() {
    let connect = Connect::in_region("us-east-1");
    let mut expected: Vec<(String, String)> = Vec::new();
    for case in CASES.iter().copied() {
        let id = create(&connect, case).await;
        let (_, body) = instance_of(&connect, &id).await;
        let role = body["Instance"]["ServiceRole"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no ServiceRole in {body}", case.name))
            .to_string();
        expected.push((id, role));
    }

    let (status, listed) = instance_page(&connect, 10).await;
    assert_eq!(status, 200, "ListInstances got {status} {listed}");
    let summaries = listed["InstanceSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("ListInstances answers a list, got {listed}"));
    for (id, role) in &expected {
        let summary = summaries
            .iter()
            .find(|entry| entry["Id"] == json!(id))
            .unwrap_or_else(|| panic!("instance {id} is missing from {listed}"));
        assert_eq!(
            summary["ServiceRole"],
            json!(role),
            "instance {id}: ListInstances must report the ServiceRole DescribeInstance does, \
             got {}",
            summary["ServiceRole"]
        );
    }
}

/// RULE: the suffix is per INSTANCE — every instance of the account presents its own role,
/// so a grant or policy scoped to one instance's principal is not scoped to another's.
#[tokio::test]
async fn every_instance_presents_its_own_role() {
    let connect = Connect::in_region("us-east-1");
    let mut ids: Vec<String> = Vec::new();
    // More instances than the table has rows, so the uniqueness claim is tested over a run
    // of instances minted back to back rather than over the table's spread alone.
    for index in 0..6 {
        let case = CASES[index % CASES.len()];
        ids.push(create_with(&connect, case.directory_type, Some(&format!("slr-run-{index}"))).await);
    }

    let (status, listed) = instance_page(&connect, 10).await;
    assert_eq!(status, 200, "ListInstances got {status} {listed}");
    assert_eq!(
        ids_of(&listed["InstanceSummaryList"], "Id").len(),
        ids.len(),
        "the store holds every created instance, got {listed}"
    );

    let mut roles: BTreeSet<String> = BTreeSet::new();
    for id in &ids {
        let (_, body) = instance_of(&connect, id).await;
        let role = body["Instance"]["ServiceRole"]
            .as_str()
            .unwrap_or_else(|| panic!("instance {id}: no ServiceRole in {body}"))
            .to_string();
        assert!(
            role_suffix(&role).is_some(),
            "instance {id}: expected a ServiceRole of the form {}<word>, got {role}",
            role_arn_prefix()
        );
        assert!(
            roles.insert(role.clone()),
            "instance {id}: two instances report the same ServiceRole {role}"
        );
    }
    assert_eq!(
        roles.len(),
        ids.len(),
        "every instance must present its own role, got {roles:?}"
    );
}
