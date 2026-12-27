// SPDX-License-Identifier: CC0-1.0

//! The `AWS::Route53Resolver::*` resource types a template may DECLARE: every operation that
//! submits a template admits a body declaring one of them.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the
//! catalogue a submitted template is held to, so a body declaring it is admitted — the
//! `Template format error: Unrecognized resource types: [<types>]` refusal is reserved for a
//! type that is no registered resource type at all, and must never be the answer for a type
//! that is one.** This is the half of the rule this crate owns on its own: whether the
//! template is admitted, which is what a client sees before any resource is attempted. What
//! the stack then DOES with each declaration — the call to Route 53 Resolver's own
//! `CreateResolverQueryLogConfig`, `AssociateResolverQueryLogConfig`,
//! `UpdateResolverConfig`, `UpdateResolverDnssecConfig` and `CreateOutpostResolver`, and the
//! resources that service holds afterwards — needs that service mounted beside this one, so
//! it lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_route53resolver_configurations.rs`).
//!
//! The rows span the WHOLE namespace the resource reference publishes rather than one type,
//! and they differ along what the rule generalises over: a configuration created by its own
//! create call, an ASSOCIATION over two other resources, a per-VPC setting no create mints, a
//! resource placed on an Outpost, and the endpoint/rule/firewall types that were already
//! catalogued — with both template spellings (JSON and YAML), several declarations in one
//! body, and a declaration standing beside a resource of another namespace.
//!
//! Source for the catalogue of type NAMES: the "AWS resource and property types reference" of
//! the CloudFormation User Guide, which publishes one page per type under its service's
//! namespace; the service's Smithy model enumerates no resource types at all
//! (`smithy_query(query="shape", shape="ResourceTypes")` is a list of plain `ResourceType`
//! strings).

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};

use crate::harness::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which
/// no published type may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The VPC the per-VPC rows configure and the query-logging association binds: an id of the
/// form `VpcId` takes.
const VPC_ID: &str = "vpc-0123456789abcdef0";

/// The Amazon S3 bucket a query logging configuration delivers to, as
/// `CreateResolverQueryLogConfig$DestinationArn` takes it.
const DESTINATION_ARN: &str = "arn:aws:s3:::route53resolver-query-logs";

/// The Outpost an `AWS::Route53Resolver::OutpostResolver` is placed on, matching the
/// `OutpostArn` pattern that type's create declares
/// (`^arn:aws([a-z-]+)?:outposts:[a-z\d-]+:\d{12}:outpost/op-[a-f0-9]{17}$`).
const OUTPOST_ARN: &str = "arn:aws:outposts:us-east-1:000000000000:outpost/op-0123456789abcdef0";

/// One row: the type under test and a template body declaring it.
struct Row {
    case: &'static str,
    resource_type: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The QUERY LOGGING CONFIGURATION, whose id Route 53 Resolver mints: the declaration
        // states the name and the destination, and `Ref` returns that id.
        Row {
            case: "a query logging configuration, with Ref read back",
            resource_type: "AWS::Route53Resolver::ResolverQueryLoggingConfig",
            stack_name: "resolver-query-logging-config",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                 "Resources": {{"Logging": {{
                   "Type": "AWS::Route53Resolver::ResolverQueryLoggingConfig",
                   "Properties": {{"Name": "estate-query-logs",
                     "DestinationArn": "{DESTINATION_ARN}"}}}}}},
                 "Outputs": {{"Id": {{"Value": {{"Ref": "Logging"}}}}}}}}"#
            ),
        },
        // Its ASSOCIATION, in the YAML spelling, declared beside the configuration it names —
        // which is the pair a Route 53 Resolver query-logging construct synthesizes.
        Row {
            case: "a query logging association beside its configuration, in YAML",
            resource_type: "AWS::Route53Resolver::ResolverQueryLoggingConfigAssociation",
            stack_name: "resolver-query-logging-association",
            template: format!(
                "\
Resources:
  Logging:
    Type: AWS::Route53Resolver::ResolverQueryLoggingConfig
    Properties:
      Name: estate-query-logs
      DestinationArn: {DESTINATION_ARN}
  Association:
    Type: AWS::Route53Resolver::ResolverQueryLoggingConfigAssociation
    Properties:
      ResolverQueryLogConfigId: !Ref Logging
      ResourceId: {VPC_ID}
Outputs:
  AssociationId:
    Value: !GetAtt Association.Id
"
            ),
        },
        // A per-VPC AUTODEFINED-REVERSE setting, which no create mints: the declaration states
        // the VPC and the flag, and `UpdateResolverConfig` is what moves it.
        Row {
            case: "a VPC's autodefined-reverse configuration",
            resource_type: "AWS::Route53Resolver::ResolverConfig",
            stack_name: "resolver-config",
            template: format!(
                r#"{{"Resources": {{"ReverseLookups": {{
                   "Type": "AWS::Route53Resolver::ResolverConfig",
                   "Properties": {{"ResourceId": "{VPC_ID}",
                     "AutodefinedReverseFlag": "DISABLE"}}}}}}}}"#
            ),
        },
        // A per-VPC DNSSEC validation setting, declared beside a resource of another namespace:
        // the catalogue admits every type a body declares or none of them.
        Row {
            case: "a VPC's DNSSEC configuration beside a resource of another namespace",
            resource_type: "AWS::Route53Resolver::ResolverDNSSECConfig",
            stack_name: "resolver-dnssec-config",
            template: format!(
                r#"{{"Resources": {{
                   "Dnssec": {{"Type": "AWS::Route53Resolver::ResolverDNSSECConfig",
                     "Properties": {{"ResourceId": "{VPC_ID}"}}}},
                   "Topic": {{"Type": "AWS::SNS::Topic",
                     "Properties": {{"TopicName": "resolver-dnssec-topic"}}}}}}}}"#
            ),
        },
        // The Resolver placed on an OUTPOST, whose instance count a template may write as a
        // quoted scalar.
        Row {
            case: "a Resolver on an Outpost, with a quoted instance count",
            resource_type: "AWS::Route53Resolver::OutpostResolver",
            stack_name: "resolver-outpost",
            template: format!(
                r#"{{"Resources": {{"OutpostResolver": {{
                   "Type": "AWS::Route53Resolver::OutpostResolver",
                   "Properties": {{"Name": "edge-resolver",
                     "OutpostArn": "{OUTPOST_ARN}",
                     "PreferredInstanceType": "m5.large",
                     "InstanceCount": "4",
                     "Tags": [{{"Key": "team", "Value": "networking"}}]}}}}}},
                 "Outputs": {{"Arn": {{"Value": {{"Fn::GetAtt": ["OutpostResolver", "Arn"]}}}}}}}}"#
            ),
        },
        // The ENDPOINT, the RULE and its ASSOCIATION, three in one body: catalogued before
        // this change, and held to the same rule here so the namespace is covered whole.
        Row {
            case: "an endpoint, a rule and a rule association in one body",
            resource_type: "AWS::Route53Resolver::ResolverEndpoint",
            stack_name: "resolver-rules",
            template: format!(
                r#"{{"Resources": {{
                   "Endpoint": {{"Type": "AWS::Route53Resolver::ResolverEndpoint",
                     "Properties": {{"Direction": "OUTBOUND",
                       "IpAddresses": [{{"SubnetId": "subnet-0123456789abcdef0"}}],
                       "SecurityGroupIds": ["sg-0123456789abcdef0"]}}}},
                   "Rule": {{"Type": "AWS::Route53Resolver::ResolverRule",
                     "Properties": {{"RuleType": "FORWARD", "DomainName": "example.internal",
                       "ResolverEndpointId": {{"Ref": "Endpoint"}}}}}},
                   "Association": {{"Type": "AWS::Route53Resolver::ResolverRuleAssociation",
                     "Properties": {{"ResolverRuleId": {{"Ref": "Rule"}},
                       "VPCId": "{VPC_ID}"}}}}}}}}"#
            ),
        },
        // The three DNS FIREWALL types, likewise catalogued before this change.
        Row {
            case: "a firewall domain list, rule group and association in one body",
            resource_type: "AWS::Route53Resolver::FirewallDomainList",
            stack_name: "resolver-firewall",
            template: format!(
                r#"{{"Resources": {{
                   "Domains": {{"Type": "AWS::Route53Resolver::FirewallDomainList",
                     "Properties": {{"Name": "blocked", "Domains": ["blocked.example."]}}}},
                   "Group": {{"Type": "AWS::Route53Resolver::FirewallRuleGroup",
                     "Properties": {{"Name": "estate-group"}}}},
                   "GroupAssociation": {{
                     "Type": "AWS::Route53Resolver::FirewallRuleGroupAssociation",
                     "Properties": {{"FirewallRuleGroupId": {{"Ref": "Group"}},
                       "Priority": 101, "VpcId": "{VPC_ID}"}}}}}}}}"#
            ),
        },
    ]
}

/// Every type of this namespace the catalogue publishes, which is what the rows above are
/// held to covering: the entries of [`AWS_RESOURCE_TYPES`] under the Route 53 Resolver
/// namespace.
const NAMESPACE_PREFIX: &str = "AWS::Route53Resolver::";

/// Assert one answer admitted the body rather than refusing its resource types.
fn assert_admitted(case: &str, resource_type: &str, status: u16, body: &str) {
    let message = xml_text(body, "Message").unwrap_or_default();
    assert!(
        !message.starts_with(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected the published type {resource_type:?} to be recognised, got \
         {message:?}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for a body declaring {resource_type:?}, got {status} \
         with body {body}"
    );
}

/// Every operation that submits a template for deployment admits a body declaring one of these
/// types, and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_route53resolver_types() {
    for row in rows() {
        let router = router();
        let (status, body) = create_stack(&router, row.stack_name, &row.template, &[]).await;
        assert_admitted(row.case, row.resource_type, status, &body);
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
        assert_admitted(row.case, row.resource_type, status, &body);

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
        assert_admitted(row.case, row.resource_type, status, &body);
    }
}

/// The catalogue entries the rule rests on: every type the rows declare is published and
/// recognised, and the rows between them cover every Route 53 Resolver type the catalogue
/// carries — so no published type of the namespace is left outside the rule.
#[test]
fn the_catalogue_publishes_every_route53resolver_type_the_rows_declare() {
    for row in rows() {
        let declared = row.resource_type;
        assert!(
            AWS_RESOURCE_TYPES.contains(&declared),
            "case {:?}: expected {declared:?} in the published catalogue, it is absent",
            row.case
        );
        assert!(
            is_published(declared) && is_recognized(declared),
            "case {:?}: expected {declared:?} to be a type a template may declare, it is not",
            row.case
        );
    }
    // The namespace's catalogued types, each of which some row's template declares: a type
    // the catalogue carries and no row exercises would leave the admission of a published
    // type unchecked.
    let catalogued: Vec<&&str> = AWS_RESOURCE_TYPES
        .iter()
        .filter(|entry| entry.starts_with(NAMESPACE_PREFIX))
        .collect();
    assert!(
        catalogued.len() >= 11,
        "expected the catalogue to carry every published Route 53 Resolver type, got \
         {catalogued:?}"
    );
    let declared_by_rows: Vec<String> = rows()
        .iter()
        .flat_map(|row| {
            row.template
                .match_indices(NAMESPACE_PREFIX)
                .map(|(at, _)| {
                    row.template[at..]
                        .split(|c: char| !(c.is_ascii_alphanumeric() || c == ':'))
                        .next()
                        .unwrap_or_default()
                        .to_string()
                })
                .collect::<Vec<String>>()
        })
        .collect();
    for entry in catalogued {
        assert!(
            declared_by_rows.iter().any(|spelled| spelled == *entry),
            "expected a row declaring {entry:?}, the rows declare {declared_by_rows:?}"
        );
    }
}

/// ...and the catalogue is a list of NAMES rather than a shape test, so a spelling of this
/// namespace it does not carry stays unrecognised however close it is to one it does — which
/// is what the `Unrecognized resource types` refusal is reserved for.
#[tokio::test]
async fn a_route53resolver_spelling_the_catalogue_does_not_carry_is_refused() {
    // Each is a spelling the resource reference does NOT publish: the query-logging type
    // under the API's own shorter word, a plural, a dropped segment, and a resource name that
    // is no type at all.
    for misspelled in [
        "AWS::Route53Resolver::ResolverQueryLogConfig",
        "AWS::Route53Resolver::ResolverQueryLoggingConfigs",
        "AWS::Route53Resolver::QueryLoggingConfig",
        "AWS::Route53Resolver::NotAThing",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
        let router = router();
        let template = format!(
            r#"{{"Resources": {{"Unknown": {{"Type": "{misspelled}", "Properties": {{}}}}}}}}"#
        );
        let (status, body) = create_stack(&router, "unrecognized-resolver", &template, &[]).await;
        assert_eq!(
            status, 400,
            "case {misspelled:?}: expected HTTP 400 for an unregistered type, got {status} with \
             body {body}"
        );
        let message = xml_text(&body, "Message").unwrap_or_default();
        assert_eq!(
            message,
            format!("{UNRECOGNIZED_PREFIX}{misspelled}]"),
            "case {misspelled:?}: expected the refusal naming the submitted type, got {message:?}"
        );
    }
}
