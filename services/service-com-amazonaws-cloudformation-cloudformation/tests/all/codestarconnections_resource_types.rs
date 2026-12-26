// SPDX-License-Identifier: CC0-1.0

//! `AWS::CodeStarConnections::Connection` is a resource type a template may DECLARE: every
//! operation that submits a template admits a body declaring it, and the catalogue entries behind
//! that say what a connection of that type is identified by and reports.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the catalogue a
//! submitted template is held to, so a body declaring it is admitted and the type reports the
//! identity and the return values its own "Return values" section publishes** — the half of the
//! rule this crate owns on its own. It is the mirror of `unrecognized_resource_types.rs`, which
//! pins the other direction: a type CloudFormation does NOT know is refused `Template format
//! error: Unrecognized resource types: [<types>]`, and that refusal must never be the answer for a
//! type AWS publishes — which is what it was for this one, the whole of the report that led here.
//!
//! What the stack then DOES with the declaration — the call to that endpoint's own
//! `CreateConnection`, the ARN every reader of the stack publishes, its removal with the stack and
//! the rollback a provider type that endpoint does not admit settles on — needs that service
//! mounted beside this one, so it lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_codeconnections_provisioning.rs`). This suite asserts
//! admission alone, which is what a client sees before any resource is attempted.
//!
//! The rows differ along what the rule generalises over: the provider the declaration states, the
//! optional properties beside the required ones (the host reference and the type's own `Tags`),
//! the template spelling (JSON and YAML), how many connections one body declares, and whether the
//! declaration stands beside a resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::primary_identifier;
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, name_property_candidates, published_attribute_names,
};

use crate::harness::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The type name under test, as a template declares it.
const CODESTARCONNECTIONS_CONNECTION: &str = "AWS::CodeStarConnections::Connection";

/// One row: a template body declaring the type, and the stack name it is submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The reported body: one connection with the required properties alone, every return
        // value read back through `Outputs`.
        Row {
            case: "the reported body: one connection, with every return value read back",
            stack_name: "codestarconnections-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{
                       "Conn": {{"Type": "{CODESTARCONNECTIONS_CONNECTION}",
                         "Properties": {{"ConnectionName": "my-connection",
                           "ProviderType": "GitHub"}}}}}},
                     "Outputs": {{
                       "ConnectionRef": {{"Value": {{"Ref": "Conn"}}}},
                       "ConnectionArnAtt": {{"Value": {{"Fn::GetAtt": ["Conn", "ConnectionArn"]}}}},
                       "ConnectionStatusAtt": {{"Value": {{"Fn::GetAtt": ["Conn", "ConnectionStatus"]}}}},
                       "OwnerAccountIdAtt": {{"Value": {{"Fn::GetAtt": ["Conn", "OwnerAccountId"]}}}}}}}}"#
            ),
        },
        // The optional host reference, stated as a literal ARN of that endpoint's own namespace.
        Row {
            case: "a connection installed on a host of that endpoint",
            stack_name: "codestarconnections-hosted-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "Conn": {{"Type": "{CODESTARCONNECTIONS_CONNECTION}",
                       "Properties": {{"ConnectionName": "hosted-connection",
                         "HostArn": "arn:aws:codestar-connections:us-east-1:000000000000:host/h1"}}}}}}}}"#
            ),
        },
        // The YAML spelling, with the type's own `Tags` and a short-form intrinsic.
        Row {
            case: "the YAML spelling, with the type's own Tags",
            stack_name: "codestarconnections-yaml-admitted",
            template: format!(
                "\
Resources:
  Conn:
    Type: {CODESTARCONNECTIONS_CONNECTION}
    Properties:
      ConnectionName: yaml-connection
      ProviderType: GitLab
      Tags:
        - Key: team
          Value: sre
Outputs:
  ConnectionArn:
    Value: !GetAtt Conn.ConnectionArn
"
            ),
        },
        // Two connections in one body, beside a resource of another type: the catalogue admits
        // every type a body declares or none of them.
        Row {
            case: "two connections beside a resource of another type",
            stack_name: "codestarconnections-mixed-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "First": {{"Type": "{CODESTARCONNECTIONS_CONNECTION}",
                       "Properties": {{"ConnectionName": "first", "ProviderType": "Bitbucket"}}}},
                     "Second": {{"Type": "{CODESTARCONNECTIONS_CONNECTION}",
                       "Properties": {{"ConnectionName": "second",
                         "ProviderType": "GitLabSelfManaged"}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "codestarconnections-topic"}}}}}}}}"#
            ),
        },
        // A provider type the owning endpoint does not admit: still a type the catalogue carries,
        // so the body is ADMITTED here and the value is judged by the service that owns the
        // resource instead — the two questions are decided at different stages, and the type
        // catalogue answers only the first.
        Row {
            case: "a provider type no endpoint admits, which is not a type refusal",
            stack_name: "codestarconnections-bad-provider-admitted",
            template: format!(
                r#"{{"Resources": {{"Conn": {{"Type": "{CODESTARCONNECTIONS_CONNECTION}",
                     "Properties": {{"ConnectionName": "bad-provider-connection",
                       "ProviderType": "NotARealProvider"}}}}}}}}"#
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

/// Every operation that submits a template for deployment admits a body declaring the type, and so
/// does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_legacy_connection_type() {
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

/// The catalogue entries the rule rests on: the type is published and recognised, a near-miss
/// spelling of it still is not, and it reports the identity and the return values its own "Return
/// values" section publishes.
#[test]
fn the_catalogue_publishes_the_legacy_connection_type_and_what_it_returns() {
    assert!(
        AWS_RESOURCE_TYPES.contains(&CODESTARCONNECTIONS_CONNECTION),
        "expected {CODESTARCONNECTIONS_CONNECTION:?} in the published catalogue, it is absent"
    );
    assert!(
        is_published(CODESTARCONNECTIONS_CONNECTION) && is_recognized(CODESTARCONNECTIONS_CONNECTION),
        "expected {CODESTARCONNECTIONS_CONNECTION:?} to be a type a template may declare, it is not"
    );
    // That endpoint MINTS the identifier: the create takes the connection's name and no identifier
    // at all, and the ARN it answers carries an id no name CloudFormation decides could be.
    assert!(
        identity_is_service_assigned(CODESTARCONNECTIONS_CONNECTION),
        "expected the identity of {CODESTARCONNECTIONS_CONNECTION:?} to be the one the owning \
         service assigns, it is reported as computed from the declaration"
    );
    // ...and the name the create is made under is read off the type's own name property, which the
    // convention finds among its candidates (the type's last segment plus `Name`), so the type
    // needs no entry of its own in the catalogue of unconventional name properties.
    assert!(
        name_property_candidates(CODESTARCONNECTIONS_CONNECTION)
            .iter()
            .any(|candidate| candidate == "ConnectionName"),
        "expected \"ConnectionName\" among the name properties the convention reads, got {:?}",
        name_property_candidates(CODESTARCONNECTIONS_CONNECTION)
    );
    assert_eq!(
        published_attribute_names(CODESTARCONNECTIONS_CONNECTION),
        ["ConnectionArn", "ConnectionStatus", "OwnerAccountId"],
        "expected the published return values of {CODESTARCONNECTIONS_CONNECTION:?}, got {:?}",
        published_attribute_names(CODESTARCONNECTIONS_CONNECTION)
    );
    assert_eq!(
        primary_identifier::properties(CODESTARCONNECTIONS_CONNECTION),
        vec!["ConnectionArn".to_string()],
        "expected \"ConnectionArn\" to be the primary identifier, got {:?}",
        primary_identifier::properties(CODESTARCONNECTIONS_CONNECTION)
    );
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::CodeStarConnections::Connections",
        "AWS::CodestarConnections::Connection",
        "AWS::CodeStarConnections::Host",
        "AWS::CodeStarConnection::Connection",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
}
