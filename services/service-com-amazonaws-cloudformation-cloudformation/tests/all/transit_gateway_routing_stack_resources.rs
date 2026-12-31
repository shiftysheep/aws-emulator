// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 transit gateway ROUTING BINDINGS a stack declares are MADE IN AMAZON EC2 —
//! the association that binds one attachment to one route table, and the propagation that
//! pushes that attachment's routes into one.
//!
//! RULE: **a declared resource of a type whose owning service this emulator serves is created
//! in that service**, so the binding a template declares really holds there: Amazon EC2's own
//! `GetTransitGatewayRouteTableAssociations` and `GetTransitGatewayRouteTablePropagations`
//! report the attachment under the route table the template named, in the state that service
//! reports a binding in force in — and a stack that only RECORDED the binding would leave the
//! table associated with nothing and propagating nothing, so nothing would forward through the
//! gateway the standard hub-and-spoke template builds.
//!
//! Neither binding is a resource Amazon EC2 mints an identifier for, so what identifies one is
//! the pair it binds: the resource's physical id — what `Ref` returns — is the route table and
//! the attachment joined the way CloudFormation joins the parts of a composite identifier, and
//! that is also what the teardown unbinds by. The teardown is part of the rule: the route
//! table's own delete is refused while an association of it is still being taken down, so a
//! stack whose bindings were reported removed early could not tear its own route table down.
//!
//! The rows differ along what the rule generalises over: which of the two bindings is
//! declared, which of the two types that spell an attachment the binding is made for, how the
//! template reads the two ids it binds (`Ref` and `Fn::GetAtt`), whether the propagation goes
//! into the table the association is on or into a second table of the same gateway, and how
//! many bindings stand in one stack.

use service_com_amazonaws_cloudformation_cloudformation::state::template::COMPOSITE_IDENTITY_SEPARATOR;

use crate::stack_lifecycle::{
    call, create_stack, ec2, member, router, settled_stack, xml_text, xml_texts,
};

/// The `TransitGatewayAssociationState` an association in force is reported in, and the
/// `TransitGatewayPropagationState` a propagation in force is.
///
/// Shared with the suite that carries the same rule over an UPDATE that drops a binding
/// (`transit_gateway_routing_bindings_dropped_by_an_update.rs`), so the two cannot disagree
/// about which state a binding in force is reported in.
pub(crate) const ASSOCIATED: &str = "associated";
/// See [`ASSOCIATED`].
pub(crate) const ENABLED: &str = "enabled";

/// A stack whose association and propagation are both on ONE custom route table, whose
/// attachment is spelled `AWS::EC2::TransitGatewayAttachment`, and which reads the two ids each
/// binding names through `Ref`.
const ONE_ROUTE_TABLE: &str = r#"{"Resources":{
    "Vpc":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.80.0.0/16"}},
    "Subnet":{"Type":"AWS::EC2::Subnet","Properties":{
      "VpcId":{"Ref":"Vpc"},"CidrBlock":"10.80.0.0/20",
      "AvailabilityZone":{"Fn::Select":[0,{"Fn::GetAZs":""}]}}},
    "Gateway":{"Type":"AWS::EC2::TransitGateway","Properties":{
      "Description":"the stack's hub",
      "DefaultRouteTableAssociation":"disable","DefaultRouteTablePropagation":"disable"}},
    "RouteTable":{"Type":"AWS::EC2::TransitGatewayRouteTable","Properties":{
      "TransitGatewayId":{"Ref":"Gateway"}}},
    "Attachment":{"Type":"AWS::EC2::TransitGatewayAttachment","Properties":{
      "TransitGatewayId":{"Ref":"Gateway"},
      "VpcId":{"Ref":"Vpc"},"SubnetIds":[{"Ref":"Subnet"}]}},
    "Association":{"Type":"AWS::EC2::TransitGatewayRouteTableAssociation","Properties":{
      "TransitGatewayRouteTableId":{"Ref":"RouteTable"},
      "TransitGatewayAttachmentId":{"Ref":"Attachment"}}},
    "Propagation":{"Type":"AWS::EC2::TransitGatewayRouteTablePropagation","Properties":{
      "TransitGatewayRouteTableId":{"Ref":"RouteTable"},
      "TransitGatewayAttachmentId":{"Ref":"Attachment"}}}},
  "Outputs":{
    "RouteTableId":{"Value":{"Ref":"RouteTable"}},
    "PropagationRouteTableId":{"Value":{"Ref":"RouteTable"}},
    "AttachmentId":{"Value":{"Ref":"Attachment"}},
    "AssociationId":{"Value":{"Ref":"Association"}},
    "PropagationId":{"Value":{"Ref":"Propagation"}}}}"#;

/// A stack whose propagation goes into a SECOND route table of the same gateway rather than
/// into the one the association is on, whose attachment is spelled
/// `AWS::EC2::TransitGatewayVpcAttachment`, and which reads every id through each type's own
/// `Fn::GetAtt` attribute instead of through `Ref`.
const TWO_ROUTE_TABLES: &str = r#"{"Resources":{
    "Vpc":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.81.0.0/16"}},
    "Subnet":{"Type":"AWS::EC2::Subnet","Properties":{
      "VpcId":{"Ref":"Vpc"},"CidrBlock":"10.81.0.0/20",
      "AvailabilityZone":{"Fn::Select":[0,{"Fn::GetAZs":""}]}}},
    "Gateway":{"Type":"AWS::EC2::TransitGateway","Properties":{
      "DefaultRouteTableAssociation":"disable","DefaultRouteTablePropagation":"disable"}},
    "RouteTable":{"Type":"AWS::EC2::TransitGatewayRouteTable","Properties":{
      "TransitGatewayId":{"Fn::GetAtt":["Gateway","Id"]}}},
    "PropagationTable":{"Type":"AWS::EC2::TransitGatewayRouteTable","Properties":{
      "TransitGatewayId":{"Fn::GetAtt":["Gateway","Id"]}}},
    "Attachment":{"Type":"AWS::EC2::TransitGatewayVpcAttachment","Properties":{
      "TransitGatewayId":{"Fn::GetAtt":["Gateway","Id"]},
      "VpcId":{"Ref":"Vpc"},"SubnetIds":[{"Ref":"Subnet"}]}},
    "Association":{"Type":"AWS::EC2::TransitGatewayRouteTableAssociation","Properties":{
      "TransitGatewayRouteTableId":{"Fn::GetAtt":["RouteTable","TransitGatewayRouteTableId"]},
      "TransitGatewayAttachmentId":{"Fn::GetAtt":["Attachment","Id"]}}},
    "Propagation":{"Type":"AWS::EC2::TransitGatewayRouteTablePropagation","Properties":{
      "TransitGatewayRouteTableId":{
        "Fn::GetAtt":["PropagationTable","TransitGatewayRouteTableId"]},
      "TransitGatewayAttachmentId":{"Fn::GetAtt":["Attachment","Id"]}}}},
  "Outputs":{
    "RouteTableId":{"Value":{"Fn::GetAtt":["RouteTable","TransitGatewayRouteTableId"]}},
    "PropagationRouteTableId":{
      "Value":{"Fn::GetAtt":["PropagationTable","TransitGatewayRouteTableId"]}},
    "AttachmentId":{"Value":{"Fn::GetAtt":["Attachment","Id"]}},
    "AssociationId":{"Value":{"Ref":"Association"}},
    "PropagationId":{"Value":{"Ref":"Propagation"}}}}"#;

/// One deployment: the case, the stack name and the template.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "an association and a propagation on one route table, read through Ref",
        stack: "transit-gateway-routing-one-table",
        template: ONE_ROUTE_TABLE,
    },
    Row {
        case: "a propagation into a second route table, read through Fn::GetAtt",
        stack: "transit-gateway-routing-two-tables",
        template: TWO_ROUTE_TABLES,
    },
];

/// The output value of `key`, as the settled stack reported it.
fn published(case: &str, body: &str, key: &str) -> String {
    let keys = xml_texts(body, "OutputKey");
    let values = xml_texts(body, "OutputValue");
    keys.iter()
        .zip(values.iter())
        .find(|(name, _)| name.as_str() == key)
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| panic!("case {case:?}: the stack published no {key} in {body}"))
}

/// The binding Amazon EC2 reports between `route_table_id` and `attachment_id`, as that
/// service's own report of one carries it: the `<state>` of the one entry the filtered report
/// holds, or `None` for a pair it reports no binding between.
///
/// The ONE read of a binding in this crate's suites, so the create assertions, the teardown
/// assertions and the update assertions of
/// `transit_gateway_routing_bindings_dropped_by_an_update.rs` ask that service the same
/// question: the report is given the route table and filtered to the attachment, which is how a
/// client reads one binding back.
pub(crate) async fn reported_binding(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    action: &str,
    route_table_id: &str,
    attachment_id: &str,
) -> Option<String> {
    let (status, body) = ec2(
        router,
        action,
        &[
            ("TransitGatewayRouteTableId", route_table_id),
            ("Filter.1.Name", "transit-gateway-attachment-id"),
            ("Filter.1.Value.1", attachment_id),
        ],
    )
    .await;
    if status != 200 {
        // A route table that service no longer holds holds no binding either, which is the
        // same answer an empty report is.
        let code = xml_text(&body, "Code").unwrap_or_default();
        assert!(
            code.ends_with(".NotFound"),
            "case {case:?}: {action} answered {status} with {body}"
        );
        return None;
    }
    if !body.contains(attachment_id) {
        return None;
    }
    xml_text(&body, "state")
}

/// Deploy one row, assert the bindings it declared really hold in Amazon EC2, then tear the
/// stack down and assert that service no longer reports them.
async fn the_bindings_a_stack_declares_hold_in_ec2(row: &Row) {
    let case = row.case;
    let router = router();

    let (status, body) = create_stack(&router, row.stack, row.template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack answered {status} with {body}"
    );
    let settled = settled_stack(&router, case, row.stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the deploy to complete, got {settled}"
    );

    let route_table_id = published(case, &settled, "RouteTableId");
    let propagation_table_id = published(case, &settled, "PropagationRouteTableId");
    let attachment_id = published(case, &settled, "AttachmentId");

    // Each binding is PUBLISHED as the pair it binds — Amazon EC2 mints no identifier for one
    // — so its `Ref` is the route table and the attachment joined the way CloudFormation
    // joins the parts of a composite identifier, and never a generated name.
    for (what, key, table) in [
        ("the association", "AssociationId", &route_table_id),
        ("the propagation", "PropagationId", &propagation_table_id),
    ] {
        let identity = published(case, &settled, key);
        assert_eq!(
            identity,
            format!("{table}{COMPOSITE_IDENTITY_SEPARATOR}{attachment_id}"),
            "case {case:?}: expected {what} to publish the pair it binds, got {identity:?}"
        );
        assert!(
            !identity.contains(row.stack),
            "case {case:?}: expected {what} to publish the pair rather than a generated name, \
             got {identity:?}"
        );
    }

    // The bindings really hold in Amazon EC2, in the state that service reports one in force
    // in: the stack reached CREATE_COMPLETE, so neither may still be coming up.
    for (what, action, table, in_force) in [
        (
            "the association",
            "GetTransitGatewayRouteTableAssociations",
            &route_table_id,
            ASSOCIATED,
        ),
        (
            "the propagation",
            "GetTransitGatewayRouteTablePropagations",
            &propagation_table_id,
            ENABLED,
        ),
    ] {
        let state = reported_binding(&router, case, action, table, &attachment_id).await;
        assert_eq!(
            state.as_deref(),
            Some(in_force),
            "case {case:?}: expected Amazon EC2 to report {what} of {attachment_id} with \
             {table} {in_force}, got {state:?}"
        );
    }

    // The teardown unbinds both and then takes the route tables away, which Amazon EC2 would
    // refuse for a table an association of it still held.
    let (status, body) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteStack answered {status} with {body}"
    );
    let after = settled_stack(&router, case, row.stack).await;
    assert!(
        after.is_empty() || xml_text(&after, "StackStatus").as_deref() == Some("DELETE_COMPLETE"),
        "case {case:?}: expected the teardown to reach DELETE_COMPLETE, got {after}"
    );
    for (what, action, table) in [
        (
            "the association",
            "GetTransitGatewayRouteTableAssociations",
            &route_table_id,
        ),
        (
            "the propagation",
            "GetTransitGatewayRouteTablePropagations",
            &propagation_table_id,
        ),
    ] {
        let state = reported_binding(&router, case, action, table, &attachment_id).await;
        assert!(
            state.is_none(),
            "case {case:?}: expected Amazon EC2 to report {what} of {attachment_id} with \
             {table} gone, got {state:?}"
        );
    }
}

/// RULE: the association and the propagation a stack declares on ONE route table are made in
/// Amazon EC2, published as the pair each binds, and unbound by the stack's own teardown.
#[tokio::test]
async fn one_route_table_carries_the_bindings_a_stack_declares() {
    the_bindings_a_stack_declares_hold_in_ec2(&ROWS[0]).await;
}

/// RULE (the same rule over the other shape a declaration takes): a propagation into a SECOND
/// route table of the gateway, on an attachment spelled with the other of the two types and
/// read through `Fn::GetAtt`, is made in that service just the same.
#[tokio::test]
async fn a_second_route_table_carries_a_propagation_of_its_own() {
    the_bindings_a_stack_declares_hold_in_ec2(&ROWS[1]).await;
}
