// SPDX-License-Identifier: CC0-1.0

//! Which instances a describe REPORTS when another Amazon Web Services service manages one of
//! them, driven over the wire the service speaks (`ec2Query`, an
//! `application/x-www-form-urlencoded` POST answered with XML).
//!
//! THE RULE: an instance is a MANAGED resource when its own `Operator` says so — "describes
//! whether the resource is managed by a service provider and, if so, describes the service
//! provider that manages it" (`OperatorResponse`) — and it is HIDDEN when that answer carries
//! `$HiddenByDefault`, "if `true`, the resource is hidden by default based on the managed
//! resource visibility settings for the account". A describe that did not ask for managed
//! resources leaves a hidden instance out, and one carrying `IncludeManagedResources=true`
//! reports it: "if this parameter is set to true, the output includes resources that are
//! managed by Amazon Web Services services, even if managed resource visibility is set to
//! hidden" (`DescribeInstancesRequest$IncludeManagedResources`). That member, and nothing else,
//! is what the flag reveals: an instance a service manages WITHOUT hiding it is reported either
//! way, and so is an instance the account launched for itself.
//!
//! The rows span what the rule generalises over: what the instance's own operator ANSWERS (no
//! operator at all, managed but not hidden, managed and hidden), what the request ASKS (nothing,
//! `false`, `true`), and WHICH describe asks it (`DescribeInstances` and
//! `DescribeInstanceStatus`, the two instance reports whose request carries the member). An
//! instance the request NAMES BY ID is reported either way, as the sibling interface describe
//! reports one: an id this service resolves is an instance the caller asked for by name, and an
//! id it holds nothing for is refused rather than silently absent.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use ec2::ops::types::OperatorResponse;
use ec2::state::ComAmazonawsEc2Amazonec2State as Ec2State;

use super::ec2_query::{call, element};
use super::wire::{child, child_text, document};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// An AMI id of the right FORM: which image a launch names is not the subject here.
const AMI: &str = "ami-0123456789abcdef0";

/// The service principal the managed instances of this suite name as their operator — a
/// service that launches instances to serve a resource of the account.
const PRINCIPAL: &str = "bedrock-agentcore.amazonaws.com";

fn p(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// Launch one instance, and answer the id Amazon EC2 minted for it.
async fn launch(router: &MultiServiceRouter, case: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "RunInstances",
        &[p("ImageId", AMI), p("MinCount", "1"), p("MaxCount", "1")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the launch must be served, got {status} with body {body}"
    );
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: expected an instanceId in {body}"))
}

/// Put `operator` on the stored instance `instance_id` — the answer that instance gives the
/// `Operator` question, which is what a launch by a managing service settles on it.
fn given_operator(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    instance_id: &str,
    operator: Option<OperatorResponse>,
) {
    let state = engine.state::<Ec2State>();
    let mut store = state.lock();
    let record = store
        .instances
        .get_mut(instance_id)
        .unwrap_or_else(|| panic!("case {case:?}: the instance must be stored"));
    record.detail.operator = operator;
}

/// The instance ids one describe reports: every element that carries both an `instanceId` and
/// the `member` only an instance of that report carries.
fn reported_ids(case: &str, body: &str, member: &str) -> Vec<String> {
    let parsed = document(case, body);
    let mut ids: Vec<String> = parsed
        .descendants()
        .filter(|node| {
            node.is_element()
                && child(*node, "instanceId").is_some()
                && child(*node, member).is_some()
        })
        .filter_map(|instance| child_text(instance, "instanceId"))
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// The ids `action` reports for `params`, having first asserted it answered at all.
async fn described(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    member: &str,
    params: &[(String, String)],
) -> Vec<String> {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    reported_ids(case, &body, member)
}

/// The `(managed, principal, hiddenByDefault)` the instance `instance_id` reports, read off a
/// describe that NAMED it.
async fn reported_operator(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> (Option<String>, Option<String>, Option<String>) {
    let (status, body) = call(
        router,
        REGION,
        "DescribeInstances",
        &[p("InstanceId.1", instance_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeInstances, got {status} with {body}"
    );
    let parsed = document(case, &body);
    let holder = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "instanceId").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no instance element in {body}"));
    let operator = child(holder, "operator")
        .unwrap_or_else(|| panic!("case {case:?}: the instance reports no <operator> in {body}"));
    (
        child_text(operator, "managed"),
        child_text(operator, "principal"),
        child_text(operator, "hiddenByDefault"),
    )
}

/// One instance report this suite drives: the action, the member only an instance of THAT
/// report carries, and the extra parameters the report needs.
type Report = (&'static str, &'static str, Vec<(String, String)>);

/// One row of the visibility table: what the instance's operator answers, and whether a request
/// that does NOT ask for managed resources sees the instance.
struct Row {
    case: &'static str,
    operator: Option<OperatorResponse>,
    visible_by_default: bool,
}

/// The rows: the three answers the `Operator` question has, of which only the third hides the
/// instance.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no operator at all",
            operator: None,
            visible_by_default: true,
        },
        Row {
            case: "managed but not hidden",
            operator: Some(OperatorResponse {
                managed: Some(true),
                principal: Some(PRINCIPAL.to_string()),
                hidden_by_default: Some(false),
            }),
            visible_by_default: true,
        },
        Row {
            case: "managed and hidden",
            operator: Some(OperatorResponse {
                managed: Some(true),
                principal: Some(PRINCIPAL.to_string()),
                hidden_by_default: Some(true),
            }),
            visible_by_default: false,
        },
    ]
}

/// Both instance reports leave a hidden managed instance out until the request asks for managed
/// resources, and report every other instance whatever the request asks.
#[tokio::test]
async fn a_hidden_managed_instance_is_reported_only_when_the_request_asks_for_it() {
    let (router, engine) = super::ec2_query::emulator();
    // One instance of the account's own, which every read below must report whatever it asks:
    // the hiding is a property of the managed instance and of nothing else.
    let mine = launch(&router, "the account's own instance").await;
    let theirs = launch(&router, "the managed instance").await;

    for row in rows() {
        let case = row.case;
        given_operator(&engine, case, &theirs, row.operator.clone());

        // (the describe, the member only an instance of that report carries, the extra
        // parameters it needs)
        let reports: [Report; 2] = [
            ("DescribeInstances", "instanceState", Vec::new()),
            (
                "DescribeInstanceStatus",
                "instanceStatus",
                // "When true, includes the health status for all instances": asked for so the
                // report is the same set whatever state the launch has reached.
                vec![p("IncludeAllInstances", "true")],
            ),
        ];
        for (action, member, extra) in reports {
            for asked in [None, Some("false"), Some("true")] {
                let mut params = extra.clone();
                if let Some(value) = asked {
                    params.push(p("IncludeManagedResources", value));
                }
                let asks_for_managed = asked == Some("true");
                let case = format!("{case} under {action} with IncludeManagedResources={asked:?}");
                let reported = described(&router, &case, action, member, &params).await;
                let mut expected = vec![mine.clone()];
                if row.visible_by_default || asks_for_managed {
                    expected.push(theirs.clone());
                }
                expected.sort();
                assert_eq!(
                    reported, expected,
                    "case {case:?}: expected {expected:?}, got {reported:?}"
                );
            }
        }

        // The instance's own answer to the `Operator` question travels on the wire, which is
        // what a client filtering managed resources for itself reads.
        let (managed, principal, hidden) = reported_operator(&router, case, &theirs).await;
        let expected = row.operator.clone().unwrap_or_else(ec2::state::unmanaged_operator);
        assert_eq!(
            (managed, principal, hidden),
            (
                expected.managed.map(|managed| managed.to_string()),
                expected.principal.clone(),
                expected
                    .hidden_by_default
                    .map(|hidden| hidden.to_string()),
            ),
            "case {case:?}: expected the instance to report its own operator {expected:?}"
        );

        // Named by id, the instance is reported whatever its operator says: the caller asked
        // for that instance.
        let by_id = described(
            &router,
            case,
            "DescribeInstances",
            "instanceState",
            &[p("InstanceId.1", &theirs)],
        )
        .await;
        assert_eq!(
            by_id,
            vec![theirs.clone()],
            "case {case:?}: expected the named instance to be reported, got {by_id:?}"
        );
    }
}
