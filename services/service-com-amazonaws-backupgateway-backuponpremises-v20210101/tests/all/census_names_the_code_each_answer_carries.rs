// SPDX-License-Identifier: CC0-1.0

//! Tests for ONE rule about the `## Errors` census each operation of this service carries in
//! its module doc, the half the sibling suite
//! `error_census_states_what_the_handler_answers` leaves to the operations it was filed
//! against.
//!
//! The rule under test: an entry for a shape the handler really ANSWERS states what that
//! answer carries — the status this service answers the condition at and the `ErrorCode` the
//! answer carries, or that it carries none — so a client reading one operation's contract can
//! predict the status/code pairing it will get. The generated line restating the model's
//! documentation states neither, and for the shapes this service answers at a status their
//! own `@httpError` does not declare it states the WRONG one, which is why the entry has to
//! be the operation's own statement rather than the model's.
//!
//! The span is the whole class, derived from the crate's own source rather than from a list
//! kept by hand: every operation file of this service crossed with every shape its own census
//! lists and its handler constructs
//! ([`every_entry_for_an_answered_shape_names_the_code_and_the_status`]), then — for the
//! family of refusals whose code names WHICH resource was not found — the kinds each handler
//! can miss, read off the handler itself
//! ([`a_missing_resource_entry_names_the_code_of_every_kind_its_handler_can_miss`]).
//!
//! The last test drives the shape whose `ErrorCode` member the model makes `@required`
//! (`smithy_query(query="shape",shape="ConflictException")`) over the wire, through every
//! operation of this service whose handler constructs it — the set is read off the sources
//! too, so a third operation that starts answering it fails here until its own census
//! predicts the answer. Every wire case drives a real `POST /` awsJson1_0 request through the
//! `MultiServiceRouter` — the harness of `gateway_lifecycle` — so what is asserted is the
//! wire behaviour.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{
    gateway_already_associated_message, MintedResource, MissingResource, ACTIVATION_KEY_NOT_FOUND,
    BANDWIDTH_RATE_LIMIT_SCHEDULE_INVALID, GATEWAY_ALREADY_ASSOCIATED, GATEWAY_NOT_ASSOCIATED,
    GATEWAY_NOT_ASSOCIATED_MESSAGE, GATEWAY_NOT_FOUND, GATEWAY_OUT_OF_DATE, HYPERVISOR_NOT_FOUND,
    INVALID_PARAMETER, INVALID_RESOURCE_ARN, MAINTENANCE_START_TIME_INVALID,
    MAPPINGS_NOT_CONFIGURED, MAPPINGS_NOT_CONFIGURED_STATUS, MAPPINGS_NOT_FOUND,
    VIRTUAL_MACHINE_NOT_FOUND,
};

use crate::error_census_states_what_the_handler_answers::{
    census_entry_for, census_shape, operation_sources, states_it_is_not_answered,
};
use crate::gateway_lifecycle::{build_engine, build_router, call, create, Reply};
use crate::gateway_server_association::{associate, import, message_of, reported_hypervisor_id};
use crate::validation_census_names_every_cause::{error_census, ops_dir, NO_ERROR_CODE};

/// Every `ErrorCode` a handler of this service can put in an error answer: the constant the
/// crate reads it off, and the value the wire carries.
///
/// The catalog is `src/state.rs`'s own `ErrorCode` constants — each documented there against
/// the member it fills, which the model declares as a string on four shapes
/// (`smithy_query(query="shape",shape="ConflictException")` and its siblings) —
/// and [`the_code_catalog_is_the_one_the_state_declares`] holds it against that source, so a
/// constant renamed or given another value is caught here rather than silently dropping a row.
///
/// Shared with the sibling `refusals_name_the_condition` suite, which holds its census of the
/// conditions against this catalog, so both read one list of codes.
pub(crate) fn error_codes() -> Vec<(&'static str, &'static str)> {
    vec![
        ("ACTIVATION_KEY_NOT_FOUND", ACTIVATION_KEY_NOT_FOUND),
        (
            "BANDWIDTH_RATE_LIMIT_SCHEDULE_INVALID",
            BANDWIDTH_RATE_LIMIT_SCHEDULE_INVALID,
        ),
        ("GATEWAY_ALREADY_ASSOCIATED", GATEWAY_ALREADY_ASSOCIATED),
        ("GATEWAY_NOT_ASSOCIATED", GATEWAY_NOT_ASSOCIATED),
        ("GATEWAY_NOT_FOUND", GATEWAY_NOT_FOUND),
        ("GATEWAY_OUT_OF_DATE", GATEWAY_OUT_OF_DATE),
        ("HYPERVISOR_NOT_FOUND", HYPERVISOR_NOT_FOUND),
        ("INVALID_PARAMETER", INVALID_PARAMETER),
        ("INVALID_RESOURCE_ARN", INVALID_RESOURCE_ARN),
        (
            "MAINTENANCE_START_TIME_INVALID",
            MAINTENANCE_START_TIME_INVALID,
        ),
        ("MAPPINGS_NOT_CONFIGURED", MAPPINGS_NOT_CONFIGURED),
        ("MAPPINGS_NOT_FOUND", MAPPINGS_NOT_FOUND),
        ("VIRTUAL_MACHINE_NOT_FOUND", VIRTUAL_MACHINE_NOT_FOUND),
    ]
}

/// The file `src/state.rs`, the one place this service declares what a refusal carries.
fn state_source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/state.rs")
}

/// The source of one operation, comment lines dropped, so what is read off it is what the
/// handler DOES rather than what its documentation says about it.
pub(crate) fn handler_code(source: &str) -> String {
    let text = fs::read_to_string(ops_dir().join(source))
        .unwrap_or_else(|error| panic!("case {source:?}: the file must be readable, got {error}"));
    text.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether any path of `source`'s handler constructs `shape` — the handler names its own
/// generated enum (`<Operation>ErrorModeled::<Shape>`) to build a modelled failure, whether it
/// builds the shape itself or hands the variant to one of `crate::state`'s refusal
/// constructors, and that operation is implemented in this ONE file.
///
/// Shared with the sibling suite that holds each entry's STATUS against the answer
/// (`census_status_is_the_one_the_answer_carries`), so both read one derivation of which
/// shapes an operation really answers.
pub(crate) fn answers(code: &str, shape: &str) -> bool {
    code.contains(&format!("Modeled::{shape}"))
}

/// The status the bullet that opens a census entry declares — the `409` of
/// `` * `ConflictException` (HTTP 409) — … `` — which is the shape's own `@httpError`.
fn declared_status(entry: &str) -> u16 {
    let digits: String = entry
        .split("(HTTP ")
        .nth(1)
        .unwrap_or_else(|| panic!("entry {entry:?} must open with the status it declares"))
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect();
    digits
        .parse()
        .unwrap_or_else(|error| panic!("entry {entry:?} must declare a status, got {error}"))
}

/// The status THIS service answers `shape` at, which is not always the one the shape declares:
/// two conditions are answered at a status read off the crate rather than off the model, and
/// both are read off it here rather than restated. The second half is the constant that holds
/// it where there is one, since an entry may state the status by naming that constant.
fn answered_status(shape: &str, declared: u16) -> (u16, Option<&'static str>) {
    match shape {
        // One place chooses the status of a refusal for a resource this service holds no
        // record of, and it takes no kind into account.
        "ResourceNotFoundException" => (MissingResource::Gateway.status(), None),
        // The one permissions refusal this service answers is answered at the status AWS is
        // recorded stating it with.
        "AccessDeniedException" => (
            MAPPINGS_NOT_CONFIGURED_STATUS,
            Some("MAPPINGS_NOT_CONFIGURED_STATUS"),
        ),
        _ => (declared, None),
    }
}

/// Whether a census entry names an `ErrorCode` the answer can carry, by the constant the crate
/// reads it off or by the value the wire carries.
fn names_a_code(entry: &str) -> bool {
    error_codes()
        .iter()
        .any(|(constant, value)| entry.contains(constant) || entry.contains(value))
}

/// RULE: the catalog of codes these tests hold the censuses against is the one `src/state.rs`
/// declares — every row is a constant of that file, with the value that file gives it.
#[test]
fn the_code_catalog_is_the_one_the_state_declares() {
    let path = state_source();
    let state = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "case the state source: it must be readable at {}, got {error}",
            path.display()
        )
    });
    for (constant, value) in error_codes() {
        let declaration = format!("pub const {constant}: &str = {value:?}");
        assert!(
            state.contains(&declaration),
            "case {constant:?}: the state must declare it as {declaration:?}"
        );
    }
}

/// RULE: every census entry for a shape its own handler constructs states the status this
/// service answers that condition at and the `ErrorCode` the answer carries — or states that
/// the answer carries no such member at all, which is a statement about the answer too.
///
/// The span is the whole class: every operation file of this service crossed with every shape
/// its own census lists, so an operation added, or a bullet left as the generated line
/// restating the model, fails here. A shape the census states the operation never answers is
/// the sibling suite's half and is skipped: there is no answer for it to predict.
#[test]
fn every_entry_for_an_answered_shape_names_the_code_and_the_status() {
    let mut checked = 0usize;
    for source in operation_sources() {
        let code = handler_code(&source);
        for entry in error_census(&source) {
            let Some(shape) = census_shape(&entry) else {
                continue;
            };
            if !answers(&code, shape) {
                assert!(
                    states_it_is_not_answered(&entry),
                    "case {source} / {shape}: no path of the handler constructs this shape, so \
                     its entry must state that the operation does not answer it, got {entry:?}"
                );
                continue;
            }
            let case = format!("{source} / {shape}");
            assert!(
                names_a_code(&entry) || entry.contains(NO_ERROR_CODE),
                "case {case:?}: the handler answers this shape, so its entry must name the \
                 ErrorCode the answer carries, or state that it carries none, got {entry:?}"
            );
            let (status, constant) = answered_status(shape, declared_status(&entry));
            assert!(
                entry.contains(&status.to_string())
                    || constant.is_some_and(|constant| entry.contains(constant)),
                "case {case:?}: the entry must state the status this service answers the \
                 condition at ({status}), got {entry:?}"
            );
            checked += 1;
        }
    }
    assert!(
        checked > 1,
        "case the operations directory: every operation's census must have been read, checked \
         {checked} answered entries"
    );
}

/// The kinds of missing resource one handler can answer for, read off the handler itself: the
/// kind it names outright, and — for an operation whose one member takes ANY resource this
/// service holds — every kind that member accepts, since the refusal is read off the kind the
/// ARN itself named.
pub(crate) fn kinds_the_handler_can_miss(code: &str) -> BTreeSet<&'static str> {
    let mut kinds = BTreeSet::new();
    for kind in [
        MissingResource::Gateway,
        MissingResource::Hypervisor,
        MissingResource::VirtualMachine,
        MissingResource::PropertyMappings,
    ] {
        if code.contains(&format!("MissingResource::{kind:?}")) {
            kinds.insert(kind.error_code());
        }
    }
    if code.contains("MintedResource::EVERY_KIND") && code.contains(".missing()") {
        for kind in MintedResource::EVERY_KIND {
            kinds.insert(kind.missing().error_code());
        }
    }
    kinds
}

/// RULE, for the family of refusals whose `ErrorCode` names WHICH resource was not found: the
/// entry of an operation that answers it names the code of every kind that operation can miss,
/// and the status this service answers it at — so a client reading one operation's contract
/// can predict which of the codes it will get, and is not told the 404 the shape declares.
///
/// The rows are derived from the sources: every operation whose handler constructs the shape,
/// crossed with every kind that handler can resolve.
#[test]
fn a_missing_resource_entry_names_the_code_of_every_kind_its_handler_can_miss() {
    const SHAPE: &str = "ResourceNotFoundException";
    let names_of: Vec<(&str, &str)> = error_codes();
    let mut checked = 0usize;
    for source in operation_sources() {
        let code = handler_code(&source);
        if !answers(&code, SHAPE) {
            continue;
        }
        let kinds = kinds_the_handler_can_miss(&code);
        assert!(
            !kinds.is_empty(),
            "case {source:?}: it answers {SHAPE}, so its handler must name the kinds it can \
             miss through crate::state"
        );
        let entry = census_entry_for(&source, SHAPE);
        for kind in kinds {
            let constant = names_of
                .iter()
                .find(|(_, value)| *value == kind)
                .unwrap_or_else(|| panic!("case {source:?}: {kind} must be a code of the catalog"))
                .0;
            assert!(
                entry.contains(constant) || entry.contains(kind),
                "case {source} / {kind}: this handler can miss that resource, so its {SHAPE} \
                 entry must name the code the answer then carries, got {entry:?}"
            );
            checked += 1;
        }
        let status = MissingResource::Gateway.status();
        assert!(
            entry.contains(&status.to_string()),
            "case {source:?}: the {SHAPE} entry must state the status this service answers a \
             missing resource at ({status}), got {entry:?}"
        );
    }
    assert!(
        checked > 1,
        "case the operations directory: every operation that answers {SHAPE} must have been \
         read, checked {checked} kinds"
    );
}

/// One answer a client can get from the shape whose `ErrorCode` member the model makes
/// `@required`, and what the census of the operation that answers it has to predict.
struct Conflict {
    /// What the store holds that makes this the condition the request meets.
    case: &'static str,
    /// The file whose census carries that operation's contract.
    source: &'static str,
    /// The answer the wire carried.
    reply: Reply,
    /// The `ErrorCode` the answer has to carry, and the sentence that goes with it.
    error_code: &'static str,
    message: String,
    /// What the `ConflictException` entry of that census must state: the condition, the
    /// status this service answers at and the constant the code is read off.
    census_states: &'static [&'static str],
}

/// RULE, over the wire, for the shape this suite's rule was filed against: every answer a
/// client can get from an operation that answers `ConflictException` is the answer that
/// operation's own census predicts — the status, the shape and the `@required` `ErrorCode`
/// — and a refused conflict writes nothing.
///
/// The rows span the class the rule generalises over: both operations of this service whose
/// handler constructs the shape (the set is derived from the sources, so a third one fails
/// here), each reached through every way the store can come to meet its condition — a gateway
/// linked to another server, whichever of two servers is asked for; a gateway that was never
/// linked, and one whose link was cleared again.
#[tokio::test]
async fn every_conflict_answer_is_the_one_its_own_census_predicts() {
    // The operations that really answer the shape, read off the sources rather than listed
    // here, so the table below is held against the class instead of standing for it.
    let answering: BTreeSet<String> = operation_sources()
        .into_iter()
        .filter(|source| answers(&handler_code(source), "ConflictException"))
        .collect();
    assert_eq!(
        answering,
        BTreeSet::from([
            "associate_gateway_to_server.rs".to_string(),
            "disassociate_gateway_from_server.rs".to_string(),
        ]),
        "case the operations directory: every operation that answers ConflictException must be \
         driven below, got {answering:?}"
    );

    let engine = build_engine();
    let router = build_router(&engine);

    // Two servers, so the conflict of an associated gateway can be asked for either of them.
    let first_server = import(&router, "hv-conflict-census-one", "198.51.100.210").await;
    let second_server = import(&router, "hv-conflict-census-two", "198.51.100.211").await;

    const ASSOCIATE: &str = "associate_gateway_to_server.rs";
    const DISASSOCIATE: &str = "disassociate_gateway_from_server.rs";
    const ALREADY_STATES: &[&str] = &["HTTP 409", "GATEWAY_ALREADY_ASSOCIATED", "already associated"];
    const NOT_STATES: &[&str] = &["HTTP 409", "GATEWAY_NOT_ASSOCIATED", "associated with NO"];

    let mut answers_given = Vec::new();

    // A gateway linked to the first server, asked for the second: the refusal names the server
    // the stored link points at, not the one the request carried.
    let linked = create(&router, "gw-conflict-census-linked").await;
    let established = associate(&router, &linked, &first_server).await;
    assert_eq!(
        established.status, 200,
        "case a gateway and a server this store holds: the association must answer 200, got {} {:?}",
        established.status, established.body
    );
    answers_given.push(Conflict {
        case: "a gateway already associated with a different server",
        source: ASSOCIATE,
        reply: associate(&router, &linked, &second_server).await,
        error_code: GATEWAY_ALREADY_ASSOCIATED,
        message: gateway_already_associated_message(&first_server),
        census_states: ALREADY_STATES,
    });

    // The same gateway asked for a third server: a different request, the same condition and
    // the same stored server in the sentence.
    let third_server = import(&router, "hv-conflict-census-three", "198.51.100.212").await;
    answers_given.push(Conflict {
        case: "the same gateway asked for yet another server",
        source: ASSOCIATE,
        reply: associate(&router, &linked, &third_server).await,
        error_code: GATEWAY_ALREADY_ASSOCIATED,
        message: gateway_already_associated_message(&first_server),
        census_states: ALREADY_STATES,
    });

    // A gateway that was never associated with anything.
    let never = create(&router, "gw-conflict-census-never").await;
    answers_given.push(Conflict {
        case: "a gateway that was never associated with a server",
        source: DISASSOCIATE,
        reply: call(
            &router,
            "DisassociateGatewayFromServer",
            &json!({ "GatewayArn": never }),
        )
        .await,
        error_code: GATEWAY_NOT_ASSOCIATED,
        message: GATEWAY_NOT_ASSOCIATED_MESSAGE.to_string(),
        census_states: NOT_STATES,
    });

    // A gateway whose link was established and then cleared: the second disassociation meets
    // the same condition as a gateway that never had one, because the condition is a fact of
    // the record and not of its history.
    let cleared = create(&router, "gw-conflict-census-cleared").await;
    let linked_again = associate(&router, &cleared, &second_server).await;
    assert_eq!(
        linked_again.status, 200,
        "case a gateway linked to make a link to clear: the association must answer 200, got {} {:?}",
        linked_again.status, linked_again.body
    );
    let first_clear = call(
        &router,
        "DisassociateGatewayFromServer",
        &json!({ "GatewayArn": cleared }),
    )
    .await;
    assert_eq!(
        first_clear.status, 200,
        "case a gateway associated with a server: the disassociation must answer 200, got {} {:?}",
        first_clear.status, first_clear.body
    );
    answers_given.push(Conflict {
        case: "a gateway whose link was already cleared",
        source: DISASSOCIATE,
        reply: call(
            &router,
            "DisassociateGatewayFromServer",
            &json!({ "GatewayArn": cleared }),
        )
        .await,
        error_code: GATEWAY_NOT_ASSOCIATED,
        message: GATEWAY_NOT_ASSOCIATED_MESSAGE.to_string(),
        census_states: NOT_STATES,
    });

    for answer in &answers_given {
        assert_eq!(
            (
                answer.reply.status,
                answer.reply.code.as_deref(),
                answer.reply.str_at("/ErrorCode"),
            ),
            (409, Some("ConflictException"), Some(answer.error_code)),
            "case {:?}: must be answered 409 ConflictException / ErrorCode {}, got {} {:?}",
            answer.case,
            answer.error_code,
            answer.reply.status,
            answer.reply.body
        );
        assert_eq!(
            message_of(&answer.reply),
            answer.message,
            "case {:?}: the refusal must state the sentence that goes with its code",
            answer.case
        );

        let entry = census_entry_for(answer.source, "ConflictException");
        for stated in answer.census_states {
            assert!(
                entry.contains(stated),
                "case {:?}: the census entry of {} for ConflictException must state {stated:?}, \
                 got {entry:?}",
                answer.case,
                answer.source
            );
        }
    }

    // Each refusal above is the condition it names rather than the operation refusing every
    // request: asserting the link that already exists is not a conflict, and the refused
    // requests left the stored link alone.
    let repeated = associate(&router, &linked, &first_server).await;
    assert_eq!(
        repeated.status, 200,
        "case the association that already holds: it must answer 200, got {} {:?}",
        repeated.status, repeated.body
    );
    let stored = reported_hypervisor_id(&router, &linked).await;
    let first_server_id = first_server
        .rsplit_once('/')
        .map(|(_, id)| id.to_string())
        .unwrap_or_else(|| panic!("{first_server} names no resource id"));
    assert_eq!(
        stored,
        Some(first_server_id),
        "case a gateway a conflict was refused for: its stored link must be the one the refusal \
         named"
    );
}
