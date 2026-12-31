// SPDX-License-Identifier: CC0-1.0

//! The members a gateway WRITE has to carry, driven end to end over the shared wire harness in
//! [`crate::ecs_wire`] — the same front door a client uses, so nothing reaches into the state
//! struct and a response that is not computed from persisted state cannot pass.
//!
//! The rules under test:
//!
//! 1. **An update states the role.** `UpdateGateway` "modifies the configuration of a gateway"
//!    and "the changes are applied to each load balancer the gateway manages", under the IAM role
//!    the gateway's infrastructure is managed as ("If you specify `infrastructureRoleArn`, you
//!    must have the `iam:PassRole` permission for that role") — so a request that asks a gateway
//!    to change and hands over no role is refused `InvalidParameterException` with the one
//!    sentence this surface publishes for that member, and the gateway keeps every value it had.
//!    The member left OUT and the member present naming NO role at all are the same refusal: in
//!    both the role Amazon ECS would act as is missing.
//! 2. **A configuration names its variant.** The `configuration` a gateway create or update
//!    carries is what settles the gateway's TYPE, and this model declares exactly one variant for
//!    it (`smithy_query(query="shape",shape="GatewayConfiguration,UpdateGatewayConfiguration")`
//!    gives `hostSharedAlb` alone) — so a `configuration` the request carries that names no
//!    variant configures no gateway Amazon ECS serves and is refused
//!    `InvalidParameterException`, naming the member path it has to carry and the one gateway
//!    type that variant configures. The rule is the MEMBER's, so it holds on the create and the
//!    update alike, and nothing is created or changed for such a request.
//!
//! The rows span what each rule generalises over: for rule 1, WHICH members the refused update
//! carries beside the gateway (a configuration, the protection, the tag propagation, several at
//! once) and HOW the role fails to name one (absent, empty, whitespace); for rule 2, the shape of
//! the `configuration` the request carries (an empty object, and an object naming a member the
//! union does not declare) at each of the two doors.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{gateway_arn_of, list, ok, refusal, service, string, with_members};
use crate::express_gateway_services::infrastructure_role;

/// The gateway every case acts on, and the configuration its create names — so a refused write
/// is shown to have left exactly these values standing.
const GATEWAY: &str = "edge";
const CREATED_DESYNC: &str = "monitor";
const CREATED_MAX_ALB_COUNT: i64 = 3;

/// The modelled error a gateway write that carries no role, and one whose configuration names no
/// variant, are both refused with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole sentence this surface publishes for an update that hands Amazon ECS no role: fixed
/// text naming the member and nothing of the request.
const ROLE_REQUIRED: &str = "infrastructureRoleArn is required and cannot be blank";

/// The whole sentence a `configuration` naming no variant earns: the member path the request has
/// to carry and the one gateway type it configures.
const VARIANT_REQUIRED: &str = "configuration.hostSharedAlb is required; HOST_SHARED_ALB is the \
                                only supported configuration type";

/// Create the gateway every case acts on, with deletion protection off so a row may turn it on,
/// and answer the ARN the create reported.
async fn create_gateway(router: &MultiServiceRouter, case: &str) -> String {
    let created = ok(
        router,
        "CreateGateway",
        json!({
            "name": GATEWAY,
            "infrastructureRoleArn": infrastructure_role(),
            "deletionProtection": false,
            "configuration": {
                "hostSharedAlb": {
                    "httpDesync": CREATED_DESYNC,
                    "maxAlbCount": CREATED_MAX_ALB_COUNT,
                },
            },
        }),
        case,
    )
    .await;
    gateway_arn_of(&created, GATEWAY, case)
}

/// The gateway as `DescribeGateway` reports it.
async fn described(router: &MultiServiceRouter, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeGateway",
        json!({ "gateway": GATEWAY }),
        case,
    )
    .await;
    body["gateway"].clone()
}

#[tokio::test]
async fn an_update_that_hands_over_no_role_is_refused_and_changes_nothing() {
    let case = "an update with no infrastructure role";
    let router = service();
    let arn = create_gateway(&router, case).await;
    let before = described(&router, case).await;

    // Each row is an update that asks the gateway to change and hands over no role: the member
    // absent, and the member present carrying no role at all.
    let rows: [(&str, Value); 6] = [
        (
            "a configuration-only update",
            json!({ "configuration": { "hostSharedAlb": { "httpDesync": "strictest" } } }),
        ),
        (
            "an update turning deletion protection on",
            json!({ "deletionProtection": true }),
        ),
        (
            "an update naming only the tag propagation",
            json!({ "propagateTags": "NONE" }),
        ),
        (
            "an update naming several members at once",
            json!({
                "deletionProtection": true,
                "propagateTags": "NONE",
                "configuration": { "hostSharedAlb": { "maxAlbCount": 9 } },
            }),
        ),
        (
            "an update carrying an empty role beside a configuration",
            json!({
                "infrastructureRoleArn": "",
                "configuration": { "hostSharedAlb": { "httpDesync": "strictest" } },
            }),
        ),
        (
            "an update carrying a role of whitespace alone",
            json!({ "infrastructureRoleArn": "   ", "deletionProtection": true }),
        ),
    ];

    for (row, update) in rows {
        let mut request = json!({ "gateway": arn.clone() });
        with_members(&mut request, update);
        let (code, message) = refusal(&router, "UpdateGateway", request, row).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, ROLE_REQUIRED),
            "case {row:?}: expected the update to be refused for the role, got {code} with \
             {message:?}"
        );

        // Nothing of the gateway moved: a refused update is not an update, so the status, the
        // protection and the configuration are the ones the create left.
        let after = described(&router, row).await;
        assert_eq!(
            after, before,
            "case {row:?}: expected the refused update to leave the gateway exactly as it was, \
             got {after}"
        );
    }

    // The control: the same update WITH a role is served, and the change it names is applied —
    // so the rows above are refused for the role and not for the members they carried.
    let answered = ok(
        &router,
        "UpdateGateway",
        json!({
            "gateway": arn,
            "infrastructureRoleArn": infrastructure_role(),
            "configuration": { "hostSharedAlb": { "httpDesync": "strictest" } },
        }),
        case,
    )
    .await;
    assert_eq!(
        string(&answered, "status", case),
        "UPDATE_IN_PROGRESS",
        "case {case:?}: expected an accepted update to report the update under way, got \
         {answered}"
    );
}

#[tokio::test]
async fn a_configuration_naming_no_variant_is_refused_at_both_doors() {
    let case = "a configuration naming no variant";
    let router = service();
    let arn = create_gateway(&router, case).await;
    let before = described(&router, case).await;

    // The rows differ along the DOOR the configuration arrives at and the shape it takes: an
    // empty object, and an object naming a member `GatewayConfiguration` does not declare.
    let rows: [(&str, &str, Value); 4] = [
        (
            "a create whose configuration is empty",
            "CreateGateway",
            json!({
                "name": "created-empty",
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": {},
            }),
        ),
        (
            "a create whose configuration names a variant the union does not declare",
            "CreateGateway",
            json!({
                "name": "created-unknown",
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": { "networkLoadBalancer": { "maxAlbCount": 2 } },
            }),
        ),
        (
            "an update whose configuration is empty",
            "UpdateGateway",
            json!({
                "gateway": GATEWAY,
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": {},
            }),
        ),
        (
            "an update whose configuration names a variant the union does not declare",
            "UpdateGateway",
            json!({
                "gateway": GATEWAY,
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": { "networkLoadBalancer": {} },
            }),
        ),
    ];

    for (row, operation, request) in rows {
        let (code, message) = refusal(&router, operation, request, row).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, VARIANT_REQUIRED),
            "case {row:?}: expected {operation} to name the variant it requires, got {code} with \
             {message:?}"
        );
    }

    // Nothing was created and nothing was changed: the account holds the one gateway its create
    // made, exactly as it was.
    let after = described(&router, case).await;
    assert_eq!(
        after, before,
        "case {case:?}: expected the refused writes to leave the gateway alone, got {after}"
    );
    let listed = ok(&router, "ListGateways", json!({}), case).await;
    let gateways = list(&listed, "gateways", case);
    assert_eq!(
        gateways.len(),
        1,
        "case {case:?}: expected the refused creates to have stored nothing, got {listed}"
    );
    assert_eq!(
        string(&gateways[0], "gatewayArn", case),
        arn,
        "case {case:?}: expected the one gateway the account holds, got {listed}"
    );
}
