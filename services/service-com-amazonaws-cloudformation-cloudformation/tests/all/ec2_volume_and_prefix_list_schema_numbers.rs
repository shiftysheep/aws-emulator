// SPDX-License-Identifier: CC0-1.0

//! What CloudFormation makes of an `AWS::EC2::Volume` and an `AWS::EC2::PrefixList` whose
//! declared NUMBER its resource type's schema does not admit — end to end over the awsQuery
//! wire, with Amazon EC2 mounted beside CloudFormation on the one engine the shared harness
//! builds.
//!
//! RULE under test: **a declared property is held to its resource type's schema before the
//! service that owns the type is called, and WHICH of the two schema questions a number fails
//! decides where it is reported: a value whose JSON TYPE the schema does not state fails the
//! pre-deployment stage, so `DescribeEvents` carries one `VALIDATION_ERROR` result naming the
//! property, the type the schema states and the type the template wrote, at that property's own
//! path; a value OF the stated type that lies outside the bound the schema publishes for it is
//! the provider's own model validation, so the RESOURCE fails with the schema validator's
//! sentence naming the keyword the number broke and nothing is asked of the owning service. A
//! number both questions admit — the published bound included — is carried to that service and
//! the resource is created.**
//!
//! Why it matters: `CreateVolume` takes the size as an integer and `CreateManagedPrefixList`
//! takes the entry ceiling with no range of its own, so a client that reads CloudFormation's own
//! diagnosis to tell a template defect from a service-side refusal has only these two sentences
//! to go on. Reported as the owning API's parameter refusal instead, a mistyped size and an
//! out-of-range ceiling both read as something Amazon EC2 decided, and neither names the
//! template property at fault.
//!
//! The rows differ along what the rule generalises over: which property states the constraint,
//! which question the value fails (its type, its bound), which type the schema states for it (a
//! whole number stated with the schema's `integer` keyword, a flag), which type the template
//! wrote instead (text that spells no number, a fraction, text that spells no flag, a whole
//! number where a flag is stated), which end of the bound is broken and by how much, the form
//! the value takes (a number and the quoted scalar a YAML template gives one) — and, as the
//! controls, the published bound itself and a value well inside it, which deploy and are read
//! back in Amazon EC2.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::template::EC2_VOLUME;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{
    call, create_stack, failed_resource_reason, member, quoted_and_class, router, settled_stack,
    settled_stack_status, xml_blocks, xml_text, xml_unescape, REGION,
};
use crate::replaced_resource_minted_identity::outputs_of;
use crate::stack_lifecycle::ec2;

/// The customer-managed prefix list type, as a template declares it. Source:
/// `state::provisioning::ec2_network_plumbing::EC2_PREFIX_LIST`.
const EC2_PREFIX_LIST: &str = "AWS::EC2::PrefixList";

/// The logical id every row declares its resource under.
const LOGICAL_ID: &str = "R";

/// The Availability Zone a declared volume is placed in — a zone of the Region these suites
/// deploy in, which is what `CreateVolume` requires beside the size.
const ZONE: &str = "us-east-1a";

/// The `EventType` a validation result is reported under, from the model's own `EventType` enum
/// (`smithy_query(query="shape",shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's schema. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// `OperationEvent$ValidationStatus` for a validation that failed, from the model's own
/// `ValidationStatus` enum (`[FAILED, SKIPPED]`).
const VALIDATION_FAILED: &str = "FAILED";

/// The class a refused REQUEST is reported under (`HandlerErrorCode`, whose values the model
/// publishes).
const INVALID_REQUEST: &str = "InvalidRequest";

/// The floor `AWS::EC2::PrefixList$MaxEntries` is held to: a prefix list holds at least one
/// entry, which that type's schema states as the property's `minimum`. Source: the crate's own
/// catalogue, `state::provisioning::model_validation::BOUNDED_PROPERTIES` — Amazon EC2's model
/// states no range on the member at all
/// (`smithy_query(query="operation",operation="CreateManagedPrefixList")`).
const MIN_MAX_ENTRIES: i64 = 1;

/// The JSON-schema keyword a value below a published floor breaks, which is the name the
/// validator's sentence carries for it.
const MINIMUM_KEYWORD: &str = "minimum";

/// How the pre-deployment stage reports a value whose type its property's schema does not
/// state. Source: `state::property_validation::type_mismatch::type_mismatch_reason`, whose
/// stated-type token is the keyword the type's schema states for the property and whose found
/// token is the JSON type the template wrote.
fn wrong_type(property: &str, schema_type: &str, found: &str) -> String {
    format!("Property [{property}] expected type: {schema_type}, found: {found}")
}

/// The sentence a PROVIDER's model validation states for a property whose number is outside the
/// bounds its type's schema publishes, at the location of that property in the validated
/// document. Source: `state::provisioning::model_validation::range_reason`.
fn model_validation_message(property: &str, keyword: &str) -> String {
    format!(
        "Model validation failed (#/{property}: failed validation constraint for keyword \
         [{keyword}])"
    )
}

// One provider message in the envelope CloudFormation quotes it in is read back through the
// harness's own reader of that envelope (`quoted_and_class`), so this suite and every other one
// that asks what a provider reported split it the same way.

/// What the schema owes one declared property document.
enum Verdict {
    /// Both questions admit it, so the resource is created in Amazon EC2 and read back by the
    /// identity the stack publishes.
    Admitted,
    /// Its JSON type is not the one the schema states: the PRE-DEPLOYMENT stage reports it,
    /// naming the property, the stated type and the type the template wrote.
    WrongType {
        property: &'static str,
        schema_type: &'static str,
        found: &'static str,
    },
    /// Its value is outside a published bound: the PROVIDER's model validation reports it,
    /// naming the property and the keyword the number broke.
    OutsideBound {
        property: &'static str,
        keyword: &'static str,
    },
}

/// One row: the type declared, the property document it carries, and the verdict its schema owes
/// that document.
struct Row {
    case: &'static str,
    stack: &'static str,
    resource_type: &'static str,
    properties: fn() -> Value,
    verdict: Verdict,
}

/// The reported shape of the type question, and the forms of value around it.
fn volume_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a volume whose size is text that spells no number",
            stack: "ec2-volume-size-text",
            resource_type: EC2_VOLUME,
            properties: || json!({"AvailabilityZone": ZONE, "Size": "not-a-number"}),
            verdict: Verdict::WrongType {
                property: "Size",
                schema_type: "Integer",
                found: "String",
            },
        },
        Row {
            case: "a volume whose size is a fraction where a whole number is stated",
            stack: "ec2-volume-size-fraction",
            resource_type: EC2_VOLUME,
            properties: || json!({"AvailabilityZone": ZONE, "Size": 8.5}),
            verdict: Verdict::WrongType {
                property: "Size",
                schema_type: "Integer",
                found: "Double",
            },
        },
        Row {
            case: "a volume whose provisioned throughput is a flag",
            stack: "ec2-volume-throughput-flag",
            resource_type: EC2_VOLUME,
            properties: || json!({"AvailabilityZone": ZONE, "Size": 8, "Throughput": true}),
            verdict: Verdict::WrongType {
                property: "Throughput",
                schema_type: "Integer",
                found: "Boolean",
            },
        },
        Row {
            case: "a volume whose encryption flag is text that spells no flag",
            stack: "ec2-volume-encrypted-text",
            resource_type: EC2_VOLUME,
            properties: || json!({"AvailabilityZone": ZONE, "Size": 8, "Encrypted": "sometimes"}),
            verdict: Verdict::WrongType {
                property: "Encrypted",
                schema_type: "Boolean",
                found: "String",
            },
        },
        Row {
            case: "a volume whose size is the TEXT of a number, which is coerced",
            stack: "ec2-volume-size-coerced",
            resource_type: EC2_VOLUME,
            properties: || json!({"AvailabilityZone": ZONE, "Size": "8"}),
            verdict: Verdict::Admitted,
        },
        Row {
            case: "a volume whose scalars are values of the types their schema states",
            stack: "ec2-volume-typed",
            resource_type: EC2_VOLUME,
            properties: || json!({"AvailabilityZone": ZONE, "Size": 8, "Encrypted": false}),
            verdict: Verdict::Admitted,
        },
    ]
}

/// The prefix list's own property document: one whose entry ceiling is below the floor the
/// schema publishes, and the bound itself beside it.
fn prefix_list_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a prefix list whose entry ceiling is below the floor the schema publishes",
            stack: "ec2-prefix-list-below-floor",
            resource_type: EC2_PREFIX_LIST,
            properties: || prefix_list_properties("ec2-prefix-list-below-floor", json!(0)),
            verdict: Verdict::OutsideBound {
                property: "MaxEntries",
                keyword: MINIMUM_KEYWORD,
            },
        },
        Row {
            case: "a prefix list whose entry ceiling is far below that floor",
            stack: "ec2-prefix-list-far-below",
            resource_type: EC2_PREFIX_LIST,
            properties: || prefix_list_properties("ec2-prefix-list-far-below", json!(-5)),
            verdict: Verdict::OutsideBound {
                property: "MaxEntries",
                keyword: MINIMUM_KEYWORD,
            },
        },
        Row {
            case: "a prefix list whose entry ceiling is below the floor as a quoted scalar",
            stack: "ec2-prefix-list-text-below",
            resource_type: EC2_PREFIX_LIST,
            properties: || prefix_list_properties("ec2-prefix-list-text-below", json!("0")),
            verdict: Verdict::OutsideBound {
                property: "MaxEntries",
                keyword: MINIMUM_KEYWORD,
            },
        },
        Row {
            case: "a prefix list whose entry ceiling IS the floor",
            stack: "ec2-prefix-list-at-floor",
            resource_type: EC2_PREFIX_LIST,
            properties: || {
                prefix_list_properties("ec2-prefix-list-at-floor", json!(MIN_MAX_ENTRIES))
            },
            verdict: Verdict::Admitted,
        },
        Row {
            case: "a prefix list whose entry ceiling is well above the floor",
            stack: "ec2-prefix-list-inside",
            resource_type: EC2_PREFIX_LIST,
            properties: || prefix_list_properties("ec2-prefix-list-inside", json!(20)),
            verdict: Verdict::Admitted,
        },
    ]
}

/// The property document a prefix-list row declares: the name it is created under, the address
/// family its entries are of, and the row's own entry ceiling.
fn prefix_list_properties(name: &str, max_entries: Value) -> Value {
    json!({
        "PrefixListName": name,
        "AddressFamily": "IPv4",
        "MaxEntries": max_entries,
    })
}

/// The template one row deploys: its resource, publishing the identifier the owning service
/// minted so an admitted row can be read back by it.
fn template(row: &Row) -> String {
    json!({
        "Resources": {
            LOGICAL_ID: {"Type": row.resource_type, "Properties": (row.properties)()},
        },
        "Outputs": {"Identifier": {"Value": {"Ref": LOGICAL_ID}}},
    })
    .to_string()
}

/// The validation RESULTS `DescribeEvents` reports for `stack`: one tuple per event carrying a
/// `ValidationName`.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String, String, String, String)> {
    let (code, body) = call(router, "DescribeEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the operation's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "ValidationName").is_some())
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "EventType").unwrap_or_default(),
                xml_text(event, "ValidationName").unwrap_or_default(),
                xml_text(event, "ValidationStatus").unwrap_or_default(),
                xml_text(event, "ValidationStatusReason")
                    .map(|reason| xml_unescape(&reason))
                    .unwrap_or_default(),
                xml_text(event, "ValidationPath").unwrap_or_default(),
            )
        })
        .collect()
}

/// The identifier the stack published for its one resource.
async fn published_identifier(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let described = settled_stack(case, router, REGION, stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: expected a declaration the schema admits to deploy, got {described}"
    );
    let outputs = outputs_of(case, &described);
    let identifier = outputs
        .get("Identifier")
        .cloned()
        .unwrap_or_default();
    assert!(
        !identifier.is_empty(),
        "case {case:?}: expected the identifier the owning service minted, got {outputs:?}"
    );
    identifier
}

/// Deploy one row and hold the stack to the verdict its schema owes the declaration.
async fn deploy_and_judge(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    let (code, created) = create_stack(router, row.stack, &template(row), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200 — the request itself is valid and the stack \
         exists — got {code} with body {created}"
    );
    match row.verdict {
        Verdict::Admitted => {
            let identifier = published_identifier(router, case, row.stack).await;
            assert!(
                !identifier.is_empty(),
                "case {case:?}: expected a published identifier, got {identifier:?}"
            );
        }
        Verdict::WrongType {
            property,
            schema_type,
            found,
        } => {
            let settled = settled_stack_status(case, router, REGION, row.stack).await;
            assert_eq!(
                settled,
                status::ROLLBACK_COMPLETE,
                "case {case:?}: expected a value of another type to roll the create back, got \
                 {settled:?}"
            );
            let results = validation_results(router, case, row.stack).await;
            assert_eq!(
                results,
                vec![(
                    LOGICAL_ID.to_string(),
                    VALIDATION_ERROR.to_string(),
                    PROPERTY_VALIDATION.to_string(),
                    VALIDATION_FAILED.to_string(),
                    wrong_type(property, schema_type, found),
                    format!("/Resources/{LOGICAL_ID}/Properties/{property}"),
                )],
                "case {case:?}: expected the one validation result naming the property, its \
                 stated type and the type the template wrote, got {results:?}"
            );
        }
        Verdict::OutsideBound { property, keyword } => {
            let settled = settled_stack_status(case, router, REGION, row.stack).await;
            assert_eq!(
                settled,
                status::ROLLBACK_COMPLETE,
                "case {case:?}: expected a number outside the published bound to roll the create \
                 back, got {settled:?}"
            );
            let reason = failed_resource_reason(
                case,
                router,
                REGION,
                row.stack,
                LOGICAL_ID,
                resource_status::CREATE_FAILED,
            )
            .await;
            let expected = model_validation_message(property, keyword);
            let (quoted, class) = quoted_and_class(case, &reason);
            assert_eq!(
                quoted, expected,
                "case {case:?}: expected the provider's message {expected:?}, got {quoted:?}"
            );
            assert_eq!(
                class, INVALID_REQUEST,
                "case {case:?}: expected the {INVALID_REQUEST} class, got {class:?}"
            );
            // Nothing was asked of Amazon EC2: the provider validated the model it was handed
            // before it called, so that service holds no prefix list of this stack's name.
            let (status_code, listed) = ec2(router, "DescribeManagedPrefixLists", &[]).await;
            assert_eq!(
                status_code, 200,
                "case {case:?}: DescribeManagedPrefixLists must answer 200, got {status_code} \
                 {listed}"
            );
            assert!(
                !listed.contains(row.stack),
                "case {case:?}: expected no prefix list to have been created, got {listed}"
            );
        }
    }
}

#[tokio::test]
async fn a_volume_property_of_another_type_is_reported_as_a_validation_error() {
    for row in volume_rows() {
        let router = router();
        deploy_and_judge(&router, &row).await;
    }
}

#[tokio::test]
async fn a_prefix_list_entry_ceiling_below_its_schemas_floor_fails_the_resource() {
    for row in prefix_list_rows() {
        let router = router();
        deploy_and_judge(&router, &row).await;
        if matches!(row.verdict, Verdict::Admitted) {
            // A ceiling the bound admits reaches Amazon EC2, which creates the list: the
            // identifier the stack published is one that service really holds.
            let identifier = published_identifier(&router, row.case, row.stack).await;
            let (status_code, described) = ec2(
                &router,
                "DescribeManagedPrefixLists",
                &[("PrefixListId.1", &identifier)],
            )
            .await;
            assert_eq!(
                status_code, 200,
                "case {:?}: DescribeManagedPrefixLists({identifier}) must answer 200, got \
                 {status_code} {described}",
                row.case
            );
            assert!(
                described.contains(&identifier),
                "case {:?}: expected Amazon EC2 to report the prefix list {identifier}, got \
                 {described}",
                row.case
            );
        }
    }
}
