// SPDX-License-Identifier: CC0-1.0

//! Tests for ONE rule about the HTTP STATUS a client refusal of this service answers at.
//!
//! The rule under test: the status belongs to the CONDITION, and it is the status the
//! modelled error shape the refusal carries declares in its own `@httpError` — except for the
//! two conditions this service states a status of its own for (a resource it holds no record
//! of, and the property-mappings precondition of a metadata sync), which answer 400 whatever
//! their shape declares. So a refusal carrying `ConflictException` answers that shape's 409,
//! one carrying the service-common `ValidationException` answers its 400, and only those two
//! conditions answer a status their shape does not declare.
//!
//! This holds the crate's two statements of that rule against each other: the companion
//! `overridden_refusal_status_is_one_answer` spans the overriding half (one status for both
//! overridden conditions, whichever kind of resource and whichever operation reaches them),
//! and `refusals_name_the_condition` spans the `ErrorCode` and the sentence of each
//! condition. Neither a conflict refusal "corrected" to 400 nor a new condition quietly
//! taking a status its shape does not declare can pass here.
//!
//! What the table spans: every one of the FOUR modelled error shapes a client refusal of this
//! service carries, and the four statuses they declare (400, 403, 404 and 409) — a refusal of
//! each condition that reaches a shape, through the operations that reach it and through ARNs
//! differing in resource type, partition and whether they name a record at all. Which rows
//! answer a status their shape does not declare is asserted to be EXACTLY the arms of the two
//! overridden conditions, so a row changing sides fails whichever side it moves to. The other
//! conditions this service refuses with are all carried by the `ValidationException` of the
//! rows below, at the 400 that shape declares, and each is pinned by the suite that owns it
//! (the bandwidth schedule, the maintenance window, the activation key, the page token).
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`,
//! reusing the harness of `gateway_lifecycle`.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{
    GATEWAY_ALREADY_ASSOCIATED, GATEWAY_NOT_ASSOCIATED, GATEWAY_NOT_FOUND, HYPERVISOR_NOT_FOUND,
    INVALID_PARAMETER, INVALID_RESOURCE_ARN, MAPPINGS_NOT_CONFIGURED, MAPPINGS_NOT_FOUND,
    VIRTUAL_MACHINE_NOT_FOUND,
};

use crate::gateway_lifecycle::{build_engine, build_router, call, create, never_created_arn, REGION};
use crate::gateway_server_association::{arn_of, associate, import};
use crate::overridden_refusal_status_is_one_answer::{
    ANSWERED_STATUS as SERVICE_STATED_STATUS, MODELLED_ACCESS_DENIED_STATUS,
    MODELLED_NOT_FOUND_STATUS,
};

/// The statuses the modelled error shapes of this service declare, written out rather than
/// read off the code under test — `smithy_query(query="shape",shape="ConflictException")`
/// (`httpError: 409`) and `"ValidationException"` (400). The other two statuses of the table,
/// and the one this service states of its own, are read from the companion suite that owns
/// them (`overridden_refusal_status_is_one_answer`), so no value is written down twice.
const MODELLED_CONFLICT_STATUS: u16 = 409;
/// See [`MODELLED_CONFLICT_STATUS`].
const MODELLED_VALIDATION_STATUS: u16 = 400;

/// Every `ErrorCode` the two conditions this service states a status for are answered with:
/// the four arms of the missing-resource condition this service's operations reach, and the
/// metadata-sync property-mappings precondition. A refusal carrying any OTHER `ErrorCode`
/// answers the status its shape declares.
const EVERY_SERVICE_STATED_CODE: [&str; 5] = [
    GATEWAY_NOT_FOUND,
    HYPERVISOR_NOT_FOUND,
    VIRTUAL_MACHINE_NOT_FOUND,
    MAPPINGS_NOT_FOUND,
    MAPPINGS_NOT_CONFIGURED,
];

/// One refused request: the condition, the shape it is answered with, the status that shape
/// declares, and whether this service states a status of its own for the condition.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
    /// The awsJson error discriminator the refusal carries, namespace stripped.
    shape: &'static str,
    /// The `ErrorCode` the refusal states, which names the condition.
    error_code: &'static str,
    /// The status `shape`'s own `@httpError` declares.
    modelled_status: u16,
    /// `true` for the two conditions this service answers at [`SERVICE_STATED_STATUS`]
    /// instead of `modelled_status`.
    service_states_the_status: bool,
}

impl Row {
    /// The status this row must be answered at: the shape's, unless the condition is one of
    /// the two this service states a status for.
    fn expected_status(&self) -> u16 {
        if self.service_states_the_status {
            SERVICE_STATED_STATUS
        } else {
            self.modelled_status
        }
    }
}

/// RULE: a refusal answers at the status its modelled shape declares, and the only refusals
/// that do not are the two conditions this service states one for.
#[tokio::test]
async fn every_refusal_answers_at_its_shapes_status_unless_the_service_states_one() {
    let engine = build_engine();
    let router = build_router(&engine);

    // The scene: a hypervisor this store really holds and no mappings were ever put for, a
    // gateway associated with no server, and a gateway associated with one — so each row is
    // refused for the condition it is about and not for an empty store.
    let unserved = import(&router, "hv-status-unserved", "192.0.2.70").await;
    let free_gateway = create(&router, "gw-status-free").await;
    let linked_gateway = create(&router, "gw-status-linked").await;
    let held_server = import(&router, "hv-status-held", "192.0.2.71").await;
    let other_server = import(&router, "hv-status-other", "192.0.2.72").await;
    let linked = associate(&router, &linked_gateway, &held_server).await;
    assert_eq!(
        linked.status, 200,
        "the association the conflict rows stand on must answer 200, got {} {:?}",
        linked.status, linked.body
    );

    let rows = vec![
        Row {
            case: "a gateway ARN this store holds no gateway under",
            operation: "GetBandwidthRateLimitSchedule",
            body: json!({ "GatewayArn": never_created_arn() }),
            shape: "ResourceNotFoundException",
            error_code: GATEWAY_NOT_FOUND,
            modelled_status: MODELLED_NOT_FOUND_STATUS,
            service_states_the_status: true,
        },
        Row {
            case: "a hypervisor ARN this store holds no hypervisor under",
            operation: "GetHypervisor",
            body: json!({ "HypervisorArn": arn_of("hypervisor", "hv-ffffffffffffff50") }),
            shape: "ResourceNotFoundException",
            error_code: HYPERVISOR_NOT_FOUND,
            modelled_status: MODELLED_NOT_FOUND_STATUS,
            service_states_the_status: true,
        },
        Row {
            case: "a vm ARN this service reports no virtual machine under",
            operation: "GetVirtualMachine",
            body: json!({ "ResourceArn": arn_of("vm", "vm-ffffffffffffff51") }),
            shape: "ResourceNotFoundException",
            error_code: VIRTUAL_MACHINE_NOT_FOUND,
            modelled_status: MODELLED_NOT_FOUND_STATUS,
            service_states_the_status: true,
        },
        Row {
            case: "the property mappings of a hypervisor that carries none",
            operation: "GetHypervisorPropertyMappings",
            body: json!({ "HypervisorArn": unserved.clone() }),
            shape: "ResourceNotFoundException",
            error_code: MAPPINGS_NOT_FOUND,
            modelled_status: MODELLED_NOT_FOUND_STATUS,
            service_states_the_status: true,
        },
        Row {
            case: "a metadata sync of a hypervisor whose mappings were never configured",
            operation: "StartVirtualMachinesMetadataSync",
            body: json!({ "HypervisorArn": unserved.clone() }),
            shape: "AccessDeniedException",
            error_code: MAPPINGS_NOT_CONFIGURED,
            modelled_status: MODELLED_ACCESS_DENIED_STATUS,
            service_states_the_status: true,
        },
        Row {
            case: "a GatewayArn spelling a hypervisor resource",
            operation: "DisassociateGatewayFromServer",
            body: json!({ "GatewayArn": unserved.clone() }),
            shape: "ValidationException",
            error_code: INVALID_RESOURCE_ARN,
            modelled_status: MODELLED_VALIDATION_STATUS,
            service_states_the_status: false,
        },
        Row {
            case: "a connection test naming a gateway of another partition",
            operation: "TestHypervisorConfiguration",
            body: json!({
                "GatewayArn": format!(
                    "arn:aws-cn:backup-gateway:{REGION}:{}:gateway/bgw-0000000000000777",
                    engine::EMULATOR_ACCOUNT_ID
                ),
                "Host": "192.0.2.73",
            }),
            shape: "ValidationException",
            error_code: INVALID_PARAMETER,
            modelled_status: MODELLED_VALIDATION_STATUS,
            service_states_the_status: false,
        },
        Row {
            case: "a disassociation of a gateway associated with no server",
            operation: "DisassociateGatewayFromServer",
            body: json!({ "GatewayArn": free_gateway.clone() }),
            shape: "ConflictException",
            error_code: GATEWAY_NOT_ASSOCIATED,
            modelled_status: MODELLED_CONFLICT_STATUS,
            service_states_the_status: false,
        },
        Row {
            case: "an association of a gateway already associated with another server",
            operation: "AssociateGatewayToServer",
            body: json!({
                "GatewayArn": linked_gateway.clone(),
                "ServerArn": other_server.clone(),
            }),
            shape: "ConflictException",
            error_code: GATEWAY_ALREADY_ASSOCIATED,
            modelled_status: MODELLED_CONFLICT_STATUS,
            service_states_the_status: false,
        },
    ];

    // The `ErrorCode` of every row answered at a status its shape does not declare: the wire
    // `ErrorCode` is pinned to the row's by the assertion inside the loop, so this set is what
    // the two statements of the rule have to agree on.
    let mut answered_at_a_stated_status = BTreeSet::new();

    for row in &rows {
        let reply = call(&router, row.operation, &row.body).await;
        let expected = row.expected_status();
        assert_eq!(
            (
                reply.status,
                reply.code.as_deref(),
                reply.str_at("/ErrorCode")
            ),
            (expected, Some(row.shape), Some(row.error_code)),
            "case {:?}: {} must be refused with {} / ErrorCode {} at {expected}, got {} {:?}",
            row.case,
            row.operation,
            row.shape,
            row.error_code,
            reply.status,
            reply.body
        );
        if reply.status != row.modelled_status {
            assert_eq!(
                reply.status, SERVICE_STATED_STATUS,
                "case {:?}: a refusal that does not carry the status {} declares must carry \
                 the one this service states, got {}",
                row.case, row.shape, reply.status
            );
            answered_at_a_stated_status.insert(row.error_code);
        }
    }

    assert_eq!(
        answered_at_a_stated_status,
        BTreeSet::from(EVERY_SERVICE_STATED_CODE),
        "the conditions answered at a status their shape does not declare are the two this \
         service states one for and no others, got {answered_at_a_stated_status:?}"
    );
}
