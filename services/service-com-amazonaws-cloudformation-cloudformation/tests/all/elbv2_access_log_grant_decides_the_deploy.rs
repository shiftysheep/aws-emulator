// SPDX-License-Identifier: CC0-1.0

//! Whether the destination bucket's policy grants the delivery its own write is what decides a
//! deployment of a load balancer with access logging switched on — and either way it SETTLES.
//!
//! RULE: a stack whose `AWS::ElasticLoadBalancingV2::LoadBalancer` declares the
//! `access_logs.s3.*` attributes that switch delivery on reaches a terminal status: the
//! deployment whose destination Elastic Load Balancing refuses is rolled back to
//! `ROLLBACK_COMPLETE` with ONE `CREATE_FAILED` row, carrying that service's own sentence in
//! the resource-handler envelope and naming the log bucket, and leaving no load balancer
//! behind; the identical template whose bucket policy DOES admit the delivery's write reaches
//! `CREATE_COMPLETE` and the load balancer reports the attributes the template declared through
//! `DescribeLoadBalancerAttributes`.
//!
//! The rows differ along what the rule generalises over: whether the destination is granted at
//! all, how the grant is SCOPED (this account's own delivery folder, the whole bucket), and
//! whether the delivery goes under a prefix of the template's own.
//!
//! What is asserted about the REFUSED deployment is the whole of its settling — one failed
//! resource and nothing else, so no resource of the network it was rolled back over was left
//! undeletable by a load balancer still holding it. The sibling suite
//! ([`crate::elbv2_refused_follow_on_call_undoes_its_create`]) states that rule on its own and
//! owns the fixtures this one borrows.
//!
//! The ACCEPTED deployment is asserted all the way into Amazon S3: the destination it accepted
//! is verified the way Elastic Load Balancing verifies one, by the file it writes into the
//! destination's own folder, read back out of the bucket through Amazon S3's own wire — the
//! three services are mounted on one engine here ([`crate::harness::router_with_engine`]), so
//! the bucket the attributes name is the bucket the stack created.

use crate::elbv2_refused_follow_on_call_undoes_its_create::{
    assert_absent, load_balancer_arn, reason_for, reported_failures, Absent, BUCKET_ATTRIBUTE,
    ENABLED_ATTRIBUTE, NETWORK, PREFIX_ATTRIBUTE,
};
use crate::harness::quoted_and_class;
use crate::provisioned_resources::s3;
use crate::stack_lifecycle::{
    create_stack, elbv2, member, router, settled_stack, xml_blocks, xml_text, ACCOUNT_ID,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The segment the delivery itself writes into every key, under whatever prefix the attributes
/// name, and the name Elastic Load Balancing gives the file it verifies a destination with.
const DELIVERED_LOGS_SEGMENT: &str = "AWSLogs";
const TEST_FILE_NAME: &str = "ELBAccessLogTestFile";

/// Where the file that verifies a destination lands for a row: the destination's own folder,
/// `<prefix>/AWSLogs/<account-id>/ELBAccessLogTestFile`, with no prefix segment at all for a
/// row whose prefix attribute is empty.
fn verification_key(prefix: &str) -> String {
    let opening = if prefix.is_empty() {
        String::new()
    } else {
        format!("{prefix}/")
    };
    format!("{opening}{DELIVERED_LOGS_SEGMENT}/{ACCOUNT_ID}/{TEST_FILE_NAME}")
}

/// One attribute of a reported attribute collection, or `None` where the collection carries no
/// such key. The value of a key reported with an empty one is the empty string.
fn attribute_of(body: &str, key: &str) -> Option<String> {
    xml_blocks(body, "member")
        .into_iter()
        .find(|block| xml_text(block, "Key").as_deref() == Some(key))
        .map(|block| xml_text(&block, "Value").unwrap_or_default())
}

/// One row: whether the destination bucket's policy grants the delivery its own write, and what
/// the deployment then reaches.
struct Row {
    case: &'static str,
    stack: &'static str,
    bucket: &'static str,
    prefix: &'static str,
    /// The `Resource` the bucket policy's grant covers, or `None` for a template that declares
    /// no bucket policy at all.
    granted: Option<&'static str>,
    reaches: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "no bucket policy at all, so the delivery is granted nothing",
        stack: "elb-logs-ungranted",
        bucket: "elb-logs-ungranted-logs",
        prefix: "",
        granted: None,
        reaches: status::ROLLBACK_COMPLETE,
    },
    Row {
        case: "the published grant on this account's own delivery folder",
        stack: "elb-logs-granted",
        bucket: "elb-logs-granted-logs",
        prefix: "",
        granted: Some("!Sub \"${LogsBucket.Arn}/AWSLogs/${AWS::AccountId}/*\""),
        reaches: status::CREATE_COMPLETE,
    },
    Row {
        case: "the same grant over the whole bucket, with a prefix of the template's own",
        stack: "elb-logs-prefixed",
        bucket: "elb-logs-prefixed-logs",
        prefix: "shop",
        granted: Some("!Sub \"${LogsBucket.Arn}/*\""),
        reaches: status::CREATE_COMPLETE,
    },
];

/// The template one row deploys: the destination bucket, its policy where the row grants one,
/// the network and the load balancer whose declared attributes switch the delivery on.
fn template_of(row: &Row) -> String {
    let Row {
        stack,
        bucket,
        prefix,
        granted,
        ..
    } = row;
    let (policy, depends_on) = match granted {
        Some(resource) => (
            format!(
                "  AlbAccessLogDelivery:
    Type: AWS::S3::BucketPolicy
    Properties:
      Bucket: !Ref LogsBucket
      PolicyDocument:
        Version: \"2012-10-17\"
        Statement:
          - Effect: Allow
            Principal:
              Service: logdelivery.elasticloadbalancing.amazonaws.com
            Action: s3:PutObject
            Resource: {resource}
"
            ),
            "    DependsOn: AlbAccessLogDelivery\n",
        ),
        None => (String::new(), ""),
    };
    format!(
        "Resources:
  LogsBucket:
    Type: AWS::S3::Bucket
    Properties:
      BucketName: {bucket}
{policy}{NETWORK}  Alb:
    Type: AWS::ElasticLoadBalancingV2::LoadBalancer
{depends_on}    Properties:
      Name: {stack}-alb
      Type: application
      Scheme: internet-facing
      Subnets:
        - !Ref SubnetA
        - !Ref SubnetB
      SecurityGroups:
        - !Ref AlbSecurityGroup
      LoadBalancerAttributes:
        - Key: {ENABLED_ATTRIBUTE}
          Value: \"true\"
        - Key: {BUCKET_ATTRIBUTE}
          Value: !Ref LogsBucket
        - Key: {PREFIX_ATTRIBUTE}
          Value: \"{prefix}\"
"
    )
}

/// RULE: a deployment whose access-log destination the owning service refuses settles — rolled
/// back, with the refusal reported on the resource it failed and no load balancer left behind —
/// and the same template whose bucket policy admits the delivery completes and round-trips the
/// attributes it declared.
#[tokio::test(flavor = "multi_thread")]
async fn an_access_log_deployment_settles_whether_the_destination_is_granted_or_not() {
    for row in ROWS {
        let case = row.case;
        // One emulator per row, so the buckets, networks and load balancers of one row are
        // never what another row's deployment found.
        let router = router();
        let (code, body) = create_stack(&router, row.stack, &template_of(row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} with {body}"
        );

        let described = settled_stack(&router, case, row.stack).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached, row.reaches,
            "case {case:?}: expected the deployment to settle on {}, got {reached:?}; the \
             failures it reported: {:?}",
            row.reaches,
            reported_failures(&router, row.stack).await
        );

        let name = format!("{}-alb", row.stack);
        if row.reaches == status::ROLLBACK_COMPLETE {
            // Exactly one resource failed, and it is the load balancer whose attributes could
            // not be applied: nothing else of the stack failed to come up or to come down.
            let failures = reported_failures(&router, row.stack).await;
            assert_eq!(
                failures.len(),
                1,
                "case {case:?}: expected exactly one failed resource, got {failures:?}"
            );
            let reason =
                reason_for(&router, row.stack, "Alb", resource_status::CREATE_FAILED).await;
            let (quoted, class) = quoted_and_class(case, &reason);
            assert!(
                quoted.contains(row.bucket),
                "case {case:?}: the refusal must name the log bucket {:?}, got {quoted:?}",
                row.bucket
            );
            assert!(
                !class.is_empty(),
                "case {case:?}: the envelope must name a HandlerErrorCode, got {reason:?}"
            );
            assert_absent(&router, case, &Absent::LoadBalancerNamed(&name)).await;
            continue;
        }

        // The positive control: the attributes the template declared are the ones Elastic Load
        // Balancing reports for the load balancer the stack created.
        let arn = load_balancer_arn(&router, &name)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: expected the stack's load balancer {name}"));
        let (code, body) = elbv2(
            &router,
            "DescribeLoadBalancerAttributes",
            &[member("LoadBalancerArn", &arn)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeLoadBalancerAttributes must answer 200, got {code} {body}"
        );
        for (key, expected) in [
            (ENABLED_ATTRIBUTE, "true"),
            (BUCKET_ATTRIBUTE, row.bucket),
            (PREFIX_ATTRIBUTE, row.prefix),
        ] {
            let reported = attribute_of(&body, key);
            assert_eq!(
                reported.as_deref(),
                Some(expected),
                "case {case:?}: expected {key} = {expected:?}, got {reported:?}"
            );
        }
        // The account every ARN this emulator emits carries is the one the published grant was
        // written for, so the row's grant really is the one that admitted this delivery.
        assert!(
            arn.contains(ACCOUNT_ID),
            "case {case:?}: expected the load balancer's ARN to carry the account the grant \
             names, got {arn:?}"
        );

        // And the destination the deployment accepted was VERIFIED: the one file Elastic Load
        // Balancing writes for that is in the bucket, in the destination's own folder, where a
        // client reading the bucket finds it.
        let (code, _, listed) = s3(
            &router,
            "GET",
            &format!("/{}?list-type=2", row.bucket),
            &[],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: ListObjectsV2({}) must answer 200, got {code} with {listed}",
            row.bucket
        );
        let held: Vec<String> = xml_blocks(&listed, "Contents")
            .into_iter()
            .filter_map(|block| xml_text(&block, "Key"))
            .collect();
        assert_eq!(
            held,
            vec![verification_key(row.prefix)],
            "case {case:?}: enabling the delivery at deploy must leave exactly the file that \
             verifies the destination, got {held:?}"
        );
    }
}
