// SPDX-License-Identifier: CC0-1.0

//! What an Elastic Load Balancing v2 collection read STATES when it resolves none of the
//! identifiers a selection carried, over the wire.
//!
//! RULE: **a read that SELECTS resources by an identifier LIST and resolves one of those
//! identifiers to nothing is refused with its resource kind's collection-level sentence —
//! "One or more <plural noun> not found" — fixed text that carries NO value of the
//! request**: the same words however many identifiers the selection carried, whichever form
//! or load-balancer family they name, whether the same identifier appears twice, whether
//! some of the others resolved, and however the resource came to be missing (never created,
//! or deleted after it was). The refusals themselves are the reads' own modelled errors,
//! carried on the awsQuery wire as `LoadBalancerNotFound` and `TargetGroupNotFound` under
//! HTTP 400
//! (`smithy_query(query="operation",operation="DescribeLoadBalancers,DescribeTargetGroups")`).
//!
//! Why the sentence may not be built from the request: it is the text a client matches to
//! confirm a resource is really gone, so a message interpolating the identifier it asked
//! about matches nothing even when the resource really is gone, and varies per call where
//! the service states a constant.
//!
//! The ONE recorded exception is the other selector of the load-balancer read,
//! `DescribeLoadBalancers`' `Names`, which quotes the names it could not resolve; that
//! selector is pinned by `describe_load_balancers_not_found_identifiers`, and the rows below
//! deliberately leave it alone.
//!
//! The rows differ along what the rule generalises over: WHICH read and which of its
//! identifier-list selectors carried the identifiers, HOW MANY it carried (one, two, a
//! repeat, and the widest selection one call may ask about), WHICH family or form each
//! names, whether an identifier that DOES resolve sits beside one that does not, and HOW the
//! resource came to be missing. Each row compares the WHOLE sentence against the constant
//! this suite spells out itself, so a sentence carrying any value of the request — an
//! identifier, a name, the Region, the account id — fails the row it was answered to.
//!
//! The wire harness (`router`, `call`, `action`, `p`) comes from `wire` and the message
//! reader from `target_group_attributes_and_modification`; nothing here restates them.

use smithy_server_runtime::MultiServiceRouter;

use crate::target_group_attributes_and_modification::unescaped;
use crate::wire::{action, call, p, router, Reply};

/// The status every refusal below is answered under, and the two awsQuery codes the two
/// reads carry.
const REFUSED_STATUS: u16 = 400;
const LOAD_BALANCER_NOT_FOUND: &str = "LoadBalancerNotFound";
const TARGET_GROUP_NOT_FOUND: &str = "TargetGroupNotFound";

/// The two sentences under test, spelled out here rather than imported from the service, so
/// a wrong constant in a handler cannot make this suite pass.
const LOAD_BALANCERS_NOT_FOUND: &str = "One or more load balancers not found";
const TARGET_GROUPS_NOT_FOUND: &str = "One or more target groups not found";

/// How many resources one of these reads may be asked about, from `LoadBalancerArns`' own
/// documentation — "You can specify up to 20 load balancers in a single call" — which the
/// target-group read applies to its own lists too. The widest selection a row can carry,
/// which is why one row of each read carries exactly that many.
const IDENTIFIERS_PER_CALL: usize = 20;

/// The subnets a created load balancer is placed in. Where it sits is not what these rows
/// are about: whether it EXISTS is.
const SUBNETS: [&str; 2] = ["subnet-11111111", "subnet-22222222"];

/// Create a load balancer called `name` and answer its ARN.
async fn create_load_balancer(router: &MultiServiceRouter, name: &str) -> String {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    form.push(p("Subnets.member.1", SUBNETS[0]));
    form.push(p("Subnets.member.2", SUBNETS[1]));
    let created = call(router, &form).await;
    assert_eq!(
        created.status, 200,
        "case setup {name}: expected the create to be served, got {} body {}",
        created.status, created.body
    );
    created
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case setup {name}: no ARN in {}", created.body))
}

/// Create a target group called `name` and answer its ARN.
async fn create_target_group(router: &MultiServiceRouter, name: &str) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", name));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("VpcId", "vpc-12345678"));
    let created = call(router, &form).await;
    assert_eq!(
        created.status, 200,
        "case setup {name}: expected the create to be served, got {} body {}",
        created.status, created.body
    );
    created
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case setup {name}: no ARN in {}", created.body))
}

/// Delete the resource `member`/`arn` names through `operation`, which must be served.
async fn delete(router: &MultiServiceRouter, operation: &str, member: &str, arn: &str) {
    let mut form = action(operation);
    form.push(p(member, arn));
    let deleted = call(router, &form).await;
    assert_eq!(
        deleted.status, 200,
        "case setup {operation}: expected the delete to be served, got {} body {}",
        deleted.status, deleted.body
    );
}

/// The `<member>.member.N` selectors naming `values`, in the order given.
fn selection(member: &str, values: &[String]) -> Vec<(String, String)> {
    values
        .iter()
        .enumerate()
        .map(|(index, value)| p(&format!("{member}.member.{}", index + 1), value))
        .collect()
}

/// Call `operation` with the selectors `selectors` carries.
async fn describe(
    router: &MultiServiceRouter,
    operation: &str,
    selectors: &[(String, String)],
) -> Reply {
    let mut form = action(operation);
    form.extend_from_slice(selectors);
    call(router, &form).await
}

/// A well-formed load-balancer ARN of `family` that nothing created: the form this service
/// writes (`loadbalancer/<type code>/<name>/<16 hex id>`) over this emulator's own account
/// and the Region the request addresses, so the only thing missing is the resource it names.
fn absent_load_balancer_arn(family: &str, name: &str) -> String {
    format!(
        "arn:aws:elasticloadbalancing:{}:{}:loadbalancer/{family}/{name}/0123456789abcdef",
        crate::provisioning_loop::REGION,
        crate::provisioning_loop::account()
    )
}

/// A well-formed target-group ARN that nothing created, in the form this service writes
/// (`targetgroup/<name>/<16 hex id>`).
fn absent_target_group_arn(name: &str) -> String {
    format!(
        "arn:aws:elasticloadbalancing:{}:{}:targetgroup/{name}/0123456789abcdef",
        crate::provisioning_loop::REGION,
        crate::provisioning_loop::account()
    )
}

/// Assert that `operation` selected by `selectors` is refused with exactly `code` under
/// [`REFUSED_STATUS`] and states exactly `expected`.
///
/// The whole sentence is compared, against a constant this suite spells out itself, which is
/// what makes every row an assertion that the refusal carries NO value of the request: a
/// sentence carrying an identifier, a name, the Region or the account id is not equal to it.
async fn assert_fixed_sentence(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    selectors: &[(String, String)],
    code: &str,
    expected: &str,
) {
    let reply = describe(router, operation, selectors).await;
    assert_eq!(
        (reply.status, reply.error_code().as_str()),
        (REFUSED_STATUS, code),
        "case {case:?}: expected {REFUSED_STATUS} {code}, got {} body {}",
        reply.status,
        reply.body
    );
    let stated = reply
        .text("Message")
        .map(|text| unescaped(&text))
        .unwrap_or_else(|| panic!("case {case:?}: no message in {}", reply.body));
    assert_eq!(
        stated, expected,
        "case {case:?}: expected {expected:?}, got {stated:?}"
    );
}

/// RULE, on the load-balancer read: every selection by `LoadBalancerArns` that resolves no
/// load balancer is refused with the one collection-level sentence, naming nothing of the
/// request.
#[tokio::test]
async fn a_load_balancer_arn_selection_states_one_fixed_sentence() {
    let router = router();

    // One load balancer the account holds, so a row can put an ARN that resolves beside one
    // that does not, and one it DELETES, so a row can ask about a resource that existed.
    let held_name = "fixed-sentence-held";
    let held = create_load_balancer(&router, held_name).await;
    let gone_name = "fixed-sentence-gone";
    let gone = create_load_balancer(&router, gone_name).await;
    delete(&router, "DeleteLoadBalancer", "LoadBalancerArn", &gone).await;

    let never = absent_load_balancer_arn("app", "fixed-sentence-never");
    // The widest selection one call may ask about, with one ARN that resolves at its head.
    let mut widest: Vec<String> = (0..IDENTIFIERS_PER_CALL)
        .map(|index| absent_load_balancer_arn("net", &format!("fixed-sentence-{index:02}")))
        .collect();
    widest[0] = held.clone();

    let rows: Vec<(&str, Vec<String>)> = vec![
        ("one ARN nothing ever held", vec![never.clone()]),
        ("that ARN twice over", vec![never.clone(), never.clone()]),
        (
            "an ARN of a load balancer that was deleted",
            vec![gone.clone()],
        ),
        (
            "a deleted load balancer's ARN behind one the account holds",
            vec![held.clone(), gone.clone()],
        ),
        (
            "a network-family ARN nothing ever held",
            vec![absent_load_balancer_arn("net", "fixed-sentence-net")],
        ),
        (
            "a gateway-family ARN nothing ever held",
            vec![absent_load_balancer_arn("gwy", "fixed-sentence-gwy")],
        ),
        (
            "an absent ARN among the widest selection one call may ask about",
            widest,
        ),
    ];

    for (case, arns) in rows {
        assert_fixed_sentence(
            &router,
            case,
            "DescribeLoadBalancers",
            &selection("LoadBalancerArns", &arns),
            LOAD_BALANCER_NOT_FOUND,
            LOAD_BALANCERS_NOT_FOUND,
        )
        .await;
    }

    // The control: the read still reports the load balancer the account does hold, so what
    // the rows pin is a missing resource rather than a read that refuses everything.
    let served = describe(
        &router,
        "DescribeLoadBalancers",
        &selection("LoadBalancerArns", std::slice::from_ref(&held)),
    )
    .await;
    assert_eq!(
        (served.status, served.text("LoadBalancerArn").as_deref()),
        (200, Some(held.as_str())),
        "case the load balancer the account holds: expected it to be reported, got body {}",
        served.body
    );
}

/// RULE, on the target-group read: every selection it resolves no target group for is
/// refused with the one collection-level sentence — under EITHER of its identifier-list
/// selectors, `TargetGroupArns` and `Names` — naming nothing of the request.
#[tokio::test]
async fn a_target_group_selection_states_one_fixed_sentence_under_either_selector() {
    let router = router();

    let held_name = "fixed-sentence-held-tg";
    let held = create_target_group(&router, held_name).await;
    let gone_name = "fixed-sentence-gone-tg";
    let gone = create_target_group(&router, gone_name).await;
    delete(&router, "DeleteTargetGroup", "TargetGroupArn", &gone).await;

    let never = absent_target_group_arn("fixed-sentence-never-tg");
    let mut widest: Vec<String> = (0..IDENTIFIERS_PER_CALL)
        .map(|index| absent_target_group_arn(&format!("fixed-sentence-tg-{index:02}")))
        .collect();
    widest[0] = held.clone();

    // `(selector, case, identifiers)`: the ARN selector and the NAME selector of the same
    // read, each over the same shape of selection.
    let rows: Vec<(&str, &str, Vec<String>)> = vec![
        (
            "TargetGroupArns",
            "one ARN nothing ever held",
            vec![never.clone()],
        ),
        (
            "TargetGroupArns",
            "that ARN twice over",
            vec![never.clone(), never.clone()],
        ),
        (
            "TargetGroupArns",
            "the ARN of a target group that was deleted",
            vec![gone.clone()],
        ),
        (
            "TargetGroupArns",
            "a deleted target group's ARN behind one the account holds",
            vec![held.clone(), gone.clone()],
        ),
        (
            "TargetGroupArns",
            "an absent ARN among the widest selection one call may ask about",
            widest,
        ),
        (
            "Names",
            "one name nothing ever held",
            vec!["fixed-sentence-no-such".to_string()],
        ),
        (
            "Names",
            "two names nothing ever held",
            vec![
                "fixed-sentence-no-such".to_string(),
                "fixed-sentence-nor-this".to_string(),
            ],
        ),
        (
            "Names",
            "the name of a target group that was deleted",
            vec![gone_name.to_string()],
        ),
        (
            "Names",
            "a deleted target group's name behind one the account holds",
            vec![held_name.to_string(), gone_name.to_string()],
        ),
    ];

    for (selector, case, identifiers) in rows {
        let case = format!("{selector}: {case}");
        assert_fixed_sentence(
            &router,
            &case,
            "DescribeTargetGroups",
            &selection(selector, &identifiers),
            TARGET_GROUP_NOT_FOUND,
            TARGET_GROUPS_NOT_FOUND,
        )
        .await;
    }

    // The control, under both selectors: the target group the account holds is still
    // reported, by ARN and by name.
    let controls = [
        ("TargetGroupArns", held.clone()),
        ("Names", held_name.to_string()),
    ];
    for (selector, value) in controls {
        let served = describe(
            &router,
            "DescribeTargetGroups",
            &selection(selector, std::slice::from_ref(&value)),
        )
        .await;
        assert_eq!(
            (served.status, served.text("TargetGroupArn").as_deref()),
            (200, Some(held.as_str())),
            "case {selector}: the target group the account holds: expected it to be reported, \
             got body {}",
            served.body
        );
    }
}
