// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE Amazon ECS refuses a placement policy past one of its published maximums with.
//!
//! The rule under test, for the two members that say WHERE a placement may go
//! (`smithy_query(query="operation",operation="RunTask,CreateService,UpdateService")`:
//! `placementConstraints` -> `PlacementConstraints`, `placementStrategy` ->
//! `PlacementStrategies`, neither carrying a modelled `@length`):
//!
//! > **How many rules one placement may state is a maximum Amazon ECS publishes for that member,
//! > and a request past it is refused with `InvalidParameterException` (HTTP 400) and that
//! > service's own fixed sentence — `Maximum number of <the rules the member states> is <the
//! > maximum>.`** The sentence names the kind of rule and the number, and carries nothing of the
//! > list the request sent, so a caller counts its own entries against the number it names. The
//! > generic list-length sentence this API bounds a MODELLED list with never words this refusal.
//!
//! The maximums are the members' own docs
//! (`smithy_query(query="doc",shape="com.amazonaws.ecs#CreateServiceRequest",member=\
//! "placementConstraints")`: "You can specify up to 10 constraints for each task"; and
//! `member="placementStrategy"`: "You can specify a maximum of five strategy rules for each
//! service"), not values of one recorded request.
//!
//! The rows differ along what the rule generalises over: WHICH member is past its maximum, HOW
//! FAR past it the request is, WHAT the entries themselves state (a `spread`, a `random` and a
//! `binpack` rule, a `memberOf` and a `distinctInstance` constraint), and WHICH of the three
//! operations that take the members carries it. A list AT the maximum is accepted and read back,
//! so the rows above are refused for the count and not for the members themselves.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door a
//! client uses.

use serde_json::{json, Value};

use crate::ecs_wire::{create_cluster, list, ok, refusal, register_definition, service};

/// The class Amazon ECS answers a parameter it cannot act on with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The published maximums the rows sit on — the two member docs quoted in this module's header.
const MAX_CONSTRAINTS: usize = 10;
const MAX_STRATEGIES: usize = 5;

/// The cluster and the family every row places against.
const CLUSTER: &str = "policysentences";
const FAMILY: &str = "policysentencesfamily";

/// `count` placement CONSTRAINTS, alternating between the two `PlacementConstraintType` members
/// (`smithy_query(query="shape",shape="com.amazonaws.ecs#PlacementConstraintType")`: `distinctInstance`,
/// `memberOf`) so a row is not refused for what its entries state.
fn constraints(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| {
                if index % 2 == 0 {
                    json!({ "type": "memberOf", "expression": "attribute:slot == alpha" })
                } else {
                    json!({ "type": "distinctInstance" })
                }
            })
            .collect(),
    )
}

/// `count` placement STRATEGY rules, cycling through the three `PlacementStrategyType` members
/// (`smithy_query(query="shape",shape="com.amazonaws.ecs#PlacementStrategyType")`: `random`,
/// `spread`, `binpack`), each with a field its own type admits.
fn strategies(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| match index % 3 {
                0 => json!({ "type": "spread", "field": "instanceId" }),
                1 => json!({ "type": "random" }),
                _ => json!({ "type": "binpack", "field": "memory" }),
            })
            .collect(),
    )
}

/// The three operations that state a placement policy, each carrying `policy` on top of what it
/// needs of its own, named for the row they are reported under.
fn requests(revision: &str, policy: &Value, service_name: &str) -> [(&'static str, Value); 3] {
    let mut run = json!({
        "cluster": CLUSTER,
        "taskDefinition": revision,
        "launchType": "EC2",
        "count": 1,
    });
    let mut create = json!({
        "cluster": CLUSTER,
        "serviceName": service_name,
        "taskDefinition": revision,
        "desiredCount": 0,
        "launchType": "EC2",
    });
    let mut update = json!({ "cluster": CLUSTER, "service": service_name });
    for request in [&mut run, &mut create, &mut update] {
        crate::ecs_wire::with_members(request, policy.clone());
    }
    [
        ("RunTask", run),
        ("CreateService", create),
        ("UpdateService", update),
    ]
}

#[tokio::test]
async fn a_placement_policy_past_a_published_maximum_is_refused_with_that_maximums_sentence() {
    let case = "placement policy maximums";
    let router = service();
    create_cluster(&router, CLUSTER, case).await;
    let revision = register_definition(&router, FAMILY, case).await;

    // (the row, the policy the request states, the sentence it must earn) — each member one past
    // its maximum, two past it, and at twice it, so the sentence is shown to carry the published
    // maximum rather than anything of the list the request sent.
    let mut rows: Vec<(String, Value, String)> = Vec::new();
    for stated in [
        MAX_CONSTRAINTS + 1,
        MAX_CONSTRAINTS + 2,
        MAX_CONSTRAINTS * 2,
    ] {
        rows.push((
            format!("{stated} placement constraints"),
            json!({ "placementConstraints": constraints(stated) }),
            format!("Maximum number of constraints is {MAX_CONSTRAINTS}."),
        ));
    }
    for stated in [MAX_STRATEGIES + 1, MAX_STRATEGIES + 2, MAX_STRATEGIES * 2] {
        rows.push((
            format!("{stated} placement strategy rules"),
            json!({ "placementStrategy": strategies(stated) }),
            format!("Maximum number of strategies is {MAX_STRATEGIES}."),
        ));
    }
    // And a request past BOTH maximums at once: the constraints are weighed first, so that is
    // the sentence it earns.
    rows.push((
        "both members past their maximums".to_string(),
        json!({
            "placementConstraints": constraints(MAX_CONSTRAINTS + 1),
            "placementStrategy": strategies(MAX_STRATEGIES + 1),
        }),
        format!("Maximum number of constraints is {MAX_CONSTRAINTS}."),
    ));
    // A strategy past its maximum beside a policy of constraints WITHIN theirs still earns the
    // strategy sentence.
    rows.push((
        "constraints within their maximum beside too many strategy rules".to_string(),
        json!({
            "placementConstraints": constraints(MAX_CONSTRAINTS),
            "placementStrategy": strategies(MAX_STRATEGIES + 1),
        }),
        format!("Maximum number of strategies is {MAX_STRATEGIES}."),
    ));

    for (shape, policy, expected) in rows {
        for (operation, request) in requests(&revision, &policy, "policysentencesrefused") {
            let row = format!("{operation}: {shape}");
            let (code, message) = refusal(&router, operation, request, &row).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, expected.as_str()),
                "case {row:?}: expected the refusal {expected:?}, got {code} with {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_placement_policy_at_the_published_maximums_is_accepted_and_read_back() {
    let case = "placement policy at the maximums";
    let router = service();
    create_cluster(&router, CLUSTER, case).await;
    let revision = register_definition(&router, FAMILY, case).await;

    // Exactly the maximum of each member: the bound refuses the count PAST it, so this create is
    // served and the service reports back every rule it was given.
    let name = "policysentencesaccepted";
    let created = ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": name,
            "taskDefinition": revision,
            "desiredCount": 0,
            "launchType": "EC2",
            "placementConstraints": constraints(MAX_CONSTRAINTS),
            "placementStrategy": strategies(MAX_STRATEGIES),
        }),
        case,
    )
    .await;
    assert_eq!(
        list(&created["service"], "placementStrategy", case).len(),
        MAX_STRATEGIES,
        "case {case:?}: expected the create to report every strategy rule, got {created}"
    );

    let described = ok(
        &router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [name] }),
        case,
    )
    .await;
    let services = list(&described, "services", case);
    let service = services
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected the created service, got {described}"));
    assert_eq!(
        list(service, "placementStrategy", case).len(),
        MAX_STRATEGIES,
        "case {case:?}: expected the stored service to hold every strategy rule, got {described}"
    );
    assert_eq!(
        list(service, "placementConstraints", case).len(),
        MAX_CONSTRAINTS,
        "case {case:?}: expected the stored service to hold every constraint, got {described}"
    );
}
