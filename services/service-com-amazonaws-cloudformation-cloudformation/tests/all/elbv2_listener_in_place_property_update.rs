// SPDX-License-Identifier: CC0-1.0

//! An UPDATE of a stack that changes a property of an `AWS::ElasticLoadBalancingV2::Listener`
//! which Elastic Load Balancing CAN change on the listener that exists.
//!
//! The rule under test: **a declared property a deployed resource's owning service can change
//! on the resource that exists is applied to THAT resource through the owning service's own
//! modify call — the physical id the stack published is unchanged, the logical resource goes
//! `UPDATE_IN_PROGRESS` then `UPDATE_COMPLETE`, the stack reaches `UPDATE_COMPLETE`, and the
//! owning service's own read reports the new configuration.** For a listener that service
//! publishes `ModifyListener`, which takes every member of the create but the load balancer, and
//! `ModifyListenerAttributes` for the attribute collection that is a member of no create.
//!
//! Each row changes a property of a DIFFERENT shape, because the rule generalises over the form
//! of the changed property rather than over one of them: a nested structure inside the default
//! action's list (the fixed response's status code and body, its content type), a scalar of the
//! listener itself, the whole default ACTION the listener runs, and an entry of the attribute
//! collection that reaches the listener as a second call. `Protocol` carries no row of its own:
//! moving an HTTP listener to HTTPS requires a default certificate to be added in the same
//! change, which is a case about the certificate bracket rather than about the update path.
//!
//! `elbv2_stack_update_lifecycle.rs` pins the same rule across the five Elastic Load Balancing
//! types one row each; this suite is the LISTENER's own column of it, over the property forms
//! that type declares.

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    call, create_stack, elbv2, list_members, member, output_value, resource_event_statuses, router,
    settled_stack, stack_event_members, xml_text, xml_texts,
};

/// The default action a listener's declaration states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    /// `fixed-response`: the listener answers from its own configuration.
    FixedResponse,
    /// `forward`: the listener hands the request to the declared target group.
    Forward,
}

/// The values a template DECLARES for the listener, so a case can deploy one template and then
/// update the stack with the same template carrying one changed value.
#[derive(Clone, Copy, Debug)]
struct Declared {
    /// The listener's `Port`.
    port: &'static str,
    /// Which default action the listener runs.
    action: Action,
    /// `StatusCode` of the fixed response.
    status_code: &'static str,
    /// `ContentType` of the fixed response.
    content_type: &'static str,
    /// `MessageBody` of the fixed response.
    message_body: &'static str,
    /// The listener attribute `routing.http.response.server.enabled`, which is no member of
    /// any create: it reaches the listener as `ModifyListenerAttributes`.
    server_header: &'static str,
}

/// What every case deploys first: an internet-facing Application Load Balancer with one HTTP
/// listener whose default action is a fixed response, and a target group a row can point that
/// listener's default action at.
const BASE: Declared = Declared {
    port: "80",
    action: Action::FixedResponse,
    status_code: "503",
    content_type: "text/plain",
    message_body: "listener revision one",
    server_header: "true",
};

/// The whole template for `declared`.
fn template(declared: &Declared) -> String {
    let Declared {
        port,
        action,
        status_code,
        content_type,
        message_body,
        server_header,
    } = declared;
    let default_actions = match action {
        Action::FixedResponse => format!(
            "        - Type: fixed-response
          FixedResponseConfig:
            StatusCode: \"{status_code}\"
            ContentType: {content_type}
            MessageBody: {message_body}"
        ),
        Action::Forward => "        - Type: forward
          TargetGroupArn: !Ref Tg"
            .to_string(),
    };
    format!(
        "Resources:
  Vpc:
    Type: AWS::EC2::VPC
    Properties:
      CidrBlock: 10.14.0.0/16
  SubnetA:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref Vpc
      CidrBlock: 10.14.1.0/24
      AvailabilityZone: us-east-1a
  SubnetB:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref Vpc
      CidrBlock: 10.14.2.0/24
      AvailabilityZone: us-east-1b
  Igw:
    Type: AWS::EC2::InternetGateway
  Attachment:
    Type: AWS::EC2::VPCGatewayAttachment
    Properties:
      VpcId: !Ref Vpc
      InternetGatewayId: !Ref Igw
  Sg:
    Type: AWS::EC2::SecurityGroup
    Properties:
      GroupDescription: the group the load balancer is placed in
      VpcId: !Ref Vpc
  Alb:
    Type: AWS::ElasticLoadBalancingV2::LoadBalancer
    Properties:
      Type: application
      Scheme: internet-facing
      Subnets:
        - !Ref SubnetA
        - !Ref SubnetB
      SecurityGroups:
        - !Ref Sg
  Tg:
    Type: AWS::ElasticLoadBalancingV2::TargetGroup
    Properties:
      Port: 80
      Protocol: HTTP
      TargetType: ip
      VpcId: !Ref Vpc
      HealthCheckPath: /
  Listener:
    Type: AWS::ElasticLoadBalancingV2::Listener
    Properties:
      LoadBalancerArn: !Ref Alb
      Port: {port}
      Protocol: HTTP
      ListenerAttributes:
        - Key: routing.http.response.server.enabled
          Value: \"{server_header}\"
      DefaultActions:
{default_actions}
Outputs:
  AlbArn:
    Value: !Ref Alb
  ListenerArn:
    Value: !Ref Listener
  TgArn:
    Value: !Ref Tg
"
    )
}

/// The Elastic Load Balancing read through which a row's change must be reported.
#[derive(Clone, Copy, Debug)]
enum Read {
    /// `DescribeListeners`, which reports the listener's own configuration.
    Listeners,
    /// `DescribeListenerAttributes`, which reports the attribute collection that is a call of
    /// its own on both sides.
    Attributes,
}

/// One row: a declared value changed on a deployed stack, and what the owning service must
/// report for the listener before and after the stack applied that change.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The template the stack is UPDATED with — [`BASE`] with one value changed.
    updated: Declared,
    /// The read that reports the changed property.
    read: Read,
    /// The (element, value) pairs that read must report for the DEPLOYED declaration, so what
    /// follows is a change rather than a value the listener already carried.
    before: &'static [(&'static str, &'static str)],
    /// The pairs it must report once the update has been applied.
    after: &'static [(&'static str, &'static str)],
}

/// The rows: one per form a listener property takes.
const ROWS: &[Row] = &[
    Row {
        // The change the issue filed: the default action's fixed response, a structure nested
        // inside the `DefaultActions` list, at two of its members at once.
        case: "the default action's fixed-response status code and message body",
        stack: "elbv2-listener-fixed-response",
        updated: Declared {
            status_code: "200",
            message_body: "listener revision two",
            ..BASE
        },
        read: Read::Listeners,
        before: &[
            ("StatusCode", "503"),
            ("MessageBody", "listener revision one"),
        ],
        after: &[
            ("StatusCode", "200"),
            ("MessageBody", "listener revision two"),
        ],
    },
    Row {
        case: "the default action's fixed-response content type",
        stack: "elbv2-listener-content-type",
        updated: Declared {
            content_type: "application/json",
            ..BASE
        },
        read: Read::Listeners,
        before: &[("ContentType", "text/plain")],
        after: &[("ContentType", "application/json")],
    },
    Row {
        case: "the listener's own port",
        stack: "elbv2-listener-port",
        updated: Declared {
            port: "8080",
            ..BASE
        },
        read: Read::Listeners,
        before: &[("Port", "80")],
        after: &[("Port", "8080")],
    },
    Row {
        // Not a member of the action's configuration but the ACTION itself: the listener stops
        // answering from its own configuration and hands the request to the target group.
        case: "the default action itself, from a fixed response to a forward",
        stack: "elbv2-listener-action",
        updated: Declared {
            action: Action::Forward,
            ..BASE
        },
        read: Read::Listeners,
        before: &[("Type", "fixed-response")],
        after: &[("Type", "forward")],
    },
    Row {
        // A property that is a SECOND call of the owning service rather than a member of
        // `ModifyListener`.
        case: "a listener attribute, which is a call of its own",
        stack: "elbv2-listener-attribute",
        updated: Declared {
            server_header: "false",
            ..BASE
        },
        read: Read::Attributes,
        before: &[("routing.http.response.server.enabled", "true")],
        after: &[("routing.http.response.server.enabled", "false")],
    },
];

/// Every (element, value) pair `read` reports for the listener, among the elements `named`
/// names.
///
/// `DescribeListenerAttributes` reports a collection of `Key`/`Value` entries, so each pair is
/// read INSIDE the entry that carries it and one attribute's key can never be paired with
/// another's value.
async fn held(
    router: &MultiServiceRouter,
    case: &str,
    listener_arn: &str,
    read: Read,
    named: &[(&str, &str)],
) -> Vec<(String, String)> {
    let (action, addressing) = match read {
        Read::Listeners => ("DescribeListeners", "ListenerArns.member.1"),
        Read::Attributes => ("DescribeListenerAttributes", "ListenerArn"),
    };
    let (status_code, answered) =
        elbv2(router, action, &[member(addressing, listener_arn)]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: {action} on the listener the stack published ({listener_arn:?}) must \
         answer 200, got {status_code} {answered}"
    );
    match read {
        Read::Listeners => named
            .iter()
            .flat_map(|(element, _)| {
                xml_texts(&answered, element)
                    .into_iter()
                    .map(|value| ((*element).to_string(), value))
                    .collect::<Vec<_>>()
            })
            .collect(),
        Read::Attributes => list_members(&answered, "Attributes")
            .iter()
            .map(|attribute| {
                (
                    xml_text(attribute, "Key").unwrap_or_default(),
                    xml_text(attribute, "Value").unwrap_or_default(),
                )
            })
            .collect(),
    }
}

/// Assert the read reports every pair of `expected`.
fn reports(case: &str, held: &[(String, String)], expected: &[(&str, &str)], when: &str) {
    for (element, value) in expected {
        assert!(
            held.iter()
                .any(|(name, reported)| name == element && reported == value),
            "case {case:?}: expected the owning service to report {element} {value:?} {when}, \
             got {held:?}"
        );
    }
}

/// The failed resource events a stack recorded, as the (logical id, status, reason) triples
/// its event stream carries — the diagnosis a deployment that did not complete is read by, and
/// the same view the issue this suite pins reported.
async fn failed_events(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String)> {
    stack_event_members(router, case, stack)
        .await
        .iter()
        .map(|entry| {
            (
                xml_text(entry, "LogicalResourceId").unwrap_or_default(),
                xml_text(entry, "ResourceStatus").unwrap_or_default(),
                xml_text(entry, "ResourceStatusReason").unwrap_or_default(),
            )
        })
        .filter(|(_, reported, _)| reported.ends_with("_FAILED"))
        .collect()
}

/// The value one output of a described stack carries.
fn identifier(case: &str, described: &str, key: &str) -> String {
    output_value(described, key)
        .unwrap_or_else(|| panic!("case {case:?}: no {key:?} output, got {described}"))
}

/// RULE: a change to a listener property Elastic Load Balancing can apply to the listener that
/// exists is applied THERE through that service's own call — the ARN the stack published is
/// unchanged, the resource reports `UPDATE_IN_PROGRESS` then `UPDATE_COMPLETE`, the stack
/// reaches `UPDATE_COMPLETE`, and that service reports the new configuration.
#[tokio::test]
async fn an_in_place_listener_property_change_is_applied_through_the_owning_service() {
    for row in ROWS {
        let case = row.case;
        // One router — so one engine — per row: a row's estate is its own.
        let router = router();

        let (status_code, body) = create_stack(&router, row.stack, &template(&BASE), &[]).await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: CreateStack must answer 200, got {status_code} {body}"
        );
        let stack_id = xml_text(&body, "StackId").unwrap_or_default();
        assert!(
            !stack_id.is_empty(),
            "case {case:?}: CreateStack must answer the stack's id, got {body}"
        );
        let described = settled_stack(&router, case, &stack_id).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: the stack must reach CREATE_COMPLETE, failed events {:?}, got \
             {described}",
            failed_events(&router, case, &stack_id).await
        );

        // The listener the stack published, and the configuration the owning service holds for
        // it: what the update then has to CHANGE.
        let listener_arn = identifier(case, &described, "ListenerArn");
        let deployed = held(&router, case, &listener_arn, row.read, row.before).await;
        reports(case, &deployed, row.before, "for the deployed declaration");

        let (status_code, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", &stack_id),
                member("TemplateBody", &template(&row.updated)),
            ],
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: UpdateStack must answer 200, got {status_code} {body}"
        );
        let described = settled_stack(&router, case, &stack_id).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::UPDATE_COMPLETE),
            "case {case:?}: the stack must reach UPDATE_COMPLETE, failed events {:?}, got \
             {described}",
            failed_events(&router, case, &stack_id).await
        );

        // The listener was changed IN PLACE: the physical id a client already holds is the one
        // the stack still publishes.
        assert_eq!(
            identifier(case, &described, "ListenerArn"),
            listener_arn,
            "case {case:?}: expected the listener to keep the ARN the stack published"
        );

        // …and the resource itself reports the walk of an applied change rather than a refusal.
        let statuses = resource_event_statuses(&router, case, &stack_id, "Listener").await;
        assert!(
            !statuses
                .iter()
                .any(|reported| reported == resource_status::UPDATE_FAILED),
            "case {case:?}: expected no UPDATE_FAILED event for the listener, got {statuses:?}"
        );
        for expected in [
            resource_status::UPDATE_COMPLETE,
            resource_status::UPDATE_IN_PROGRESS,
        ] {
            assert!(
                statuses.iter().any(|reported| reported == expected),
                "case {case:?}: expected the listener's events to carry {expected}, got \
                 {statuses:?}"
            );
        }

        // The change is in force in Elastic Load Balancing itself, and the value it replaced is
        // no longer reported.
        let now = held(&router, case, &listener_arn, row.read, row.after).await;
        reports(case, &now, row.after, "once the update was applied");
        for (element, replaced) in row.before {
            if row
                .after
                .iter()
                .any(|(name, value)| name == element && value != replaced)
            {
                assert!(
                    !now.iter()
                        .any(|(name, reported)| name == element && reported == replaced),
                    "case {case:?}: expected {element} {replaced:?} to be gone once the update \
                     was applied, got {now:?}"
                );
            }
        }
    }
}
