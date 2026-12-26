// SPDX-License-Identifier: CC0-1.0

//! The capability acknowledgement a change set over a NESTED stack hierarchy is held to.
//!
//! RULE: "in some cases, you must explicitly acknowledge that your stack template contains
//! certain capabilities" — the acknowledgement covers every template of the hierarchy a change
//! set is created for (`CreateChangeSetInput$IncludeNestedStacks`: "creates a change set for
//! the all nested stacks specified in the template"), not only the one the request submits. So
//! a child template declaring a resource whose capability the request did not carry leaves the
//! plan UNEXECUTABLE: the change set's creation settles `FAILED` with `ExecutionStatus`
//! `UNAVAILABLE`, its `StatusReason` the same requires-capabilities refusal the submitted
//! template would be refused with, and `ExecuteChangeSet` answers the modelled
//! `InvalidChangeSetStatusException` for it. The requirement is found while the change set is
//! being CREATED — that is when the child templates are read — so the call that submits the
//! root is answered as usual.
//!
//! The acknowledgement is a privilege gate: without it a caller could create IAM principals
//! from a nested template with no acknowledgement at all.
//!
//! The rows differ along what the rule generalises over: WHICH IAM resource type a template of
//! the hierarchy declares (the capability catalogue is "Acknowledging IAM resources in
//! CloudFormation templates" in the CloudFormation User Guide — the rows below use
//! `AWS::IAM::Policy`, `AWS::IAM::ManagedPolicy` with a custom name and `AWS::IAM::Group`, none
//! of them the type the recorded case used), WHICH LEVEL declares it (the child the root names,
//! the grandchild below it, and both at once), and WHICH acknowledgement the request carries
//! (none, `CAPABILITY_IAM`, `CAPABILITY_NAMED_IAM` — "if you have IAM resources, you can specify
//! either capability", and a custom-named one requires the named form).
//!
//! The acknowledgement of the template the request SUBMITS is `iam_capability_gate.rs`, which
//! pins the synchronous `InsufficientCapabilitiesException` that refusal is: this suite is about
//! the templates BELOW it, which no request submits and which are read while the change set is
//! created.
//!
//! Everything goes over the awsQuery wire of the router the harness builds, with the child
//! templates staged in Amazon S3 by a client's own `PutObject`, so what is asserted is what a
//! client sees.

use serde_json::{json, Value};

use crate::change_set_lifecycle::{create_change_set, describe_change_set, settle_the_store};
use crate::harness::{call, member, router_with_engine, xml_text};
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::template_by_reference::{create_staging_bucket, stage};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    change_set_status, execution_status,
};

/// The `Capability` values the model's own enum carries for IAM resources.
const CAPABILITY_IAM: &str = "CAPABILITY_IAM";
const CAPABILITY_NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// The logical id the root declares its nested stack under.
const CHILD: &str = "Child";

/// The logical id a level between the root and the leaf declares the level below it under.
const GRANDCHILD: &str = "Grandchild";

/// One IAM resource, as a level's `Resources` entry.
fn iam_resource(logical_id: &str, resource_type: &str, properties: Value) -> Value {
    json!({logical_id: {"Type": resource_type, "Properties": properties}})
}

/// A custom-named managed policy, which is a declaration the NAMED acknowledgement exists for.
fn named_managed_policy(name: &str) -> Value {
    iam_resource(
        "Managed",
        "AWS::IAM::ManagedPolicy",
        json!({
            "ManagedPolicyName": name,
            "PolicyDocument": {"Version": "2012-10-17"},
        }),
    )
}

/// What a level declares beside the nested stack below it, where it declares nothing of its own.
fn nothing() -> Value {
    json!({})
}

/// One level's template: the resources it declares, plus the nested stack at `template_url`
/// where there is a level below it.
fn level_template(resources: &Value, template_url: Option<&str>) -> String {
    let mut declared = resources.as_object().cloned().unwrap_or_default();
    if let Some(template_url) = template_url {
        declared.insert(
            GRANDCHILD.to_string(),
            json!({
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {"TemplateURL": template_url},
            }),
        );
    }
    json!({"Resources": declared}).to_string()
}

/// The ROOT template, which declares the hierarchy's top nested stack and nothing else: what a
/// template the request SUBMITS requires is `iam_capability_gate.rs`'s subject, not this one's.
fn root_template(template_url: &str) -> String {
    json!({
        "Resources": {
            CHILD: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {"TemplateURL": template_url},
            }
        },
    })
    .to_string()
}

/// One row: what each NESTED level of the hierarchy declares, and what the request
/// acknowledges.
struct Case {
    case: &'static str,
    stack: &'static str,
    /// The resources each nested level declares, DEEPEST FIRST: `levels[0]` is the bottom of
    /// the hierarchy and the last entry is the child the root names.
    levels: Vec<Value>,
    /// The `Capabilities` the request carries, if any.
    acknowledged: Option<&'static str>,
    /// The capability the change set must settle FAILED for, or `None` where the request
    /// acknowledged everything the hierarchy requires.
    withheld: Option<&'static str>,
}

/// The table. Every IAM type below is one the capability catalogue lists; the custom-named rows
/// are the ones the named form exists for.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a child declaring an inline policy, nothing acknowledged",
            stack: "nested-cap-policy",
            levels: vec![iam_resource(
                "Inline",
                "AWS::IAM::Policy",
                json!({"PolicyName": "probe", "PolicyDocument": {"Version": "2012-10-17"}}),
            )],
            acknowledged: None,
            withheld: Some(CAPABILITY_IAM),
        },
        Case {
            case: "a GRANDCHILD declaring a group, nothing acknowledged",
            stack: "nested-cap-grandchild",
            levels: vec![
                iam_resource("Team", "AWS::IAM::Group", json!({})),
                nothing(),
            ],
            acknowledged: None,
            withheld: Some(CAPABILITY_IAM),
        },
        Case {
            case: "a child declaring a CUSTOM-NAMED managed policy, CAPABILITY_IAM only",
            stack: "nested-cap-named",
            levels: vec![named_managed_policy("probe-policy")],
            acknowledged: Some(CAPABILITY_IAM),
            withheld: Some(CAPABILITY_NAMED_IAM),
        },
        Case {
            // Two levels requiring DIFFERENT capabilities: the named form acknowledges both,
            // so it is the one the reason asks for.
            case: "a grandchild requiring the named form beside a child requiring the unnamed \
                   one, nothing acknowledged",
            stack: "nested-cap-both",
            levels: vec![
                named_managed_policy("probe-both"),
                iam_resource("Team", "AWS::IAM::Group", json!({})),
            ],
            acknowledged: None,
            withheld: Some(CAPABILITY_NAMED_IAM),
        },
        Case {
            case: "a child declaring a group, CAPABILITY_IAM acknowledged",
            stack: "nested-cap-acknowledged",
            levels: vec![iam_resource("Team", "AWS::IAM::Group", json!({}))],
            acknowledged: Some(CAPABILITY_IAM),
            withheld: None,
        },
        Case {
            case: "a GRANDCHILD declaring a custom-named managed policy, the named form \
                   acknowledged",
            stack: "nested-cap-named-acknowledged",
            levels: vec![named_managed_policy("probe-named"), nothing()],
            acknowledged: Some(CAPABILITY_NAMED_IAM),
            withheld: None,
        },
        Case {
            // The control: a hierarchy with NO IAM resource anywhere needs no acknowledgement.
            case: "a child declaring no IAM resource at all, nothing acknowledged",
            stack: "nested-cap-control",
            levels: vec![json!({
                "Wait": {"Type": "AWS::CloudFormation::WaitConditionHandle"}
            })],
            acknowledged: None,
            withheld: None,
        },
    ]
}

/// RULE (above): a change set created for a hierarchy is held to the acknowledgement every
/// template of that hierarchy requires, and one whose requirement the request withheld settles
/// unexecutable.
#[tokio::test]
async fn a_hierarchys_capabilities_are_acknowledged_for_every_level() {
    let (router, engine) = router_with_engine();
    create_staging_bucket(&router).await;

    for row in cases() {
        let case = row.case;
        // The deepest level first, each level above it declaring the nested stack below it.
        let mut url: Option<String> = None;
        for (depth, resources) in row.levels.iter().enumerate() {
            let key = format!("{}/level-{depth}.json", row.stack);
            stage(
                &router,
                &key,
                &level_template(resources, url.as_deref()),
            )
            .await;
            url = Some(staged_url(&key));
        }
        let root = root_template(
            url.as_deref()
                .unwrap_or_else(|| panic!("case {case:?}: a row states at least one level")),
        );

        let mut members = vec![
            member("ChangeSetType", "CREATE"),
            member("TemplateBody", &root),
            member("IncludeNestedStacks", "true"),
        ];
        if let Some(acknowledged) = row.acknowledged {
            members.push(member("Capabilities.member.1", acknowledged));
        }
        let (code, created) = create_change_set(&router, row.stack, "plan", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the creation is answered as usual — the child templates are read \
             while the change set is created, got {code} {created}"
        );
        let change_set_id = xml_text(&created, "Id")
            .unwrap_or_else(|| panic!("case {case:?}: expected the change set's Id, got {created}"));

        settle_the_store(&router, &engine).await;
        let (code, described) = describe_change_set(&router, &change_set_id, None).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the change set must be readable, got {code} {described}"
        );
        let status = xml_text(&described, "Status").unwrap_or_default();
        let execution = xml_text(&described, "ExecutionStatus").unwrap_or_default();
        let reason = xml_text(&described, "StatusReason").unwrap_or_default();

        match row.withheld {
            Some(capability) => {
                assert_eq!(
                    (status.as_str(), execution.as_str()),
                    (change_set_status::FAILED, execution_status::UNAVAILABLE),
                    "case {case:?}: a withheld {capability} must leave the plan unexecutable, \
                     got ({status:?}, {execution:?}) with the reason {reason:?}"
                );
                assert_eq!(
                    reason,
                    format!("Requires capabilities : [{capability}]"),
                    "case {case:?}: the reason must name the capability the request withheld, \
                     got {reason:?}"
                );
                // ...and the plan can never be carried out.
                let (code, refused) = call(
                    &router,
                    "ExecuteChangeSet",
                    &[member("ChangeSetName", &change_set_id)],
                )
                .await;
                assert_eq!(
                    code, 400,
                    "case {case:?}: the failed plan must not be executable, got {code} {refused}"
                );
                let wire_code = xml_text(&refused, "Code");
                assert_eq!(
                    wire_code.as_deref(),
                    Some("InvalidChangeSetStatus"),
                    "case {case:?}: expected the status refusal, got {wire_code:?} {refused}"
                );
            }
            None => assert_eq!(
                (status.as_str(), execution.as_str()),
                (
                    change_set_status::CREATE_COMPLETE,
                    execution_status::AVAILABLE
                ),
                "case {case:?}: an acknowledged hierarchy must plan as usual, got \
                 ({status:?}, {execution:?}) with the reason {reason:?}"
            ),
        }
    }
}
