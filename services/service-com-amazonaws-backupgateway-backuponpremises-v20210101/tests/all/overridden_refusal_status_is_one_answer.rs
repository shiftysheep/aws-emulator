// SPDX-License-Identifier: CC0-1.0

//! Tests for ONE rule: where this service answers a refusal at a status the error SHAPE it
//! carries does not declare, that status is ONE answer for the CONDITION — decided in a
//! single place in `backup_gateway::state` and taking no account of which KIND of resource
//! the refusal names, which member named it or which operation reached it.
//!
//! The two conditions this service states such a status for are the ones under test here:
//! a resource it holds no record of, built by `MissingResource::refusal` and answered at
//! `MissingResource::status`, and the property-mappings precondition of a metadata sync,
//! answered at `MAPPINGS_NOT_CONFIGURED_STATUS`. Both answer 400 while keeping the modelled
//! shape, its members and its wire discriminator — so a client reading the shape still reads
//! the modelled one, and the status it branches on is the service's.
//!
//! What the tables span: every kind of missing resource the one constructor can name
//! (`MissingResource`'s four arms — a hypervisor, a stored hypervisor's absent property
//! mappings, a gateway, a virtual machine), reached through the enum directly so no arm is
//! left to an operation that happens to exist, and then over the wire through an operation
//! per kind crossed with the OTHER overridden condition, whose shape declares a different
//! status again (403 against 404). So a status decided per kind, per member or per operation
//! fails here: the observed statuses are asserted to be ONE value across every row, and that
//! value is asserted to be neither shape's modelled one.
//!
//! The wire rows drive a real `POST /` awsJson1_0 request through the `MultiServiceRouter`,
//! reusing the harness of `gateway_lifecycle`.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::ops::types::ResourceNotFoundException;
use backup_gateway::scaffolded::Scaffolded;
use backup_gateway::state::MissingResource;

use crate::gateway_lifecycle::{build_engine, build_router, call, never_created_arn};
use crate::gateway_server_association::{arn_of, import, message_of};

/// The status this service answers both overridden conditions with, written out rather than
/// read off the code under test. `refusal_status_follows_the_modelled_shape` reads it from
/// here, so the status this service states of its own is written down once.
pub(crate) const ANSWERED_STATUS: u16 = 400;

/// The status `ResourceNotFoundException`'s own `@httpError` declares
/// (`smithy_query(query="shape",shape="ResourceNotFoundException")`: `httpError: 404`), which
/// a missing-resource refusal of this service does NOT carry.
pub(crate) const MODELLED_NOT_FOUND_STATUS: u16 = 404;

/// The status `AccessDeniedException`'s own `@httpError` declares
/// (`smithy_query(query="shape",shape="AccessDeniedException")`: `httpError: 403`), which the
/// metadata-sync precondition refusal does NOT carry.
pub(crate) const MODELLED_ACCESS_DENIED_STATUS: u16 = 403;

/// Every kind of resource the one missing-resource constructor can name — all four arms of
/// `MissingResource`, so the rule is checked over the whole enum and not over the arms some
/// operation happens to reach.
const EVERY_KIND: [MissingResource; 4] = [
    MissingResource::Hypervisor,
    MissingResource::PropertyMappings,
    MissingResource::Gateway,
    MissingResource::VirtualMachine,
];

/// The status the refusal the one constructor builds for `kind` is answered at, read off the
/// error channel it returns rather than off the accessor, so an arm that decided its own
/// status on the way through would show up here.
fn built_refusal_status(kind: MissingResource) -> u16 {
    let refusal: Scaffolded<ResourceNotFoundException> = kind.refusal(|exception| exception);
    match refusal {
        Scaffolded::ModeledWithStatus { status, .. } => status,
        other => panic!(
            "case {kind:?}: a missing resource must be refused with the modelled shape at the \
             status this service states, got {other:?}"
        ),
    }
}

/// One wire row: a request this service refuses at a status its error shape does not declare.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
    /// The wire discriminator the refusal keeps — the modelled shape, which overriding the
    /// status does not change.
    shape: &'static str,
    /// The status that shape's own `@httpError` declares, which this row must NOT carry.
    modelled_status: u16,
}

/// Every arm of the one constructor is answered at the one status `MissingResource::status`
/// states: the same value for all four kinds, and never the 404 the modelled shape declares.
#[test]
fn the_missing_resource_status_is_one_answer_for_every_kind() {
    let mut answered = BTreeSet::new();

    for kind in EVERY_KIND {
        let built = built_refusal_status(kind);
        assert_eq!(
            built,
            kind.status(),
            "case {kind:?}: the refusal must be answered at the status this service states \
             for the condition, got {built}"
        );
        assert_eq!(
            built, ANSWERED_STATUS,
            "case {kind:?}: every kind of missing resource is answered at one status, got \
             {built}"
        );
        assert_ne!(
            built, MODELLED_NOT_FOUND_STATUS,
            "case {kind:?}: the refusal must not carry the status the error shape declares, \
             got {built}"
        );
        answered.insert(built);
    }

    assert_eq!(
        answered,
        BTreeSet::from([ANSWERED_STATUS]),
        "the status of a missing-resource refusal is decided for the condition and not per \
         kind, so every kind must answer the one value, got {answered:?}"
    );
}

/// Both conditions this service overrides the modelled status for answer that one status
/// over the wire, whichever kind of resource and whichever operation is involved — and each
/// keeps the modelled shape it carries, whose own `@httpError` declares something else (404
/// for one condition, 403 for the other).
#[tokio::test]
async fn every_overridden_refusal_answers_the_one_status_over_the_wire() {
    let engine = build_engine();
    let router = build_router(&engine);

    // A hypervisor this store really holds and no mappings were ever put for, so the two rows
    // that name it are refused for the resource each is about and not for an empty store.
    let imported = import(&router, "hv-overridden-status", "192.0.2.180").await;

    let rows = vec![
        Row {
            case: "a gateway ARN this store holds no gateway under",
            operation: "GetBandwidthRateLimitSchedule",
            body: json!({ "GatewayArn": never_created_arn() }),
            shape: "ResourceNotFoundException",
            modelled_status: MODELLED_NOT_FOUND_STATUS,
        },
        Row {
            case: "a hypervisor ARN this store holds no hypervisor under",
            operation: "GetHypervisor",
            body: json!({ "HypervisorArn": arn_of("hypervisor", "hv-ffffffffffffff40") }),
            shape: "ResourceNotFoundException",
            modelled_status: MODELLED_NOT_FOUND_STATUS,
        },
        Row {
            case: "a vm ARN this service reports no virtual machine under",
            operation: "GetVirtualMachine",
            body: json!({ "ResourceArn": arn_of("vm", "vm-ffffffffffffff41") }),
            shape: "ResourceNotFoundException",
            modelled_status: MODELLED_NOT_FOUND_STATUS,
        },
        Row {
            case: "a resource ARN a tagging call names, with no record behind it",
            operation: "ListTagsForResource",
            body: json!({ "ResourceArn": arn_of("gateway", "bgw-ffffffffffffff42") }),
            shape: "ResourceNotFoundException",
            modelled_status: MODELLED_NOT_FOUND_STATUS,
        },
        Row {
            case: "the property mappings of a hypervisor this store does hold",
            operation: "GetHypervisorPropertyMappings",
            body: json!({ "HypervisorArn": imported }),
            shape: "ResourceNotFoundException",
            modelled_status: MODELLED_NOT_FOUND_STATUS,
        },
        Row {
            case: "a metadata sync of a hypervisor whose mappings were never configured",
            operation: "StartVirtualMachinesMetadataSync",
            body: json!({ "HypervisorArn": imported }),
            shape: "AccessDeniedException",
            modelled_status: MODELLED_ACCESS_DENIED_STATUS,
        },
    ];

    let mut answered = BTreeSet::new();

    for row in &rows {
        let reply = call(&router, row.operation, &row.body).await;
        assert_eq!(
            (reply.status, reply.code.as_deref()),
            (ANSWERED_STATUS, Some(row.shape)),
            "case {:?}: {} must answer the modelled shape at the status this service states \
             for the condition, got {} {:?}",
            row.case,
            row.operation,
            reply.status,
            reply.body
        );
        assert_ne!(
            reply.status, row.modelled_status,
            "case {:?}: the refusal must not be answered at the status {} declares, got {}",
            row.case, row.shape, reply.status
        );
        assert!(
            !message_of(&reply).is_empty(),
            "case {:?}: the refusal must state the sentence for the condition, got {:?}",
            row.case,
            reply.body
        );
        answered.insert(reply.status);
    }

    assert_eq!(
        answered,
        BTreeSet::from([ANSWERED_STATUS]),
        "the status of each of these refusals is decided for its condition, so every row \
         must answer the one value, got {answered:?}"
    );
}
