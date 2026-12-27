// SPDX-License-Identifier: CC0-1.0

//! What a resource of an Amazon DocumentDB type the owning control plane REFUSED reports on its
//! `CREATE_FAILED` event, end to end over the awsQuery wire.
//!
//! RULE under test: **a resource provider reports a refused call as the exception the SDK
//! CLIENT IT HOLDS raised — that service's own sentence followed by the client's diagnostic of
//! the call, naming the service as that client names it and the HTTP status the call was
//! refused with beside the id of the call and the attempts the client made at it — and the
//! client a handler of an `AWS::DocDB::*` type holds is the RELATIONAL front door's, the
//! control plane Amazon DocumentDB's API is served on, so every one of those types reports the
//! front door's own name whichever type failed and whichever of its calls was refused. Whether
//! the answer is reported WITH the `HandlerErrorCode` class CloudFormation filed the failure
//! under is the PROVIDER's own: the cluster's closes at the token of the resource request,
//! where the other three close on the class.**
//!
//! Why it matters: a client diagnoses a rolled-back deployment from the failed resource's
//! `ResourceStatusReason`, and automation that keys on which service refused the call reads the
//! name out of that diagnostic. A name no SDK client of the handler reports attributes the
//! failure to a service the deployment never called.
//!
//! The rows differ along what the rule generalises over: WHICH type of these failed — every one
//! of the six this deployment publishes: a cluster, a member instance, the subnet group one is
//! launched into, the cluster parameter group one runs under, the event subscription that
//! publishes their events and the global cluster they span Regions as — which call of it was
//! refused, WHY it was refused (an engine version the control plane publishes no row for, the
//! Availability Zones the declared subnets cover, a cluster that is not there, a parameter-group
//! family no engine version belongs to, a delivery topic the account holds none of, a source
//! cluster to build a global database from that is not there) and the HTTP STATUS it was refused
//! with — 400 for a declaration the control plane will not take, 404 for a resource it does not
//! hold — with the `HandlerErrorCode` class each of those falls in.
//!
//! `crate::state::provisioner::docdb_resources` is the layer under test, reached through the
//! deployment that drives it.

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, envelope_parts_with_optional_class,
    failed_resource_reason,
};
use crate::stack_lifecycle::{create_stack, router, settled_stack, xml_text, REGION};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The name the exception a refused `AWS::DocDB::*` call raises states the service under: the
/// relational front door's own, which is the SDK client a handler of one of these types holds.
const DOCDB_SDK_SERVICE: &str = "Rds";

/// The statuses the owning control plane answers the refusals below with: a declaration it will
/// not take, and a resource the declaration names that is not there.
const REFUSED_STATUS: u16 = 400;
const NOT_FOUND_STATUS: u16 = 404;

/// The `HandlerErrorCode` classes those two refusals fall in — both values of the model's own
/// `HandlerErrorCode` enum.
const INVALID_REQUEST: &str = "InvalidRequest";
const NOT_FOUND: &str = "NotFound";

/// One row: the stack to deploy, the resource the owning control plane refuses, and what the
/// reason it records must report.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    logical_id: &'static str,
    /// The HTTP status the diagnostic must state, which is the one that control plane answered.
    status: u16,
    /// A fragment of that control plane's OWN sentence the quoted message must carry, so the
    /// row is pinned to the refusal it means rather than to any refusal.
    sentence: &'static str,
    /// The `HandlerErrorCode` class the refusal falls in, or `None` for a type whose provider
    /// reports no class with its answer.
    class: Option<&'static str>,
}

/// A cluster declaring an engine version this control plane publishes no row for: the version
/// is the owning API's to judge, so the template is accepted and the resource fails.
const UNPUBLISHED_VERSION_TEMPLATE: &str = r#"{"Resources":{
    "Cluster":{"Type":"AWS::DocDB::DBCluster","Properties":{
      "DBClusterIdentifier":"docdb-diag-bad-version",
      "MasterUsername":"docdbadmin","MasterUserPassword":"docdb-Secret-99",
      "EngineVersion":"99.9.9"}}}}"#;

/// A VPC, two subnets pinned to the SAME Availability Zone and a DB subnet group over both: the
/// control plane counts the zones the declared subnets lie in and refuses a group that covers
/// fewer than the minimum.
const SINGLE_ZONE_TEMPLATE: &str = r#"{"Resources":{
    "Vpc":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.44.0.0/16"}},
    "SubnetA":{"Type":"AWS::EC2::Subnet","Properties":{
      "VpcId":{"Ref":"Vpc"},"CidrBlock":"10.44.1.0/24",
      "AvailabilityZone":{"Fn::Select":[0,{"Fn::GetAZs":""}]}}},
    "SubnetB":{"Type":"AWS::EC2::Subnet","Properties":{
      "VpcId":{"Ref":"Vpc"},"CidrBlock":"10.44.2.0/24",
      "AvailabilityZone":{"Fn::Select":[0,{"Fn::GetAZs":""}]}}},
    "SubnetGroup":{"Type":"AWS::DocDB::DBSubnetGroup","Properties":{
      "DBSubnetGroupName":"docdb-diag-single-zone",
      "DBSubnetGroupDescription":"two subnets of one zone",
      "SubnetIds":[{"Ref":"SubnetA"},{"Ref":"SubnetB"}]}}}}"#;

/// A member instance of a cluster no cluster of the account answers to: a different type, a
/// different call, and the status that control plane answers for a resource it does not hold.
const ABSENT_CLUSTER_TEMPLATE: &str = r#"{"Resources":{
    "Member":{"Type":"AWS::DocDB::DBInstance","Properties":{
      "DBInstanceIdentifier":"docdb-diag-orphan-instance",
      "DBInstanceClass":"db.r5.large",
      "DBClusterIdentifier":"docdb-diag-no-such-cluster"}}}}"#;

/// A cluster parameter group whose declared family belongs to no engine version this front door
/// publishes — the fourth type, through the parameter-group calls of the same door.
const UNPUBLISHED_FAMILY_TEMPLATE: &str = r#"{"Resources":{
    "Params":{"Type":"AWS::DocDB::DBClusterParameterGroup","Properties":{
      "Name":"docdb-diag-bad-family-group",
      "Description":"a refused probe group",
      "Family":"docdb99.9"}}}}"#;

/// An event subscription whose delivery topic is an ARN no topic of the account answers to — the
/// fifth type, through the event-subscription calls of the same door. The ARN is spelled from the
/// deployment's own Region and account, so it names a topic of the Region the stack is deployed
/// in and one the service that owns topics holds nothing under.
const ABSENT_TOPIC_TEMPLATE: &str = r#"{"Resources":{
    "Events":{"Type":"AWS::DocDB::EventSubscription","Properties":{
      "SubscriptionName":"docdb-diag-absent-topic-sub",
      "SnsTopicArn":{"Fn::Sub":
        "arn:aws:sns:${AWS::Region}:${AWS::AccountId}:docdb-diag-no-such-topic"}}}}}"#;

/// A global cluster built around a source DB cluster no cluster of the account answers to — the
/// sixth type, through the global-cluster calls of the same door, and the second type whose
/// declaration merely NAMES a cluster that is not there.
const ABSENT_SOURCE_CLUSTER_TEMPLATE: &str = r#"{"Resources":{
    "Global":{"Type":"AWS::DocDB::GlobalCluster","Properties":{
      "GlobalClusterIdentifier":"docdb-diag-orphan-global",
      "SourceDBClusterIdentifier":"docdb-diag-no-such-primary"}}}}"#;

const ROWS: &[Row] = &[
    Row {
        case: "a cluster declaring an engine version the control plane publishes none of",
        stack: "docdb-diag-bad-version",
        template: UNPUBLISHED_VERSION_TEMPLATE,
        logical_id: "Cluster",
        status: REFUSED_STATUS,
        sentence: "Cannot find version 99.9.9 for docdb",
        // This provider's answer closes at the resource request's token: see
        // `Provisioner::reports_the_handler_error_class`.
        class: None,
    },
    Row {
        case: "a subnet group whose subnets cover one Availability Zone",
        stack: "docdb-diag-single-zone",
        template: SINGLE_ZONE_TEMPLATE,
        logical_id: "SubnetGroup",
        status: REFUSED_STATUS,
        sentence: "Availability Zone (AZ) coverage requirement",
        class: Some(INVALID_REQUEST),
    },
    Row {
        case: "a member instance naming a cluster the control plane does not hold",
        stack: "docdb-diag-absent-cluster",
        template: ABSENT_CLUSTER_TEMPLATE,
        logical_id: "Member",
        status: NOT_FOUND_STATUS,
        sentence: "docdb-diag-no-such-cluster",
        class: Some(NOT_FOUND),
    },
    Row {
        case: "a cluster parameter group in a family no engine version belongs to",
        stack: "docdb-diag-bad-family",
        template: UNPUBLISHED_FAMILY_TEMPLATE,
        logical_id: "Params",
        status: REFUSED_STATUS,
        sentence: "is not a valid parameter group family",
        class: Some(INVALID_REQUEST),
    },
    Row {
        case: "an event subscription whose delivery topic the account holds none of",
        stack: "docdb-diag-absent-topic",
        template: ABSENT_TOPIC_TEMPLATE,
        logical_id: "Events",
        status: NOT_FOUND_STATUS,
        sentence: "docdb-diag-no-such-topic Not Found.",
        class: Some(NOT_FOUND),
    },
    Row {
        case: "a global cluster built from a source cluster the control plane does not hold",
        stack: "docdb-diag-absent-source-cluster",
        template: ABSENT_SOURCE_CLUSTER_TEMPLATE,
        logical_id: "Global",
        status: NOT_FOUND_STATUS,
        sentence: "docdb-diag-no-such-primary",
        class: Some(NOT_FOUND),
    },
];

#[tokio::test]
async fn a_refused_documentdb_resource_names_the_front_door_its_handler_calls() {
    for row in ROWS {
        let router = router();
        let (code, created) = create_stack(&router, row.stack, row.template, &[]).await;
        assert_eq!(
            code, 200,
            "case {:?}: CreateStack must answer 200, got {code} {created}",
            row.case
        );
        // Polled for: the create's conclusion and the rollback a failed one owes are each due at
        // an instant this service records.
        let settled = settled_stack(&router, row.case, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::ROLLBACK_COMPLETE),
            "case {:?}: a declaration the owning control plane refuses must roll the stack \
             back, got {settled}",
            row.case
        );

        let reason = failed_resource_reason(
            row.case,
            &router,
            REGION,
            row.stack,
            row.logical_id,
            resource_status::CREATE_FAILED,
        )
        .await;
        let (quoted, _, class) = envelope_parts_with_optional_class(row.case, &reason);
        assert!(
            quoted.contains(row.sentence),
            "case {:?}: expected the owning control plane's own sentence carrying {:?}, got \
             {quoted:?}",
            row.case,
            row.sentence
        );
        assert_eq!(
            class.as_deref(),
            row.class,
            "case {:?}: expected the {:?} class, got {class:?} in {reason:?}",
            row.case,
            row.class
        );
        // ...and the diagnostic the handler's own client appended: the front door it called,
        // under the name that client reports it by, with the attempts it made at the call.
        assert_sdk_diagnostic_with_attempts(row.case, &quoted, DOCDB_SDK_SERVICE, row.status);
    }
}
