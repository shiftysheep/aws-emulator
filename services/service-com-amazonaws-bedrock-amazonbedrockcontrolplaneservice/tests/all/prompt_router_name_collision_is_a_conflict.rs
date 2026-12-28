// SPDX-License-Identifier: CC0-1.0

//! `CreatePromptRouter` for a `promptRouterName` the account and region already holds.
//!
//! The rule, asserted over a SET of inputs rather than over one recorded request: a name
//! another router of this account and region already holds cannot be given to a SECOND router,
//! so a create under it collides with the router that is already there and is refused 400
//! `ConflictException` — Amazon Bedrock reports the taken name as the conflict with the router
//! that holds it — in the sentence
//! naming the name asked for and the ID of the router holding it. WHAT ELSE the second request
//! carries does not change that: the same criteria or another, the optional members or none, a
//! `clientRequestToken` or none, all collide with the same router and earn the same refusal.
//! Being a refusal, it writes nothing: the router holding the name keeps every member it was
//! created with, exactly one router of the account carries the name, the refused request's
//! `clientRequestToken` is not recorded, and the next create under a free name is admitted
//! and readable.
//!
//! The class and the sentence are the ones this service answers with
//! (`crate::state::prompt_router_already_exists_message`), which the crate's own
//! refusal-wording suite reads at the same operation.
//!
//! `promptRouterName` is documented "The name must be unique within your Amazon Web
//! Services account in the current region" and is modelled `PromptRouterName`, length
//! 1..64, pattern `^([0-9a-zA-Z][ _-]?)+$`
//! (`smithy_query(query="operation",operation="CreatePromptRouter")`,
//! `smithy_query(query="shape",shape="PromptRouterName")`), so the rows below span that
//! shape: the shortest admitted name, names carrying each separator the pattern admits,
//! a name at the published maximum length and one of digits alone. They also span the SHAPE OF
//! THE SECOND REQUEST — a different routing criteria, extra optional members, a
//! `clientRequestToken`, and a body identical to the first — none of which changes the refusal
//! the taken name earns.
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

/// The class a create under a name another router of the account and region already holds is
/// refused under: Amazon Bedrock reports the taken name as the conflict with the router that
/// holds it, the modelled `ConflictException` (`@httpError 400`).
///
/// `pub(crate)` for the sibling suite that reads WHICH of a create's faults the one sentence
/// reports ([`crate::prompt_router_create_refusal_classes`]).
pub(crate) const COLLISION_CLASS: &str = "ConflictException";

/// The sentence Amazon Bedrock answers a create whose name another router already holds. The
/// fixed text is `A router named `, ` already exists: ` and the closing `.`; the variable parts
/// are the name THE REQUEST asked for and the ID of the router that already holds it.
///
/// `pub(crate)` because the sibling suite that reads WHICH of a create's faults the one
/// sentence reports ([`crate::prompt_router_create_refusal_classes`]) compares against this
/// same wording: one statement of it, not one per suite.
pub(crate) fn already_exists(prompt_router_name: &str, held_by: &str) -> String {
    format!("A router named {prompt_router_name} already exists: {held_by}.")
}

/// The router ID inside `arn`: the resource half, which is what the collision sentence names
/// the holder by and what a read of that router is taken by.
///
/// `pub(crate)` for the sibling suites that word the same sentence.
pub(crate) fn router_id(arn: &str) -> &str {
    arn.rsplit_once('/').map_or(arn, |(_, id)| id)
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
    WithOptionalMembers,    /// An `@idempotencyToken` beside the first create's own members — which a REFUSED create
    /// must not record, so the same token under a free name still mints a router of its own.
    WithToken(&'static str),
    /// Byte for byte what the first create carried.
    Identical,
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
async fn a_name_another_router_holds_is_the_conflict_with_that_router() {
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
        // Whatever else the second create carries, it collides with the router that already
        // holds the name: the resource-state conflict with that router, in the sentence
        // naming the name asked for and the id of the router holding it.
        let held_id = router_id(&arn).to_string();
        let expected = already_exists(&row.name, &held_id);
        assert_eq!(
            refused.error.as_deref(),
            Some(COLLISION_CLASS),
            "case {case}: the refusal belongs to {COLLISION_CLASS}, got {:?}",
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
        // The sentence's variable parts are the name the request asked for and the id of the
        // router that holds it.
        assert!(
            stated.contains(held_id.as_str()),
            "case {case}: the sentence names the router holding the name \
             ({held_id}), got {stated:?}"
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
        Some(COLLISION_CLASS),
        "case promptRouterName={held:?}: a create under the held name collides with the \
         router holding it, got {:?}",
        refused.error
    );
    let expected = already_exists(held, router_id(&held_arn));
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

    // And on that same name, a create carrying the holder's own members is the same conflict,
    // naming the router the caller already has.
    let resubmitted = create(&emu, create_body(held, 0.0)).await;
    assert_eq!(
        (resubmitted.status, resubmitted.error.as_deref()),
        (400, Some(COLLISION_CLASS)),
        "case promptRouterName={held:?}: a create carrying the holder's own members is the \
         conflict with it, got {} {:?}",
        resubmitted.status,
        resubmitted.body
    );
    let expected = already_exists(held, router_id(&held_arn));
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

/// RULE, read off the REQUEST and off the STORE: the sentence states the name THE
/// REQUEST asked for and the id of the router that holds it, so several routers of one account
/// each earn a sentence naming their own name and their own holder — and the router holding it
/// is left readable, which is how a caller recovers.
///
/// The rows are several names held by several routers, with the collisions driven in a
/// different order than the creates, so a sentence that named the last minted router or a
/// constant fails: only the pair the request asked for and the router holding that name
/// satisfies every row.
#[tokio::test]
async fn the_conflict_states_the_name_the_request_asked_for_and_the_router_holding_it() {
    let emu = emulator();

    let names = ["holder one", "holder_two", "holder-3", "4"];
    let mut held: Vec<(&str, String)> = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let minted = create(&emu, create_body(name, (index as f64) * 5.0)).await;
        assert_eq!(
            minted.status, 200,
            "case {name:?}: the create holding the name must be admitted, got {} {:?}",
            minted.status, minted.body
        );
        held.push((name, minted.text("promptRouterArn")));
    }

    // Collided in the reverse of the order they were minted in, so a sentence naming the
    // newest router passes no row but the first.
    for (name, arn) in held.iter().rev() {
        let case = format!("promptRouterName={name:?}");
        let refused = create(&emu, create_body(name, 100.0)).await;
        assert_eq!(
            (refused.status, refused.error.as_deref()),
            (400, Some(COLLISION_CLASS)),
            "case {case}: a create under a held name is the conflict with its holder, got {} \
             {:?}",
            refused.status,
            refused.body
        );
        let stated = refused
            .body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let expected = already_exists(name, router_id(arn));
        assert_eq!(
            stated, expected,
            "case {case}: expected the message {expected:?}, got {:?}",
            refused.body
        );

        // The router holding the name is left as it was, which is what a caller reads next:
        // it addresses that router and no other.
        let read = get(&emu, arn).await;
        assert_eq!(
            read.status, 200,
            "case {case}: the router holding the name must read back, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body.get("promptRouterName").and_then(Value::as_str),
            Some(*name),
            "case {case}: the router holding the name must be the one the sentence is about, \
             got {:?}",
            read.body
        );
        assert!(
            stated.contains(router_id(arn)),
            "case {case}: the sentence names the holder's id, got {stated:?}"
        );
    }
}

/// RULE: the id the conflict names RESOLVES — it is the id of the router that holds the name,
/// so a caller that reads the sentence can address that router and find the name it asked for
/// on it. That is what the id is FOR, and it is what tells this sentence from one carrying any
/// other twelve-digit value.
///
/// The rows span what the rule generalises over: how many routers the account holds when the
/// collision happens (the holder alone, and the holder behind several later routers), so a
/// sentence naming the newest router or the last one minted satisfies no row but one. Each row
/// takes the id out of the sentence, puts it back into the resource half of a prompt-router
/// ARN, and reads THAT router: the name on it is the name the refused create asked for.
#[tokio::test]
async fn the_id_the_conflict_names_addresses_the_router_holding_the_name() {
    /// The id the sentence `A router named <name> already exists: <id>.` names.
    fn stated_id(sentence: &str) -> &str {
        sentence
            .rsplit_once(": ")
            .map_or("", |(_, tail)| tail.trim_end_matches('.'))
    }

    /// `arn` with its resource half replaced by `id`, which is how a caller turns the id the
    /// sentence names back into something a read is taken by.
    fn arn_of_id(arn: &str, id: &str) -> String {
        match arn.rsplit_once('/') {
            Some((prefix, _)) => format!("{prefix}/{id}"),
            None => id.to_string(),
        }
    }

    let emu = emulator();
    // (case, the name the holder takes, how many routers are minted AFTER it)
    let rows: &[(&str, &str, usize)] = &[
        ("the holder is the only router of the account", "sole holder", 0),
        ("the holder is behind three later routers", "earlier holder", 3),
    ];
    for (case, name, later) in rows {
        let holder = create(&emu, create_body(name, 0.0)).await;
        assert_eq!(
            holder.status, 200,
            "case {case}: the create holding {name:?} must be admitted, got {} {:?}",
            holder.status, holder.body
        );
        let held_arn = holder.text("promptRouterArn");

        for index in 0..*later {
            let fresh = format!("{name} later {index}");
            let minted = create(&emu, create_body(&fresh, 5.0)).await;
            assert_eq!(
                minted.status, 200,
                "case {case}: the create under {fresh:?} must be admitted, got {} {:?}",
                minted.status, minted.body
            );
        }

        let refused = create(&emu, create_body(name, 20.0)).await;
        assert_eq!(
            (refused.status, refused.error.as_deref()),
            (400, Some(COLLISION_CLASS)),
            "case {case}: the create under the held name is the conflict with its holder, got \
             {} {:?}",
            refused.status,
            refused.body
        );
        let stated = refused
            .body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let named = stated_id(&stated);
        assert_eq!(
            named,
            router_id(&held_arn),
            "case {case}: the sentence must name the holder's id, got {stated:?}"
        );

        // And that id addresses the holder: read the router the id names and find the name the
        // refused create asked for on it.
        let addressed = get(&emu, &arn_of_id(&held_arn, named)).await;
        assert_eq!(
            addressed.status, 200,
            "case {case}: the router the sentence's id names must read back, got {} {:?}",
            addressed.status, addressed.body
        );
        assert_eq!(
            addressed.body.get("promptRouterName").and_then(Value::as_str),
            Some(*name),
            "case {case}: the router the sentence's id names must hold {name:?}, got {:?}",
            addressed.body
        );
    }
}
