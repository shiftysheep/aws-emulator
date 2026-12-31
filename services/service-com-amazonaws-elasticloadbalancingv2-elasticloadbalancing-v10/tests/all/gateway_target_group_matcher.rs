// SPDX-License-Identifier: CC0-1.0

//! The health-check MATCHER of a target group whose family the model fixes the success
//! criterion for — over the wire, through the router.
//!
//! RULE: **`Matcher$HttpCode` leaves the codes a health check counts as success to the caller
//! for two of the three load balancer families and FIXES them for the third — "For Application
//! Load Balancers, you can specify values between 200 and 499 … For Network Load Balancers …
//! between 200 and 599 … For Gateway Load Balancers, this must be "200-399""
//! (`smithy_query(query="doc",shape="Matcher",member="HttpCode")`). A member with exactly one
//! admissible value is no choice the caller makes, so a target group of that family takes no
//! matcher of its own: `CreateTargetGroup` and `ModifyTargetGroup` refuse any `Matcher` the
//! request states — a single code, a sub-range, a list, one inside the fixed range, a gRPC code
//! — with `ValidationError` and the fixed sentence "Custom health check matchers are not
//! supported for the requested target group", a refused create stores no target group at all
//! and a refused modify leaves the matcher where it was. Such a group created without a matcher
//! carries the fixed criterion, and a request that states exactly that criterion asks for no
//! custom matcher and is accepted.**
//!
//! Why it matters: a matcher a client believes is in force decides which answers from an
//! appliance behind a Gateway Load Balancer count as healthy. Persisting one the service would
//! never accept makes health look as if it were graded on codes that the real service fixes at
//! 200-399, and a negative control the real service fails passes here.
//!
//! The rows span what the rule generalises over: the spelling of the matcher the request states
//! (one code, a list, a sub-range, the fixed range written out, a code outside it, a gRPC code)
//! crossed with the operation that states it (the create that mints the group and the modify
//! that replaces its health check).
//!
//! The wire harness comes from `all/provisioning_loop.rs` and the message reader from
//! `all/target_group_attributes_and_modification.rs`; nothing here restates them.

use smithy_server_runtime::MultiServiceRouter;

use crate::provisioning_loop::{action, call, emulator, p, Reply};
use crate::target_group_attributes_and_modification::unescaped;

/// The error code this service answers a value rule its own documentation states with, and the
/// status it is answered under.
const VALIDATION_ERROR: &str = "ValidationError";
const REFUSED_STATUS: u16 = 400;

/// The awsQuery code a read of a target group nothing holds is refused with, which is what says
/// a refused create stored nothing.
const TARGET_GROUP_NOT_FOUND: &str = "TargetGroupNotFound";

/// The one sentence such a request is refused with: fixed text, with no variable part.
const UNSUPPORTED: &str = "Custom health check matchers are not supported for the requested \
                           target group";

/// The protocol a Gateway Load Balancer's target groups carry, the one port they take traffic
/// on, and the success criterion the model fixes for them — written out here rather than read
/// from the crate, so the VALUES the service holds the request to are under test.
const GENEVE: &str = "GENEVE";
const GENEVE_PORT: &str = "6081";
const FIXED_CRITERION: &str = "200-399";

/// One row: the case, the `Matcher` member the request states and its value, and whether the
/// service accepts it.
struct Row {
    case: &'static str,
    member: &'static str,
    value: &'static str,
    accepted: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the recorded matcher: a single code inside the fixed range",
        member: "HttpCode",
        value: "200",
        accepted: false,
    },
    Row {
        case: "a sub-range of the fixed range",
        member: "HttpCode",
        value: "200-299",
        accepted: false,
    },
    Row {
        case: "a list of codes inside it",
        member: "HttpCode",
        value: "200,204",
        accepted: false,
    },
    Row {
        case: "a code outside the fixed range",
        member: "HttpCode",
        value: "404",
        accepted: false,
    },
    Row {
        case: "a gRPC code, which no group of this family grades on either",
        member: "GrpcCode",
        value: "0",
        accepted: false,
    },
    Row {
        case: "the fixed criterion written out, which asks for no custom matcher",
        member: "HttpCode",
        value: FIXED_CRITERION,
        accepted: true,
    },
];

/// The fields of the Gateway Load Balancer's target group every row builds on, health-checked
/// over HTTP so the matcher is a member such a group reports at all.
fn gateway_fields() -> Vec<(String, String)> {
    vec![
        p("Protocol", GENEVE),
        p("Port", GENEVE_PORT),
        p("VpcId", "vpc-0a1b2c3d4e5f60081"),
        p("TargetType", "ip"),
        p("HealthCheckProtocol", "HTTP"),
        p("HealthCheckPath", "/health"),
    ]
}

/// The `(status, code, message)` of a refusal, as a caller reads it.
fn refusal(reply: &Reply) -> (u16, String, String) {
    (
        reply.status,
        reply.error_code(),
        unescaped(&reply.text("Message").unwrap_or_default()),
    )
}

/// What `DescribeTargetGroups` answers for the group called `name`.
async fn describe_by_name(router: &MultiServiceRouter, name: &str) -> Reply {
    let mut form = action("DescribeTargetGroups");
    form.push(p("Names.member.1", name));
    call(router, &form).await
}

#[tokio::test]
async fn a_gateway_target_group_takes_no_custom_health_check_matcher_on_create() {
    let (router, _engine) = emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("gwmatcher-create-{index}");
        let mut form = action("CreateTargetGroup");
        form.push(p("Name", &name));
        form.extend(gateway_fields());
        form.push(p(&format!("Matcher.{}", row.member), row.value));
        let reply = call(&router, &form).await;

        if row.accepted {
            assert_eq!(
                reply.status, 200,
                "case {:?}: expected the create to be served, got {} body {}",
                row.case, reply.status, reply.body
            );
            assert_eq!(
                reply.text("HttpCode").as_deref(),
                Some(FIXED_CRITERION),
                "case {:?}: the group must carry the fixed criterion, got {}",
                row.case,
                reply.body
            );
            continue;
        }

        assert_eq!(
            refusal(&reply),
            (
                REFUSED_STATUS,
                VALIDATION_ERROR.to_string(),
                UNSUPPORTED.to_string()
            ),
            "case {:?}: expected {REFUSED_STATUS} {VALIDATION_ERROR} {UNSUPPORTED:?}, got {}",
            row.case,
            reply.body
        );
        // A refused create stores nothing, so a later read by that name finds no target group.
        let read = describe_by_name(&router, &name).await;
        assert_eq!(
            (read.status, read.error_code()),
            (REFUSED_STATUS, TARGET_GROUP_NOT_FOUND.to_string()),
            "case {:?}: a refused create must store no target group, got {}",
            row.case,
            read.body
        );
    }
}

#[tokio::test]
async fn a_gateway_target_group_takes_no_custom_health_check_matcher_on_modify() {
    let (router, _engine) = emulator();

    // One group, created WITHOUT a matcher: it carries the criterion the model fixes, which is
    // what every refused modify below must leave in place.
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", "gwmatcher-modify"));
    form.extend(gateway_fields());
    let created = call(&router, &form).await;
    assert_eq!(
        created.status, 200,
        "case the group under test: expected the create to be served, got {} body {}",
        created.status, created.body
    );
    assert_eq!(
        created.text("HttpCode").as_deref(),
        Some(FIXED_CRITERION),
        "case the group under test: a group created with no matcher carries the fixed one, got {}",
        created.body
    );
    let arn = created.text("TargetGroupArn").unwrap_or_else(|| {
        panic!(
            "case the group under test: no TargetGroupArn in {}",
            created.body
        )
    });

    for row in ROWS {
        let mut form = action("ModifyTargetGroup");
        form.push(p("TargetGroupArn", &arn));
        form.push(p(&format!("Matcher.{}", row.member), row.value));
        let reply = call(&router, &form).await;

        if row.accepted {
            assert_eq!(
                reply.status, 200,
                "case {:?}: expected the modify to be served, got {} body {}",
                row.case, reply.status, reply.body
            );
        } else {
            assert_eq!(
                refusal(&reply),
                (
                    REFUSED_STATUS,
                    VALIDATION_ERROR.to_string(),
                    UNSUPPORTED.to_string()
                ),
                "case {:?}: expected {REFUSED_STATUS} {VALIDATION_ERROR} {UNSUPPORTED:?}, got {}",
                row.case,
                reply.body
            );
        }
        // Either way the group still grades on the criterion the model fixes for its family.
        let mut read = action("DescribeTargetGroups");
        read.push(p("TargetGroupArns.member.1", &arn));
        let read = call(&router, &read).await;
        assert_eq!(
            read.text("HttpCode").as_deref(),
            Some(FIXED_CRITERION),
            "case {:?}: the matcher must still be the fixed criterion, got {}",
            row.case,
            read.body
        );
    }
}
