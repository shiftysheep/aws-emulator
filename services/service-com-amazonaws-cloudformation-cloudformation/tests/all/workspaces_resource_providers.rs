// SPDX-License-Identifier: CC0-1.0

//! The two `AWS::WorkSpaces::*` resource providers, driven end to end: a stack that declares a
//! connection alias or an IP access control group really creates it in Amazon WorkSpaces, is
//! published under the identity that service minted, applies a changed rule list through the
//! call that service publishes for it, has its resources deleted with the stack — and reports a
//! declaration that service REFUSES as a failed resource carrying that refusal.
//!
//! The rule under test: **a resource type AWS publishes is one a template may declare, and a
//! declaration of it is deployed by calling the service that OWNS the type — so what the stack
//! publishes is the identity that service answered with, what a changed declaration applies is
//! the call that service publishes for the change, and what that service refuses is a FAILED
//! RESOURCE rather than a template-format error.** Which is why every row reads the resource back
//! through Amazon WorkSpaces' OWN wire rather than out of the stack alone: a record
//! CloudFormation keeps is not the provisioning.
//!
//! Two services have to agree for any of it to hold — CloudFormation decides what is sent and
//! what is published, Amazon WorkSpaces holds the alias and the group and answers for them — so
//! that service is mounted beside CloudFormation on the one engine, as the other suites of this
//! target that deploy another service's resource do.
//!
//! Nothing here waits out a span: every stack is polled until it rests in a terminal status or a
//! generous deadline passes, and nothing asserts how long a step took.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, quoted_and_class, reported_failures, settled_stack,
    settled_stack_status, xml_blocks, xml_text, REGION,
};

/// The two resource types under test.
const CONNECTION_ALIAS: &str = "AWS::WorkSpaces::ConnectionAlias";
const IP_GROUP: &str = "AWS::WorkSpaces::WorkspaceIpGroup";

/// Amazon WorkSpaces' own wire identity: the signing name its model declares and the service
/// shape an awsJson `X-Amz-Target` names an operation under
/// (`smithy_query(query="service_info")`).
const WORKSPACES: &str = "workspaces";
const TARGET_PREFIX: &str = "WorkspacesService";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for a type AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The terminal statuses a create, a rolled-back create, an update and a rolled-back update
/// reach.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const UPDATE_ROLLBACK_COMPLETE: &str = "UPDATE_ROLLBACK_COMPLETE";

/// The state Amazon WorkSpaces reports a created connection alias in (`ConnectionAliasState`:
/// `CREATING`, `CREATED`, `DELETING`).
const CREATED_STATE: &str = "CREATED";

/// The emulator with the services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them: CloudFormation and the Amazon WorkSpaces that owns both
/// `AWS::WorkSpaces::*` types.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_workspaces_workspacesservice::EmulatedService::new(engine),
    );
    router
}

/// The ARN an IP access control group of this account and Region carries, which is what the
/// type's `Ref` returns: `arn:<partition>:workspaces:<region>:<account>:workspaceipgroup/<group
/// id>`, built from the account the engine mints rather than from a literal.
fn ip_group_arn(group_id: &str) -> String {
    format!(
        "arn:aws:workspaces:{REGION}:{}:workspaceipgroup/{group_id}",
        engine::emulator_account_id()
    )
}

/// One Amazon WorkSpaces call over the `awsJson1_1` wire its model declares.
async fn workspaces(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let host = format!("{WORKSPACES}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{WORKSPACES}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed Amazon WorkSpaces request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The IP access control group Amazon WorkSpaces reports for `group_id`, or `None` where it holds
/// no such group.
async fn read_ip_group(router: &MultiServiceRouter, case: &str, group_id: &str) -> Option<Value> {
    let (status, read) =
        workspaces(router, "DescribeIpGroups", &json!({"GroupIds": [group_id]})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeIpGroups({group_id:?}) must answer 200, got {status} {read}"
    );
    read.get("Result")
        .and_then(Value::as_array)
        .and_then(|groups| groups.first())
        .cloned()
}

/// The rules Amazon WorkSpaces reports the group `group_id` holding, in that model's own member
/// spelling.
async fn group_rules(router: &MultiServiceRouter, case: &str, group_id: &str) -> Vec<Value> {
    let read = read_ip_group(router, case, group_id)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: Amazon WorkSpaces holds no {group_id}"));
    read.get("userRules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The connection alias Amazon WorkSpaces reports for `alias_id`, or `None` where it holds no such
/// alias.
async fn read_alias(router: &MultiServiceRouter, case: &str, alias_id: &str) -> Option<Value> {
    let (status, read) = workspaces(
        router,
        "DescribeConnectionAliases",
        &json!({"AliasIds": [alias_id]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeConnectionAliases({alias_id:?}) must answer 200, got {status} \
         {read}"
    );
    read.get("ConnectionAliases")
        .and_then(Value::as_array)
        .and_then(|aliases| aliases.first())
        .cloned()
}

/// The tags Amazon WorkSpaces reports the resource `resource_id` carrying.
async fn read_tags(
    router: &MultiServiceRouter,
    case: &str,
    resource_id: &str,
) -> BTreeMap<String, String> {
    let (status, read) =
        workspaces(router, "DescribeTags", &json!({"ResourceId": resource_id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeTags({resource_id:?}) must answer 200, got {status} {read}"
    );
    read.get("TagList")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    Some((
                        tag.get("Key")?.as_str()?.to_string(),
                        tag.get("Value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The outputs of a settled `DescribeStacks` body, keyed by `OutputKey`. An entry whose
/// `OutputValue` the service could not evaluate carries the empty string, which is what makes a
/// missing value visible rather than silently equal to an evaluated one.
fn outputs_of(described: &str) -> BTreeMap<String, String> {
    let keys = xml_blocks(described, "Outputs");
    let outputs = keys.first().cloned().unwrap_or_default();
    xml_blocks(&outputs, "member")
        .into_iter()
        .filter_map(|entry| {
            Some((
                xml_text(&entry, "OutputKey")?,
                xml_text(&entry, "OutputValue").unwrap_or_default(),
            ))
        })
        .collect()
}

/// Deploy `template` as `stack` and assert it settles `expected`, answering the settled
/// `DescribeStacks` body.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
    expected: &str,
) -> String {
    let (status, created) = create_stack(router, stack, template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200 — a type AWS publishes is one a template may \
         declare — got {status} {created}"
    );
    assert!(
        !created.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: CreateStack must not refuse a published type, got {created}"
    );
    let described = settled_stack(case, router, REGION, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled,
        expected,
        "case {case:?}: expected the stack to settle {expected}, got {settled:?} with failures \
         {:?}",
        reported_failures(router, REGION, stack).await
    );
    described
}

/// Update `stack` to `template` and assert it settles `expected`.
async fn updated(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
    expected: &str,
) {
    let (status, answered) = call(
        router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", template),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateStack must answer 200, got {status} {answered}"
    );
    let settled = settled_stack_status(case, router, REGION, stack).await;
    assert_eq!(
        settled,
        expected,
        "case {case:?}: expected the update to settle {expected}, got {settled:?} with failures \
         {:?}",
        reported_failures(router, REGION, stack).await
    );
}

/// A template declaring one IP access control group, publishing every value the type returns: the
/// ARN its `Ref` resolves to, and the `Arn` and `GroupId` `Fn::GetAtt` reads off it.
fn ip_group_template(properties: Value) -> String {
    json!({
        "Resources": {"Group": {"Type": IP_GROUP, "Properties": properties}},
        "Outputs": {
            "GroupRef": {"Value": {"Ref": "Group"}},
            "GroupArn": {"Value": {"Fn::GetAtt": ["Group", "Arn"]}},
            "GroupId": {"Value": {"Fn::GetAtt": ["Group", "GroupId"]}},
        },
    })
    .to_string()
}

/// A template declaring one connection alias, with every value the type publishes as an output.
fn alias_template(properties: Value) -> String {
    json!({
        "Resources": {"Alias": {"Type": CONNECTION_ALIAS, "Properties": properties}},
        "Outputs": {
            "AliasRef": {"Value": {"Ref": "Alias"}},
            "AliasId": {"Value": {"Fn::GetAtt": ["Alias", "AliasId"]}},
            "AliasState": {"Value": {"Fn::GetAtt": ["Alias", "ConnectionAliasState"]}},
        },
    })
    .to_string()
}

/// RULE: a declared `AWS::WorkSpaces::*` resource is CREATED in Amazon WorkSpaces, and the
/// identity the stack publishes for it — its `Ref`, its published attributes and its physical
/// resource id — is built on what that service minted, which is the handle every call of that API
/// on the resource takes.
///
/// The rows differ along what the rule generalises over: WHICH of the two types the stack
/// declares, which properties the declaration states (a group with rules and a description, a
/// group with neither, a group whose rule list is empty, a rule carrying no description, an alias
/// with tags and one without), how many rules it carries, and whether the stack declares one
/// resource or both at once.
#[tokio::test]
async fn a_declared_workspaces_resource_is_created_under_the_identity_that_service_minted() {
    /// One row: the stack, the template it deploys, and what each declared resource must read
    /// back as in Amazon WorkSpaces.
    struct Row {
        case: &'static str,
        stack: &'static str,
        template: String,
        /// The group's declared name, its description and the rules it must hold, as that
        /// service's own read reports them.
        group: Option<(&'static str, Option<&'static str>, Vec<Value>)>,
        /// The string the alias must redirect.
        alias: Option<&'static str>,
        /// The tags the resources the stack created must end up carrying, which is what the
        /// declaration asked for beside what the stack propagates — never a key in the reserved
        /// `aws:` namespace, which that service admits from nobody.
        tags: BTreeMap<String, String>,
    }

    let rows = vec![
        Row {
            case: "a group with a description and two rules",
            stack: "workspaces-group-two-rules",
            template: ip_group_template(json!({
                "GroupName": "engineering-offices",
                "GroupDesc": "the offices engineering works from",
                "UserRules": [
                    {"IpRule": "203.0.113.0/24", "RuleDesc": "london"},
                    {"IpRule": "198.51.100.17/32", "RuleDesc": "a single host"},
                ],
                "Tags": [{"Key": "team", "Value": "networking"}],
            })),
            group: Some((
                "engineering-offices",
                Some("the offices engineering works from"),
                vec![
                    json!({"ipRule": "203.0.113.0/24", "ruleDesc": "london"}),
                    json!({"ipRule": "198.51.100.17/32", "ruleDesc": "a single host"}),
                ],
            )),
            alias: None,
            tags: BTreeMap::from([("team".to_string(), "networking".to_string())]),
        },
        Row {
            case: "a group stating only the name its type requires",
            stack: "workspaces-group-name-only",
            template: ip_group_template(json!({"GroupName": "bare-group"})),
            group: Some(("bare-group", None, Vec::new())),
            alias: None,
            tags: BTreeMap::new(),
        },
        Row {
            case: "a group whose declared rule list is empty",
            stack: "workspaces-group-no-rules",
            template: ip_group_template(json!({
                "GroupName": "empty-rules",
                "UserRules": [],
            })),
            group: Some(("empty-rules", None, Vec::new())),
            alias: None,
            tags: BTreeMap::new(),
        },
        Row {
            case: "a group whose one rule carries no description",
            stack: "workspaces-group-rule-no-desc",
            template: ip_group_template(json!({
                "GroupName": "undescribed-rule",
                "UserRules": [{"IpRule": "10.0.0.0/8"}],
            })),
            group: Some((
                "undescribed-rule",
                None,
                vec![json!({"ipRule": "10.0.0.0/8"})],
            )),
            alias: None,
            tags: BTreeMap::new(),
        },
        Row {
            case: "an alias with tags of its own",
            stack: "workspaces-alias-tagged",
            template: alias_template(json!({
                "ConnectionString": "desktops.example.com",
                "Tags": [{"Key": "team", "Value": "platform"}],
            })),
            group: None,
            alias: Some("desktops.example.com"),
            tags: BTreeMap::from([("team".to_string(), "platform".to_string())]),
        },
        Row {
            case: "an alias stating only the connection string its type requires",
            stack: "workspaces-alias-bare",
            template: alias_template(json!({"ConnectionString": "bare.example.com"})),
            group: None,
            alias: Some("bare.example.com"),
            tags: BTreeMap::new(),
        },
        Row {
            case: "one stack declaring both types at once",
            stack: "workspaces-both-types",
            template: json!({
                "Resources": {
                    "Group": {
                        "Type": IP_GROUP,
                        "Properties": {
                            "GroupName": "both-types-group",
                            "UserRules": [{"IpRule": "192.0.2.0/25", "RuleDesc": "branch"}],
                        },
                    },
                    "Alias": {
                        "Type": CONNECTION_ALIAS,
                        "Properties": {"ConnectionString": "both.example.com"},
                    },
                },
                "Outputs": {
                    "GroupRef": {"Value": {"Ref": "Group"}},
                    "GroupArn": {"Value": {"Fn::GetAtt": ["Group", "Arn"]}},
                    "GroupId": {"Value": {"Fn::GetAtt": ["Group", "GroupId"]}},
                    "AliasRef": {"Value": {"Ref": "Alias"}},
                    "AliasId": {"Value": {"Fn::GetAtt": ["Alias", "AliasId"]}},
                    "AliasState": {"Value": {"Fn::GetAtt": ["Alias", "ConnectionAliasState"]}},
                },
            })
            .to_string(),
            group: Some((
                "both-types-group",
                None,
                vec![json!({"ipRule": "192.0.2.0/25", "ruleDesc": "branch"})],
            )),
            alias: Some("both.example.com"),
            tags: BTreeMap::new(),
        },
    ];

    for row in rows {
        let router = build_router();
        let case = row.case;
        let described = deployed(&router, case, row.stack, &row.template, CREATE_COMPLETE).await;
        let outputs = outputs_of(&described);

        if let Some((name, description, rules)) = row.group {
            let group_id = outputs.get("GroupId").cloned().unwrap_or_default();
            assert!(
                group_id.starts_with("wsipg-"),
                "case {case:?}: expected the group id Amazon WorkSpaces minted, got \
                 {group_id:?} ({outputs:?})"
            );
            let arn = ip_group_arn(&group_id);
            assert_eq!(
                (outputs.get("GroupRef"), outputs.get("GroupArn")),
                (Some(&arn), Some(&arn)),
                "case {case:?}: expected Ref and Fn::GetAtt Arn to be the group's ARN {arn:?}, \
                 got {outputs:?}"
            );
            let read = read_ip_group(&router, case, &group_id)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: Amazon WorkSpaces holds no {group_id}"));
            assert_eq!(
                read.get("groupName").and_then(Value::as_str),
                Some(name),
                "case {case:?}: expected the declared group name {name:?}, got {read}"
            );
            assert_eq!(
                read.get("groupDesc").and_then(Value::as_str),
                description,
                "case {case:?}: expected the declared description {description:?}, got {read}"
            );
            let held = group_rules(&router, case, &group_id).await;
            assert_eq!(
                held, rules,
                "case {case:?}: expected the declared rules under that model's own member names \
                 ({rules:?}), got {held:?}"
            );
            let tags = read_tags(&router, case, &group_id).await;
            assert_eq!(
                tags, row.tags,
                "case {case:?}: expected the group to carry the declared tags {:?}, got {tags:?}",
                row.tags
            );
        }

        if let Some(connection_string) = row.alias {
            let alias_id = outputs.get("AliasId").cloned().unwrap_or_default();
            assert!(
                alias_id.starts_with("wsca-"),
                "case {case:?}: expected the alias id Amazon WorkSpaces minted, got {alias_id:?} \
                 ({outputs:?})"
            );
            assert_eq!(
                outputs.get("AliasRef"),
                Some(&alias_id),
                "case {case:?}: expected Ref to resolve to the minted alias id {alias_id:?}, got \
                 {:?}",
                outputs.get("AliasRef")
            );
            assert_eq!(
                outputs.get("AliasState").map(String::as_str),
                Some(CREATED_STATE),
                "case {case:?}: expected the state that service reports a created alias in, got \
                 {:?}",
                outputs.get("AliasState")
            );
            let read = read_alias(&router, case, &alias_id)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: Amazon WorkSpaces holds no {alias_id}"));
            assert_eq!(
                read.get("ConnectionString").and_then(Value::as_str),
                Some(connection_string),
                "case {case:?}: expected the declared connection string {connection_string:?}, \
                 got {read}"
            );
            let tags = read_tags(&router, case, &alias_id).await;
            assert_eq!(
                tags, row.tags,
                "case {case:?}: expected the alias to carry the declared tags {:?}, got {tags:?}",
                row.tags
            );
        }
    }
}

/// RULE: a CHANGED declaration is applied to the resource the stack already has through the call
/// the owning service publishes for that change — `UpdateRulesOfIpGroup`, which "replaces the
/// current rules of the specified IP access control group with the specified rules" — so the
/// group keeps the identity that service minted and the rules it holds afterwards are the ones
/// the new declaration states.
///
/// The rows differ along what the rule generalises over: how the rule list changes (one rule
/// added, one replaced, every rule removed, the property dropped altogether) and how many rules
/// the group ends up holding.
#[tokio::test]
async fn a_changed_rule_list_is_applied_to_the_group_the_stack_already_has() {
    /// One row: the properties the update declares, and the rules the group must hold afterwards.
    struct Row {
        case: &'static str,
        stack: &'static str,
        properties: Value,
        held: Vec<Value>,
    }

    let declared = json!({"IpRule": "203.0.113.0/24", "RuleDesc": "london"});
    let held = json!({"ipRule": "203.0.113.0/24", "ruleDesc": "london"});
    let declared_second = json!({"IpRule": "198.51.100.0/24", "RuleDesc": "berlin"});
    let held_second = json!({"ipRule": "198.51.100.0/24", "ruleDesc": "berlin"});
    let rows = vec![
        Row {
            case: "a second rule added beside the first",
            stack: "workspaces-rules-added",
            properties: json!({
                "GroupName": "updated-group",
                "UserRules": [declared.clone(), declared_second.clone()],
            }),
            held: vec![held.clone(), held_second.clone()],
        },
        Row {
            case: "the one rule replaced by another",
            stack: "workspaces-rules-replaced",
            properties: json!({
                "GroupName": "updated-group",
                "UserRules": [declared_second.clone()],
            }),
            held: vec![held_second.clone()],
        },
        Row {
            case: "every rule removed, the list left empty",
            stack: "workspaces-rules-emptied",
            properties: json!({"GroupName": "updated-group", "UserRules": []}),
            held: Vec::new(),
        },
        Row {
            case: "the rule property dropped altogether",
            stack: "workspaces-rules-dropped",
            properties: json!({"GroupName": "updated-group"}),
            held: Vec::new(),
        },
    ];

    for row in rows {
        let router = build_router();
        let case = row.case;
        let created = ip_group_template(json!({
            "GroupName": "updated-group",
            "UserRules": [declared.clone()],
        }));
        let described = deployed(&router, case, row.stack, &created, CREATE_COMPLETE).await;
        let group_id = outputs_of(&described)
            .get("GroupId")
            .cloned()
            .unwrap_or_default();

        updated(
            &router,
            case,
            row.stack,
            &ip_group_template(row.properties),
            UPDATE_COMPLETE,
        )
        .await;

        let after = group_rules(&router, case, &group_id).await;
        assert_eq!(
            after, row.held,
            "case {case:?}: expected the group to hold the rules the update declared ({:?}), got \
             {after:?}",
            row.held
        );
    }
}

/// RULE: a declaration the OWNING service refuses is reported as a FAILED RESOURCE carrying that
/// service's own refusal, and nothing it refused is changed — so a create it refuses rolls the
/// stack back with no resource created, and an update it refuses leaves the resource exactly as
/// it was.
///
/// The rows differ along the CLASS of declaration that service refuses: a rule whose prefix
/// length is outside an address range, a rule that is no address at all, and a connection string
/// the account already holds an alias under — each reported on the resource that failed, never as
/// the `Template format error: Unrecognized resource types` a type CloudFormation does not know
/// is refused with.
#[tokio::test]
async fn a_declaration_amazon_workspaces_refuses_fails_the_resource_with_its_own_refusal() {
    let router = build_router();

    // A create Amazon WorkSpaces refuses on a rule's own form: the stack rolls back and that
    // service holds no group of the declared name. The rows span the ways a declared rule is not
    // an address range.
    for (index, (case, rule)) in [
        ("a prefix length past /32", "203.0.113.0/33"),
        ("a prefix length that is no number", "203.0.113.0/xx"),
        ("a rule that is no address", "not-an-address/24"),
    ]
    .into_iter()
    .enumerate()
    {
        let stack = format!("workspaces-refused-rule-{index}");
        let template = ip_group_template(json!({
            "GroupName": format!("refused-{index}"),
            "UserRules": [{"IpRule": rule}],
        }));
        deployed(&router, case, &stack, &template, ROLLBACK_COMPLETE).await;
        let failures = reported_failures(&router, REGION, &stack).await;
        let (_, _, reason) = failures
            .iter()
            .find(|(logical_id, _, _)| logical_id == "Group")
            .unwrap_or_else(|| panic!("case {case:?}: expected a failed Group, got {failures:?}"));
        let (_, class) = quoted_and_class(case, reason);
        assert_eq!(
            class, "InvalidRequest",
            "case {case:?}: expected the class an invalid declaration is reported under, got \
             {class:?} ({reason:?})"
        );
    }

    // A create that service refuses because the connection string is already an alias of this
    // account: the second stack rolls back with the resource-provider plugin's own already-exists
    // failure about the identity it was asked to create, and the first stack's alias is untouched.
    let held = alias_template(json!({"ConnectionString": "taken.example.com"}));
    let case = "the first alias of a connection string";
    let described = deployed(
        &router,
        case,
        "workspaces-alias-first",
        &held,
        CREATE_COMPLETE,
    )
    .await;
    let first_id = outputs_of(&described)
        .get("AliasId")
        .cloned()
        .unwrap_or_default();

    let case = "a second alias of a connection string the account already holds";
    deployed(
        &router,
        case,
        "workspaces-alias-duplicate",
        &held,
        ROLLBACK_COMPLETE,
    )
    .await;
    let failures = reported_failures(&router, REGION, "workspaces-alias-duplicate").await;
    let (_, _, reason) = failures
        .iter()
        .find(|(logical_id, _, _)| logical_id == "Alias")
        .unwrap_or_else(|| panic!("case {case:?}: expected a failed Alias, got {failures:?}"));
    let (quoted, class) = quoted_and_class(case, reason);
    assert_eq!(
        quoted,
        format!(
            "Resource of type '{CONNECTION_ALIAS}' with identifier 'taken.example.com' already \
             exists."
        ),
        "case {case:?}: expected the plugin's already-exists sentence about the identity the \
         declaration asked for, got {quoted:?}"
    );
    assert_eq!(
        class, "AlreadyExists",
        "case {case:?}: expected the already-exists class, got {class:?} ({reason:?})"
    );
    assert!(
        read_alias(&router, case, &first_id).await.is_some(),
        "case {case:?}: expected the alias the first stack created to be untouched, got none for \
         {first_id:?}"
    );

    // An UPDATE that service refuses: the group keeps the rules it already held.
    let case = "an update to a rule that is no address range";
    let stack = "workspaces-rules-refused-update";
    let described = deployed(
        &router,
        case,
        stack,
        &ip_group_template(json!({
            "GroupName": "kept-rules",
            "UserRules": [{"IpRule": "203.0.113.0/24", "RuleDesc": "london"}],
        })),
        CREATE_COMPLETE,
    )
    .await;
    let group_id = outputs_of(&described)
        .get("GroupId")
        .cloned()
        .unwrap_or_default();
    updated(
        &router,
        case,
        stack,
        &ip_group_template(json!({
            "GroupName": "kept-rules",
            "UserRules": [{"IpRule": "203.0.113.0/64"}],
        })),
        UPDATE_ROLLBACK_COMPLETE,
    )
    .await;
    let after = group_rules(&router, case, &group_id).await;
    assert_eq!(
        after,
        vec![json!({"ipRule": "203.0.113.0/24", "ruleDesc": "london"})],
        "case {case:?}: expected the group to keep the rules the refused update did not replace, \
         got {after:?}"
    );
}

/// RULE: the identity a stack publishes and the resource it creates do not depend on HOW the
/// template is spelled or on where a declared value comes from — so a group declared in YAML with
/// the short-form intrinsics, its name and description read off the stack's own pseudo
/// parameters and a parameter, deploys the same resource as the JSON spelling, carrying the tags
/// the declaration and the stack operation state between them.
#[tokio::test]
async fn a_yaml_declaration_reading_the_stacks_own_values_deploys_the_same_resource() {
    let router = build_router();
    let case = "a YAML group whose values come from pseudo parameters and a parameter";
    let stack = "workspaces-yaml-group";
    let template = "\
AWSTemplateFormatVersion: '2010-09-09'
Description: a group declared in YAML
Parameters:
  Label:
    Type: String
Resources:
  Group:
    Type: AWS::WorkSpaces::WorkspaceIpGroup
    Properties:
      GroupName: !Ref 'AWS::StackName'
      GroupDesc: !Sub '${AWS::StackName} offices'
      UserRules:
        - IpRule: 203.0.113.0/24
          RuleDesc: !Ref Label
      Tags:
        - Key: declared
          Value: !Ref Label
  Alias:
    Type: AWS::WorkSpaces::ConnectionAlias
    Properties:
      ConnectionString: !Sub '${Label}.example.com'
Outputs:
  GroupRef:
    Value: !Ref Group
  GroupId:
    Value: !GetAtt Group.GroupId
  AliasRef:
    Value: !Ref Alias
";
    let (status, created) = create_stack(
        &router,
        stack,
        template,
        &[
            member("Parameters.member.1.ParameterKey", "Label"),
            member("Parameters.member.1.ParameterValue", "offices"),
            member("Tags.member.1.Key", "propagated"),
            member("Tags.member.1.Value", "from-the-stack"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200, got {status} {created}"
    );
    let described = settled_stack(case, &router, REGION, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled,
        CREATE_COMPLETE,
        "case {case:?}: expected the stack to settle {CREATE_COMPLETE}, got {settled:?} with \
         failures {:?}",
        reported_failures(&router, REGION, stack).await
    );

    let outputs = outputs_of(&described);
    let group_id = outputs.get("GroupId").cloned().unwrap_or_default();
    assert_eq!(
        outputs.get("GroupRef"),
        Some(&ip_group_arn(&group_id)),
        "case {case:?}: expected Ref to be the ARN built on the minted group id, got {outputs:?}"
    );
    let read = read_ip_group(&router, case, &group_id)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: Amazon WorkSpaces holds no {group_id}"));
    assert_eq!(
        read.get("groupName").and_then(Value::as_str),
        Some(stack),
        "case {case:?}: expected the group to be named after the stack, got {read}"
    );
    assert_eq!(
        read.get("groupDesc").and_then(Value::as_str),
        Some(format!("{stack} offices").as_str()),
        "case {case:?}: expected the substituted description, got {read}"
    );
    assert_eq!(
        read.get("userRules").and_then(Value::as_array),
        Some(&vec![json!({"ipRule": "203.0.113.0/24", "ruleDesc": "offices"})]),
        "case {case:?}: expected the rule the parameter described, got {read}"
    );
    assert_eq!(
        read_tags(&router, case, &group_id).await,
        BTreeMap::from([
            ("declared".to_string(), "offices".to_string()),
            ("propagated".to_string(), "from-the-stack".to_string()),
        ]),
        "case {case:?}: expected the declared tag beside the one the stack propagates, got {read}"
    );

    let alias_id = outputs.get("AliasRef").cloned().unwrap_or_default();
    let read = read_alias(&router, case, &alias_id)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: Amazon WorkSpaces holds no {alias_id}"));
    assert_eq!(
        read.get("ConnectionString").and_then(Value::as_str),
        Some("offices.example.com"),
        "case {case:?}: expected the substituted connection string, got {read}"
    );
}

/// RULE: the stack DELETES the resources it created in the service that owns them, so a deleted
/// stack leaves nothing behind in Amazon WorkSpaces.
#[tokio::test]
async fn deleting_the_stack_deletes_what_it_created_in_amazon_workspaces() {
    let router = build_router();
    let case = "a stack holding one alias and one group";
    let stack = "workspaces-teardown";
    let template = json!({
        "Resources": {
            "Group": {
                "Type": IP_GROUP,
                "Properties": {"GroupName": "torn-down", "UserRules": []},
            },
            "Alias": {
                "Type": CONNECTION_ALIAS,
                "Properties": {"ConnectionString": "torndown.example.com"},
            },
        },
        "Outputs": {
            "GroupId": {"Value": {"Fn::GetAtt": ["Group", "GroupId"]}},
            "AliasId": {"Value": {"Fn::GetAtt": ["Alias", "AliasId"]}},
        },
    })
    .to_string();
    let described = deployed(&router, case, stack, &template, CREATE_COMPLETE).await;
    let outputs = outputs_of(&described);
    let group_id = outputs.get("GroupId").cloned().unwrap_or_default();
    let alias_id = outputs.get("AliasId").cloned().unwrap_or_default();

    let (status, deleted) = call(&router, "DeleteStack", &[member("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteStack must answer 200, got {status} {deleted}"
    );
    let settled = settled_stack(case, &router, REGION, stack).await;
    let settled = xml_text(&settled, "StackStatus").unwrap_or_default();
    assert!(
        settled.is_empty() || settled == "DELETE_COMPLETE",
        "case {case:?}: expected the stack's deletion to complete, got {settled:?}"
    );
    assert!(
        read_ip_group(&router, case, &group_id).await.is_none(),
        "case {case:?}: expected Amazon WorkSpaces to hold no group {group_id:?} after the \
         deletion"
    );
    assert!(
        read_alias(&router, case, &alias_id).await.is_none(),
        "case {case:?}: expected Amazon WorkSpaces to hold no alias {alias_id:?} after the \
         deletion"
    );
}
