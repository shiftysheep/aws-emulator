// SPDX-License-Identifier: CC0-1.0

//! `CreatePromptRouter` for a `promptRouterName` the account and region already holds.
//!
//! The rule, asserted over a SET of inputs rather than over one recorded request: a name
//! another router of this account and region already holds cannot be given to a SECOND router,
//! so a create under it is refused 400 — and WHICH modelled refusal it is turns on what the
//! rest of the request asks for. A create whose other members are the ones the router holding
//! the name was created with re-submits a router that already exists, which is the
//! resource-state conflict `ConflictException` in the sentence naming the name asked for and
//! the id of the router holding it; a create asking for a DIFFERENT router under that name
//! submits a `promptRouterName` this account cannot take, which is `ValidationException` in
//! the sentence naming that name and nothing else. Either way, being a refusal, it writes
//! nothing: the router holding the name keeps every member it was
//! created with, exactly one router of the account carries the name, the refused request's
//! `clientRequestToken` is not recorded, and the next create under a free name is admitted
//! and readable.
//!
//! The classes and the sentences are the ones this service answers with
//! (`crate::state::prompt_router_already_exists_message` and
//! `crate::state::duplicate_prompt_router_message`), which the crate's own refusal-wording
//! suite reads at the same operation.
//!
//! `promptRouterName` is documented "The name must be unique within your Amazon Web
//! Services account in the current region" and is modelled `PromptRouterName`, length
//! 1..64, pattern `^([0-9a-zA-Z][ _-]?)+$`
//! (`smithy_query(query="operation",operation="CreatePromptRouter")`,
//! `smithy_query(query="shape",shape="PromptRouterName")`), so the rows below span that
//! shape: the shortest admitted name, names carrying each separator the pattern admits,
//! a name at the published maximum length and one of digits alone. They also span the SHAPE OF
//! THE SECOND REQUEST — a different routing criteria, extra optional members, a
//! `clientRequestToken`, and a body identical to the first — which is what picks the refusal
//! the name earns.
//!
//! The refusal is BOUNDED by the same rule: it turns on the name the request asks for being
//! the one another router holds, so a name that merely resembles a held one — differing in a
//! separator the pattern admits, in a character, or in length — is a name of its own and is
//! admitted ([`a_name_that_only_resembles_a_held_one_is_admitted`]). The other dimension the
//! uniqueness is keyed by, the REGION the request addresses, is held at this operation by
//! `crate::prompt_routers::a_name_is_unique_per_region`.
//!
//! The requests go through `crate::support` — the ONE harness every suite in this crate
//! drives the emulator with.

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator};

/// Foundation-model ARNs `PromptRouterTargetModel$modelArn` admits
/// (`smithy_query(query="shape",shape="PromptRouterTargetModel")`: the member targets
/// `PromptRouterTargetModelArn`, whose pattern admits
/// `arn:aws:bedrock:<region>::foundation-model/<vendor>.<model>[:<n>]`).
const MODEL_ARNS: &[&str] = &[
    "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-pro-v1:0",
    "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-lite-v1:0",
    "arn:aws:bedrock:us-west-2::foundation-model/meta.llama3-1-8b-instruct-v1:0",
];

/// The class a create RE-SUBMITTING the router that already holds the name is refused under:
/// the create asks for a resource that exists, which is the resource-state conflict the
/// operation models (`@httpError 400`).
///
/// `pub(crate)` for the sibling suite that reads WHICH of a create's faults the one sentence
/// reports ([`crate::prompt_router_create_refusal_classes`]).
pub(crate) const RESUBMITTED_ROUTER_CLASS: &str = "ConflictException";

/// The class a create asking for a DIFFERENT router under a name another router of the account
/// and region holds is refused under: the fault is the `promptRouterName` the request
/// submitted, which is the validation class the operation models (`@httpError 400`).
pub(crate) const TAKEN_NAME_CLASS: &str = "ValidationException";

/// The sentence Amazon Bedrock answers a create that re-submits the router already holding the
/// name. The fixed text is `A router named `, ` already exists: ` and the closing `.`; the
/// variable parts are the name THE REQUEST asked for and the id of the router that holds it,
/// read off that router's ARN.
///
/// `pub(crate)` because the sibling suite that reads WHICH of a create's faults the one
/// sentence reports ([`crate::prompt_router_create_refusal_classes`]) compares against this
/// same wording: one statement of it, not one per suite.
pub(crate) fn already_exists(prompt_router_name: &str, held_by_arn: &str) -> String {
    let id = held_by_arn
        .rsplit_once('/')
        .map_or(held_by_arn, |(_, id)| id);
    format!("A router named {prompt_router_name} already exists: {id}.")
}

/// The sentence Amazon Bedrock answers a create asking for a different router under a name
/// already taken. The fixed text is `Failed to create the resource because the prompt router
/// with name ` and ` already exists.`; the ONE variable part is the name THE REQUEST asked for,
/// so nothing of the router holding it reaches the sentence.
pub(crate) fn name_already_taken(prompt_router_name: &str) -> String {
    format!(
        "Failed to create the resource because the prompt router with name \
         {prompt_router_name} already exists."
    )
}

/// A create body with only the required members, at a routing criteria the service accepts.
fn create_body(name: &str, quality_difference: f64) -> Value {
    json!({
        "promptRouterName": name,
        "models": [{ "modelArn": MODEL_ARNS[0] }],
        "fallbackModel": { "modelArn": MODEL_ARNS[1] },
        "routingCriteria": { "responseQualityDifference": quality_difference },
    })
}

async fn create(emu: &Emulator, body: Value) -> crate::support::Reply {
    emu.call("POST", "/prompt-routers", Some(body)).await
}

async fn get(emu: &Emulator, arn: &str) -> crate::support::Reply {
    emu.call("GET", &format!("/prompt-routers/{}", label(arn)), None)
        .await
}

/// Every summary `ListPromptRouters` reports for the routers this account created
/// (`type=custom`, the other member of `PromptRouterType`).
async fn custom_summaries(emu: &Emulator) -> Vec<Value> {
    let reply = emu
        .call("GET", "/prompt-routers?type=custom", None)
        .await;
    assert_eq!(
        reply.status, 200,
        "ListPromptRouters(type=custom) must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("promptRouterSummaries")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "promptRouterSummaries must be a present array, got {:?}",
                reply.body
            )
        })
        .clone()
}

/// How a row's SECOND create differs from the first, beside carrying the same name.
enum SecondRequest {
    /// Another routing criteria the service accepts, so the create asks for a router of its
    /// own under the taken name.
    OtherCriteria,
    /// The optional members a create may carry beside the required ones, which likewise make
    /// it a create of another router.
    WithOptionalMembers,
    /// An `@idempotencyToken` beside the first create's own members — which a REFUSED create
    /// must not record, so the same token under a free name still mints a router of its own.
    /// The token names the request, not the router, so this re-submits the router that holds
    /// the name.
    WithToken(&'static str),
    /// Byte for byte what the first create carried: a re-submission of the router the name
    /// already names.
    Identical,
}

impl SecondRequest {
    /// Whether the second create asks for the router that already HOLDS the name — every
    /// member beside the name and the idempotency token being the holder's — which is what
    /// picks which of the two refusals the taken name earns.
    fn asks_for_the_held_router(&self) -> bool {
        match self {
            SecondRequest::WithToken(_) | SecondRequest::Identical => true,
            SecondRequest::OtherCriteria | SecondRequest::WithOptionalMembers => false,
        }
    }
}

struct Row {
    /// The name both creates carry. Owned, so a row can state a name at the published
    /// maximum length without writing 64 characters out.
    name: String,
    /// The criteria the FIRST create stored, which the refusal must leave in place.
    first_quality: f64,
    second: SecondRequest,
}

#[tokio::test]
async fn a_name_another_router_holds_is_refused_as_the_request_it_is() {
    let rows = [
        Row {
            // The shortest name `PromptRouterName` admits (length 1..64).
            name: "a".to_string(),
            first_quality: 0.0,
            second: SecondRequest::OtherCriteria,
        },
        Row {
            // The space the pattern admits between alphanumerics.
            name: "collision router".to_string(),
            first_quality: 10.0,
            second: SecondRequest::WithOptionalMembers,
        },
        Row {
            // The other two separators the pattern admits, and digits.
            name: "collision_router-2".to_string(),
            first_quality: 55.0,
            second: SecondRequest::WithToken("CollisionToken2"),
        },
        Row {
            // The published maximum length.
            name: "p".repeat(64),
            first_quality: 100.0,
            second: SecondRequest::Identical,
        },
        Row {
            // Digits alone, which the pattern's `[0-9a-zA-Z]` class admits.
            name: "20261218".to_string(),
            first_quality: 45.0,
            second: SecondRequest::OtherCriteria,
        },
    ];

    let emu = emulator();
    for (index, row) in rows.iter().enumerate() {
        let case = format!("promptRouterName={:?}", row.name);

        let first = create(&emu, create_body(&row.name, row.first_quality)).await;
        assert_eq!(
            first.status, 200,
            "case {case}: the first create must be admitted, got {} {:?}",
            first.status, first.body
        );
        let arn = first.text("promptRouterArn");
        let before = get(&emu, &arn).await;
        assert_eq!(
            before.status, 200,
            "case {case}: the created router must be readable, got {} {:?}",
            before.status, before.body
        );

        let mut body = create_body(&row.name, row.first_quality);
        match row.second {
            SecondRequest::OtherCriteria => {
                body["routingCriteria"] = json!({ "responseQualityDifference": 20.0 });
            }
            SecondRequest::WithOptionalMembers => {
                body["description"] = json!("a second router under a taken name");
                body["tags"] = json!([{ "key": "team", "value": "search" }]);
                body["models"] = json!([
                    { "modelArn": MODEL_ARNS[1] },
                    { "modelArn": MODEL_ARNS[2] },
                ]);
            }
            SecondRequest::WithToken(token) => {
                body["clientRequestToken"] = json!(token);
            }
            SecondRequest::Identical => {}
        }

        let refused = create(&emu, body).await;
        assert_eq!(
            refused.status, 400,
            "case {case}: a create for a name another router holds must be refused, got {} \
             {:?}",
            refused.status, refused.body
        );
        // A create re-submitting the router that holds the name asks for a resource that
        // exists; one asking for another router under that name submits a name it cannot
        // have. Each keeps its own class and its own sentence.
        let (expected_class, expected) = if row.second.asks_for_the_held_router() {
            (RESUBMITTED_ROUTER_CLASS, already_exists(&row.name, &arn))
        } else {
            (TAKEN_NAME_CLASS, name_already_taken(&row.name))
        };
        assert_eq!(
            refused.error.as_deref(),
            Some(expected_class),
            "case {case}: the refusal belongs to {expected_class}, got {:?}",
            refused.error
        );
        let stated = refused
            .body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            stated, expected,
            "case {case}: expected the message {expected:?}, got {:?}",
            refused.body
        );
        // The name the request asked for is a variable part of both sentences; the id of the
        // router holding it reaches only the one that reports that router.
        let held_id = arn.rsplit_once('/').map_or(arn.as_str(), |(_, id)| id);
        assert_eq!(
            stated.contains(held_id),
            row.second.asks_for_the_held_router(),
            "case {case}: only the re-submission names the router holding the name, got \
             {stated:?}"
        );
        assert!(
            stated.contains(row.name.as_str()),
            "case {case}: the sentence names the name the request asked for, got {stated:?}"
        );

        // The refusal wrote nothing: the router holding the name reports exactly what it
        // was created with, member for member.
        let after = get(&emu, &arn).await;
        assert_eq!(
            after.body, before.body,
            "case {case}: the refused create must leave the router it collided with \
             untouched, it was {:?} and is now {:?}",
            before.body, after.body
        );

        // And the account carries exactly ONE router under the name.
        let named: Vec<Value> = custom_summaries(&emu)
            .await
            .into_iter()
            .filter(|summary| {
                summary.get("promptRouterName").and_then(Value::as_str) == Some(row.name.as_str())
            })
            .collect();
        assert_eq!(
            named.len(),
            1,
            "case {case}: exactly one router of the account carries the name, the listing \
             reported {named:?}"
        );
        assert_eq!(
            named[0].get("routingCriteria").cloned().unwrap_or(Value::Null),
            json!({ "responseQualityDifference": row.first_quality }),
            "case {case}: the listed router keeps the criteria its create stored, got {:?}",
            named[0].get("routingCriteria")
        );
        assert_eq!(
            named[0].get("promptRouterArn").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {case}: the one router under the name is the one the first create minted, \
             got {:?}",
            named[0].get("promptRouterArn")
        );

        // A free name still creates normally — and when the refused request carried a
        // token, that token minted nothing, so it is free to mint here.
        let fresh_name = format!("fresh router {index}");
        let mut fresh = create_body(&fresh_name, 5.0);
        if let SecondRequest::WithToken(token) = row.second {
            fresh["clientRequestToken"] = json!(token);
        }
        let minted = create(&emu, fresh).await;
        assert_eq!(
            minted.status, 200,
            "case {case}: a create under the free name {fresh_name:?} must be admitted, got \
             {} {:?}",
            minted.status, minted.body
        );
        let fresh_arn = minted.text("promptRouterArn");
        assert_ne!(
            fresh_arn, arn,
            "case {case}: the create under {fresh_name:?} must mint a router of its own"
        );
        let read = get(&emu, &fresh_arn).await;
        assert_eq!(
            read.status, 200,
            "case {case}: the router minted under {fresh_name:?} must be readable, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body.get("promptRouterName").and_then(Value::as_str),
            Some(fresh_name.as_str()),
            "case {case}: the read reports the name its create carried, got {:?}",
            read.body
        );
    }
}

/// The CONTROL that bounds the refusal: it turns on the name the request asks for being the
/// one another router HOLDS, not on resembling it. Each candidate below differs from the held
/// name by one thing `PromptRouterName` admits — a different separator, no separator, one
/// more character, a digit appended — so each is a name of its own: it is admitted, mints a
/// router of its own, and reads back under the name its create carried. The held name itself
/// still conflicts afterwards, so the candidates did not take it over.
#[tokio::test]
async fn a_name_that_only_resembles_a_held_one_is_admitted() {
    let held = "collision router";

    let emu = emulator();
    let first = create(&emu, create_body(held, 0.0)).await;
    assert_eq!(
        first.status, 200,
        "the create holding {held:?} must be admitted, got {} {:?}",
        first.status, first.body
    );
    let held_arn = first.text("promptRouterArn");

    // Each row differs from `held` in exactly one way the member's pattern
    // `^([0-9a-zA-Z][ _-]?)+$` admits (`smithy_query(query="shape",shape="PromptRouterName")`).
    let candidates = [
        "collision_router",
        "collision-router",
        "collisionrouter",
        "collision router 2",
        "collision route",
    ];
    let mut minted_arns: Vec<String> = vec![held_arn.clone()];
    for candidate in candidates {
        let case = format!("promptRouterName={candidate:?}");
        assert_ne!(
            candidate, held,
            "case {case}: a control row must differ from the held name"
        );

        let reply = create(&emu, create_body(candidate, 0.0)).await;
        assert_eq!(
            reply.status, 200,
            "case {case}: a name no router holds must be admitted, got {} {:?}",
            reply.status, reply.body
        );
        let arn = reply.text("promptRouterArn");
        assert!(
            !minted_arns.contains(&arn),
            "case {case}: the create must mint a router of its own, got {arn:?} which is \
             already held by {minted_arns:?}"
        );
        minted_arns.push(arn.clone());

        let read = get(&emu, &arn).await;
        assert_eq!(
            read.status, 200,
            "case {case}: the minted router must be readable, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body.get("promptRouterName").and_then(Value::as_str),
            Some(candidate),
            "case {case}: the read reports the name its create carried, got {:?}",
            read.body
        );
    }

    // And the held name is still held, by the router that took it first.
    let refused = create(&emu, create_body(held, 20.0)).await;
    assert_eq!(
        refused.status, 400,
        "case promptRouterName={held:?}: the held name must still be refused, got {} {:?}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error.as_deref(),
        Some(TAKEN_NAME_CLASS),
        "case promptRouterName={held:?}: a create asking for another router under the held \
         name submits a name it cannot have, got {:?}",
        refused.error
    );
    let expected = name_already_taken(held);
    let stated = refused
        .body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert_eq!(
        stated, expected,
        "case promptRouterName={held:?}: expected the message {expected:?}, got {:?}",
        refused.body
    );

    // And on that same name, a create RE-SUBMITTING the router holding it is answered as the
    // conflict with that router instead, naming the router the caller already has.
    let resubmitted = create(&emu, create_body(held, 0.0)).await;
    assert_eq!(
        (resubmitted.status, resubmitted.error.as_deref()),
        (400, Some(RESUBMITTED_ROUTER_CLASS)),
        "case promptRouterName={held:?}: re-submitting the router that holds the name is the \
         conflict with it, got {} {:?}",
        resubmitted.status,
        resubmitted.body
    );
    let expected = already_exists(held, &held_arn);
    let stated = resubmitted
        .body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert_eq!(
        stated, expected,
        "case promptRouterName={held:?}: expected the message {expected:?}, got {:?}",
        resubmitted.body
    );
}
