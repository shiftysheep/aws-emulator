// SPDX-License-Identifier: CC0-1.0

//! How this service CLASSIFIES the `ValidationException`s it answers, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! THE RULE UNDER TEST: a request this service refuses because of the VALUES of the
//! request's own members is answered with `ValidationException` whose `@required` `reason`
//! is `FIELD_VALIDATION_FAILED` and whose `fieldList` names the members of the rule it was
//! refused on — wherever the request carried the refused value, in its body or outside it —
//! a request is judged rule by rule and answered at the first rule it breaks,
//! because it is refused before anything is written — one
//! classification for every such refusal, whether the rule is stated on a single member or
//! across a pair of them, so a client that branches on `reason` reads the same answer from
//! all of them. `OTHER` is left for a failure no request member is answerable for.
//!
//! The tables span what the rule generalises over: the operation (the create, the two
//! updates, the tagging write, a paginated read and every operation carrying a path label
//! whose own pattern the request broke), the KIND of rule broken (two
//! instructions that cannot both be applied, a member another member's value requires, a
//! member admitted only with another member's value, a member whose own bound is exceeded,
//! a resource identifier of the wrong form, a resume point never issued and a value outside
//! the pattern its member declares), WHICH members a refusal names, and how many of them it
//! names.
//!
//! It is a CHILD module of `workspace_refusal_messages` rather than a suite of its own
//! because this crate still declares each suite by hand in `tests/all.rs`, which a fix may
//! not edit; a module declared from a declared suite needs no entry there, and keeps the
//! same place once the crate adopts the `automod` layout. It shares that suite's
//! `emulator`, `call` and `Answer`, so a refusal is read the same way here as there.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::{
    active_workspace, at, call, create, describe, emulator, service_managed_create, update,
    workspace_of, workspace_operations, Answer, CUSTOMER_MANAGED, WORKSPACE_ID_PATTERN,
};

/// The `ValidationExceptionReason` value this service states for a refusal of a request
/// member's value, beside that shape's whole value set. Source:
/// `smithy_query(query="shape", shape="ValidationException,ValidationExceptionReason")` —
/// `reason` is `@required` and targets `ValidationExceptionReason`, whose `values` are
/// `["UNKNOWN_OPERATION", "CANNOT_PARSE", "FIELD_VALIDATION_FAILED", "OTHER"]`. Spelled
/// out here so a `reason` outside the modelled set fails too.
const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";
const VALIDATION_EXCEPTION_REASONS: [&str; 4] = [
    "UNKNOWN_OPERATION",
    "CANNOT_PARSE",
    "FIELD_VALIDATION_FAILED",
    "OTHER",
];

/// A `VpcConfiguration` the model admits: `securityGroupIds` (`@length(min: 1, max: 5)`)
/// and `subnetIds` (`@length(min: 2, max: 6)`), both `@required`. Source:
/// `smithy_query(query="shape", shape="VpcConfiguration")`.
fn vpc_configuration() -> Value {
    json!({
        "securityGroupIds": ["sg-0a1b2c3d4e5f60718"],
        "subnetIds": ["subnet-0a1b2c3d4e5f60718", "subnet-1b2c3d4e5f6071829"],
    })
}

/// A `NetworkAccessConfiguration` the model admits: `prefixListIds` and `vpceIds`, both
/// `@required`, either of which "you can pass in an empty array of strings" for. Source:
/// `smithy_query(query="shape", shape="NetworkAccessConfiguration")`.
fn network_access_control(empty: bool) -> Value {
    if empty {
        json!({"prefixListIds": [], "vpceIds": []})
    } else {
        json!({"prefixListIds": ["pl-1a2b3c4d"], "vpceIds": ["vpce-01a2b3c4d5e6f7089"]})
    }
}

/// The `fieldList` entries an answer carries, as `(name, message)` rows.
fn field_list(answer: &Answer) -> Vec<(String, String)> {
    answer.body["fieldList"]
        .as_array()
        .map(|fields| {
            fields
                .iter()
                .map(|field| {
                    let at = |member: &str| field[member].as_str().unwrap_or_default().to_string();
                    (at("name"), at("message"))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Assert that `answer` is this service's refusal of the member values a request carried:
/// the status and code the model gives the shape, a `reason` of `FIELD_VALIDATION_FAILED`
/// out of the modelled set, and a `fieldList` naming exactly `members`, each with a
/// message of its own.
fn assert_field_validation_failure(case: &str, answer: &Answer, members: &[&str]) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {:?}",
        answer.body
    );
    assert!(
        !answer.message().is_empty(),
        "case {case:?}: message is a required member of the shape, got {:?}",
        answer.body
    );
    let reason = answer.body["reason"].as_str().unwrap_or_default();
    assert!(
        VALIDATION_EXCEPTION_REASONS.contains(&reason),
        "case {case:?}: reason must be a modelled ValidationExceptionReason, got {reason:?}"
    );
    assert_eq!(
        reason, FIELD_VALIDATION_FAILED,
        "case {case:?}: a refusal of the request's member values is \
         {FIELD_VALIDATION_FAILED}, got {reason:?}"
    );
    let fields = field_list(answer);
    let named: Vec<&str> = fields.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        named, members,
        "case {case:?}: the refusal must name the members at fault, got {fields:?}"
    );
    assert!(
        fields.iter().all(|(_, message)| !message.is_empty()),
        "case {case:?}: every named member must carry its own message, got {fields:?}"
    );
}

/// THE RULE on `UpdateWorkspace`, the operation that raises both kinds of refusal: every
/// request it refuses over its own member values is classified the same way and names the
/// members at fault — the pairs that cannot both be applied among them — and writes
/// nothing.
#[tokio::test]
async fn update_workspace_classifies_every_member_refusal_the_same_way() {
    // (case, the update sent, the members the refusal must name)
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "vpcConfiguration set and removed in one request",
            json!({"vpcConfiguration": vpc_configuration(), "removeVpcConfiguration": true}),
            vec!["vpcConfiguration", "removeVpcConfiguration"],
        ),
        (
            "the same pair, beside a member no rule mentions",
            json!({
                "vpcConfiguration": vpc_configuration(),
                "removeVpcConfiguration": true,
                "workspaceDescription": "both instructions at once",
            }),
            vec!["vpcConfiguration", "removeVpcConfiguration"],
        ),
        (
            "networkAccessControl set and removed in one request",
            json!({
                "networkAccessControl": network_access_control(false),
                "removeNetworkAccessConfiguration": true,
            }),
            vec!["networkAccessControl", "removeNetworkAccessConfiguration"],
        ),
        (
            "the same pair, with a configuration that allows nothing",
            json!({
                "networkAccessControl": network_access_control(true),
                "removeNetworkAccessConfiguration": true,
            }),
            vec!["networkAccessControl", "removeNetworkAccessConfiguration"],
        ),
        (
            // Judged rule by rule: the request is answered at the first rule it breaks, so
            // the field list names that rule's pair rather than every pair in the request.
            "both pairs set and removed in one request",
            json!({
                "vpcConfiguration": vpc_configuration(),
                "removeVpcConfiguration": true,
                "networkAccessControl": network_access_control(false),
                "removeNetworkAccessConfiguration": true,
            }),
            vec!["vpcConfiguration", "removeVpcConfiguration"],
        ),
        (
            "accountAccessType ORGANIZATION against a workspace holding no organizational units",
            json!({"accountAccessType": "ORGANIZATION"}),
            vec!["workspaceOrganizationalUnits"],
        ),
        (
            "permissionType CUSTOMER_MANAGED with no role named in that request",
            json!({"permissionType": CUSTOMER_MANAGED}),
            vec!["workspaceRoleArn"],
        ),
    ];

    let router = emulator();
    // One fixture serves every case: a refused update writes nothing, so the workspace is
    // still the settled, service-managed record holding no role, no organizational units
    // and no VPC or network configuration when the next case is sent.
    let id = active_workspace(&router, service_managed_create()).await;
    let before = workspace_of(&describe(&router, &id).await);

    for (case, patch, members) in cases {
        let refused = update(&router, &id, patch).await;
        assert_field_validation_failure(case, &refused, &members);

        let after = workspace_of(&describe(&router, &id).await);
        assert_eq!(
            before, after,
            "case {case:?}: a refused update must leave the stored record untouched"
        );
    }
}

/// THE RULE from the other side: each pair is refused only when BOTH instructions arrive,
/// so either member on its own is applied and read back — the refusal is a judgement about
/// the pair, not a blanket refusal of the members.
#[tokio::test]
async fn either_member_of_a_pair_on_its_own_is_applied() {
    // (case, the create's own configuration patch, the update sent, what Describe reports)
    let cases: Vec<(&str, Option<Value>, Value, &str, Value)> = vec![
        (
            "vpcConfiguration set, with no instruction to remove it",
            None,
            json!({"vpcConfiguration": vpc_configuration()}),
            "/vpcConfiguration",
            vpc_configuration(),
        ),
        (
            "vpcConfiguration set, with the removal explicitly declined",
            None,
            json!({"vpcConfiguration": vpc_configuration(), "removeVpcConfiguration": false}),
            "/vpcConfiguration",
            vpc_configuration(),
        ),
        (
            "removeVpcConfiguration on a workspace that holds one",
            Some(json!({"vpcConfiguration": vpc_configuration()})),
            json!({"removeVpcConfiguration": true}),
            "/vpcConfiguration",
            Value::Null,
        ),
        (
            "networkAccessControl set, with no instruction to remove it",
            None,
            json!({"networkAccessControl": network_access_control(false)}),
            "/networkAccessControl",
            network_access_control(false),
        ),
        (
            "removeNetworkAccessConfiguration on a workspace that holds one",
            Some(json!({"networkAccessControl": network_access_control(true)})),
            json!({"removeNetworkAccessConfiguration": true}),
            "/networkAccessControl",
            Value::Null,
        ),
    ];

    let router = emulator();
    for (case, stored, patch, pointer, expected) in cases {
        let mut creation = service_managed_create();
        if let Some(extra) = stored {
            for (member, value) in extra.as_object().expect("the fixture patch is an object") {
                creation[member] = value.clone();
            }
        }
        let id = active_workspace(&router, creation).await;

        let accepted = update(&router, &id, patch).await;
        assert_eq!(
            accepted.status, 202,
            "case {case:?}: expected HTTP 202, got {} with {:?}",
            accepted.status, accepted.body
        );
        let reported = workspace_of(&describe(&router, &id).await);
        let actual = at(&reported, pointer);
        assert_eq!(
            actual, expected,
            "case {case:?}: {pointer} expected {expected:?}, got {actual:?}"
        );
    }
}

/// The versions `ListVersions` publishes, oldest first, read from the service itself: this
/// suite takes the catalogue as given and only needs two versions apart to ask for a
/// downgrade.
async fn published_versions(router: &MultiServiceRouter) -> Vec<String> {
    let answer = call(router, "GET", "/versions", None).await;
    assert_eq!(
        answer.status, 200,
        "ListVersions must publish its catalogue, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["grafanaVersions"]
        .as_array()
        .unwrap_or_else(|| panic!("ListVersions must answer a version list: {:?}", answer.body))
        .iter()
        .map(|version| version.as_str().unwrap_or_default().to_string())
        .collect()
}

/// THE RULE across the service: every operation that refuses the values a request carried
/// classifies the refusal the same way `UpdateWorkspace` does, whichever member is at
/// fault.
#[tokio::test]
async fn every_operation_that_refuses_a_member_value_states_the_same_reason() {
    let router = emulator();

    // The create states the same cross-member rule about organizational units.
    let refused = create(
        &router,
        json!({
            "accountAccessType": "ORGANIZATION",
            "permissionType": "SERVICE_MANAGED",
            "authenticationProviders": ["AWS_SSO"],
        }),
    )
    .await;
    assert_field_validation_failure(
        "CreateWorkspace with ORGANIZATION and no organizational units",
        &refused,
        &["workspaceOrganizationalUnits"],
    );

    // A member whose own modelled bound is exceeded: `TagKey` is `@length(min: 1)`, so an
    // empty key is outside it.
    let mut with_a_bad_tag = service_managed_create();
    with_a_bad_tag["tags"] = json!({"": "dev"});
    let refused = create(&router, with_a_bad_tag).await;
    assert_field_validation_failure(
        "CreateWorkspace with a tag key outside TagKey's own bound",
        &refused,
        &["tags"],
    );

    // A `resourceArn` naming no resource this service tags is NOT among the rows: the tag
    // plane in front of those three operations refuses such a value in its own bad-request
    // class rather than in this service's modelled `ValidationException`
    // (`crate::state::tagging_refusal`), so it is no row of this table.

    // A resume point no read of this service issued.
    let refused = call(&router, "GET", "/versions?nextToken=not-a-token", None).await;
    assert_field_validation_failure(
        "ListVersions resuming at a token it never issued",
        &refused,
        &["nextToken"],
    );

    // The configuration update's own rule: the version member upgrades only.
    let published = published_versions(&router).await;
    assert!(
        published.len() >= 2,
        "a downgrade can only be asked for when the catalogue publishes two versions or \
         more, got {published:?}"
    );
    let oldest = published.first().expect("the catalogue is not empty").clone();
    let newest = published.last().expect("the catalogue is not empty").clone();
    let mut at_the_newest_version = service_managed_create();
    at_the_newest_version["grafanaVersion"] = json!(newest);
    let id = active_workspace(&router, at_the_newest_version).await;
    let refused = call(
        &router,
        "PUT",
        &format!("/workspaces/{id}/configuration"),
        Some(json!({"configuration": "{}", "grafanaVersion": oldest})),
    )
    .await;
    assert_field_validation_failure(
        "UpdateWorkspaceConfiguration asking for an earlier version than the workspace runs",
        &refused,
        &["grafanaVersion"],
    );
}

/// THE RULE on the OTHER half of a request: a value the request carries OUTSIDE its body — a
/// path label whose own `@pattern` the value is outside of — is a refusal of a request
/// member's value just as much as one a handler raises, so it is answered in the same
/// modelled shape, carrying the same `reason` and a `fieldList` naming that member, and not
/// in an error code and a message alone.
///
/// The rows differ along what the rule generalises over: the operation the request addressed
/// (every implemented one that carries a `workspaceId` in its URI, across all four HTTP
/// methods this service uses) and the WAY the value fails the pattern (the prefix, the length
/// on either side, the character class, the case and punctuation inside the value).
#[tokio::test]
async fn a_value_refused_outside_the_body_states_the_same_reason() {
    // (case, the value sent) — the ways a value fails `^g-[0-9a-f]{10}$`.
    let malformed: [(&str, &str); 8] = [
        ("no g- prefix at all", "not-a-valid-workspace-id"),
        ("the prefix but no hex digits", "g-"),
        ("one hex digit too few", "g-012345678"),
        ("one hex digit too many", "g-0123456789a"),
        ("hex digits out of range", "g-0123456xyz"),
        (
            "upper-case hex digits, which the pattern does not admit",
            "g-ABCDEF0123",
        ),
        ("a different prefix", "w-0123456789"),
        ("punctuation inside the id", "g-01234.6789"),
    ];
    let expected = format!("The workspaceId should satisfy the pattern {WORKSPACE_ID_PATTERN}.");

    let router = emulator();
    for (how, id) in malformed {
        for (operation, method, suffix, body) in workspace_operations() {
            let case = format!("{operation} with {how}");
            let answer = call(
                &router,
                method,
                &format!("/workspaces/{id}{suffix}"),
                body.clone(),
            )
            .await;
            assert_field_validation_failure(&case, &answer, &["workspaceId"]);
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                answer.message()
            );
            assert!(
                // A value that is itself a fragment of the answer (the `g-` prefix the
                // pattern spells) is no evidence either way; every other one would be.
                expected.contains(id) || !answer.body.to_string().contains(id),
                "case {case:?}: the refusal must not echo the rejected value, got {:?}",
                answer.body
            );
        }
    }
}
