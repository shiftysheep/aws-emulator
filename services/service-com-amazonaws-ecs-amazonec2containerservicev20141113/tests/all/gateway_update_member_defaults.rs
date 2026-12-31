// SPDX-License-Identifier: CC0-1.0

//! What an `UpdateGateway` leaves a top-level member reading when the request OMITS it — driven
//! end to end over HTTP through the same front door a client uses.
//!
//! The rule under test:
//!
//! > `UpdateGateway` is a REPLACE-style update of the members its own request shape carries: a
//! > member the request leaves out is resolved to that member's own documented value, not copied
//! > from the stored gateway. So a member the service publishes a default for goes back to that
//! > default — `deletionProtection` is "Specifies whether to enable deletion protection for the
//! > gateway" with "The default is `true`"
//! > (`smithy_query(query="doc",shape="CreateGatewayRequest",member="deletionProtection")`) — while
//! > a member whose own doc states what an omission means stands: `propagateTags`, "If you don't
//! > specify a value, the gateway's existing setting is unchanged"
//! > (`smithy_query(query="doc",shape="UpdateGatewayRequest",member="propagateTags")`).
//!
//! Every update below carries `infrastructureRoleArn`, which this surface REQUIRES of an update
//! that asks a gateway to change (the refusal an update omitting it earns is pinned by
//! [`crate::gateway_update_required_members`]), so what these cases vary is the members an update
//! may leave out.
//!
//! That is the same rule the handler already applies INSIDE a stated configuration, where
//! `maxAlbCount` and `httpDesync` go back to their own documented values and a `testTrafficRules`
//! the update does not restate is dropped — these cases pin it for the gateway's own members too,
//! and tell an OMITTED `deletionProtection` from one a request sends as `false` on purpose.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{emulator_with_ec2, gateway_arn_of, ok, poll_until, string};
use crate::express_gateway_services::infrastructure_role;

/// The terminal `GatewayStatus` of an applied update, which a client polls for.
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// `CreateGatewayRequest$deletionProtection`: "The default is `true`." The service default the
/// gateway's own protection member resolves to, whoever leaves it out.
const DEFAULT_DELETION_PROTECTION: bool = true;

/// `CreateGatewayRequest$propagateTags`: "The default is GATEWAY."
const DEFAULT_PROPAGATE_TAGS: &str = "GATEWAY";

/// The gateway `reference` names, as `DescribeGateway` reports it.
async fn described(router: &MultiServiceRouter, reference: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeGateway",
        json!({ "gateway": reference }),
        case,
    )
    .await;
    body["gateway"].clone()
}

/// The gateway once the update it was handed has been applied: the CLOCK owes that transition,
/// so this waits for the terminal status the enum documents rather than for a span.
async fn poll_update_complete(router: &MultiServiceRouter, reference: &str, case: &str) -> Value {
    poll_until(
        case,
        &format!("the gateway to reach {UPDATE_COMPLETE:?}"),
        || described(router, reference, case),
        |gateway| gateway["status"] == json!(UPDATE_COMPLETE),
    )
    .await
}

/// Create one gateway, stating `deletion_protection` and `propagate_tags` only where the row
/// names them, and hand back the ARN the create answered.
async fn create_gateway(
    router: &MultiServiceRouter,
    name: &str,
    deletion_protection: Option<bool>,
    propagate_tags: Option<&str>,
    case: &str,
) -> String {
    let mut request = json!({
        "name": name,
        "infrastructureRoleArn": infrastructure_role(),
        "configuration": { "hostSharedAlb": { "maxAlbCount": 3, "httpDesync": "defensive" } },
    });
    if let Some(protection) = deletion_protection {
        request["deletionProtection"] = json!(protection);
    }
    if let Some(propagate) = propagate_tags {
        request["propagateTags"] = json!(propagate);
    }
    let created = ok(router, "CreateGateway", request, case).await;
    gateway_arn_of(&created, name, case)
}

/// One row of the omitted-member table.
struct MemberRow {
    case: &'static str,
    name: &'static str,
    /// What the CREATE named for `deletionProtection`, `None` leaving it to the documented
    /// default.
    created_protection: Option<bool>,
    /// What the create named for `propagateTags`, `None` leaving it to the documented default.
    created_propagate_tags: Option<&'static str>,
    /// What the UPDATE names, beside the `gateway` it addresses.
    update: Value,
    /// What `deletionProtection` must read once that update has been applied.
    expected_protection: bool,
}

#[tokio::test]
async fn an_update_resolves_every_omitted_member_to_its_own_documented_value() {
    // The rows differ along what the rule generalises over: WHICH members the update names (a
    // configuration, the role, the tag propagation, the protection itself, several at once),
    // what the create left the gateway carrying, and whether the protection the update settles
    // on is the service default or a value the request sent on purpose.
    let rows = [
        MemberRow {
            case: "a configuration-only update over a gateway created unprotected",
            name: "edge",
            created_protection: Some(false),
            created_propagate_tags: None,
            update: json!({ "configuration": { "hostSharedAlb": { "httpDesync": "strictest" } } }),
            expected_protection: DEFAULT_DELETION_PROTECTION,
        },
        MemberRow {
            case: "a configuration-only update over a gateway created protected",
            name: "store_front-1",
            created_protection: Some(true),
            created_propagate_tags: None,
            update: json!({ "configuration": { "hostSharedAlb": { "maxAlbCount": 7 } } }),
            expected_protection: DEFAULT_DELETION_PROTECTION,
        },
        MemberRow {
            case: "a configuration-only update over a gateway left at the create's default",
            name: "20261220",
            created_protection: None,
            created_propagate_tags: None,
            update: json!({ "configuration": { "hostSharedAlb": {} } }),
            expected_protection: DEFAULT_DELETION_PROTECTION,
        },
        MemberRow {
            case: "a role-only update, which names no configuration at all",
            name: "role-gw",
            created_protection: Some(false),
            created_propagate_tags: None,
            update: json!({ "infrastructureRoleArn": format!("{}-two", infrastructure_role()) }),
            expected_protection: DEFAULT_DELETION_PROTECTION,
        },
        MemberRow {
            case: "a configuration-only update over a gateway that propagates no tags",
            name: "untagged-gw",
            created_protection: Some(false),
            created_propagate_tags: Some("NONE"),
            update: json!({ "configuration": { "hostSharedAlb": { "httpDesync": "monitor" } } }),
            expected_protection: DEFAULT_DELETION_PROTECTION,
        },
        MemberRow {
            case: "an update that sends the protection as false on purpose",
            name: "unprotected-gw",
            created_protection: Some(true),
            created_propagate_tags: None,
            update: json!({
                "deletionProtection": false,
                "configuration": { "hostSharedAlb": { "httpDesync": "strictest" } },
            }),
            expected_protection: false,
        },
        MemberRow {
            case: "an update that sends the protection as true on purpose",
            name: "protected-gw",
            created_protection: Some(false),
            created_propagate_tags: None,
            update: json!({ "deletionProtection": true }),
            expected_protection: true,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = emulator_with_ec2();
        let arn = create_gateway(
            &router,
            row.name,
            row.created_protection,
            row.created_propagate_tags,
            case,
        )
        .await;

        // What the create left, so what the update must not change is read off the gateway as it
        // stood rather than written here.
        let before = described(&router, row.name, case).await;
        assert_eq!(
            before["deletionProtection"],
            json!(row
                .created_protection
                .unwrap_or(DEFAULT_DELETION_PROTECTION)),
            "case {case:?}: expected the create to have stored the protection it named, got \
             {before}"
        );

        let mut request = row.update.clone();
        request["gateway"] = json!(arn);
        // The role every accepted update carries, where the row does not name one of its own.
        if request.get("infrastructureRoleArn").is_none() {
            request["infrastructureRoleArn"] = json!(infrastructure_role());
        }
        let named_role = string(&request, "infrastructureRoleArn", case);
        ok(&router, "UpdateGateway", request, case).await;
        let settled = poll_update_complete(&router, row.name, case).await;

        assert_eq!(
            settled["deletionProtection"],
            json!(row.expected_protection),
            "case {case:?}: expected deletionProtection {}, got {settled}",
            row.expected_protection
        );

        // `propagateTags` states its own omission, so it stands at whatever the gateway carried.
        assert_eq!(
            settled["propagateTags"],
            json!(row.created_propagate_tags.unwrap_or(DEFAULT_PROPAGATE_TAGS)),
            "case {case:?}: expected the tag propagation to stand, got {settled}"
        );

        // So does the role, which the gateway must carry one of and every update states: the
        // value the accepted update named.
        assert_eq!(
            settled["infrastructureRoleArn"],
            json!(named_role),
            "case {case:?}: expected infrastructureRoleArn {named_role:?}, got {settled}"
        );
    }
}

#[tokio::test]
async fn an_omitted_protection_and_one_sent_as_false_are_not_the_same_request() {
    // The two requests side by side on ONE gateway: a partial update that carries only the
    // configuration re-arms the protection, and the update that follows it, carrying the member
    // with `false`, clears it again — which is what tells a client's "leave it alone" from its
    // "turn it off", and what a teardown path has to send before the delete is let through.
    let case = "a partial update followed by an explicit one";
    let router = emulator_with_ec2();
    let name = "canary-gw";
    let test_traffic_rules = json!({
        "header": { "name": "x-canary-route", "values": ["blue", "green"] },
    });
    ok(
        &router,
        "CreateGateway",
        json!({
            "name": name,
            "infrastructureRoleArn": infrastructure_role(),
            "deletionProtection": false,
            "configuration": {
                "hostSharedAlb": {
                    "scheme": "internal",
                    "maxAlbCount": 3,
                    "httpDesync": "defensive",
                    "testTrafficRules": test_traffic_rules.clone(),
                },
            },
        }),
        case,
    )
    .await;
    let created = described(&router, name, case).await;
    assert_eq!(
        created["configuration"]["hostSharedAlb"]["testTrafficRules"],
        test_traffic_rules,
        "case {case:?}: expected the create to have stored the rules it named, got {created}"
    );
    assert_eq!(
        created["deletionProtection"],
        json!(false),
        "case {case:?}: expected the create to have stored the protection it named, got {created}"
    );

    // The partial update: the role and a configuration, and nothing else.
    ok(
        &router,
        "UpdateGateway",
        json!({
            "gateway": name,
            "infrastructureRoleArn": infrastructure_role(),
            "configuration": { "hostSharedAlb": { "httpDesync": "strictest" } },
        }),
        case,
    )
    .await;
    let settled = poll_update_complete(&router, name, case).await;
    let configuration = settled["configuration"]["hostSharedAlb"].clone();
    assert_eq!(
        configuration["httpDesync"],
        json!("strictest"),
        "case {case:?}: expected the update's desync mode, got {configuration}"
    );
    assert_eq!(
        configuration["testTrafficRules"],
        Value::Null,
        "case {case:?}: expected the rules the update did not restate to be dropped, got \
         {configuration}"
    );
    assert_eq!(
        settled["deletionProtection"],
        json!(DEFAULT_DELETION_PROTECTION),
        "case {case:?}: expected the omitted protection to read the service default, got {settled}"
    );

    // And the update that sends the member reads back exactly what it sent.
    ok(
        &router,
        "UpdateGateway",
        json!({
            "gateway": name,
            "infrastructureRoleArn": infrastructure_role(),
            "deletionProtection": false,
            "configuration": { "hostSharedAlb": { "httpDesync": "strictest" } },
        }),
        case,
    )
    .await;
    let cleared = poll_update_complete(&router, name, case).await;
    assert_eq!(
        cleared["deletionProtection"],
        json!(false),
        "case {case:?}: expected the protection the update sent, got {cleared}"
    );
}
