// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack declaring `AWS::IdentityStore::Group` and
//! `AWS::IdentityStore::GroupMembership` really creates them in the IAM Identity Center identity
//! store, and the identifier it publishes is the one that store minted.
//!
//! The rule under test: **a resource type CloudFormation publishes is PROVISIONED by calling the
//! service that owns it, so a stack declaring one reaches `CREATE_COMPLETE` only when that
//! service really holds the resource, the identifier the stack publishes (`Ref`, the type's own
//! `Fn::GetAtt` attribute, the physical id a resource listing reports) is the one that service
//! answered, a changed declaration the owning API can apply is applied IN PLACE, the owning
//! service's own refusal fails the resource, and the stack's deletion takes the resource away
//! again.** For these two types the identifier is the `ResourceId` the identity store draws —
//! `CreateGroup` and `CreateGroupMembership` take none and each answers the 8-4-4-4-12
//! hexadecimal id it assigned — so it cannot be computed from the template.
//!
//! Two crates have to agree for the rule to hold (CloudFormation submits the template, computes
//! the stand-in identifier and makes the calls; the identity store serves them and holds the
//! group and the membership), so the suite lives here: a crate-local test can only ever see one
//! side of it.
//!
//! The rows differ along what the rule generalises over: the Region deployed in, the resources'
//! logical ids, whether the body declares a group alone or a group with the membership that reads
//! its minted id, whether the group's optional `Description` is stated, which readers
//! the outputs publish the identifier through (`Ref`, `Fn::GetAtt`, `Fn::Sub`), and the template
//! spelling (JSON with long-form intrinsics, YAML with the short-form tags).
//!
//! Nothing here is asserted about elapsed time: what is waited for is the stack reaching a
//! TERMINAL status, looked at again until it does ([`settled_stack`]).
//!
//! The awsQuery form encoder and the XML readers are the test crate's own
//! ([`crate::query_wire`]), not another copy.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{
    blocks_of, element, elements, form_encode, is_minted_uuid, opt_element, outputs_of,
    physical_ids_of,
};

/// How long a wait for a stack to reach a TERMINAL status may run before the suite calls it a
/// failure. What is waited for is the CONDITION — the stack out of its `_IN_PROGRESS` statuses —
/// and the deadline is only a safety net so a wait that will never be satisfied still ends. It
/// is far above every clock-owed span involved, so a loaded host cannot decide the outcome.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait between two looks at a condition that is not satisfied yet.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The identity store's signing name and the `X-Amz-Target` prefix of its awsJson1_1
/// operations (that model's `sigv4Name: identitystore` and service shape `AWSIdentityStore`).
const IDENTITYSTORE: &str = "identitystore";
const IDENTITYSTORE_TARGET_PREFIX: &str = "AWSIdentityStore";

/// The identity store every row addresses: the one an emulator with no Identity Center instance
/// reports, which is where a client reads the id of the store it has.
const STORE: &str =
    service_com_amazonaws_identitystore_awsidentitystore::state::SEED_IDENTITY_STORE_ID;

/// The two type names a template spells, as CloudFormation's resource specification publishes
/// them.
const GROUP_TYPE: &str = "AWS::IdentityStore::Group";
const MEMBERSHIP_TYPE: &str = "AWS::IdentityStore::GroupMembership";

/// Whether `identifier` has the form the identity store's own `ResourceId` fixes: an 8-4-4-4-12
/// hexadecimal value, which no `<stack>-<logical-id>-<suffix>` name CloudFormation generates can
/// be ([`is_minted_uuid`] is the one reading of that form).
fn is_resource_id(identifier: &str) -> bool {
    is_minted_uuid(identifier)
}

/// The physical resource id one of these resources carries: the identifier the store minted and
/// the store it was minted in, joined as CloudFormation joins the parts of a COMPOSITE primary
/// identifier — every call of that API on one takes the store beside the resource's own id, so
/// that id names no resource on its own.
fn identity(identifier: &str, store: &str) -> String {
    format!(
        "{identifier}{}{store}",
        service_com_amazonaws_cloudformation_cloudformation::state::template::COMPOSITE_IDENTITY_SEPARATOR
    )
}

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callbacks CloudFormation makes sign their requests either way (the
/// credential scope is what routes them).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_identitystore_awsidentitystore::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`, which is
/// what routes the request and what each handler reads its Region from.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire, signed for `region`.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(String, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// [`cloudformation`] for a call whose only member is the stack it addresses.
async fn on_stack(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    stack_name: &str,
) -> (u16, String) {
    cloudformation(
        router,
        region,
        action,
        &[("StackName".to_string(), stack_name.to_string())],
    )
    .await
}

/// Call one identity-store operation over its awsJson1_1 wire, signed for `region`.
async fn identitystore(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let payload = serde_json::to_vec(request).expect("the request body serializes");
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{IDENTITYSTORE}.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("{IDENTITYSTORE_TARGET_PREFIX}.{operation}"),
        )
        .header("authorization", authorization(IDENTITYSTORE, region))
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Create a user in the store, so a membership has a member the identity store really holds,
/// and answer the `UserId` it minted.
async fn create_user(router: &MultiServiceRouter, region: &str, user_name: &str) -> String {
    let (status, answered) = identitystore(
        router,
        region,
        "CreateUser",
        &json!({ "IdentityStoreId": STORE, "UserName": user_name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateUser({user_name}) must answer 200, got {status} with {answered}"
    );
    answered
        .get("UserId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The stack's status once it is no longer `*_IN_PROGRESS`, with the `DescribeStacks` answer it
/// was read from: looked at again until it settles or [`TERMINAL_DEADLINE`] passes, so what the
/// suite waits for is the CONDITION rather than a span of the host's clock.
async fn settled_stack(
    router: &MultiServiceRouter,
    region: &str,
    stack_name: &str,
) -> (String, String) {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, described) = on_stack(router, region, "DescribeStacks", stack_name).await;
        assert_eq!(
            status, 200,
            "DescribeStacks({stack_name}) must answer 200, got {status} with body {described}"
        );
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") || Instant::now() >= deadline {
            return (reached, described);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The same wait for a stack being DELETED, which ends with the stack gone: a `DescribeStacks`
/// naming a stack by NAME stops resolving one that was deleted, which is the condition this
/// waits for — or a terminal status that is not a deletion in progress, which the caller then
/// judges.
async fn deleted_stack(router: &MultiServiceRouter, region: &str, stack_name: &str) -> String {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, described) = on_stack(router, region, "DescribeStacks", stack_name).await;
        if status != 200 {
            return described;
        }
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") || Instant::now() >= deadline {
            return described;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The reason the stack's own events report for the resource at `logical_id` that FAILED: what
/// the provider answered about it, which is the one report of a refused create.
async fn failed_resource_reason(
    router: &MultiServiceRouter,
    region: &str,
    stack_name: &str,
    logical_id: &str,
) -> String {
    let (_, events) = on_stack(router, region, "DescribeStackEvents", stack_name).await;
    for member in blocks_of(&events, "member") {
        if element(member, "LogicalResourceId") != logical_id {
            continue;
        }
        if !element(member, "ResourceStatus").ends_with("_FAILED") {
            continue;
        }
        if let Some(reason) = elements(member, "ResourceStatusReason").into_iter().next() {
            return reason;
        }
    }
    String::new()
}

/// One row: a template declaring an identity-store estate, and what the row says must be read
/// back from the identity store itself.
struct Row {
    case: &'static str,
    /// The Region the row deploys in.
    region: &'static str,
    /// The stack's name.
    stack_name: &'static str,
    /// The group's logical id in the template.
    group_logical_id: &'static str,
    /// The template body, built around the `UserId` the member was created under.
    template: fn(&str) -> String,
    /// The output key whose value is the group's BARE minted id, which is what the type's one
    /// `Fn::GetAtt` attribute carries.
    attribute_output: &'static str,
    /// The output keys whose value is the group's whole IDENTITY — the minted id joined to the
    /// store — which is what `Ref` returns and what every intrinsic that reads the resource
    /// itself resolves to.
    identity_outputs: &'static [&'static str],
    /// The display name and description the declaration asks for, which the identity store must
    /// then report for the group.
    display_name: &'static str,
    description: Option<&'static str>,
    /// The membership's logical id, where the row declares one.
    membership_logical_id: Option<&'static str>,
    /// The display name the row's UPDATE asks for, which `UpdateGroup` applies in place.
    updated_display_name: &'static str,
    /// The template the update submits.
    updated_template: fn(&str) -> String,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a group alone, Ref beside Fn::GetAtt GroupId",
            region: "us-east-1",
            stack_name: "identity-store-group",
            group_logical_id: "Engineers",
            template: |_user| {
                format!(
                    r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                         "Resources": {{"Engineers": {{"Type": "{GROUP_TYPE}",
                           "Properties": {{"IdentityStoreId": "{STORE}",
                             "DisplayName": "platform-engineers",
                             "Description": "owns the delivery platform"}}}}}},
                         "Outputs": {{
                           "GroupRef": {{"Value": {{"Ref": "Engineers"}}}},
                           "GroupAtt": {{"Value": {{"Fn::GetAtt": ["Engineers", "GroupId"]}}}},
                           "GroupSub": {{"Value": {{"Fn::Sub": "${{Engineers}}"}}}}}}}}"#
                )
            },
            attribute_output: "GroupAtt",
            identity_outputs: &["GroupRef", "GroupSub"],
            display_name: "platform-engineers",
            description: Some("owns the delivery platform"),
            membership_logical_id: None,
            updated_display_name: "platform-engineering",
            updated_template: |_user| {
                format!(
                    r#"{{"Resources": {{"Engineers": {{"Type": "{GROUP_TYPE}",
                           "Properties": {{"IdentityStoreId": "{STORE}",
                             "DisplayName": "platform-engineering",
                             "Description": "owns the delivery platform"}}}}}}}}"#
                )
            },
        },
        Row {
            case: "a group with no description and the membership that reads its id",
            region: "eu-west-2",
            stack_name: "identity-store-estate",
            group_logical_id: "Reviewers",
            template: |user| {
                format!(
                    r#"{{"Resources": {{
                         "Reviewers": {{"Type": "{GROUP_TYPE}",
                           "Properties": {{"IdentityStoreId": "{STORE}",
                             "DisplayName": "security-reviewers"}}}},
                         "Seat": {{"Type": "{MEMBERSHIP_TYPE}",
                           "Properties": {{"IdentityStoreId": "{STORE}",
                             "GroupId": {{"Fn::GetAtt": ["Reviewers", "GroupId"]}},
                             "MemberId": {{"UserId": "{user}"}}}}}}}},
                       "Outputs": {{
                         "GroupAtt": {{"Value": {{"Fn::GetAtt": ["Reviewers", "GroupId"]}}}},
                         "SeatRef": {{"Value": {{"Ref": "Seat"}}}}}}}}"#
                )
            },
            attribute_output: "GroupAtt",
            identity_outputs: &[],
            display_name: "security-reviewers",
            description: None,
            membership_logical_id: Some("Seat"),
            updated_display_name: "security-review-board",
            updated_template: |user| {
                format!(
                    r#"{{"Resources": {{
                         "Reviewers": {{"Type": "{GROUP_TYPE}",
                           "Properties": {{"IdentityStoreId": "{STORE}",
                             "DisplayName": "security-review-board"}}}},
                         "Seat": {{"Type": "{MEMBERSHIP_TYPE}",
                           "Properties": {{"IdentityStoreId": "{STORE}",
                             "GroupId": {{"Fn::GetAtt": ["Reviewers", "GroupId"]}},
                             "MemberId": {{"UserId": "{user}"}}}}}}}}}}"#
                )
            },
        },
        Row {
            case: "the YAML spelling, group and membership",
            region: "ap-southeast-2",
            stack_name: "identity-store-yaml",
            group_logical_id: "Stewards",
            template: |user| {
                format!(
                    "\
Resources:
  Stewards:
    Type: {GROUP_TYPE}
    Properties:
      IdentityStoreId: {STORE}
      DisplayName: data-stewards
      Description: curates the catalogue
  Seat:
    Type: {MEMBERSHIP_TYPE}
    Properties:
      IdentityStoreId: {STORE}
      GroupId: !GetAtt Stewards.GroupId
      MemberId:
        UserId: {user}
Outputs:
  GroupAtt:
    Value: !GetAtt Stewards.GroupId
  SeatRef:
    Value: !Ref Seat
"
                )
            },
            attribute_output: "GroupAtt",
            identity_outputs: &[],
            display_name: "data-stewards",
            description: Some("curates the catalogue"),
            membership_logical_id: Some("Seat"),
            updated_display_name: "data-stewardship",
            updated_template: |user| {
                format!(
                    "\
Resources:
  Stewards:
    Type: {GROUP_TYPE}
    Properties:
      IdentityStoreId: {STORE}
      DisplayName: data-stewardship
      Description: curates the catalogue
  Seat:
    Type: {MEMBERSHIP_TYPE}
    Properties:
      IdentityStoreId: {STORE}
      GroupId: !GetAtt Stewards.GroupId
      MemberId:
        UserId: {user}
"
                )
            },
        },
    ]
}

/// Every row's estate is created in the identity store, publishes the identifiers that store
/// minted, takes a changed display name in place, and is taken away again by the stack's
/// deletion.
#[tokio::test]
async fn a_declared_identity_store_estate_round_trips_through_the_identity_store() {
    for row in rows() {
        let case = row.case;
        let router = build_router();
        let user_id = create_user(&router, row.region, "ada").await;
        assert!(
            is_resource_id(&user_id),
            "case {case:?}: expected a minted UserId, got {user_id:?}"
        );

        let template = (row.template)(&user_id);
        let (status, created) = cloudformation(
            &router,
            row.region,
            "CreateStack",
            &[
                ("StackName".to_string(), row.stack_name.to_string()),
                ("TemplateBody".to_string(), template),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateStack to answer 200, got {status} with {created}"
        );

        let (reached, described) = settled_stack(&router, row.region, row.stack_name).await;
        assert_eq!(
            reached, "CREATE_COMPLETE",
            "case {case:?}: expected the stack to complete, got {reached:?} with {described}"
        );

        // The identifier the stack publishes is the one the identity store minted: the type's
        // own attribute carries the BARE id, and every reader of the resource itself carries
        // the identity that id and the store it lives in make.
        let outputs = outputs_of(&described);
        let group_id = outputs
            .get(row.attribute_output)
            .cloned()
            .unwrap_or_default();
        assert!(
            is_resource_id(&group_id),
            "case {case:?}: expected the published identifier to be a minted ResourceId, got \
             {group_id:?} in {outputs:?}"
        );
        let group_identity = identity(&group_id, STORE);
        for reader in row.identity_outputs {
            assert_eq!(
                outputs.get(*reader).map(String::as_str),
                Some(group_identity.as_str()),
                "case {case:?}: expected {reader:?} to carry {group_identity:?}, got {outputs:?}"
            );
        }

        // And that identity is the physical id the resource listing reports for the group.
        let (_, resources) =
            on_stack(&router, row.region, "DescribeStackResources", row.stack_name).await;
        let physical = physical_ids_of(&resources);
        assert_eq!(
            physical.get(row.group_logical_id).map(String::as_str),
            Some(group_identity.as_str()),
            "case {case:?}: expected the group's physical id to be {group_identity:?}, got \
             {physical:?}"
        );

        // The identity store really holds the group, with what the declaration asked for.
        let (status, group) = identitystore(
            &router,
            row.region,
            "DescribeGroup",
            &json!({ "IdentityStoreId": STORE, "GroupId": group_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeGroup({group_id}) to answer 200, got {status} with \
             {group}"
        );
        assert_eq!(
            group.get("DisplayName").and_then(Value::as_str),
            Some(row.display_name),
            "case {case:?}: expected the declared display name, got {group}"
        );
        assert_eq!(
            group.get("Description").and_then(Value::as_str),
            row.description,
            "case {case:?}: expected the declared description, got {group}"
        );

        // And the membership, where the row declares one: the group it names is the one the
        // same stack created, and the member is the user the declaration named.
        if let Some(logical_id) = row.membership_logical_id {
            let membership_identity = physical.get(logical_id).cloned().unwrap_or_default();
            let membership_id = membership_identity
                .split('|')
                .next()
                .unwrap_or_default()
                .to_string();
            assert_eq!(
                membership_identity,
                identity(&membership_id, STORE),
                "case {case:?}: expected the membership's physical id to be its minted id and \
                 the store, got {membership_identity:?}"
            );
            assert!(
                is_resource_id(&membership_id),
                "case {case:?}: expected a minted MembershipId, got {membership_id:?} in \
                 {physical:?}"
            );
            assert_eq!(
                outputs.get("SeatRef").map(String::as_str),
                Some(membership_identity.as_str()),
                "case {case:?}: expected the membership's Ref to carry its identity, got \
                 {outputs:?}"
            );
            let (status, membership) = identitystore(
                &router,
                row.region,
                "DescribeGroupMembership",
                &json!({ "IdentityStoreId": STORE, "MembershipId": membership_id }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected DescribeGroupMembership({membership_id}) to answer 200, \
                 got {status} with {membership}"
            );
            assert_eq!(
                membership.get("GroupId").and_then(Value::as_str),
                Some(group_id.as_str()),
                "case {case:?}: expected the membership to name the stack's group, got \
                 {membership}"
            );
            assert_eq!(
                membership
                    .get("MemberId")
                    .and_then(|member| member.get("UserId"))
                    .and_then(Value::as_str),
                Some(user_id.as_str()),
                "case {case:?}: expected the declared member, got {membership}"
            );
        }

        // A changed display name is applied IN PLACE: the group keeps the identifier that store
        // minted, and the store reports the new name.
        let (status, updated) = cloudformation(
            &router,
            row.region,
            "UpdateStack",
            &[
                ("StackName".to_string(), row.stack_name.to_string()),
                (
                    "TemplateBody".to_string(),
                    (row.updated_template)(&user_id),
                ),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateStack to answer 200, got {status} with {updated}"
        );
        let (reached, described) = settled_stack(&router, row.region, row.stack_name).await;
        assert_eq!(
            reached, "UPDATE_COMPLETE",
            "case {case:?}: expected the update to complete, got {reached:?} with {described}"
        );
        let (_, resources) =
            on_stack(&router, row.region, "DescribeStackResources", row.stack_name).await;
        assert_eq!(
            physical_ids_of(&resources)
                .get(row.group_logical_id)
                .map(String::as_str),
            Some(group_identity.as_str()),
            "case {case:?}: expected the group to keep {group_identity:?} across the update, got \
             {}",
            resources
        );
        let (_, group) = identitystore(
            &router,
            row.region,
            "DescribeGroup",
            &json!({ "IdentityStoreId": STORE, "GroupId": group_id }),
        )
        .await;
        assert_eq!(
            group.get("DisplayName").and_then(Value::as_str),
            Some(row.updated_display_name),
            "case {case:?}: expected the updated display name, got {group}"
        );

        // The stack's deletion takes the estate away again.
        let (status, deleting) = on_stack(&router, row.region, "DeleteStack", row.stack_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteStack to answer 200, got {status} with {deleting}"
        );
        deleted_stack(&router, row.region, row.stack_name).await;
        let (status, gone) = identitystore(
            &router,
            row.region,
            "DescribeGroup",
            &json!({ "IdentityStoreId": STORE, "GroupId": group_id }),
        )
        .await;
        assert_ne!(
            status, 200,
            "case {case:?}: expected the identity store to hold no group {group_id} after the \
             stack's deletion, it answered {gone}"
        );
        assert_eq!(
            gone.get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .rsplit('#')
                .next(),
            Some("ResourceNotFoundException"),
            "case {case:?}: expected the modelled not-found for a deleted group, got {gone}"
        );
    }
}

/// A display name the identity store already holds a group under is that service's own refusal,
/// so the stack's resource FAILS and the group that already exists is left exactly as it was —
/// and the API still refuses a duplicate of the name a stack deployed.
#[tokio::test]
async fn a_display_name_the_store_already_holds_fails_the_declared_group() {
    let region = "us-west-2";
    let router = build_router();
    let display_name = "already-taken";

    // A group a client created through the API itself.
    let (status, created) = identitystore(
        &router,
        region,
        "CreateGroup",
        &json!({ "IdentityStoreId": STORE, "DisplayName": display_name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateGroup({display_name}) must answer 200, got {status} with {created}"
    );
    let existing = created
        .get("GroupId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    // A stack declaring a group under the same display name: the identity store refuses the
    // create, so the stack cannot complete.
    let template = format!(
        r#"{{"Resources": {{"Clash": {{"Type": "{GROUP_TYPE}",
             "Properties": {{"IdentityStoreId": "{STORE}",
               "DisplayName": "{display_name}"}}}}}}}}"#
    );
    let (status, submitted) = cloudformation(
        &router,
        region,
        "CreateStack",
        &[
            ("StackName".to_string(), "identity-store-clash".to_string()),
            ("TemplateBody".to_string(), template),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected CreateStack to answer 200, got {status} with {submitted}"
    );
    let (reached, described) = settled_stack(&router, region, "identity-store-clash").await;
    assert_ne!(
        reached, "CREATE_COMPLETE",
        "expected the stack not to complete over a refused group, got {described}"
    );

    // The failed resource reports what the PROVIDER answered: a uniqueness claim the store
    // already holds is a resource that ALREADY EXISTS, so the provider's sentence names the
    // type it was asked to create and carries that service's own exception in its identifier
    // slot, under the already-exists class.
    let reason = failed_resource_reason(&router, region, "identity-store-clash", "Clash").await;
    assert!(
        reason.contains(&format!(
            "Resource of type '{GROUP_TYPE}' with identifier '"
        )) && reason.contains("' already exists."),
        "expected the provider's already-exists sentence about the type, got {reason:?}"
    );
    assert!(
        reason.contains("HandlerErrorCode: AlreadyExists"),
        "expected the refusal under the already-exists class, got {reason:?}"
    );
    assert!(
        reason.contains("(Service: Identitystore, Status Code: ")
            && reason.contains(") (SDK Attempt Count: "),
        "expected the SDK diagnostic of the refused call, got {reason:?}"
    );

    // The group that already existed is untouched, and the API still refuses a second group
    // under its name.
    let (status, group) = identitystore(
        &router,
        region,
        "DescribeGroup",
        &json!({ "IdentityStoreId": STORE, "GroupId": existing }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the pre-existing group to be untouched, got {status} with {group}"
    );
    assert_eq!(
        group.get("DisplayName").and_then(Value::as_str),
        Some(display_name),
        "expected the pre-existing group to keep its display name, got {group}"
    );
    let (status, refused) = identitystore(
        &router,
        region,
        "CreateGroup",
        &json!({ "IdentityStoreId": STORE, "DisplayName": display_name }),
    )
    .await;
    assert_ne!(
        status, 200,
        "expected a duplicate display name to stay refused, it answered {refused}"
    );
}
