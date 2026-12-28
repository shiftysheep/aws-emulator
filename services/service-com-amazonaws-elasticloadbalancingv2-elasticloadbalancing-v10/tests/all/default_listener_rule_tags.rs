// SPDX-License-Identifier: CC0-1.0

//! The TAGS of a listener's DEFAULT rule, over the wire.
//!
//! The rule under test: **a listener's default rule is a rule resource of this service like
//! any other — `DescribeTags` "can describe the tags for one or more Application Load
//! Balancers, Network Load Balancers, Gateway Load Balancers, target groups, listeners, or
//! rules" and takes its ARN — so `DescribeTags` on the ARN `DescribeRules` reports for it
//! answers one `TagDescription` carrying that ARN and the tags it holds, which is the EMPTY
//! list for a default rule nothing has tagged, and `AddTags`/`RemoveTags` write and clear
//! that collection.**
//!
//! The rows span what the rule generalises over: the family and protocol of the listener
//! whose default rule is asked about, and whether the rule was tagged — a default rule is
//! minted with every listener, whatever the load balancer in front of it is, so the suite
//! walks an Application and a Network listener and asserts the same answers for both. The
//! ARN under test is never composed here: it is the one `DescribeRules` reports for the
//! listener, which is how a client that enumerates a listener's rules reaches it.
//!
//! The wire harness (`emulator`, `call`, `action`, `p`) comes from `provisioning_loop`;
//! nothing here restates it.

use crate::provisioning_loop::{action, call, emulator, first_text, members, p};
use smithy_server_runtime::MultiServiceRouter;

/// One listener to put under test: the load balancer's `Type`, the listener's `Protocol`
/// and `Port`, and how many subnets the family is placed in.
struct Row {
    case: &'static str,
    lb_type: &'static str,
    protocol: &'static str,
    port: &'static str,
    subnets: usize,
}

/// Both families whose listeners carry a protocol and a port, so a default rule is read on a
/// listener of each.
const ROWS: &[Row] = &[
    Row {
        case: "an application load balancer's http listener",
        lb_type: "application",
        protocol: "HTTP",
        port: "80",
        subnets: 2,
    },
    Row {
        case: "a network load balancer's tcp listener",
        lb_type: "network",
        protocol: "TCP",
        port: "443",
        subnets: 1,
    },
];

/// Create the load balancer and the listener `row` describes, and answer the ARN of the
/// listener's DEFAULT rule as `DescribeRules` reports it.
async fn default_rule_arn(router: &MultiServiceRouter, row: &Row, name: &str) -> String {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    form.push(p("Type", row.lb_type));
    for index in 1..=row.subnets {
        form.push(p(
            &format!("Subnets.member.{index}"),
            &format!("subnet-{index}{index}{index}{index}{index}{index}{index}{index}"),
        ));
    }
    let created = call(router, &form).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: expected the load balancer to be created, got {} body {}",
        row.case, created.status, created.body
    );
    let load_balancer = created
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {:?}: no LoadBalancerArn in {}", row.case, created.body));

    let group = {
        let mut form = action("CreateTargetGroup");
        form.push(p("Name", &format!("{name}-tg")));
        form.push(p("Protocol", row.protocol));
        form.push(p("Port", row.port));
        form.push(p("VpcId", "vpc-aaaa0001"));
        let reply = call(router, &form).await;
        assert_eq!(
            reply.status, 200,
            "case {:?}: expected the target group to be created, got {} body {}",
            row.case, reply.status, reply.body
        );
        reply
            .text("TargetGroupArn")
            .unwrap_or_else(|| panic!("case {:?}: no TargetGroupArn in {}", row.case, reply.body))
    };

    let listener = {
        let mut form = action("CreateListener");
        form.push(p("LoadBalancerArn", &load_balancer));
        form.push(p("Protocol", row.protocol));
        form.push(p("Port", row.port));
        form.push(p("DefaultActions.member.1.Type", "forward"));
        form.push(p("DefaultActions.member.1.TargetGroupArn", &group));
        let reply = call(router, &form).await;
        assert_eq!(
            reply.status, 200,
            "case {:?}: expected the listener to be created, got {} body {}",
            row.case, reply.status, reply.body
        );
        reply
            .text("ListenerArn")
            .unwrap_or_else(|| panic!("case {:?}: no ListenerArn in {}", row.case, reply.body))
    };

    // The ARN is the one a client ENUMERATING the listener's rules is given, never one
    // composed here.
    let mut form = action("DescribeRules");
    form.push(p("ListenerArn", &listener));
    let described = call(router, &form).await;
    assert_eq!(
        described.status, 200,
        "case {:?}: expected the rules to be described, got {} body {}",
        row.case, described.status, described.body
    );
    let default = members(&described.body, "Rules")
        .into_iter()
        .find(|rule| first_text(rule, "IsDefault").as_deref() == Some("true"))
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: no default rule in {}",
                row.case, described.body
            )
        });
    first_text(&default, "RuleArn")
        .unwrap_or_else(|| panic!("case {:?}: no RuleArn in {default}", row.case))
}

/// The tags `DescribeTags` reports for `arn`, as `(key, value)` pairs, together with the
/// `ResourceArn` the description carries.
async fn described_tags(
    router: &MultiServiceRouter,
    arn: &str,
) -> (u16, Option<String>, Vec<(String, String)>) {
    let mut form = action("DescribeTags");
    form.push(p("ResourceArns.member.1", arn));
    let reply = call(router, &form).await;
    let descriptions = members(&reply.body, "TagDescriptions");
    let first = descriptions.first().cloned().unwrap_or_default();
    let tags = members(&first, "Tags")
        .iter()
        .map(|member| {
            (
                first_text(member, "Key").unwrap_or_default(),
                first_text(member, "Value").unwrap_or_default(),
            )
        })
        .collect();
    (reply.status, first_text(&first, "ResourceArn"), tags)
}

/// RULE: `DescribeTags` on a listener's default rule answers 200 with one description of that
/// very rule, carrying no tag for a rule nothing tagged.
#[tokio::test]
async fn a_default_rule_reports_an_empty_tag_list() {
    let (router, _engine) = emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let arn = default_rule_arn(&router, row, &format!("default-tags-{index}")).await;
        let (status, resource, tags) = described_tags(&router, &arn).await;
        assert_eq!(
            (status, resource.as_deref(), tags.len()),
            (200, Some(arn.as_str()), 0),
            "case {:?}: expected one description of {arn} carrying no tag, got status {status} \
             resource {resource:?} tags {tags:?}",
            row.case
        );
    }
}

/// RULE: a default rule's tags are WRITTEN and CLEARED like any other rule's — `AddTags`
/// stores them, `DescribeTags` reports what was stored, and `RemoveTags` leaves the empty
/// list behind.
#[tokio::test]
async fn a_default_rule_carries_the_tags_a_caller_puts_on_it() {
    let (router, _engine) = emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let arn = default_rule_arn(&router, row, &format!("tagged-default-{index}")).await;

        let mut form = action("AddTags");
        form.push(p("ResourceArns.member.1", &arn));
        form.push(p("Tags.member.1.Key", "owner"));
        form.push(p("Tags.member.1.Value", "platform"));
        form.push(p("Tags.member.2.Key", "stage"));
        form.push(p("Tags.member.2.Value", "test"));
        let written = call(&router, &form).await;
        assert_eq!(
            written.status, 200,
            "case {:?}: expected the tags to be stored, got {} body {}",
            row.case, written.status, written.body
        );

        let (status, resource, tags) = described_tags(&router, &arn).await;
        assert_eq!(
            (status, resource.as_deref(), tags.as_slice()),
            (
                200,
                Some(arn.as_str()),
                [
                    ("owner".to_string(), "platform".to_string()),
                    ("stage".to_string(), "test".to_string()),
                ]
                .as_slice()
            ),
            "case {:?}: expected the stored tags of {arn}, got status {status} resource \
             {resource:?} tags {tags:?}",
            row.case
        );

        let mut form = action("RemoveTags");
        form.push(p("ResourceArns.member.1", &arn));
        form.push(p("TagKeys.member.1", "owner"));
        form.push(p("TagKeys.member.2", "stage"));
        let removed = call(&router, &form).await;
        assert_eq!(
            removed.status, 200,
            "case {:?}: expected the tags to be removed, got {} body {}",
            row.case, removed.status, removed.body
        );
        let (status, _resource, tags) = described_tags(&router, &arn).await;
        assert_eq!(
            (status, tags.len()),
            (200, 0),
            "case {:?}: expected no tag left on {arn}, got status {status} tags {tags:?}",
            row.case
        );
    }
}

/// RULE: a rule ARN of this service's own form that names no rule of any listener is still
/// refused — the default rule resolving is about the rule a listener HAS, not about every
/// value shaped like one.
#[tokio::test]
async fn a_rule_arn_naming_no_rule_is_still_refused() {
    let (router, _engine) = emulator();
    let arn = default_rule_arn(&router, &ROWS[0], "absent-default").await;
    // The same listener's rule namespace, with another rule id: a well-formed rule ARN of
    // this account that no listener holds.
    let (listener_part, _id) = arn
        .rsplit_once('/')
        .unwrap_or_else(|| panic!("the default rule ARN {arn} carries no rule id"));
    let absent = format!("{listener_part}/00000000000000ff");
    let mut form = action("DescribeTags");
    form.push(p("ResourceArns.member.1", &absent));
    let reply = call(&router, &form).await;
    assert_eq!(
        (reply.status, reply.error_code().as_str()),
        (400, "RuleNotFound"),
        "case an absent rule: expected 400 RuleNotFound, got {} body {}",
        reply.status,
        reply.body
    );
}
