// SPDX-License-Identifier: CC0-1.0

//! A parent whose NESTED STACKS all name ONE Lambda custom-resource provider: the provider is
//! declared once, in the parent, and every child's `Custom::` resource is served by that same
//! function.
//!
//! RULE: a resource of a nested stack is provisioned exactly as a resource of a top-level stack
//! is, so a custom resource whose `ServiceToken` names a Lambda function created OUTSIDE its own
//! stack — here the parent's, passed down as a template parameter — is provisioned by invoking
//! that one function, which serves any number of such resources; the children are created after
//! the resources their declarations read, and the whole tree reaches `CREATE_COMPLETE` rather
//! than rolling back.
//!
//! `lambda_backed_custom_resources.rs` holds that rule for a custom resource and its provider in
//! ONE stack, and `nested_stacks.rs` holds what a nested stack is; this suite holds the two
//! together — the shape a client deploying a shared provider across nested stacks has — which is
//! what a parent that settles `ROLLBACK_COMPLETE` leaves unobservable.
//!
//! Every observation is one a client makes over a service's own wire: the stack operations over
//! CloudFormation's awsQuery endpoint, the provider read back through AWS Lambda's own
//! `GetFunction`, and the parameter each child built out of the provider's answer read back
//! through AWS Systems Manager's own `GetParameter` — so a child whose provider never ran, or
//! whose answer never reached the child's own resources, fails here.
//!
//! The rows differ along what the rule generalises over: how many children share the one
//! provider (one, two, three), which TYPE each child declares its custom resource with (a
//! `Custom::<Name>` and the modelled `AWS::CloudFormation::CustomResource`), and whether a
//! child's parameters are literal or COMPOSED out of a sibling child's published output, which
//! is what orders the children against each other.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::dynamic_references::ssm;
use crate::harness::{
    create_stack, physical_resource_id, router_with_engine, settled_stack, stack_event_reasons,
    xml_text, xml_texts, REGION,
};
use crate::hotswapped_function_code::lambda;
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::stack_lifecycle::acknowledging_iam;
use crate::template_by_reference::{create_staging_bucket, stage};

/// The one provider every child of every row is served by: it answers the request at the
/// address the request carried, reporting WHICH function served it (`context.invokedFunctionArn`,
/// "the Amazon Resource Name (ARN) that's used to invoke the function") beside the marker the
/// child passed it, and mints a physical resource id out of that marker.
const SHARED_PROVIDER: &str = r#"
'use strict';

const https = require('https');
const url = require('url');

exports.handler = async (event, context) => new Promise((resolve, reject) => {
    const marker = (event.ResourceProperties || {}).Marker || '';
    const document = JSON.stringify({
        Status: 'SUCCESS',
        PhysicalResourceId: 'shared-' + marker,
        StackId: event.StackId,
        RequestId: event.RequestId,
        LogicalResourceId: event.LogicalResourceId,
        Data: {
            Echo: marker,
            ServedBy: context.invokedFunctionArn,
            RequestType: event.RequestType,
        },
    });
    const parsed = url.parse(event.ResponseURL);
    const answering = https.request({
        hostname: parsed.hostname,
        port: parsed.port,
        path: parsed.path,
        method: 'PUT',
        headers: {
            'content-type': '',
            'content-length': Buffer.byteLength(document, 'utf8'),
        },
    }, () => resolve({}));
    answering.on('error', reject);
    answering.write(document);
    answering.end();
});
"#;

/// The logical id the parent declares the shared provider under.
const PROVIDER: &str = "Provider";

/// The parameters a child template takes: the provider the parent passes down, and the marker
/// that child's own custom resource is created with.
const SERVICE_TOKEN: &str = "ProviderToken";
const MARKER: &str = "Marker";

/// The outputs a child publishes: what `Ref` resolved to for its custom resource, which function
/// served it, and the value its own Systems Manager parameter is held under.
const PROBE_REF: &str = "ProbeRef";
const SERVED_BY: &str = "ServedBy";
const HELD_NAME: &str = "HeldName";

/// The types a child declares its custom resource with, and the staged key each child template
/// is addressed by.
///
/// Source: the `Type` a custom resource may carry — "`Custom::<String>`" or the modelled
/// `AWS::CloudFormation::CustomResource` — which CloudFormation treats identically.
const CUSTOM_PREFIXED_TYPE: &str = "Custom::SharedProbe";
const CUSTOM_PREFIXED_KEY: &str = "shared-provider-child-custom.json";
const MODELLED_TYPE: &str = "AWS::CloudFormation::CustomResource";
const MODELLED_KEY: &str = "shared-provider-child-modelled.json";

/// A child template: one custom resource of `resource_type`, served by the provider the parent
/// passed down, and one Systems Manager parameter built out of what that provider answered — so
/// the answer is readable in the service that owns the resource built from it, not only in the
/// child's own record.
fn child_template(resource_type: &str) -> String {
    json!({
        "Parameters": {
            SERVICE_TOKEN: {"Type": "String"},
            MARKER: {"Type": "String"}
        },
        "Resources": {
            "Probe": {
                "Type": resource_type,
                "Properties": {
                    "ServiceToken": {"Ref": SERVICE_TOKEN},
                    "Marker": {"Ref": MARKER}
                }
            },
            "Held": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": {"Ref": MARKER},
                    "Type": "String",
                    "Value": {"Fn::GetAtt": ["Probe", "Echo"]}
                }
            }
        },
        "Outputs": {
            PROBE_REF: {"Value": {"Ref": "Probe"}},
            SERVED_BY: {"Value": {"Fn::GetAtt": ["Probe", "ServedBy"]}},
            HELD_NAME: {"Value": {"Ref": "Held"}}
        }
    })
    .to_string()
}

/// What a child's `Marker` parameter is declared as.
#[derive(Debug, Clone, Copy)]
enum Marker {
    /// A literal the parent states.
    Literal(&'static str),
    /// A value COMPOSED out of what a SIBLING child published, which makes this child wait for
    /// that sibling: `<sibling's ProbeRef>-<suffix>`.
    FromSibling {
        sibling: &'static str,
        suffix: &'static str,
    },
}

/// One nested stack of a row.
#[derive(Debug, Clone, Copy)]
struct Child {
    /// The logical id the parent declares it under.
    logical_id: &'static str,
    /// The child template it is created from, which fixes the TYPE its custom resource carries.
    key: &'static str,
    resource_type: &'static str,
    marker: Marker,
}

/// One row: a parent stack and the children sharing its one provider.
struct Row {
    case: &'static str,
    stack: &'static str,
    children: &'static [Child],
}

const ROWS: &[Row] = &[
    // The control: one child, so the provider it names is reached from a stack that is not the
    // one that declared it, with nothing else in flight.
    Row {
        case: "one child served by the parent's provider",
        stack: "shared-provider-one",
        children: &[Child {
            logical_id: "Alpha",
            key: CUSTOM_PREFIXED_KEY,
            resource_type: CUSTOM_PREFIXED_TYPE,
            marker: Marker::Literal("shared-provider-one-alpha"),
        }],
    },
    // Two children at the same level, both naming the SAME provider, each declaring its custom
    // resource with one of the two types a custom resource may carry.
    Row {
        case: "two children sharing one provider, one of each declared type",
        stack: "shared-provider-two",
        children: &[
            Child {
                logical_id: "Alpha",
                key: CUSTOM_PREFIXED_KEY,
                resource_type: CUSTOM_PREFIXED_TYPE,
                marker: Marker::Literal("shared-provider-two-alpha"),
            },
            Child {
                logical_id: "Beta",
                key: MODELLED_KEY,
                resource_type: MODELLED_TYPE,
                marker: Marker::Literal("shared-provider-two-beta"),
            },
        ],
    },
    // Three children, the last of them created out of what a SIBLING published: the children are
    // ordered against each other as well as against the provider, and the shared provider still
    // serves every one of them.
    Row {
        case: "three children, one of them wired to a sibling's published id",
        stack: "shared-provider-three",
        children: &[
            Child {
                logical_id: "Alpha",
                key: CUSTOM_PREFIXED_KEY,
                resource_type: CUSTOM_PREFIXED_TYPE,
                marker: Marker::Literal("shared-provider-three-alpha"),
            },
            Child {
                logical_id: "Beta",
                key: MODELLED_KEY,
                resource_type: MODELLED_TYPE,
                marker: Marker::Literal("shared-provider-three-beta"),
            },
            Child {
                logical_id: "Gamma",
                key: MODELLED_KEY,
                resource_type: MODELLED_TYPE,
                marker: Marker::FromSibling {
                    sibling: "Alpha",
                    suffix: "gamma",
                },
            },
        ],
    },
];

impl Child {
    /// The `Marker` value the parent declares for this child.
    fn marker_declaration(&self) -> Value {
        match self.marker {
            Marker::Literal(text) => json!(text),
            Marker::FromSibling { sibling, suffix } => json!({
                "Fn::Join": ["-", [
                    {"Fn::GetAtt": [sibling, format!("Outputs.{PROBE_REF}")]},
                    suffix
                ]]
            }),
        }
    }

    /// What that `Marker` must resolve to, given what each sibling's custom resource reported as
    /// its own physical resource id.
    fn expected_marker(&self, published: &BTreeMap<&'static str, String>) -> String {
        match self.marker {
            Marker::Literal(text) => text.to_string(),
            Marker::FromSibling { sibling, suffix } => {
                let from = published
                    .get(sibling)
                    .unwrap_or_else(|| panic!("the sibling {sibling:?} must publish first"));
                format!("{from}-{suffix}")
            }
        }
    }
}

/// The physical resource id the shared provider mints for a marker — the id it answers with, and
/// so what `Ref` resolves to for the custom resource it served.
fn minted_id(marker: &str) -> String {
    format!("shared-{marker}")
}

/// The parent template one row deploys: the execution role, the one provider function, and one
/// nested stack per child, each passing that provider's ARN down as a parameter.
fn parent_template(row: &Row) -> String {
    let mut resources = Map::new();
    resources.insert(
        "Role".to_string(),
        json!({
            "Type": "AWS::IAM::Role",
            "Properties": {
                "AssumeRolePolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Action": "sts:AssumeRole",
                        "Effect": "Allow",
                        "Principal": {"Service": "lambda.amazonaws.com"}
                    }]
                }
            }
        }),
    );
    resources.insert(
        PROVIDER.to_string(),
        json!({
            "Type": "AWS::Lambda::Function",
            "Properties": {
                "Code": {"ZipFile": SHARED_PROVIDER},
                "Handler": "index.handler",
                "Role": {"Fn::GetAtt": ["Role", "Arn"]},
                "Runtime": "nodejs20.x",
                "Timeout": 60
            }
        }),
    );
    for child in row.children {
        resources.insert(
            child.logical_id.to_string(),
            json!({
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {
                    "TemplateURL": staged_url(child.key),
                    "Parameters": {
                        SERVICE_TOKEN: {"Fn::GetAtt": [PROVIDER, "Arn"]},
                        MARKER: child.marker_declaration()
                    }
                }
            }),
        );
    }
    json!({
        "Resources": resources,
        "Outputs": {
            "ProviderArn": {"Value": {"Fn::GetAtt": [PROVIDER, "Arn"]}}
        }
    })
    .to_string()
}

/// A stack's reported outputs, as the key/value map a client reads.
fn outputs_of(xml: &str) -> BTreeMap<String, String> {
    xml_texts(xml, "OutputKey")
        .into_iter()
        .zip(xml_texts(xml, "OutputValue"))
        .collect()
}

/// The value Systems Manager holds under `name`, or `None` where it holds no such parameter.
async fn parameter_value(router: &MultiServiceRouter, name: &str) -> Option<String> {
    let (code, body) = ssm(router, "GetParameter", &json!({"Name": name})).await;
    if code != 200 {
        return None;
    }
    body.pointer("/Parameter/Value")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Whether AWS Lambda itself still holds the function named by `arn` — the provider a child's
/// `ServiceToken` reached is a function of that service, not a reference the stack only recorded.
async fn lambda_holds(router: &MultiServiceRouter, arn: &str) -> bool {
    let answer = lambda(
        router,
        "GET",
        &format!("https://lambda.{REGION}.amazonaws.com/2015-03-31/functions/{arn}"),
        b"",
        &[],
    )
    .await;
    answer.status == 200
}

#[tokio::test]
async fn nested_children_are_all_served_by_the_one_provider_their_parent_declares() {
    let (router, _engine) = router_with_engine();
    create_staging_bucket(&router).await;
    stage(
        &router,
        CUSTOM_PREFIXED_KEY,
        &child_template(CUSTOM_PREFIXED_TYPE),
    )
    .await;
    stage(&router, MODELLED_KEY, &child_template(MODELLED_TYPE)).await;

    for row in ROWS {
        let case = row.case;
        let (code, created) = create_stack(
            &router,
            row.stack,
            &parent_template(row),
            &acknowledging_iam(&[]),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {created}"
        );

        // The whole tree settles, and settles COMPLETE: a parent whose children cannot be
        // created rolls back instead, which is what leaves a client no usable estate at all.
        let parent = settled_stack(case, &router, REGION, row.stack).await;
        assert_eq!(
            xml_text(&parent, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the parent complete, got {parent} because {:?}",
            stack_event_reasons(&router, REGION, row.stack).await
        );

        // The ONE provider the parent declared, which every child's custom resource named.
        let provider_arn = outputs_of(&parent)
            .get("ProviderArn")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the parent must publish its provider"));
        assert!(
            lambda_holds(&router, &provider_arn).await,
            "case {case:?}: AWS Lambda must hold the provider {provider_arn:?} the children named"
        );

        let mut published: BTreeMap<&'static str, String> = BTreeMap::new();
        for child in row.children {
            let logical_id = child.logical_id;
            let child_id = physical_resource_id(&router, case, row.stack, logical_id).await;
            let child_body = settled_stack(case, &router, REGION, &child_id).await;
            assert_eq!(
                xml_text(&child_body, "StackStatus").as_deref(),
                Some(status::CREATE_COMPLETE),
                "case {case:?}: expected the child {logical_id:?} complete, got {child_body} \
                 because {:?}",
                stack_event_reasons(&router, REGION, &child_id).await
            );

            let expected_marker = child.expected_marker(&published);
            let outputs = outputs_of(&child_body);
            // The provider's answer IS the resource: `Ref` resolves to the id it minted out of
            // the marker the parent passed this child down.
            let probe_ref = outputs.get(PROBE_REF).cloned().unwrap_or_default();
            assert_eq!(
                probe_ref,
                minted_id(&expected_marker),
                "case {case:?}: expected the child {logical_id:?} ({}) to report the id its \
                 provider minted, got {outputs:?}",
                child.resource_type
            );
            // ...and the function that served it is the one the PARENT declared, not a copy of
            // it: that is what sharing one provider across nested stacks means.
            assert_eq!(
                outputs.get(SERVED_BY).map(String::as_str),
                Some(provider_arn.as_str()),
                "case {case:?}: expected the child {logical_id:?} to have been served by \
                 {provider_arn:?}, got {outputs:?}"
            );
            // ...and what the provider answered really reached the resources the child built
            // out of it, in the service that owns them.
            let held_name = outputs.get(HELD_NAME).cloned().unwrap_or_default();
            assert_eq!(
                held_name, expected_marker,
                "case {case:?}: expected the child {logical_id:?} to hold its parameter under \
                 {expected_marker:?}, got {outputs:?}"
            );
            assert_eq!(
                parameter_value(&router, &held_name).await.as_deref(),
                Some(expected_marker.as_str()),
                "case {case:?}: expected Systems Manager to hold {expected_marker:?} under \
                 {held_name:?} for the child {logical_id:?}"
            );
            published.insert(logical_id, probe_ref);
        }
    }
}
