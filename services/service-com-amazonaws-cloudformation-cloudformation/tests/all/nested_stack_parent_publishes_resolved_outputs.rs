// SPDX-License-Identifier: CC0-1.0

//! What a PARENT stack publishes for an output built out of its NESTED stack: the value, not
//! just the key.
//!
//! RULE: every output a stack that reached a completed deployment publishes carries the value
//! its declared expression resolved to, so a declaration reading a nested
//! `AWS::CloudFormation::Stack` resource — `Fn::GetAtt <Child>.Outputs.<Key>`, which "returns
//! the value of the specified output of the nested stack", or a `Ref` to it, which "returns the
//! stack ID" — is reported with that resolved value rather than with the key alone.
//!
//! The rows differ along what the rule generalises over: WHICH intrinsic builds the parent's
//! output (the two-part `Fn::GetAtt` array, the dotted short form, a `Ref`, and both reads
//! composed into text by an `Fn::Sub`), and WHICH of the child's values it reads (an output the
//! child published with a `Fn::GetAtt`, one it published with a `Ref`, and the child stack's own
//! id). The scenarios differ along how many outputs the child publishes and whether the parent
//! passes a parameter down to it, so the rule is asserted over more than one shape of child.
//!
//! The expected values are taken from the child stack's own `DescribeStacks` and from AWS
//! Systems Manager's own read of the parameter the child created, never from the answer under
//! test.
//!
//! Nothing here sleeps for a span the emulator owes: the store's due instants are pulled into
//! the past and an ordinary read settles them ([`settle_the_store`]), and the status is read
//! through the harness's poll-for-the-condition waiter.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::change_set_lifecycle::settle_the_store;
use crate::harness::{
    call, create_stack, member, physical_resource_id, router_with_engine, settled_stack, xml_text,
    REGION,
};
use crate::nested_hierarchy_termination_protection::reported_failures;
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::stack_outputs::wire_outputs;
use crate::template_by_reference::{create_staging_bucket, stage};
use crate::update_rollback_recovery::ssm;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The logical id every parent gives its nested stack.
const CHILD_LOGICAL_ID: &str = "Child";

/// The output keys a child template publishes: the parameter's VALUE, read with an
/// `Fn::GetAtt`, and its NAME, read with a `Ref`.
const CHILD_VALUE_OUTPUT: &str = "ChildValue";
const CHILD_NAME_OUTPUT: &str = "ChildParamName";

/// A third output the wider child publishes, so the rule is asserted over a child with more
/// outputs than the reads under test name.
const CHILD_TYPE_OUTPUT: &str = "ChildType";

/// One scenario: the child template staged for it and the parent that reads it back.
struct Scenario {
    case: &'static str,
    /// The parent stack's name, and the key its child template is staged under.
    stack: &'static str,
    key: &'static str,
    /// The value the child's parameter is built around. A scenario that passes it DOWN states it
    /// as the nested stack's `Parameters`; one that does not leaves the child's declared default
    /// in force.
    seed: &'static str,
    passes_seed_down: bool,
    /// Whether the child publishes a third output beside the two the reads name.
    wider_child: bool,
}

const SCENARIOS: &[Scenario] = &[
    Scenario {
        case: "a two-output child whose seed the parent passes down",
        stack: "nested-parent-outputs-passed",
        key: "nested-parent-outputs-child-passed.json",
        seed: "passed-seed",
        passes_seed_down: true,
        wider_child: false,
    },
    Scenario {
        case: "a three-output child left on its declared default",
        stack: "nested-parent-outputs-default",
        key: "nested-parent-outputs-child-default.json",
        seed: "default-seed",
        passes_seed_down: false,
        wider_child: true,
    },
];

/// The CHILD template a scenario stages: one Systems Manager parameter, with the value it was
/// created with (`Fn::GetAtt`) and the name it was given (`Ref`) published as outputs.
fn child_template(scenario: &Scenario) -> String {
    let mut outputs = serde_json::Map::new();
    outputs.insert(
        CHILD_VALUE_OUTPUT.to_string(),
        json!({"Value": {"Fn::GetAtt": ["ChildParam", "Value"]}}),
    );
    outputs.insert(
        CHILD_NAME_OUTPUT.to_string(),
        json!({"Value": {"Ref": "ChildParam"}}),
    );
    if scenario.wider_child {
        outputs.insert(
            CHILD_TYPE_OUTPUT.to_string(),
            json!({"Value": {"Fn::GetAtt": ["ChildParam", "Type"]}}),
        );
    }
    json!({
        "Parameters": {"Seed": {"Type": "String", "Default": scenario.seed}},
        "Resources": {
            "ChildParam": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Type": "String",
                    "Value": {"Fn::Sub": "${Seed}-child"},
                },
            },
        },
        "Outputs": outputs,
    })
    .to_string()
}

/// Which of the child's values one row's parent output reads.
#[derive(Debug, Clone, Copy)]
enum Read {
    /// An output the child published, by key.
    ChildOutput(&'static str),
    /// The child stack itself — `Ref` on the `AWS::CloudFormation::Stack` resource.
    ChildStack,
}

/// How one row's parent output spells that read.
#[derive(Debug, Clone, Copy)]
enum Spelling {
    /// `{"Fn::GetAtt": ["Child", "Outputs.<key>"]}` — the two-part array form.
    GetAttArray,
    /// `{"Fn::GetAtt": "Child.Outputs.<key>"}` — the dotted short form.
    GetAttDotted,
    /// `{"Ref": "Child"}`.
    Ref,
    /// The same read inside an `Fn::Sub`, so the published value is COMPOSED from it rather than
    /// copied: `"<prefix>${…}"`.
    Subbed,
}

/// One row: the parent output key, what it reads and how it spells the read.
struct Row {
    case: &'static str,
    key: &'static str,
    read: Read,
    spelling: Spelling,
}

/// The text a [`Spelling::Subbed`] row puts in front of the read.
const SUB_PREFIX: &str = "read=";

const ROWS: &[Row] = &[
    Row {
        case: "the two-part Fn::GetAtt array over the child's Fn::GetAtt output",
        key: "FromChild",
        read: Read::ChildOutput(CHILD_VALUE_OUTPUT),
        spelling: Spelling::GetAttArray,
    },
    Row {
        case: "the dotted Fn::GetAtt short form over the child's Ref output",
        key: "FromChildName",
        read: Read::ChildOutput(CHILD_NAME_OUTPUT),
        spelling: Spelling::GetAttDotted,
    },
    Row {
        case: "the child's output composed into text by an Fn::Sub",
        key: "ComposedFromChild",
        read: Read::ChildOutput(CHILD_VALUE_OUTPUT),
        spelling: Spelling::Subbed,
    },
    Row {
        case: "Ref on the nested stack resource",
        key: "ChildRef",
        read: Read::ChildStack,
        spelling: Spelling::Ref,
    },
    Row {
        case: "the nested stack's Ref composed into text by an Fn::Sub",
        key: "ComposedChildRef",
        read: Read::ChildStack,
        spelling: Spelling::Subbed,
    },
];

/// The expression one row declares its parent output's `Value` as.
///
/// A read of the child STACK is a `Ref` however the row spells it — "Ref returns the stack ID"
/// is the only reference to the resource itself — and an `Fn::Sub` variable spells either read
/// the way the dotted `Fn::GetAtt` does: `${Child.Outputs.<key>}` for an output of the child,
/// `${Child}` for the child stack.
fn declared_value(row: &Row) -> Value {
    let dotted = match row.read {
        Read::ChildOutput(key) => format!("{CHILD_LOGICAL_ID}.Outputs.{key}"),
        Read::ChildStack => CHILD_LOGICAL_ID.to_string(),
    };
    match (row.spelling, row.read) {
        (Spelling::Subbed, _) => json!({"Fn::Sub": format!("{SUB_PREFIX}${{{dotted}}}")}),
        (Spelling::Ref, _) | (_, Read::ChildStack) => json!({"Ref": CHILD_LOGICAL_ID}),
        (Spelling::GetAttArray, Read::ChildOutput(key)) => {
            json!({"Fn::GetAtt": [CHILD_LOGICAL_ID, format!("Outputs.{key}")]})
        }
        (Spelling::GetAttDotted, Read::ChildOutput(_)) => json!({"Fn::GetAtt": dotted}),
    }
}

/// What one row's output must carry, given the value the read resolves to.
fn expected_value(row: &Row, resolved: &str) -> String {
    match row.spelling {
        Spelling::Subbed => format!("{SUB_PREFIX}{resolved}"),
        _ => resolved.to_string(),
    }
}

/// The PARENT template: the nested stack, and one output per row.
fn parent_template(scenario: &Scenario) -> String {
    let mut properties = serde_json::Map::new();
    properties.insert("TemplateURL".to_string(), json!(staged_url(scenario.key)));
    if scenario.passes_seed_down {
        properties.insert("Parameters".to_string(), json!({"Seed": scenario.seed}));
    }
    let mut outputs = serde_json::Map::new();
    for row in ROWS {
        outputs.insert(row.key.to_string(), json!({"Value": declared_value(row)}));
    }
    json!({
        "Resources": {
            CHILD_LOGICAL_ID: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": properties,
            },
        },
        "Outputs": outputs,
    })
    .to_string()
}

/// The outputs one `DescribeStacks` answer reports, as the key-to-value map a client reads: an
/// entry only for a member carrying BOTH halves, so an output reported without a value is not
/// read as an empty one.
fn outputs_of(body: &str) -> BTreeMap<String, String> {
    wire_outputs(body)
        .into_iter()
        .filter_map(|output| Some((output.key?, output.value?)))
        .collect()
}

#[tokio::test]
async fn a_parents_outputs_over_its_nested_stack_carry_their_resolved_values() {
    let (router, engine) = router_with_engine();
    create_staging_bucket(&router).await;

    for scenario in SCENARIOS {
        let case = scenario.case;
        stage(&router, scenario.key, &child_template(scenario)).await;
        let (code, body) =
            create_stack(&router, scenario.stack, &parent_template(scenario), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to be accepted, got {code} with {body}"
        );

        // The hierarchy settles level by level, each level's transition due an instant after the
        // call that started it.
        for _ in 0..4 {
            settle_the_store(&router, &engine).await;
        }
        let described = settled_stack(case, &router, REGION, scenario.stack).await;
        let reported_status = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reported_status,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the parent to reach {}, got {reported_status:?} with \
             {described}; failures: {:?}",
            status::CREATE_COMPLETE,
            reported_failures(&router, scenario.stack).await
        );

        // What the CHILD published, read from the child stack itself: the values the parent's
        // outputs had to resolve to, taken from the stack that published them rather than from
        // the answer under test.
        let child_stack = physical_resource_id(&router, case, scenario.stack, CHILD_LOGICAL_ID)
            .await;
        assert!(
            child_stack.starts_with("arn:"),
            "case {case:?}: expected the nested stack resource to carry its child's stack id, \
             got {child_stack:?}"
        );
        let (code, child_body) = call(
            &router,
            "DescribeStacks",
            &[member("StackName", &child_stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the child stack {child_stack:?} to be described, got {code} \
             with {child_body}"
        );
        let published = outputs_of(&child_body);
        let reported_child_stack_id = xml_text(&child_body, "StackId").unwrap_or_default();
        assert!(
            reported_child_stack_id.starts_with("arn:"),
            "case {case:?}: expected the child stack to report its own id, got \
             {reported_child_stack_id:?} in {child_body}"
        );
        for key in [CHILD_VALUE_OUTPUT, CHILD_NAME_OUTPUT] {
            assert!(
                published.get(key).is_some_and(|value| !value.is_empty()),
                "case {case:?}: expected the child to publish {key:?} with a value, got \
                 {published:?}"
            );
        }
        // The child's value is the one AWS Systems Manager really holds for the parameter it
        // created, so what the parent reports addresses a resource rather than reading as one.
        let parameter_name = published
            .get(CHILD_NAME_OUTPUT)
            .cloned()
            .unwrap_or_default();
        let (code, read) = ssm(&router, "GetParameter", &json!({"Name": parameter_name})).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Systems Manager to hold {parameter_name:?}, got {code} with \
             {read}"
        );
        let held = read
            .get("Parameter")
            .and_then(|parameter| parameter.get("Value"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            held,
            format!("{}-child", scenario.seed),
            "case {case:?}: expected the child's parameter to carry the seed it was created \
             with, got {held:?} in {read}"
        );
        assert_eq!(
            published.get(CHILD_VALUE_OUTPUT).map(String::as_str),
            Some(held.as_str()),
            "case {case:?}: expected the child's {CHILD_VALUE_OUTPUT:?} to be the value Systems \
             Manager holds, got {published:?}"
        );

        // ...and the PARENT's own outputs, one per row: every one carries the value its
        // expression resolved to.
        let reported = outputs_of(&described);
        let mut expected: BTreeMap<String, String> = BTreeMap::new();
        for row in ROWS {
            let resolved = match row.read {
                Read::ChildOutput(key) => published.get(key).cloned().unwrap_or_default(),
                Read::ChildStack => reported_child_stack_id.clone(),
            };
            expected.insert(row.key.to_string(), expected_value(row, &resolved));
        }
        for row in ROWS {
            let want = expected.get(row.key).cloned().unwrap_or_default();
            let got = reported.get(row.key).cloned();
            assert_eq!(
                got.as_deref(),
                Some(want.as_str()),
                "case {case:?}/{}: expected the parent's {:?} output to carry {want:?}, got \
                 {got:?} in {described}",
                row.case,
                row.key
            );
        }
        // Every declared output is reported, and no output is reported without a value: the map
        // above is built only from members carrying BOTH halves.
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the parent to publish exactly {expected:?}, got {reported:?} \
             in {described}"
        );
    }
}
