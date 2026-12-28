// SPDX-License-Identifier: CC0-1.0

//! Planning a change to a DEPLOYED `AWS::AppFlow::ConnectorProfile`, end to end over the
//! awsQuery wire.
//!
//! RULE: a change set over a stack that holds a resource is computed from the DIFFERENCE between
//! the two revisions, so a declaration restating a property the owning service applies in place is
//! planned as a `Modify` the execution would carry out (`Replacement` `False`), one restating a
//! create-only property as a `Modify` that recreates the resource (`Replacement` `True`, with that
//! property's own detail carrying `RequiresRecreation` `Always`), and the change set reaches
//! `CREATE_COMPLETE` either way — a plan is never refused for the change it describes.
//!
//! The rows differ along what the rule generalises over: WHICH property of the profile the second
//! revision restates (the credentials inside `ConnectorProfileConfig`, the connection mode, the
//! connector type, the profile's name), and so whether the change is one the owning API takes in
//! place or one that recreates the profile.
//!
//! The second test holds the same plan to the stack's own IDENTITY: `StackName` is "the name or
//! the unique ID of the stack", so a request that addresses the stack by id plans exactly what one
//! that names it plans — `${AWS::StackName}` is the stack's NAME either way, so a declaration whose
//! connector label or profile name is built from it stays the label and the name the stack really
//! deployed.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{create_change_set, settled_change_set};
use crate::harness::{
    create_stack, member, router_with_engine, settled_stack_status, stack_event_reasons,
    xml_blocks, xml_text, xml_texts, REGION,
};
use crate::stack_lifecycle::acknowledging_iam;

/// The two Amazon AppFlow types the stack declares.
const PROFILE: &str = "AWS::AppFlow::ConnectorProfile";
const CONNECTOR: &str = "AWS::AppFlow::Connector";

/// The logical ids the template declares.
const ROLE_ID: &str = "ConnectorFnRole";
const FUNCTION_ID: &str = "ConnectorFn";
const CONNECTOR_ID: &str = "Connector";
const PROFILE_ID: &str = "Profile";

/// The `ChangeSetStatus` a computed plan reaches, and the one a refused creation settles in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const FAILED: &str = "FAILED";

/// The `ChangeAction` an existing resource's change carries, and the `Replacement` values the
/// model publishes for one.
const MODIFY: &str = "Modify";
const REPLACEMENT_FALSE: &str = "False";
const REPLACEMENT_TRUE: &str = "True";

/// The `ResourceAttribute` a property-level detail targets, and the `RequiresRecreation` values a
/// property change carries.
const PROPERTIES: &str = "Properties";
const NEVER: &str = "Never";
const ALWAYS: &str = "Always";

/// One revision of the connector profile the stack declares.
#[derive(Clone, Copy)]
struct Declared {
    /// `ConnectorProfileName`, the name Amazon AppFlow holds the profile under — create-only,
    /// because no call of that service renames a profile.
    profile: &'static str,
    /// `ConnectorType`, a member of `CreateConnectorProfile` alone.
    connector_type: &'static str,
    /// `ConnectionMode`, which `UpdateConnectorProfile` takes.
    connection_mode: &'static str,
    /// The password inside `ConnectorProfileConfig.ConnectorProfileCredentials`, which that same
    /// call takes as part of the whole configuration.
    password: &'static str,
}

/// A property value as a case STATES it: a literal, or the `Fn::Sub` expression over a pseudo
/// parameter that a template routinely derives a resource's name with.
fn stated(text: &str) -> Value {
    if text.contains("${") {
        json!({ "Fn::Sub": text })
    } else {
        json!(text)
    }
}

/// The template the stack deploys: the execution role, the function the custom connector is
/// deployed as, the connector registration itself, and the profile that is an instance of it.
///
/// `label` is what the connector is registered under and `declared.profile` the name the profile
/// is held under; each is stated as the literal the stack deploys or as an expression over
/// `${AWS::StackName}` ([`stated`]).
fn template(label: &str, declared: &Declared) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            ROLE_ID: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                },
            },
            FUNCTION_ID: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Runtime": "nodejs20.x",
                    "Handler": "index.handler",
                    "Role": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
                    "Code": { "ZipFile": "exports.handler = async () => ({});" },
                },
            },
            CONNECTOR_ID: {
                "Type": CONNECTOR,
                "DependsOn": [FUNCTION_ID],
                "Properties": {
                    "ConnectorLabel": stated(label),
                    "ConnectorProvisioningType": "LAMBDA",
                    "ConnectorProvisioningConfig": {
                        "Lambda": { "LambdaArn": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] } },
                    },
                    "Description": "the connector the profile is an instance of",
                },
            },
            PROFILE_ID: {
                "Type": PROFILE,
                "DependsOn": [CONNECTOR_ID],
                "Properties": {
                    "ConnectorProfileName": stated(declared.profile),
                    "ConnectorType": declared.connector_type,
                    "ConnectorLabel": { "Ref": CONNECTOR_ID },
                    "ConnectionMode": declared.connection_mode,
                    "ConnectorProfileConfig": {
                        "ConnectorProfileProperties": {
                            "CustomConnector": { "ProfileProperties": { "region": REGION } },
                        },
                        "ConnectorProfileCredentials": {
                            "CustomConnector": {
                                "AuthenticationType": "BASIC",
                                "Basic": {
                                    "Username": "flow",
                                    "Password": declared.password,
                                },
                            },
                        },
                    },
                },
            },
        },
        "Outputs": {
            "ProfileArn": { "Value": { "Fn::GetAtt": [PROFILE_ID, "ConnectorProfileArn"] } },
        },
    })
    .to_string()
}

/// Call one Amazon AppFlow operation over the `restJson1` wire its model declares.
async fn appflow(router: &MultiServiceRouter, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://appflow.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("appflow.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/appflow/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The profile Amazon AppFlow holds under `name`, or `None` when it holds none.
async fn held_profile(router: &MultiServiceRouter, name: &str) -> Option<Value> {
    let (status, body) = appflow(
        router,
        "/describe-connector-profiles",
        &json!({ "connectorProfileNames": [name] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeConnectorProfiles {name:?}: expected HTTP 200, got {status} with {body}"
    );
    body.get("connectorProfileDetails")
        .and_then(Value::as_array)
        .and_then(|details| details.first())
        .cloned()
}

/// One row of [`a_change_to_a_deployed_connector_profile_is_planned_from_the_diff`]: the revision
/// the change set submits over the deployed one, and the plan the rule says it describes.
struct ChangeRow {
    case: &'static str,
    change_set: &'static str,
    after: Declared,
    /// The `Replacement` the one planned change carries.
    replacement: &'static str,
    /// The property-level details it carries, as `(Name, RequiresRecreation)` pairs.
    details: &'static [(&'static str, &'static str)],
}

/// The `(Name, RequiresRecreation)` pairs of the `Properties` details one `ResourceChange` block
/// carries, in response order.
fn property_details(change: &str) -> Vec<(String, String)> {
    xml_blocks(change, "Details")
        .first()
        .map(|details| {
            xml_blocks(details, "member")
                .iter()
                .filter(|entry| xml_text(entry, "Attribute").as_deref() == Some(PROPERTIES))
                .map(|entry| {
                    (
                        xml_text(entry, "Name").unwrap_or_default(),
                        xml_text(entry, "RequiresRecreation").unwrap_or_default(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A change set over a stack holding a connector profile is COMPUTED from the two revisions: it
/// reaches `CREATE_COMPLETE` carrying one `Modify` of the profile, whose `Replacement` follows
/// whether the property the revision restates is one the owning API applies in place.
#[tokio::test]
async fn a_change_to_a_deployed_connector_profile_is_planned_from_the_diff() {
    let label = "AcmeCrm";
    let deployed = Declared {
        profile: "acme-crm-profile",
        connector_type: "CustomConnector",
        connection_mode: "Public",
        password: "the-first-password",
    };
    let rows = [
        ChangeRow {
            case: "a credentials-only change inside ConnectorProfileConfig",
            change_set: "credentials",
            after: Declared {
                password: "the-second-password",
                ..deployed
            },
            replacement: REPLACEMENT_FALSE,
            details: &[("ConnectorProfileConfig", NEVER)],
        },
        ChangeRow {
            case: "a connection-mode change the owning API takes in place",
            change_set: "connection-mode",
            after: Declared {
                connection_mode: "Private",
                ..deployed
            },
            replacement: REPLACEMENT_FALSE,
            details: &[("ConnectionMode", NEVER)],
        },
        ChangeRow {
            case: "a create-only connector-type change",
            change_set: "connector-type",
            after: Declared {
                connector_type: "Salesforce",
                ..deployed
            },
            replacement: REPLACEMENT_TRUE,
            details: &[("ConnectorType", ALWAYS)],
        },
        ChangeRow {
            case: "a create-only profile-name change",
            change_set: "profile-name",
            after: Declared {
                profile: "acme-crm-profile-two",
                ..deployed
            },
            replacement: REPLACEMENT_TRUE,
            details: &[("ConnectorProfileName", ALWAYS)],
        },
    ];

    // ONE emulator for every row: assembling the service set is the costly part, and the rows plan
    // over the same deployed stack, which is exactly the situation the rule is about.
    let (router, engine) = router_with_engine();
    let stack = "appflow-profile-plans";
    let (status, created) = create_stack(
        &router,
        stack,
        &template(label, &deployed),
        &acknowledging_iam(&[]),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: expected HTTP 200 from CreateStack, got {status} with {created}"
    );
    assert_eq!(
        settled_stack_status("setup", &router, REGION, stack).await,
        "CREATE_COMPLETE",
        "setup: expected the stack to reach CREATE_COMPLETE; the events: {:?}",
        stack_event_reasons(&router, REGION, stack).await
    );
    let profile = held_profile(&router, deployed.profile)
        .await
        .unwrap_or_else(|| panic!("setup: AppFlow holds no profile {:?}", deployed.profile));
    assert_eq!(
        (
            profile.get("connectorType").and_then(Value::as_str),
            profile.get("connectorLabel").and_then(Value::as_str),
        ),
        (Some(deployed.connector_type), Some(label)),
        "setup: expected the deployed profile in AppFlow, got {profile:?}"
    );

    for row in &rows {
        let case = row.case;
        let (status, body) = create_change_set(
            &router,
            stack,
            row.change_set,
            &acknowledging_iam(&[
                member("ChangeSetType", "UPDATE"),
                member("TemplateBody", &template(label, &row.after)),
            ]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateChangeSet, got {status} with {body}"
        );
        let described = settled_change_set(&router, &engine, row.change_set, Some(stack)).await;
        let reported = xml_text(&described, "Status").unwrap_or_default();
        assert_eq!(
            reported.as_str(),
            CREATE_COMPLETE,
            "case {case:?}: expected the plan to be computed rather than settling {FAILED}, got \
             {reported:?} with reason {:?} in {described}",
            xml_text(&described, "StatusReason")
        );
        let changes = xml_blocks(&described, "ResourceChange");
        let planned = match changes.as_slice() {
            [planned] => planned,
            other => panic!(
                "case {case:?}: expected exactly one planned change, got {} in {described}",
                other.len()
            ),
        };
        assert_eq!(
            (
                xml_text(planned, "LogicalResourceId").unwrap_or_default(),
                xml_text(planned, "Action").unwrap_or_default(),
                xml_text(planned, "Replacement").unwrap_or_default(),
            ),
            (
                PROFILE_ID.to_string(),
                MODIFY.to_string(),
                row.replacement.to_string(),
            ),
            "case {case:?}: expected a {MODIFY} of {PROFILE_ID} with Replacement \
             {:?}, got {described}",
            row.replacement
        );
        let expected: Vec<(String, String)> = row
            .details
            .iter()
            .map(|(name, recreation)| (name.to_string(), recreation.to_string()))
            .collect();
        assert_eq!(
            property_details(planned),
            expected,
            "case {case:?}: expected the property details {expected:?}, got {described}"
        );
        // The plan changed nothing in the owning service: what a change set does is DESCRIBE the
        // change, so the profile AppFlow holds is still the deployed one.
        let still = held_profile(&router, deployed.profile)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the deployed profile survives planning"));
        assert_eq!(
            still.get("connectionMode").and_then(Value::as_str),
            Some(deployed.connection_mode),
            "case {case:?}: expected planning to leave the deployed profile alone, got {still:?}"
        );
    }

    // Every plan is a record of the stack's own, addressable beside the others.
    let (status, listed) = crate::harness::call(
        &router,
        "ListChangeSets",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListChangeSets, got {status} with {listed}"
    );
    let names = xml_texts(&listed, "ChangeSetName");
    for row in &rows {
        assert!(
            names.iter().any(|name| name == row.change_set),
            "case {:?}: expected the plan to be listed on the stack, got {names:?}",
            row.case
        );
    }
}

/// The same plan, over a stack whose connector label and profile name are DERIVED from
/// `${AWS::StackName}`: whichever way the request addresses the stack — by its name or by its
/// unique id, both of which `StackName` admits — the pseudo parameter resolves to the stack's own
/// NAME, so the declaration validated and planned is the one the stack deployed.
#[tokio::test]
async fn a_plan_resolves_the_stack_pseudo_parameters_from_the_stack_it_targets() {
    let (router, engine) = router_with_engine();
    let stack = "appflow-profile-identity";
    // Both names the owning service CONSTRAINS are built from the pseudo parameter: a connector
    // label (`^[a-zA-Z0-9][\w!@#.-]+$`) and the profile's name (`^[\w/!@#+=.-]+$`), neither of
    // which admits the punctuation a stack id carries.
    let label = "${AWS::StackName}-connector";
    let deployed = Declared {
        profile: "${AWS::StackName}-profile",
        connector_type: "CustomConnector",
        connection_mode: "Public",
        password: "the-first-password",
    };
    let (status, created) = create_stack(
        &router,
        stack,
        &template(label, &deployed),
        &acknowledging_iam(&[]),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: expected HTTP 200 from CreateStack, got {status} with {created}"
    );
    assert_eq!(
        settled_stack_status("setup", &router, REGION, stack).await,
        "CREATE_COMPLETE",
        "setup: expected the stack to reach CREATE_COMPLETE; the events: {:?}",
        stack_event_reasons(&router, REGION, stack).await
    );
    let stack_id = xml_text(&created, "StackId").unwrap_or_default();
    let deployed_profile = format!("{stack}-profile");
    assert!(
        held_profile(&router, &deployed_profile).await.is_some(),
        "setup: expected AppFlow to hold {deployed_profile:?}, the name built from the stack's own"
    );

    // The rows differ in HOW the request addresses the one stack: `StackName` takes "the name or
    // the unique ID of the stack".
    let rows = [
        ("addressed by name", stack, "by-name"),
        ("addressed by its unique id", stack_id.as_str(), "by-id"),
    ];
    for (case, addressed, change_set) in rows {
        let (status, body) = create_change_set(
            &router,
            addressed,
            change_set,
            &acknowledging_iam(&[
                member("ChangeSetType", "UPDATE"),
                member(
                    "TemplateBody",
                    &template(
                        label,
                        &Declared {
                            password: "the-second-password",
                            ..deployed
                        },
                    ),
                ),
            ]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateChangeSet, got {status} with {body}"
        );
        let described = settled_change_set(&router, &engine, change_set, Some(addressed)).await;
        let reported = xml_text(&described, "Status").unwrap_or_default();
        assert_eq!(
            reported.as_str(),
            CREATE_COMPLETE,
            "case {case:?}: expected the plan to be computed rather than settling {FAILED}, got \
             {reported:?} with reason {:?} in {described}",
            xml_text(&described, "StatusReason")
        );
        let changes = xml_blocks(&described, "ResourceChange");
        let planned = match changes.as_slice() {
            [planned] => planned,
            other => panic!(
                "case {case:?}: expected exactly one planned change, got {} in {described}",
                other.len()
            ),
        };
        assert_eq!(
            (
                xml_text(planned, "LogicalResourceId").unwrap_or_default(),
                xml_text(planned, "Action").unwrap_or_default(),
                xml_text(planned, "Replacement").unwrap_or_default(),
                xml_text(planned, "PhysicalResourceId").unwrap_or_default(),
            ),
            (
                PROFILE_ID.to_string(),
                MODIFY.to_string(),
                REPLACEMENT_FALSE.to_string(),
                deployed_profile.clone(),
            ),
            "case {case:?}: expected an in-place {MODIFY} of the profile the stack deployed, got \
             {described}"
        );
        assert_eq!(
            property_details(planned),
            vec![("ConnectorProfileConfig".to_string(), NEVER.to_string())],
            "case {case:?}: expected the credentials change alone, got {described}"
        );
    }
}
