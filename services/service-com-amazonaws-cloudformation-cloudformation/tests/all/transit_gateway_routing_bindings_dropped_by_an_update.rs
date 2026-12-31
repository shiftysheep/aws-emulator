// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 transit gateway ROUTING BINDINGS an UPDATE drops are UNBOUND IN AMAZON EC2 —
//! the association that binds one attachment to one route table, and the propagation that
//! pushes that attachment's routes into one.
//!
//! RULE: **a declared resource of a type whose owning service this emulator serves is created
//! in that service, and removed from it when a deployment stops declaring it** — so what Amazon
//! EC2's own `GetTransitGatewayRouteTableAssociations` and
//! `GetTransitGatewayRouteTablePropagations` report for the table the template named follows
//! the template: the binding the stack declares holds there, the binding a later template no
//! longer declares holds there no longer, and a binding the update KEEPS is untouched. A stack
//! that only recorded its bindings would answer both reads the same way before and after, so a
//! client could not tell applied wiring from absent wiring at all.
//!
//! The sibling suite `transit_gateway_routing_stack_resources.rs` carries the create and the
//! whole-stack teardown of the same rule; the rows here differ along what an UPDATE of a living
//! stack drops — both bindings, only the association, only the propagation — which is the one
//! way a binding goes away while the route table and the attachment it named stay in service.

use crate::stack_lifecycle::{
    call, create_stack, ec2, member, router, settled_stack, xml_text, xml_texts,
};
use crate::transit_gateway_routing_stack_resources::{reported_binding, ASSOCIATED, ENABLED};

/// Which of the two bindings a row declares or drops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Binding {
    Association,
    Propagation,
}

impl Binding {
    /// The resource this binding is declared as, on the stack's one route table and its one
    /// attachment.
    fn declaration(self) -> &'static str {
        match self {
            Self::Association => {
                r#""Association":{"Type":"AWS::EC2::TransitGatewayRouteTableAssociation",
                "Properties":{"TransitGatewayRouteTableId":{"Ref":"RouteTable"},
                "TransitGatewayAttachmentId":{"Ref":"Attachment"}}}"#
            }
            Self::Propagation => {
                r#""Propagation":{"Type":"AWS::EC2::TransitGatewayRouteTablePropagation",
                "Properties":{"TransitGatewayRouteTableId":{"Ref":"RouteTable"},
                "TransitGatewayAttachmentId":{"Ref":"Attachment"}}}"#
            }
        }
    }

    /// Amazon EC2's own report of this binding for one route table.
    fn report(self) -> &'static str {
        match self {
            Self::Association => "GetTransitGatewayRouteTableAssociations",
            Self::Propagation => "GetTransitGatewayRouteTablePropagations",
        }
    }

    /// The state that service reports this binding in force in.
    fn in_force(self) -> &'static str {
        match self {
            Self::Association => ASSOCIATED,
            Self::Propagation => ENABLED,
        }
    }

    /// What one of these is called in a sentence about it.
    fn noun(self) -> &'static str {
        match self {
            Self::Association => "the association",
            Self::Propagation => "the propagation",
        }
    }
}

/// Every binding a row's first template declares: each deployment starts with BOTH in force, so
/// what the update changes is the only difference between the two reads.
const BOTH: &[Binding] = &[Binding::Association, Binding::Propagation];

/// The gateway, its route table and the VPC attachment every row binds — the resources an
/// update that drops a binding keeps, declared once.
const ESTATE: &str = r#"
    "Vpc":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.82.0.0/16"}},
    "Subnet":{"Type":"AWS::EC2::Subnet","Properties":{
      "VpcId":{"Ref":"Vpc"},"CidrBlock":"10.82.0.0/20",
      "AvailabilityZone":{"Fn::Select":[0,{"Fn::GetAZs":""}]}}},
    "Gateway":{"Type":"AWS::EC2::TransitGateway","Properties":{
      "DefaultRouteTableAssociation":"disable","DefaultRouteTablePropagation":"disable"}},
    "RouteTable":{"Type":"AWS::EC2::TransitGatewayRouteTable","Properties":{
      "TransitGatewayId":{"Ref":"Gateway"}}},
    "Attachment":{"Type":"AWS::EC2::TransitGatewayVpcAttachment","Properties":{
      "TransitGatewayId":{"Ref":"Gateway"},
      "VpcId":{"Ref":"Vpc"},"SubnetIds":[{"Ref":"Subnet"}]}}"#;

/// The template that declares that estate plus exactly `bindings`, publishing the route table
/// and the attachment the reads are taken on.
fn template(bindings: &[Binding]) -> String {
    let mut resources = ESTATE.to_string();
    for binding in bindings {
        resources.push(',');
        resources.push_str(binding.declaration());
    }
    format!(
        r#"{{"Resources":{{{resources}}},"Outputs":{{
    "RouteTableId":{{"Value":{{"Ref":"RouteTable"}}}},
    "AttachmentId":{{"Value":{{"Ref":"Attachment"}}}}}}}}"#
    )
}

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

/// One deployment: the case, the stack name and the bindings the UPDATE still declares.
struct Row {
    case: &'static str,
    stack: &'static str,
    kept: &'static [Binding],
}

/// Assert Amazon EC2 reports exactly the bindings `declared` holds between `route_table_id` and
/// `attachment_id`, each in the state that service reports one in force in, and nothing for the
/// bindings it does not hold.
async fn assert_reported_bindings(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    when: &str,
    declared: &[Binding],
    route_table_id: &str,
    attachment_id: &str,
) {
    for binding in BOTH {
        let state = reported_binding(
            router,
            case,
            binding.report(),
            route_table_id,
            attachment_id,
        )
        .await;
        let expected = declared.contains(binding).then(|| binding.in_force());
        assert_eq!(
            state.as_deref(),
            expected,
            "case {case:?}: {when}, expected Amazon EC2 to report {noun} of {attachment_id} \
             with {route_table_id} as {expected:?}, got {state:?}",
            noun = binding.noun(),
        );
    }
}

/// Assert the resources the update KEEPS are still in service, so the binding is what went away
/// rather than the table or the attachment it named.
async fn assert_estate_is_still_in_service(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    route_table_id: &str,
    attachment_id: &str,
) {
    for (what, action, parameter, id) in [
        (
            "the route table",
            "DescribeTransitGatewayRouteTables",
            "TransitGatewayRouteTableIds.1",
            route_table_id,
        ),
        (
            "the attachment",
            "DescribeTransitGatewayVpcAttachments",
            "TransitGatewayAttachmentIds.1",
            attachment_id,
        ),
    ] {
        let (status, body) = ec2(router, action, &[(parameter, id)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {action} answered {status} with {body}"
        );
        assert!(
            body.contains(id),
            "case {case:?}: expected {what} {id} to be reported still, got {body}"
        );
        let state = xml_text(&body, "state");
        assert_eq!(
            state.as_deref(),
            Some("available"),
            "case {case:?}: expected {what} {id} available, got {state:?}"
        );
    }
}

/// Deploy a stack declaring both bindings, then update it to the template of `row.kept` and
/// assert Amazon EC2 reports exactly the bindings that template still declares.
async fn an_update_unbinds_what_it_stops_declaring(row: &Row) {
    let case = row.case;
    let router = router();

    let (status, body) = create_stack(&router, row.stack, &template(BOTH), &[]).await;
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
    let attachment_id = published(case, &settled, "AttachmentId");

    // The wiring the create declared really holds, which is what makes the update's effect
    // observable at all.
    assert_reported_bindings(
        &router,
        case,
        "after the create",
        BOTH,
        &route_table_id,
        &attachment_id,
    )
    .await;

    let (status, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", row.stack),
            member("TemplateBody", &template(row.kept)),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateStack answered {status} with {body}"
    );
    let settled = settled_stack(&router, case, row.stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("UPDATE_COMPLETE"),
        "case {case:?}: expected the update to complete, got {settled}"
    );

    // Each binding the update stopped declaring is gone from that service, and each one it
    // still declares is untouched.
    assert_reported_bindings(
        &router,
        case,
        "after the update",
        row.kept,
        &route_table_id,
        &attachment_id,
    )
    .await;
    assert_estate_is_still_in_service(&router, case, &route_table_id, &attachment_id).await;
}

/// RULE: an update that drops BOTH bindings leaves the route table associated with nothing and
/// propagating nothing, while the table and the attachment stay in service.
#[tokio::test]
async fn an_update_that_drops_both_bindings_unbinds_both() {
    an_update_unbinds_what_it_stops_declaring(&Row {
        case: "an update that drops the association and the propagation",
        stack: "transit-gateway-routing-update-drops-both",
        kept: &[],
    })
    .await;
}

/// RULE (the same rule where only ONE binding is dropped): the association goes away and the
/// propagation the template still declares keeps reporting enabled.
#[tokio::test]
async fn an_update_that_drops_only_the_association_keeps_the_propagation() {
    an_update_unbinds_what_it_stops_declaring(&Row {
        case: "an update that drops only the association",
        stack: "transit-gateway-routing-update-drops-the-association",
        kept: &[Binding::Propagation],
    })
    .await;
}

/// RULE (the same rule the other way round): the propagation goes away and the association the
/// template still declares keeps reporting associated.
#[tokio::test]
async fn an_update_that_drops_only_the_propagation_keeps_the_association() {
    an_update_unbinds_what_it_stops_declaring(&Row {
        case: "an update that drops only the propagation",
        stack: "transit-gateway-routing-update-drops-the-propagation",
        kept: &[Binding::Association],
    })
    .await;
}
