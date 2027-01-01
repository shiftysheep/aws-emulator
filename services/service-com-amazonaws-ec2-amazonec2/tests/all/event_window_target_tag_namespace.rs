// SPDX-License-Identifier: CC0-1.0

//! The `aws:` namespace EC2 reserves, against a tag key an event window TARGETS.
//!
//! RULE under test: the reserved namespace bounds what a request may PUT ON a
//! resource, not what a request may MATCH resources by. "Do not use the `aws:`
//! prefix … it is reserved for AWS use" is a rule about writing a tag, which is
//! why `CreateTags` and the tag specifications of the creates answer it; an
//! event window target is a SELECTOR — `AssociateInstanceEventWindow`'s
//! `InstanceTags` are "the instance tags to associate with the event window",
//! the tags an instance has to carry for the window's events to fall in it — so
//! a target naming a key of that namespace is SERVED, which is how a window
//! comes to target the keys AWS's own services put on an account's instances
//! (`aws:cloudformation:stack-name`, `aws:autoscaling:groupName`) even though no
//! caller may create one.
//!
//! The rows span the forms such a key takes: the bare prefix, a two-segment key
//! of one AWS service's namespace, a deeper one, and a key with the prefix
//! merely INSIDE it — which was never reserved — with a plain caller key as the
//! control. The reserved prefix itself is read off this crate's own constant
//! (`ec2::state::RESERVED_TAG_PREFIX`) rather than written out here, and every
//! row is read back off the window so what is asserted is the STORED target.
//!
//! The router, the ec2Query request encoder and the XML element reader are the
//! ones `all/ec2_query.rs` owns, so a request is built and read exactly one way
//! across this crate.

use ec2::state::RESERVED_TAG_PREFIX;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{elements, error_code, error_message};

/// The Region every call below is signed for.
const REGION: &str = "us-west-2";

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `action` call signed for [`REGION`].
async fn call(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// Create one event window, answering its id.
async fn event_window(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, body) = call(
        router,
        "CreateInstanceEventWindow",
        &[
            p("Name", name),
            p("CronExpression", "* 0-4 * * 1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateInstanceEventWindow, got {status} with body \
         {body}"
    );
    super::ec2_query::element(&body, "instanceEventWindowId")
        .unwrap_or_else(|| panic!("case {case:?}: no <instanceEventWindowId> in {body}"))
}

/// One row: a target tag key, with a value of its own so no two rows can be
/// confused in a read-back.
struct Row {
    case: &'static str,
    key: String,
    value: &'static str,
}

/// The rows the rule generalises over — the forms a key of the reserved
/// namespace takes, plus the key that merely contains the prefix and a plain
/// caller key as the control.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a CloudFormation stack-name key",
            key: format!("{RESERVED_TAG_PREFIX}cloudformation:stack-name"),
            value: "a-stack",
        },
        Row {
            case: "an Auto Scaling group-name key",
            key: format!("{RESERVED_TAG_PREFIX}autoscaling:groupName"),
            value: "a-group",
        },
        Row {
            case: "a deeper key of the reserved namespace",
            key: format!("{RESERVED_TAG_PREFIX}ec2launchtemplate:version:latest"),
            value: "7",
        },
        Row {
            case: "the bare reserved prefix",
            key: RESERVED_TAG_PREFIX.to_string(),
            value: "bare",
        },
        Row {
            case: "a key carrying the prefix inside it rather than at its head",
            key: format!("team{RESERVED_TAG_PREFIX}owner"),
            value: "payments",
        },
        Row {
            case: "a plain caller key, the control",
            key: "Stage".to_string(),
            value: "production",
        },
    ]
}

/// The instance tags the window `window_id` reports targeting, as `key=value`
/// pairs read off its stored association target.
async fn targeted_tags(router: &MultiServiceRouter, case: &str, window_id: &str) -> Vec<String> {
    let (status, body) = call(
        router,
        "DescribeInstanceEventWindows",
        &[p("InstanceEventWindowId.1", window_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeInstanceEventWindows, got {status} with \
         body {body}"
    );
    let keys = elements(&body, "key");
    let values = elements(&body, "value");
    keys.into_iter()
        .zip(values)
        .map(|(key, value)| format!("{key}={value}"))
        .collect()
}

/// RULE: every one of those keys is accepted as a target and is read back off
/// the window it was associated with.
#[tokio::test]
async fn an_event_window_targets_a_tag_key_of_any_namespace() {
    let (router, _engine) = super::ec2_query::emulator();
    for row in rows() {
        let case = row.case;
        // One window per row: a target tag belongs to at most one window, so each
        // row asserts on the window it associated its own key with.
        let window_id = event_window(&router, case, &format!("namespace-{}", row.value)).await;
        let (status, body) = call(
            &router,
            "AssociateInstanceEventWindow",
            &[
                p("InstanceEventWindowId", &window_id),
                p("AssociationTarget.InstanceTag.1.Key", row.key.clone()),
                p("AssociationTarget.InstanceTag.1.Value", row.value),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 for target key {:?}, got {status} with code {:?}, \
             message {:?} and body {body}",
            row.key,
            error_code(&body),
            error_message(&body)
        );
        let targeted = targeted_tags(&router, case, &window_id).await;
        let expected = format!("{}={}", row.key, row.value);
        assert!(
            targeted.contains(&expected),
            "case {case:?}: expected the window to target {expected:?}, it targets {targeted:?}"
        );
    }
}
