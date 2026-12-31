// SPDX-License-Identifier: CC0-1.0

//! Tests for ONE rule about the `## Errors` census each operation of this service carries in
//! its module doc — the STATUS half, which the sibling suites leave open:
//! `census_names_the_code_each_answer_carries` only asks that the answered status appear
//! somewhere in the entry, and the wire suites (`overridden_refusal_status_is_one_answer`,
//! `refusal_status_follows_the_modelled_shape`) hold the wire against statuses written out
//! beside their tables rather than against what each operation's own contract states.
//!
//! The rule under test: the statuses one census entry states are the status its error SHAPE
//! declares and the status this service really answers that shape at, and no others — so an
//! entry for a shape its handler answers at a status the shape does not declare states that
//! status and says it is not the one the bullet's own heading restates from the model, and the
//! status a reader of one operation's contract takes away is the one a client is answered at. A
//! generated bullet restating only the shape's `@httpError` for a condition this service
//! answers at a status of its own states the one fact the handler under it contradicts, which
//! is the failure mode this suite exists for.
//!
//! The first test spans the whole class on the axis the rule generalises over — every
//! operation file of this service crossed with every shape its own census lists — with both
//! sides derived rather than written out: the shape's status from the MODEL on disk, the
//! status this service answers at from `backup_gateway::state`, and whether the handler
//! answers the shape at all from the handler's own code. The second test closes the loop the
//! source alone cannot: it reads the status each operation's own entry states the answer is
//! given at and holds THAT against the wire, over a table spanning every error shape a client
//! refusal of this service carries — both conditions answered at a status their shape does not
//! declare, and the conditions answered at the status it does.
//!
//! Every wire case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`
//! — the harness of `gateway_lifecycle` — so what is asserted is the wire behaviour.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{MissingResource, MAPPINGS_NOT_CONFIGURED_STATUS};

use crate::census_names_the_code_each_answer_carries::{answers, handler_code};
use crate::error_census_states_what_the_handler_answers::{
    census_entry_for, census_shape, operation_sources,
};
use crate::gateway_lifecycle::{build_engine, build_router, call, create, never_created_arn, REGION};
use crate::gateway_server_association::{arn_of, import, message_of};
use crate::regional_single_resource_scope::model_path;
use crate::validation_census_names_every_cause::error_census;

/// Every status this service holds as a CONSTANT, so a census entry may state it by naming the
/// constant instead of writing the number: the name the crate declares and the value it gives
/// it, read off the crate rather than restated.
/// [`the_status_constant_catalog_is_the_one_the_state_declares`] holds this against
/// `src/state.rs`, so a constant added there without a row here fails rather than leaving an
/// entry unchecked.
fn status_constants() -> Vec<(&'static str, u16)> {
    vec![(
        "MAPPINGS_NOT_CONFIGURED_STATUS",
        MAPPINGS_NOT_CONFIGURED_STATUS,
    )]
}

/// The file `src/state.rs`, the one place this service declares the status it answers a
/// condition of its own at.
fn state_source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/state.rs")
}

/// The status each error shape's own `@httpError` declares, by short shape name — read off the
/// MODEL this crate ships rather than written out beside the table, so a shape whose declared
/// status changes is followed here.
fn declared_statuses() -> BTreeMap<String, u16> {
    let path = model_path();
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("the model {path:?} must be read: {error}"));
    let model: Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("the model {path:?} must be JSON: {error}"));
    let shapes = model
        .get("shapes")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("the model {path:?} must hold a shape map"));
    shapes
        .iter()
        .filter_map(|(id, shape)| {
            let status = shape
                .get("traits")?
                .get("smithy.api#httpError")?
                .as_u64()
                .and_then(|status| u16::try_from(status).ok())?;
            Some((id.split('#').next_back()?.to_string(), status))
        })
        .collect()
}

/// Every HTTP status one census entry STATES: the number of each `HTTP <n>` it writes, and the
/// value of each status constant it names instead of a number.
fn statuses_stated(entry: &str) -> BTreeSet<u16> {
    let mut stated: BTreeSet<u16> = entry
        .split("HTTP ")
        .skip(1)
        .filter_map(|rest| {
            let digits: String = rest.chars().take_while(|glyph| glyph.is_ascii_digit()).collect();
            digits.parse().ok()
        })
        .collect();
    for (constant, value) in status_constants() {
        if entry.contains(constant) {
            stated.insert(value);
        }
    }
    stated
}

/// The status THIS service answers `shape` at, which is not always the one the shape declares:
/// the two conditions it states a status of its own for are read off the crate here rather than
/// restated, so a status changed there is followed by this suite.
fn answered_status(shape: &str, declared: u16) -> u16 {
    match shape {
        // One place chooses the status of a refusal for a resource this service holds no record
        // of, and it takes no kind of resource into account.
        "ResourceNotFoundException" => MissingResource::Gateway.status(),
        // The one permissions refusal this service answers is answered at the status AWS is
        // recorded stating it with.
        "AccessDeniedException" => MAPPINGS_NOT_CONFIGURED_STATUS,
        _ => declared,
    }
}

/// The status one census entry states its answer is GIVEN at: the status it states that is not
/// the one its shape declares, and the shape's own when it states no other — which is the
/// statement a reader of that operation's contract takes away.
fn status_the_entry_states_the_answer_at(case: &str, entry: &str, declared: u16) -> u16 {
    let other: Vec<u16> = statuses_stated(entry)
        .into_iter()
        .filter(|status| *status != declared)
        .collect();
    assert!(
        other.len() <= 1,
        "case {case:?}: an entry states one status for its answer beside the {declared} its \
         shape declares, got {other:?} in {entry:?}"
    );
    other.first().copied().unwrap_or(declared)
}

/// Whether a census entry states that the status its SHAPE declares is not the one the answer
/// is given at — the statement a reader of the bullet's own `(HTTP <n>)` heading needs, since
/// that heading restates the model.
///
/// The crate words it several ways ("not the 404 the shape declares", "rather than at the 403
/// the shape's `@httpError` declares"), so what is looked for is the statement and not one
/// spelling of it.
fn marks_the_declared_status_as_not_the_answer(entry: &str, declared: u16) -> bool {
    [
        format!("not the {declared}"),
        format!("rather than at the {declared}"),
    ]
    .iter()
    .any(|phrase| entry.contains(phrase))
}

/// RULE: the catalog of status constants these tests hold the censuses against is the one
/// `src/state.rs` declares — every constant of that file that holds a status has a row, with
/// the value that file gives it.
#[test]
fn the_status_constant_catalog_is_the_one_the_state_declares() {
    let path = state_source();
    let state = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "case the state source: it must be readable at {}, got {error}",
            path.display()
        )
    });

    for (constant, value) in status_constants() {
        let declaration = format!("pub const {constant}: u16 = {value};");
        assert!(
            state.contains(&declaration),
            "case {constant:?}: the state must declare it as {declaration:?}"
        );
    }

    // And the catalog is COMPLETE: every status constant that file declares has a row above, so
    // a second condition given a status of its own cannot be added without being checked here.
    // A status constant is named for what it is (`<CONDITION>_STATUS`) and holds an HTTP status
    // code, which is the `u16` of this crate.
    let declared: BTreeSet<String> = state
        .lines()
        .filter_map(|line| line.trim().strip_prefix("pub const ")?.split_once(": u16"))
        .map(|(name, _)| name.to_string())
        .filter(|name| name.ends_with("_STATUS"))
        .collect();
    let catalogued: BTreeSet<String> = status_constants()
        .into_iter()
        .map(|(constant, _)| constant.to_string())
        .collect();
    assert_eq!(
        declared, catalogued,
        "case the state source: every status constant it declares must be catalogued here, got \
         {declared:?} against {catalogued:?}"
    );
}

/// RULE, over the sources: the statuses one census entry states are the status its shape
/// declares and the status this service answers that shape at, and no others — and an entry for
/// a shape its handler really answers states the status the answer is given at, whether or not
/// that is the one the shape declares.
///
/// The span is the whole class: every operation file of this service crossed with every shape
/// its own census lists, so an operation added, a bullet left as the generated line restating
/// the model, or a status quietly changed in `crate::state` fails here.
#[test]
fn every_census_entry_states_the_status_its_answer_is_given_at() {
    let declared_statuses = declared_statuses();
    let mut checked = 0usize;
    let mut overridden = BTreeSet::new();

    for source in operation_sources() {
        let code = handler_code(&source);
        for entry in error_census(&source) {
            let Some(shape) = census_shape(&entry) else {
                continue;
            };
            let case = format!("{source} / {shape}");
            let declared = *declared_statuses.get(shape).unwrap_or_else(|| {
                panic!("case {case:?}: the model must declare a status for the shape it names")
            });
            let stated = statuses_stated(&entry);

            if !answers(&code, shape) {
                // No request can be answered with this shape here, so the entry has one status
                // to state: the one the shape declares. A status this operation never answers
                // at is exactly what must not stand in its contract.
                assert_eq!(
                    stated,
                    BTreeSet::from([declared]),
                    "case {case:?}: no path of the handler answers this shape, so its entry \
                     must state the status its shape declares and no other, got {entry:?}"
                );
                continue;
            }

            let answered = answered_status(shape, declared);
            assert!(
                stated.contains(&answered),
                "case {case:?}: the handler answers this shape, so its entry must state the \
                 status the answer is given at ({answered}), got {stated:?} in {entry:?}"
            );
            assert!(
                stated.is_subset(&BTreeSet::from([declared, answered])),
                "case {case:?}: an entry states the status its shape declares ({declared}) and \
                 the one the answer is given at ({answered}), and no other, got {stated:?} in \
                 {entry:?}"
            );
            assert_eq!(
                status_the_entry_states_the_answer_at(&case, &entry, declared),
                answered,
                "case {case:?}: the status this entry states its answer is given at must be the \
                 one this service answers at, got {entry:?}"
            );
            if answered != declared {
                assert!(
                    marks_the_declared_status_as_not_the_answer(&entry, declared),
                    "case {case:?}: the answer is not given at the {declared} this entry's own \
                     heading restates from the model, so the entry must state that, got {entry:?}"
                );
                overridden.insert(case.clone());
            }
            checked += 1;
        }
    }

    assert!(
        checked > 1,
        "case the operations directory: every operation's census must have been read, checked \
         {checked} answered entries"
    );
    assert!(
        overridden.len() > 1,
        "case the operations directory: this service answers more than one entry at a status \
         its shape does not declare, so the half the rule is about must have been reached, got \
         {overridden:?}"
    );
}

/// A well-formed gateway ARN whose REGION segment is not this endpoint's, which identifies no
/// gateway here however the store is filled — the condition answered with the shape whose own
/// `@httpError` this service does not override.
fn arn_of_another_region() -> String {
    let elsewhere = if REGION == "us-east-1" {
        "us-west-2"
    } else {
        "us-east-1"
    };
    format!(
        "arn:aws:backup-gateway:{elsewhere}:{}:gateway/bgw-0000000000000998",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// One answer a client can really be given, and the file whose census states what that
/// operation answers the shape at.
struct Answer {
    /// What the request and the store make this the condition it meets.
    case: &'static str,
    operation: &'static str,
    /// The ONE file that operation is implemented in, whose census carries its contract.
    source: &'static str,
    body: Value,
    /// The awsJson error discriminator the refusal carries, namespace stripped.
    shape: &'static str,
}

/// RULE, over the wire: the status a client is answered at is the status that operation's OWN
/// census entry states the answer is given at — read out of the entry rather than written out
/// here, so a contract and the handler under it cannot state two different statuses for one
/// condition in either direction.
///
/// The rows span the class the rule generalises over: every error shape a client refusal of
/// this service carries, crossed with the conditions that reach it — the missing-resource
/// refusal through an operation per kind of resource it can name and through the tagging
/// member that takes any kind, the permissions refusal of a metadata sync, and the two
/// conditions answered at the status their shape does declare, so a row of each side of the
/// rule is driven.
#[tokio::test]
async fn every_answer_is_given_at_the_status_its_own_census_states() {
    let engine = build_engine();
    let router = build_router(&engine);

    // The scene: a hypervisor this store really holds and no mappings were ever put for, and a
    // gateway associated with no server — so the rows that name them meet the condition each is
    // about rather than an empty store.
    let held = import(&router, "hv-census-status", "192.0.2.90").await;
    let free_gateway = create(&router, "gw-census-status").await;

    let answers_given = vec![
        Answer {
            case: "a gateway ARN this store holds no gateway under",
            operation: "GetBandwidthRateLimitSchedule",
            source: "get_bandwidth_rate_limit_schedule.rs",
            body: json!({ "GatewayArn": never_created_arn() }),
            shape: "ResourceNotFoundException",
        },
        Answer {
            case: "a delete of a gateway this store never held",
            operation: "DeleteGateway",
            source: "delete_gateway.rs",
            body: json!({ "GatewayArn": arn_of("gateway", "bgw-ffffffffffffff60") }),
            shape: "ResourceNotFoundException",
        },
        Answer {
            case: "a hypervisor ARN this store holds no hypervisor under",
            operation: "GetHypervisor",
            source: "get_hypervisor.rs",
            body: json!({ "HypervisorArn": arn_of("hypervisor", "hv-ffffffffffffff61") }),
            shape: "ResourceNotFoundException",
        },
        Answer {
            case: "a vm ARN this service reports no virtual machine under",
            operation: "GetVirtualMachine",
            source: "get_virtual_machine.rs",
            body: json!({ "ResourceArn": arn_of("vm", "vm-ffffffffffffff62") }),
            shape: "ResourceNotFoundException",
        },
        Answer {
            case: "a tagging call naming a resource with no record behind it",
            operation: "ListTagsForResource",
            source: "list_tags_for_resource.rs",
            body: json!({ "ResourceArn": arn_of("gateway", "bgw-ffffffffffffff63") }),
            shape: "ResourceNotFoundException",
        },
        Answer {
            case: "the property mappings of a hypervisor this store does hold",
            operation: "GetHypervisorPropertyMappings",
            source: "get_hypervisor_property_mappings.rs",
            body: json!({ "HypervisorArn": held.clone() }),
            shape: "ResourceNotFoundException",
        },
        Answer {
            case: "a metadata sync of a hypervisor whose mappings were never configured",
            operation: "StartVirtualMachinesMetadataSync",
            source: "start_virtual_machines_metadata_sync.rs",
            body: json!({ "HypervisorArn": held.clone() }),
            shape: "AccessDeniedException",
        },
        Answer {
            case: "a disassociation of a gateway associated with no server",
            operation: "DisassociateGatewayFromServer",
            source: "disassociate_gateway_from_server.rs",
            body: json!({ "GatewayArn": free_gateway.clone() }),
            shape: "ConflictException",
        },
        Answer {
            case: "a gateway ARN whose region segment is not this endpoint's",
            operation: "GetGateway",
            source: "get_gateway.rs",
            body: json!({ "GatewayArn": arn_of_another_region() }),
            shape: "ValidationException",
        },
    ];

    // Every shape a client refusal of this service carries is driven, so the rule is held over
    // the whole class and not over the one condition it was filed about.
    let driven: BTreeSet<&str> = answers_given.iter().map(|answer| answer.shape).collect();
    assert_eq!(
        driven,
        BTreeSet::from([
            "AccessDeniedException",
            "ConflictException",
            "ResourceNotFoundException",
            "ValidationException",
        ]),
        "case the table: every error shape a client refusal of this service carries must be \
         driven, got {driven:?}"
    );

    let declared_statuses = declared_statuses();
    for answer in &answers_given {
        let case = format!("{} on {}", answer.operation, answer.case);
        let declared = *declared_statuses.get(answer.shape).unwrap_or_else(|| {
            panic!("case {case:?}: the model must declare a status for {}", answer.shape)
        });
        let entry = census_entry_for(answer.source, answer.shape);
        let stated = status_the_entry_states_the_answer_at(&case, &entry, declared);

        let reply = call(&router, answer.operation, &answer.body).await;
        assert_eq!(
            (reply.status, reply.code.as_deref()),
            (stated, Some(answer.shape)),
            "case {case:?}: its own census states this answer is given at {stated}, got {} {:?}",
            reply.status,
            reply.body
        );
        assert!(
            !message_of(&reply).is_empty(),
            "case {case:?}: the refusal must state the sentence for the condition, got {:?}",
            reply.body
        );
    }
}
