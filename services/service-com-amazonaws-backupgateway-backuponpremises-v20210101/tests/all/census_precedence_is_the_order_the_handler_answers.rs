// SPDX-License-Identifier: CC0-1.0

//! Tests for ONE rule about the PRECEDENCE an operation's `## Errors` census states for a
//! refusal it lists.
//!
//! The rule under test: a census entry that states its refusal is asked only once other rules
//! admit the request names those rules itself, and every rule it names is one the handler
//! answers before it consults the store — a rule judged against STORED state (a count read off
//! the record an identifier resolved) can never precede the lookup that resolves that record,
//! so no entry may claim it does.
//!
//! The failure mode this matters for: a reader of the contract predicting which refusal a
//! request meeting two conditions at once is answered with. An entry that defers to the rules
//! another entry happens to enumerate inherits whatever that enumeration later grows — a rule
//! the handler can only judge with the record in hand included — and the contract then predicts
//! a refusal no request can be answered with.
//!
//! The first test spans the class the rule generalises over: every operation of this service
//! crossed with every entry of its own census, with each rule a precedence claim names held
//! against the handler's own source — where that rule is answered relative to the state lookup
//! — rather than against a list written out here.
//!
//! The second drives the crossing the claim is about over the wire, through a real `POST /`
//! awsJson1_0 request on the `MultiServiceRouter` (the harness of `gateway_lifecycle`): every
//! `Tags` payload that breaks a rule of a different stage, crossed with every kind of
//! `ResourceARN` this one member accepts — resolved and unresolved alike — so what the census
//! states and what a client is answered are pinned to each other.
//!
//! The sibling `tag_rules_precede_the_resource_lookup` suite drives the pair rules themselves;
//! this suite is about the ORDER the contract states and the service answers.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{
    GATEWAY_NOT_FOUND, HYPERVISOR_NOT_FOUND, INVALID_RESOURCE_ARN, MAX_TAGS_PER_RESOURCE,
    VIRTUAL_MACHINE_NOT_FOUND,
};

use crate::census_names_the_code_each_answer_carries::handler_code;
use crate::error_census_states_what_the_handler_answers::{census_entry_for, operation_sources};
use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, never_created_arn, persisted_client_tags, Reply,
    REGION,
};
use crate::gateway_server_association::{arn_of, import};
use crate::validation_census_names_every_cause::error_census;

/// The ONE file carrying the contract this rule was filed against.
const SOURCE: &str = "tag_resource.rs";

/// How a census entry states that its refusal is deferred to other rules: the claim opens with
/// this phrase and runs to the end of its sentence, which is the span the rules it defers to
/// have to be named in.
const PRECEDENCE_PHRASE: &str = "asked only once";

/// The ways an entry can point at ANOTHER entry's enumeration instead of naming the rules
/// itself — which is how one file came to state two different orders for one handler.
const POINTS_ELSEWHERE: [&str; 4] = [
    "the entry below",
    "the entry above",
    "the entries below",
    "the entries above",
];

/// The call that reaches this service's store, the line every handler of this crate crosses
/// before it can judge anything against a stored record.
const REACHES_THE_STORE: &str = "crate::state::service_state";

/// The precedence claim of one census entry: from [`PRECEDENCE_PHRASE`] to the end of the
/// sentence it is made in, `None` for an entry that states no precedence at all.
fn precedence_claim(entry: &str) -> Option<&str> {
    let from = entry.find(PRECEDENCE_PHRASE)?;
    let claim = &entry[from..];
    Some(match claim.find(". ") {
        Some(end) => &claim[..end],
        None => claim,
    })
}

/// The `crate::state` items one span of documentation names, in the order it names them: the
/// rules a precedence claim defers to are named as links to the one place each is decided.
fn state_items_named(span: &str) -> Vec<String> {
    span.split("crate::state::")
        .skip(1)
        .map(|rest| {
            rest.chars()
                .take_while(|character| character.is_alphanumeric() || *character == '_')
                .collect::<String>()
        })
        .filter(|item| !item.is_empty())
        .collect()
}

/// RULE: every precedence claim any operation's census makes names the rules it defers to and
/// no rule the handler answers only once it has consulted the store.
///
/// The span is every operation of this service crossed with every entry of its census, and the
/// verdict for each named rule is read off that handler's own source — where it is called
/// relative to the state lookup — so a rule moving to the other side of that lookup fails here.
#[test]
fn every_precedence_claim_names_rules_the_handler_answers_before_the_store() {
    let mut claiming: BTreeSet<String> = BTreeSet::new();
    for source in operation_sources() {
        let code = handler_code(&source);
        for entry in error_census(&source) {
            let Some(claim) = precedence_claim(&entry) else {
                continue;
            };
            claiming.insert(source.clone());

            for pointer in POINTS_ELSEWHERE {
                assert!(
                    !claim.contains(pointer),
                    "case {source:?}: a precedence claim must name the rules it defers to \
                     rather than pointing at {pointer:?}, got {claim:?}"
                );
            }

            let named = state_items_named(claim);
            assert!(
                !named.is_empty(),
                "case {source:?}: a precedence claim must name the rules it defers to, got \
                 {claim:?}"
            );

            let store_at = code.find(REACHES_THE_STORE).unwrap_or_else(|| {
                panic!(
                    "case {source:?}: its handler must reach this service's store through \
                     {REACHES_THE_STORE}"
                )
            });
            for rule in named {
                let called_at = code.find(&format!("{rule}(")).unwrap_or_else(|| {
                    panic!(
                        "case {source:?}: the precedence claim names {rule}, which this handler \
                         never answers, got {claim:?}"
                    )
                });
                assert!(
                    called_at < store_at,
                    "case {source:?}: the precedence claim names {rule}, which this handler \
                     answers only after it has consulted the store, so the refusal cannot be \
                     asked once {rule} admits the request, got {claim:?}"
                );
            }
        }
    }

    // The detection is live: this contract states a precedence, so a change that stopped
    // finding one at all cannot pass this test by checking nothing.
    assert!(
        claiming.contains(SOURCE),
        "case the operations directory: the contract stating a precedence must have been read, \
         got {claiming:?}"
    );
}

/// What one answer said, reduced to the parts a client branches on.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Answer {
    status: u16,
    /// The awsJson error discriminator, namespace stripped.
    shape: Option<String>,
    /// The `ErrorCode` member of the modelled error shape, absent where it states none.
    error_code: Option<String>,
    message: String,
}

fn answer_of(reply: &Reply) -> Answer {
    Answer {
        status: reply.status,
        shape: reply.code.clone(),
        error_code: reply.str_at("/ErrorCode").map(str::to_string),
        // A refusal the framework made before the handler ran states its sentence in
        // `message`, a modelled error the handler returned in the `Message` member — and a
        // SERVED call states neither, which is what the empty string stands for here.
        message: reply
            .str_at("/message")
            .or_else(|| reply.str_at("/Message"))
            .unwrap_or_default()
            .to_string(),
    }
}

/// The stage of the handler's order a request is answered at — the ladder the contract states,
/// each rung the one rule that settles the request once it is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// A tag PAIR this service may not persist: a fact of the request alone.
    PairRule,
    /// A `ResourceARN` that identifies no resource of this endpoint at all.
    NoSuchResourceKind,
    /// A well-formed ARN of a kind this service names that the store holds no record under.
    MissingRecord,
    /// The per-resource tag ceiling, counted over the tags the resolved record carries.
    Ceiling,
    /// Nothing left to refuse.
    Served,
}

/// What the ARN a row carries is, which decides the stage the request is settled at once its
/// pairs are admitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    /// A record this store really holds.
    Record,
    /// A kind this service names, under which the store holds no record; the `ErrorCode` the
    /// refusal carries names that kind.
    NoRecord(&'static str),
    /// No resource of this endpoint at all.
    NotOfThisEndpoint,
}

/// One `TagResource` call carrying `pairs` in the order given.
async fn tag(router: &MultiServiceRouter, arn: &str, pairs: &[(String, String)]) -> Reply {
    let tags: Vec<Value> = pairs
        .iter()
        .map(|(key, value)| json!({ "Key": key, "Value": value }))
        .collect();
    call(
        router,
        "TagResource",
        &json!({ "ResourceARN": arn, "Tags": tags }),
    )
    .await
}

fn pair(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// `count` pairs this service may persist, each one acceptable on its own, so the only tag rule
/// a list of them can break is the one about the resource.
fn acceptable_pairs(count: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|index| pair(&format!("order-key-{index}"), &format!("v{index}")))
        .collect()
}

/// A gateway ARN of a region this endpoint was not addressed as — no resource of this endpoint,
/// whatever another region's stores hold.
fn another_region_arn() -> String {
    format!(
        "arn:aws:backup-gateway:eu-west-1:{}:gateway/bgw-0000000000000777",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// One `Tags` payload, with the stage the handler's order settles it at once the ARN beside it
/// has been judged.
struct Payload {
    case: &'static str,
    pairs: Vec<(String, String)>,
    /// The stage this payload reaches on its own, before the ARN is taken into account:
    /// [`Stage::PairRule`] for a payload carrying a pair this service may not persist,
    /// [`Stage::Ceiling`] for one that would carry a resource past the ceiling, and
    /// [`Stage::Served`] for one that breaks no tag rule at all.
    stage: Stage,
    /// The half of the offending pair the refusal has to report, for a payload refused at the
    /// pair rules.
    offending: Option<String>,
}

/// The payloads, spanning the stages a `Tags` list can reach: a list this service may persist
/// outright, a list past the per-resource ceiling, a list breaking one of the two prose-only
/// pair rules (the reserved key prefix and a value carrying a space — the tag rules the model
/// states in prose, `smithy_query(query="shape",shape="Tag")`), and each of those pair rules
/// broken by a list that is ALSO past the ceiling, which is the crossing the precedence claim
/// predicts an answer for.
fn payloads() -> Vec<Payload> {
    // One pair past the ceiling: the resource carries the AWS-assigned pairs beside these, so a
    // list of this length is past the ceiling on any resource this service holds.
    let past_the_ceiling = acceptable_pairs(MAX_TAGS_PER_RESOURCE + 1);

    let mut reserved_and_past = past_the_ceiling.clone();
    reserved_and_past[MAX_TAGS_PER_RESOURCE / 2] = pair("aws:owner", "platform");
    let mut spaced_and_past = past_the_ceiling.clone();
    spaced_and_past[MAX_TAGS_PER_RESOURCE / 2] = pair("Owner", "two words");

    vec![
        Payload {
            case: "one pair this service may persist",
            pairs: vec![pair("Department", "Finance")],
            stage: Stage::Served,
            offending: None,
        },
        Payload {
            case: "pairs this service may persist, past the per-resource ceiling",
            pairs: past_the_ceiling,
            stage: Stage::Ceiling,
            offending: None,
        },
        Payload {
            case: "a key in the reserved namespace, inside the ceiling",
            pairs: vec![pair("aws:owner", "platform")],
            stage: Stage::PairRule,
            offending: Some("aws:owner".to_string()),
        },
        Payload {
            case: "a value carrying a space, inside the ceiling",
            pairs: vec![pair("Owner", "two words")],
            stage: Stage::PairRule,
            offending: Some("two words".to_string()),
        },
        Payload {
            case: "a key in the reserved namespace among pairs past the ceiling",
            pairs: reserved_and_past,
            stage: Stage::PairRule,
            offending: Some("aws:owner".to_string()),
        },
        Payload {
            case: "a value carrying a space among pairs past the ceiling",
            pairs: spaced_and_past,
            stage: Stage::PairRule,
            offending: Some("two words".to_string()),
        },
    ]
}

/// The clause this service refuses the per-resource ceiling with, written out as the template it
/// is — the member the count is reported at and the bound it was counted against — rather than
/// read off the code under test.
fn ceiling_clause() -> String {
    format!(
        "at 'tags' failed to satisfy constraint: a resource must carry at most \
         {MAX_TAGS_PER_RESOURCE} tags"
    )
}

/// The stage a request carrying `payload` at an ARN that is `named` is settled at: the FIRST
/// rung of the ladder it reaches.
fn settled_at(payload: Stage, named: Named) -> Stage {
    match (payload, named) {
        (Stage::PairRule, _) => Stage::PairRule,
        (_, Named::NotOfThisEndpoint) => Stage::NoSuchResourceKind,
        (_, Named::NoRecord(_)) => Stage::MissingRecord,
        (stage, Named::Record) => stage,
    }
}

/// Hold one answer against the stage the order settles the request at.
fn assert_answered_at(case: &str, stage: Stage, named: Named, answer: &Answer) {
    let observed = (
        answer.status,
        answer.shape.as_deref(),
        answer.error_code.as_deref(),
    );
    match stage {
        Stage::PairRule => {
            assert_eq!(
                observed,
                (400, Some("ValidationException"), None),
                "case {case:?}: a pair this service may not persist must be refused with 400 \
                 ValidationException carrying no ErrorCode, got {answer:?}"
            );
            assert!(
                answer.message.contains("at 'tags."),
                "case {case:?}: the refusal must name the half of the pair that failed, got \
                 {answer:?}"
            );
        }
        Stage::NoSuchResourceKind => {
            assert_eq!(
                observed,
                (400, Some("ValidationException"), Some(INVALID_RESOURCE_ARN)),
                "case {case:?}: an ARN identifying no resource of this endpoint must take this \
                 service's one answer for that condition, got {answer:?}"
            );
        }
        Stage::MissingRecord => {
            let Named::NoRecord(code) = named else {
                panic!("case {case:?}: only an ARN of a kind this service names can miss a record")
            };
            assert_eq!(
                observed,
                (400, Some("ResourceNotFoundException"), Some(code)),
                "case {case:?}: an ARN this store holds no record under must be refused as the \
                 missing resource it names, got {answer:?}"
            );
        }
        Stage::Ceiling => {
            assert_eq!(
                observed,
                (400, Some("ValidationException"), None),
                "case {case:?}: the per-resource ceiling must be refused with 400 \
                 ValidationException carrying no ErrorCode, got {answer:?}"
            );
            assert!(
                answer.message.contains(&ceiling_clause()),
                "case {case:?}: the refusal must state the ceiling at the tag member itself \
                 ({:?}), got {answer:?}",
                ceiling_clause()
            );
        }
        Stage::Served => {
            assert_eq!(
                (answer.status, answer.shape.as_deref()),
                (200, None),
                "case {case:?}: a request breaking no rule must be served, got {answer:?}"
            );
        }
    }

    // The precedence itself: a request settled before the ceiling is never answered FOR the
    // ceiling, whatever else its `Tags` carry.
    if stage != Stage::Ceiling {
        assert!(
            !answer.message.contains("must carry at most"),
            "case {case:?}: a request settled at {stage:?} must not be answered for the \
             per-resource ceiling, got {answer:?}"
        );
    }
}

/// RULE over the wire: the order the contract states is the order the handler answers — the two
/// tag PAIR rules first, then the resource-identifier gate, then the record lookup, and the
/// per-resource ceiling last, on the store's side of that lookup.
///
/// The rows span the crossing the precedence claim is about: every `Tags` payload that reaches a
/// different rung, crossed with every kind of `ResourceARN` this one member accepts — a record
/// this store holds, an ARN of each kind this service names that it holds no record under, a
/// kind it does not name, and another region's.
#[tokio::test]
async fn the_order_a_census_states_is_the_order_the_wire_answers() {
    let engine = build_engine();
    let router = build_router(&engine);

    for (index, payload) in payloads().into_iter().enumerate() {
        // A record of each kind a request can resolve, fresh per payload, so what a row is
        // answered depends on its own `Tags` and not on what an earlier row wrote.
        let gateway = create(&router, &format!("gw-order-{index}")).await;
        let hypervisor = import(
            &router,
            &format!("hv-order-{index}"),
            &format!("198.51.100.{}", 10 + index),
        )
        .await;

        let arns: Vec<(String, String, Named)> = vec![
            ("a gateway this store holds".to_string(), gateway.clone(), Named::Record),
            (
                "a hypervisor this store holds".to_string(),
                hypervisor.clone(),
                Named::Record,
            ),
            (
                "a gateway that was never created".to_string(),
                never_created_arn(),
                Named::NoRecord(GATEWAY_NOT_FOUND),
            ),
            (
                "a hypervisor that was never imported".to_string(),
                arn_of("hypervisor", "hv-7777777777777777"),
                Named::NoRecord(HYPERVISOR_NOT_FOUND),
            ),
            (
                "a virtual machine no sync ever reported".to_string(),
                arn_of("vm", "vm-7777777777777777"),
                Named::NoRecord(VIRTUAL_MACHINE_NOT_FOUND),
            ),
            (
                "a resource type this service does not name".to_string(),
                arn_of("appliance", "ap-7777777777777777"),
                Named::NotOfThisEndpoint,
            ),
            (
                "a gateway of another region".to_string(),
                another_region_arn(),
                Named::NotOfThisEndpoint,
            ),
        ];

        for (arn_case, arn, named) in arns {
            let case = format!("{} on {arn_case}", payload.case);
            let stage = settled_at(payload.stage, named);
            let reply = tag(&router, &arn, &payload.pairs).await;
            let answer = answer_of(&reply);
            assert_answered_at(&case, stage, named, &answer);

            if let (Stage::PairRule, Some(offending)) = (stage, payload.offending.as_deref()) {
                assert!(
                    answer.message.contains(offending),
                    "case {case:?}: the refusal must report the {offending:?} it refused, got \
                     {answer:?}"
                );
            }
        }

        // Nothing a refused request carries reaches the store: both records hold exactly what
        // the one served payload wrote, and nothing of the payloads refused at any rung.
        let written: BTreeMap<String, String> = if payload.stage == Stage::Served {
            payload.pairs.iter().cloned().collect()
        } else {
            BTreeMap::new()
        };
        for (kind, arn) in [("gateway", &gateway), ("hypervisor", &hypervisor)] {
            let held = persisted_client_tags(&engine, arn);
            assert_eq!(
                held, written,
                "case {:?}: the {kind} must carry {written:?} after this payload, the store \
                 holds {held:?}",
                payload.case
            );
        }
    }

    // The region the harness signs for, named so a reader can tell the cross-region row from
    // the rows of this endpoint.
    assert!(
        never_created_arn().contains(REGION),
        "the ARNs of this endpoint must name {REGION}, got {}",
        never_created_arn()
    );
}

/// RULE (text against wire): the entry that states the precedence names the rule the wire shows
/// really precedes it, and not the one the wire shows is judged after the lookup it is about.
#[test]
fn the_entry_stating_the_precedence_names_the_rule_that_precedes_it() {
    let entry = census_entry_for(SOURCE, "ResourceNotFoundException");
    let claim = precedence_claim(&entry).unwrap_or_else(|| {
        panic!("case {SOURCE:?}: its ResourceNotFoundException entry must state the precedence")
    });
    assert!(
        state_items_named(claim).contains(&"validate_tags".to_string()),
        "case {SOURCE:?}: the claim must name the tag PAIR rules the handler answers before the \
         store, got {claim:?}"
    );
    assert!(
        !claim.contains("merged_tags") && !claim.to_lowercase().contains("ceiling"),
        "case {SOURCE:?}: the claim must not defer this refusal to the per-resource ceiling, \
         which is judged against the record the ARN resolved, got {claim:?}"
    );

    // And the entry the ceiling belongs to says which side of that lookup it sits on, so the two
    // entries of one file state one order.
    let validation = census_entry_for(SOURCE, "ValidationException");
    assert!(
        validation.contains("merged_tags") && validation.contains("after that lookup"),
        "case {SOURCE:?}: the ValidationException entry must state that the ceiling is judged \
         after the record lookup, got {validation:?}"
    );
}
