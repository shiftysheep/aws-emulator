// SPDX-License-Identifier: CC0-1.0

//! The four `AWS::GlobalAccelerator::*` types are types a template may DECLARE: every operation
//! that submits a template admits a body declaring them, and the catalogue entries behind that
//! say what a resource of each type is identified by and what it reports.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the catalogue
//! a submitted template is held to, so a body declaring it is admitted and the type reports the
//! identity and the return values its own schema publishes** — the half of the rule this crate
//! owns on its own. It is the mirror of `unrecognized_resource_types.rs`, which pins the other
//! direction: a type CloudFormation does NOT know is refused `Template format error:
//! Unrecognized resource types: [<types>]`, and that refusal must never be the answer for a type
//! AWS publishes.
//!
//! What the stack then DOES with each declaration — the `CreateAccelerator`, `CreateListener`,
//! `CreateEndpointGroup` and `CreateCrossAccountAttachment` calls, the resources a client reads
//! back under the ARNs the stack publishes, their removal with the stack and the refusals they
//! answer — needs Global Accelerator mounted beside this one, so it lives in the assembled
//! router's own suite
//! (`core/router/tests/all/cloudformation_globalaccelerator_published_identifiers.rs`). This
//! suite asserts admission and the per-type catalogue entries, which is what a client sees
//! before any resource is attempted.
//!
//! The rows differ along what the rule generalises over: which of the four types a body declares
//! and how deeply they nest, which optional properties each declaration states, the template
//! spelling (JSON and YAML), and whether the declaration stands beside a resource of another
//! type.

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, published_attribute_names, published_list_attribute_names,
    IMPLEMENTED_RESOURCE_TYPES,
};

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text};

/// The four resource types under test, spelled as AWS's own resource-type reference publishes
/// them (the middle segment is that service model's `awsService.cloudFormationName`).
const ACCELERATOR: &str = "AWS::GlobalAccelerator::Accelerator";
const LISTENER: &str = "AWS::GlobalAccelerator::Listener";
const ENDPOINT_GROUP: &str = "AWS::GlobalAccelerator::EndpointGroup";
const CROSS_ACCOUNT_ATTACHMENT: &str = "AWS::GlobalAccelerator::CrossAccountAttachment";

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// One row: a template body declaring at least one of the four types, and the stack name it is
/// submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The nesting the family is built on, with every return value the three types publish
        // read back through `Outputs`.
        Row {
            case: "an accelerator with a listener and an endpoint group under it",
            stack_name: "globalaccelerator-nested-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{
                       "Accelerator": {{"Type": "{ACCELERATOR}",
                         "Properties": {{"Name": "AdmittedAccelerator",
                           "Enabled": true,
                           "IpAddressType": "DUAL_STACK",
                           "Tags": [{{"Key": "team", "Value": "edge"}}]}}}},
                       "Listener": {{"Type": "{LISTENER}",
                         "Properties": {{"AcceleratorArn": {{"Ref": "Accelerator"}},
                           "Protocol": "TCP",
                           "ClientAffinity": "SOURCE_IP",
                           "PortRanges": [{{"FromPort": 80, "ToPort": 80}}]}}}},
                       "EndpointGroup": {{"Type": "{ENDPOINT_GROUP}",
                         "Properties": {{"ListenerArn": {{"Ref": "Listener"}},
                           "EndpointGroupRegion": "us-west-2",
                           "HealthCheckProtocol": "HTTP",
                           "HealthCheckPath": "/health",
                           "HealthCheckPort": 80,
                           "HealthCheckIntervalSeconds": 30,
                           "ThresholdCount": 3,
                           "TrafficDialPercentage": 100,
                           "PortOverrides": [
                             {{"ListenerPort": 80, "EndpointPort": 8080}}],
                           "EndpointConfigurations": [
                             {{"EndpointId": "10.0.0.7", "Weight": 128}}]}}}}}},
                     "Outputs": {{
                       "AcceleratorRef": {{"Value": {{"Ref": "Accelerator"}}}},
                       "AcceleratorArn": {{
                         "Value": {{"Fn::GetAtt": ["Accelerator", "AcceleratorArn"]}}}},
                       "AcceleratorDns": {{
                         "Value": {{"Fn::GetAtt": ["Accelerator", "DnsName"]}}}},
                       "AcceleratorDualStackDns": {{
                         "Value": {{"Fn::GetAtt": ["Accelerator", "DualStackDnsName"]}}}},
                       "AcceleratorFirstIpv4": {{
                         "Value": {{"Fn::Select": [
                           0, {{"Fn::GetAtt": ["Accelerator", "Ipv4Addresses"]}}]}}}},
                       "ListenerArn": {{
                         "Value": {{"Fn::GetAtt": ["Listener", "ListenerArn"]}}}},
                       "EndpointGroupArn": {{
                         "Value": {{"Fn::GetAtt": ["EndpointGroup", "EndpointGroupArn"]}}}}}}}}"#
            ),
        },
        // The cross-account attachment on its own: the type of this family that hangs off no
        // accelerator at all.
        Row {
            case: "a cross-account attachment on its own",
            stack_name: "globalaccelerator-attachment-admitted",
            template: format!(
                r#"{{"Resources": {{"Attachment": {{"Type": "{CROSS_ACCOUNT_ATTACHMENT}",
                       "Properties": {{"Name": "AdmittedAttachment",
                         "Principals": ["123456789012"],
                         "Resources": [
                           {{"EndpointId": "i-0123456789abcdef0", "Region": "us-west-2"}},
                           {{"Cidr": "169.254.59.0/24"}}],
                         "Tags": [{{"Key": "team", "Value": "edge"}}]}}}}}},
                     "Outputs": {{
                       "AttachmentRef": {{"Value": {{"Ref": "Attachment"}}}},
                       "AttachmentArn": {{
                         "Value": {{"Fn::GetAtt": ["Attachment", "AttachmentArn"]}}}}}}}}"#
            ),
        },
        // The YAML spelling, with short-form intrinsics and the smallest declaration of each
        // type: an accelerator that states no address family at all.
        Row {
            case: "the YAML spelling, with short-form intrinsics and the required set alone",
            stack_name: "globalaccelerator-yaml-admitted",
            template: format!(
                "\
Resources:
  Accel:
    Type: {ACCELERATOR}
    Properties:
      Name: YamlAccelerator
  Listen:
    Type: {LISTENER}
    Properties:
      AcceleratorArn: !Ref Accel
      Protocol: UDP
      PortRanges:
        - FromPort: 7000
          ToPort: 7100
Outputs:
  AccelArn:
    Value: !GetAtt Accel.AcceleratorArn
  ListenArn:
    Value: !GetAtt Listen.ListenerArn
"
            ),
        },
        // Two accelerators and an attachment beside a resource of another type: the catalogue
        // admits every type a body declares or none of them.
        Row {
            case: "two accelerators and an attachment beside a resource of another type",
            stack_name: "globalaccelerator-mixed-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "First": {{"Type": "{ACCELERATOR}",
                       "Properties": {{"Name": "FirstAccelerator"}}}},
                     "Second": {{"Type": "{ACCELERATOR}",
                       "Properties": {{"Name": "SecondAccelerator",
                         "IpAddressType": "IPV4"}}}},
                     "Attachment": {{"Type": "{CROSS_ACCOUNT_ATTACHMENT}",
                       "Properties": {{"Name": "MixedAttachment"}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "globalaccelerator-topic"}}}}}}}}"#
            ),
        },
    ]
}

/// Assert one answer admitted the body rather than refusing its resource types.
fn assert_admitted(case: &str, status: u16, body: &str) {
    let message = xml_text(body, "Message").unwrap_or_default();
    assert!(
        !message.starts_with(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
         {message:?}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for a body declaring a published type, got {status} \
         with body {body}"
    );
}

/// Every operation that submits a template for deployment admits a body declaring these types,
/// and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_global_accelerator_types() {
    for row in rows() {
        let router = router();
        let (status, body) = create_stack(&router, row.stack_name, &row.template, &[]).await;
        assert_admitted(row.case, status, &body);
        let stack_id = xml_text(&body, "StackId").unwrap_or_default();
        assert!(
            stack_id.contains(":stack/"),
            "case {:?}: expected CreateStack to answer a stack id, got {body}",
            row.case
        );

        let (status, body) = call(
            &router,
            "ValidateTemplate",
            &[member("TemplateBody", &row.template)],
        )
        .await;
        assert_admitted(row.case, status, &body);

        let (status, body) = call(
            &router,
            "CreateChangeSet",
            &[
                member("StackName", &format!("{}-change-set", row.stack_name)),
                member("ChangeSetName", "a-change-set"),
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &row.template),
            ],
        )
        .await;
        assert_admitted(row.case, status, &body);
    }
}

/// The catalogue entries the rule rests on: each type is published, recognised and implemented, a
/// near-miss spelling of one still is not, and each reports the identity and the return values
/// its own schema publishes.
#[test]
fn the_catalogue_publishes_the_global_accelerator_types_and_what_they_return() {
    // (the type, the attributes it publishes, those of them that carry a LIST)
    let rows: [(&str, &[&str], &[&str]); 4] = [
        (
            ACCELERATOR,
            &[
                "AcceleratorArn",
                "DnsName",
                "DualStackDnsName",
                "Ipv4Addresses",
                "Ipv6Addresses",
            ],
            &["Ipv4Addresses", "Ipv6Addresses"],
        ),
        (LISTENER, &["ListenerArn"], &[]),
        (ENDPOINT_GROUP, &["EndpointGroupArn"], &[]),
        (CROSS_ACCOUNT_ATTACHMENT, &["AttachmentArn"], &[]),
    ];
    for (resource_type, attributes, list_attributes) in rows {
        assert!(
            AWS_RESOURCE_TYPES.contains(&resource_type),
            "case {resource_type:?}: expected it in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "case {resource_type:?}: expected a type a template may declare, it is not"
        );
        assert!(
            IMPLEMENTED_RESOURCE_TYPES.contains(&resource_type),
            "case {resource_type:?}: expected a type this emulator publishes return values for, \
             it is absent"
        );
        assert_eq!(
            published_attribute_names(resource_type),
            attributes,
            "case {resource_type:?}: expected {attributes:?}, got {:?}",
            published_attribute_names(resource_type)
        );
        assert_eq!(
            published_list_attribute_names(resource_type),
            list_attributes,
            "case {resource_type:?}: expected {list_attributes:?} to be the list-valued return \
             values, got {:?}",
            published_list_attribute_names(resource_type)
        );
        // No create of this family takes an identifier for the resource it makes: each answers
        // the ARN Global Accelerator minted, which is what the type's `Ref` returns.
        assert!(
            identity_is_service_assigned(resource_type),
            "case {resource_type:?}: expected the identity to be the owning service's, it is not"
        );
    }

    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::GlobalAccelerator::Accelerators",
        "AWS::GlobalAccelerator::CustomRoutingAccelerator",
        "AWS::Globalaccelerator::Accelerator",
        "AWS::GlobalAccelerator::Attachment",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
}
