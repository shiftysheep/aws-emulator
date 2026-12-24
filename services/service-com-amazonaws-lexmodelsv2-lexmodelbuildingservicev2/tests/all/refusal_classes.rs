// SPDX-License-Identifier: CC0-1.0

//! Which refusal this service answers a request it does not serve with, and what that
//! refusal says.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the modelled constraints and the error envelopes are
//! exercised exactly as a client sees them. The harness and the bot, locale and intent setup
//! are the other suites', reused rather than copied.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * the alias Amazon Lex keeps for testing a bot is the service's own: a delete addressing
//!   it is refused as a request field that isn't valid, and the alias is still served by
//!   every read afterwards;
//! * a name a sibling resource of the same scope already carries is a request field that
//!   isn't valid — the modelled precondition failure — rather than a conflicting resource
//!   STATE a client could retry unchanged;
//! * a write resolves the resource it ADDRESSES as well as the parents that resource hangs
//!   off, and states each absence as the resource it is: the service's sentence for the
//!   addressed resource, or its sentence for a parent;
//! * an intent may be based only on a built-in intent Amazon Lex publishes, and a slot may
//!   elicit values only for a slot type that resolves — a published built-in or one of the
//!   locale's own — so a reference naming neither is refused, creating nothing;
//! * an update resolves the resource its path addresses BEFORE the members of its body, so a
//!   resource that is gone is reported as gone whatever the body asked for.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::ops::types::TestSetStorageLocation;
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{
    call, create_bot, create_body, emulator, emulator_with_engine, error_code, member, text,
};
use crate::bot_locale::{host_bot, locale_body, locale_uri, locales_uri};
use crate::intents_and_builds::{create_intent, intent_body, intent_uri, intents_uri};
use crate::slots::{listed_slot_names, slot_body, slots_uri};

/// The working copy every resource of these rows is authored in.
const DRAFT: &str = "DRAFT";

/// The locale every row authors in, which [`state::SUPPORTED_LOCALES`] carries.
const LOCALE: &str = "en_US";

/// An IAM role ARN satisfying the modelled `RoleArn` shape, for the seeded test sets.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/lex-refusal-classes";

/// `ListBotAliases`' URI: `POST /bots/{botId}/botaliases`, which `CreateBotAlias` is under
/// `PUT`.
fn aliases_uri(bot_id: &str) -> String {
    format!("/bots/{bot_id}/botaliases")
}

/// One alias addressed by its own id: `DescribeBotAlias` under `GET`, `DeleteBotAlias` under
/// `DELETE` and `UpdateBotAlias` under `PUT`.
fn alias_uri(bot_id: &str, bot_alias_id: &str) -> String {
    format!("{}/{bot_alias_id}", aliases_uri(bot_id))
}

/// The `botAliasId`s `ListBotAliases` reports for one bot.
async fn listed_alias_ids(router: &MultiServiceRouter, bot_id: &str) -> Vec<String> {
    let (status, listed) = call(router, "POST", &aliases_uri(bot_id), Some(json!({}))).await;
    assert_eq!(
        status, 200,
        "expected ListBotAliases to answer 200, got {status} {listed:?}"
    );
    member(&listed, "botAliasSummaries")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| text(summary, "botAliasId"))
        .collect()
}

/// RULE: the alias Amazon Lex keeps for testing a bot is not the caller's to remove, so a
/// `DeleteBotAlias` addressing its service-assigned id is refused as the request field that
/// isn't valid (the modelled `ValidationException`, HTTP 400) and the alias is still served by
/// every read afterwards — while an alias a caller created IS removed by the same call.
///
/// The rows differ in the bot the alias belongs to — what it was created with, its type and
/// the shape of its name — none of which changes that the alias is the service's.
#[tokio::test]
async fn deleting_the_alias_amazon_lex_keeps_for_testing_a_bot_is_refused() {
    let router = emulator();

    // (case, the CreateBot body)
    let rows: [(&str, Value); 3] = [
        (
            "a bot created with only the required members",
            create_body("TestAliasMinimalBot", 300, json!({})),
        ),
        (
            "a bot whose test alias was tagged as it was created",
            create_body(
                "TestAliasTaggedBot",
                1_800,
                json!({ "testBotAliasTags": { "env": "test" } }),
            ),
        ),
        (
            "a bot whose name uses the separators the pattern allows",
            create_body("Test_Alias-Bot_3", 60, json!({})),
        ),
    ];

    for (case, body) in rows {
        let bot_id = create_bot(&router, &body).await;

        let (status, refused) = call(
            &router,
            "DELETE",
            &alias_uri(&bot_id, state::TEST_BOT_ALIAS_ID),
            None,
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), text(&refused, "message")),
            (
                400,
                "ValidationException",
                state::CANNOT_DELETE_TEST_BOT_ALIAS_MESSAGE.to_string()
            ),
            "case {case:?}: expected the modelled refusal of the test alias, got {status} \
             {refused:?}"
        );
        // The sentence is fixed text: nothing the request carried reaches it.
        assert!(
            !text(&refused, "message").contains(&bot_id),
            "case {case:?}: the sentence names no identifier, got {refused:?}"
        );

        // The alias is still there, still ready for use on the bot's working copy.
        let (status, described) = call(
            &router,
            "GET",
            &alias_uri(&bot_id, state::TEST_BOT_ALIAS_ID),
            None,
        )
        .await;
        assert_eq!(
            (
                status,
                text(&described, "botAliasName"),
                text(&described, "botAliasStatus"),
                text(&described, "botVersion"),
            ),
            (
                200,
                state::TEST_BOT_ALIAS_NAME.to_string(),
                state::BOT_ALIAS_STATUS_AVAILABLE.to_string(),
                DRAFT.to_string(),
            ),
            "case {case:?}: the refused delete must leave the test alias as it was, got \
             {status} {described:?}"
        );
        assert!(
            listed_alias_ids(&router, &bot_id)
                .await
                .contains(&state::TEST_BOT_ALIAS_ID.to_string()),
            "case {case:?}: the test alias must keep appearing in the listing"
        );

        // The same call DOES remove an alias the caller created, which is what makes the
        // rows above a refusal of that one alias rather than of every delete.
        let (status, created) = call(
            &router,
            "PUT",
            &aliases_uri(&bot_id),
            Some(json!({ "botAliasName": "Removable" })),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected CreateBotAlias to answer 202, got {status} {created:?}"
        );
        let alias_id = text(&created, "botAliasId");
        let (status, deleted) = call(&router, "DELETE", &alias_uri(&bot_id, &alias_id), None).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected the caller's alias to be removed, got {status} {deleted:?}"
        );
        assert!(
            !listed_alias_ids(&router, &bot_id).await.contains(&alias_id),
            "case {case:?}: the removed alias must stop being listed"
        );
    }
}

/// RULE: a `botAliasName` a sibling alias of the same bot already carries is a request field
/// that isn't valid — the modelled `PreconditionFailedException` (HTTP 412) — stated with the
/// name the request sent, and nothing is created; the same name under ANOTHER bot is free.
///
/// The rows differ in the form and length of the name, and in whether the name is one the
/// caller created or the one Amazon Lex created with the bot.
#[tokio::test]
async fn an_alias_name_the_bot_already_carries_is_refused_as_a_precondition() {
    let router = emulator();
    let bot_id = host_bot(&router, "DuplicateAliasBot").await;
    let other_bot = host_bot(&router, "DuplicateAliasOtherBot").await;

    // (case, the name the second create asks for, whether this suite creates it first)
    let rows: [(&str, String, bool); 4] = [
        ("a short name", "Prod".to_string(), true),
        (
            "a name using the separators the pattern allows",
            "Live_Alias-2".to_string(),
            true,
        ),
        (
            "a name of a hundred characters, the published maximum",
            "Alias".chars().cycle().take(100).collect(),
            true,
        ),
        (
            "the name of the alias Amazon Lex created with the bot",
            state::TEST_BOT_ALIAS_NAME.to_string(),
            false,
        ),
    ];

    for (case, name, create_first) in rows {
        if create_first {
            let (status, created) = call(
                &router,
                "PUT",
                &aliases_uri(&bot_id),
                Some(json!({ "botAliasName": name })),
            )
            .await;
            assert_eq!(
                status, 202,
                "case {case:?}: the first create must be accepted, got {status} {created:?}"
            );
        }
        let before = listed_alias_ids(&router, &bot_id).await;

        let (status, refused) = call(
            &router,
            "PUT",
            &aliases_uri(&bot_id),
            Some(json!({ "botAliasName": name })),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), text(&refused, "message")),
            (
                412,
                "PreconditionFailedException",
                state::name_already_exists(state::BOT_ALIAS_RESOURCE_LABEL, &name)
            ),
            "case {case:?}: expected the modelled precondition failure naming {name:?}, got \
             {status} {refused:?}"
        );
        assert_eq!(
            listed_alias_ids(&router, &bot_id).await,
            before,
            "case {case:?}: a refused create must leave the bot's aliases as they were"
        );

        // Another bot holds its own names, so a name a CALLER created is free there — while
        // the name Amazon Lex creates with every bot is taken under each of them.
        let (status, elsewhere) = call(
            &router,
            "PUT",
            &aliases_uri(&other_bot),
            Some(json!({ "botAliasName": name })),
        )
        .await;
        let expected_elsewhere = if create_first { 202 } else { 412 };
        assert_eq!(
            status, expected_elsewhere,
            "case {case:?}: expected {expected_elsewhere} under another bot, got {status} \
             {elsewhere:?}"
        );
    }
}

/// RULE: a write resolves the resource its path ADDRESSES as well as the parents that
/// resource hangs off, and states each absence as the resource it is — the service's sentence
/// for a resource it does not hold when the addressed resource is gone, and its sentence for a
/// parent when a parent is.
///
/// The rows span the operations this service words that pair of sentences on and both sides
/// of the distinction: an alias, a locale and an intent, each addressed on a parent that is
/// there and on one that is not.
#[tokio::test]
async fn a_refusal_names_the_resource_the_request_addresses_not_its_parent() {
    let router = emulator();
    let bot_id = host_bot(&router, "AddressedResourceBot").await;
    let (status, created) = call(
        &router,
        "PUT",
        &locales_uri(&bot_id, DRAFT),
        Some(locale_body(LOCALE, 0.4, json!({}))),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup CreateBotLocale: expected 202, got {status} {created:?}"
    );
    let intent_id = create_intent(
        &router,
        &bot_id,
        LOCALE,
        &intent_body("AddressedIntent", json!({})),
    )
    .await;

    // An id in the shape the modelled `Id` fixes that names no record: minting draws from
    // the upper-case alphanumerics, so a lower-case id is well formed and resolves to
    // nothing.
    let absent = "nosuchid00";
    let absent_resource = state::RESOURCE_NOT_FOUND_MESSAGE;
    let absent_parent = state::PARENT_RESOURCE_NOT_FOUND_MESSAGE;

    // (case, method, uri, body, the sentence the refusal must state)
    let rows: Vec<(&str, &str, String, Value, &str)> = vec![
        (
            "UpdateBotAlias on an alias id the bot holds none under",
            "PUT",
            alias_uri(&bot_id, absent),
            json!({ "botAliasName": "Renamed" }),
            absent_resource,
        ),
        (
            "UpdateBotAlias on an alias of a bot this service does not hold",
            "PUT",
            alias_uri(absent, state::TEST_BOT_ALIAS_ID),
            json!({ "botAliasName": "Renamed" }),
            absent_parent,
        ),
        (
            "UpdateBotLocale on a locale the bot version does not hold",
            "PUT",
            locale_uri(&bot_id, DRAFT, "de_DE"),
            locale_body("de_DE", 0.4, json!({})),
            absent_resource,
        ),
        (
            "UpdateBotLocale on a locale of a bot this service does not hold",
            "PUT",
            locale_uri(absent, DRAFT, LOCALE),
            locale_body(LOCALE, 0.4, json!({})),
            absent_parent,
        ),
        (
            "UpdateIntent on an intent id the locale holds none under",
            "PUT",
            intent_uri(&bot_id, DRAFT, LOCALE, absent),
            intent_body("Renamed", json!({})),
            absent_resource,
        ),
        (
            "UpdateIntent on an intent of a locale the bot version does not hold",
            "PUT",
            intent_uri(&bot_id, DRAFT, "de_DE", &intent_id),
            intent_body("Renamed", json!({})),
            absent_parent,
        ),
        (
            "DeleteBotAlias on an alias id the bot holds none under",
            "DELETE",
            alias_uri(&bot_id, absent),
            Value::Null,
            absent_resource,
        ),
    ];

    for (case, method, uri, body, expected) in rows {
        let request = if body.is_null() { None } else { Some(body) };
        let (status, refused) = call(&router, method, &uri, request).await;
        assert_eq!(
            (status, error_code(&refused), text(&refused, "message")),
            (
                412,
                "PreconditionFailedException",
                expected.to_string()
            ),
            "case {case:?}: expected the sentence for the resource that is missing, got \
             {status} {refused:?}"
        );
    }

    // The same writes ARE served where every resource resolves, so the rows above are
    // refusals of a lookup rather than of the request itself.
    let (status, renamed) = call(
        &router,
        "PUT",
        &intent_uri(&bot_id, DRAFT, LOCALE, &intent_id),
        Some(intent_body("AddressedIntentRenamed", json!({}))),
    )
    .await;
    assert_eq!(
        (status, text(&renamed, "intentName")),
        (200, "AddressedIntentRenamed".to_string()),
        "an update naming resources that resolve must be served, got {status} {renamed:?}"
    );
}

/// RULE: an intent may be based only on a built-in intent Amazon Lex publishes
/// ([`state::BUILT_IN_INTENT_SIGNATURES`]), so a `parentIntentSignature` naming none is
/// refused with the modelled `ValidationException` (HTTP 400), stating the signature the
/// request sent, and no intent is created or changed.
///
/// The rows differ in HOW the signature misses the catalogue — a name Amazon Lex publishes no
/// intent under, the namespace alone, a built-in SLOT TYPE signature, another case of a
/// published signature and a custom name — and the published signatures that ARE accepted are
/// read back through `DescribeIntent`.
#[tokio::test]
async fn a_parent_intent_signature_must_name_a_published_built_in_intent() {
    let router = emulator();
    let bot_id = host_bot(&router, "ParentSignatureBot").await;
    let (status, created) = call(
        &router,
        "PUT",
        &locales_uri(&bot_id, DRAFT),
        Some(locale_body(LOCALE, 0.4, json!({}))),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup CreateBotLocale: expected 202, got {status} {created:?}"
    );
    let authored = create_intent(
        &router,
        &bot_id,
        LOCALE,
        &intent_body("AuthoredIntent", json!({})),
    )
    .await;

    // (case, the signature the request sends)
    let refused_rows: [(&str, &str); 5] = [
        ("a name no built-in intent carries", "AMAZON.HelperIntent"),
        ("the AMAZON namespace alone", "AMAZON."),
        ("a built-in slot type signature", "AMAZON.Number"),
        ("another case of a published signature", "amazon.helpintent"),
        ("a custom name", "OrderFlowers"),
    ];

    for (case, signature) in refused_rows {
        let expected = state::unknown_parent_intent_signature_message(signature);
        let (status, refused) = call(
            &router,
            "PUT",
            &intents_uri(&bot_id, DRAFT, LOCALE),
            Some(intent_body(
                "DerivedIntent",
                json!({ "parentIntentSignature": signature }),
            )),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), text(&refused, "message")),
            (400, "ValidationException", expected.clone()),
            "case {case:?}: expected the modelled refusal naming the signature, got {status} \
             {refused:?}"
        );

        // Nothing was created: the name the refused create asked for is still free, which is
        // what a create under it proves — and the same signature is refused on the UPDATE of
        // an intent that does exist, leaving that intent as it was.
        let (status, refused_update) = call(
            &router,
            "PUT",
            &intent_uri(&bot_id, DRAFT, LOCALE, &authored),
            Some(intent_body(
                "AuthoredIntent",
                json!({ "parentIntentSignature": signature }),
            )),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused_update), text(&refused_update, "message")),
            (400, "ValidationException", expected),
            "case {case:?}: expected UpdateIntent to refuse the same signature, got {status} \
             {refused_update:?}"
        );
        let (status, read) = call(
            &router,
            "GET",
            &intent_uri(&bot_id, DRAFT, LOCALE, &authored),
            None,
        )
        .await;
        assert_eq!(
            (status, member(&read, "parentIntentSignature")),
            (200, Value::Null),
            "case {case:?}: a refused update must leave the intent unbased, got {status} \
             {read:?}"
        );
    }

    // Every signature the catalogue publishes IS accepted, and the intent reads back based on
    // it. Each gets a name of its own, since an intent name is unique in its locale.
    for (index, signature) in state::BUILT_IN_INTENT_SIGNATURES.iter().enumerate() {
        let intent_id = create_intent(
            &router,
            &bot_id,
            LOCALE,
            &intent_body(
                &format!("DerivedIntent{index}"),
                json!({ "parentIntentSignature": signature }),
            ),
        )
        .await;
        let (status, read) = call(
            &router,
            "GET",
            &intent_uri(&bot_id, DRAFT, LOCALE, &intent_id),
            None,
        )
        .await;
        assert_eq!(
            (status, text(&read, "parentIntentSignature")),
            (200, (*signature).to_string()),
            "case {signature:?}: a published signature must be stored and read back, got \
             {status} {read:?}"
        );
    }
}

/// RULE: a slot elicits values for a slot type that RESOLVES — a custom slot type of its own
/// locale, or a built-in one Amazon Lex publishes ([`state::BUILT_IN_SLOT_TYPES`]) —
/// and a reference naming neither is refused with the modelled `PreconditionFailedException`
/// (HTTP 412) stating the sentence this service has for a parent that does not resolve,
/// creating nothing.
///
/// The rows differ in HOW the reference misses: a signature in the Amazon form that names no
/// published slot type, a built-in INTENT signature, another case of a published signature and
/// a plain id no slot type of the locale carries. Every published signature IS accepted, and
/// the created slot carries it back.
#[tokio::test]
async fn a_slot_type_reference_must_name_a_published_built_in_or_one_of_the_locale() {
    let router = emulator();
    let bot_id = host_bot(&router, "SlotTypeReferenceBot").await;
    let (status, created) = call(
        &router,
        "PUT",
        &locales_uri(&bot_id, DRAFT),
        Some(locale_body(LOCALE, 0.4, json!({}))),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup CreateBotLocale: expected 202, got {status} {created:?}"
    );
    let intent_id = create_intent(
        &router,
        &bot_id,
        LOCALE,
        &intent_body("SlotHostIntent", json!({})),
    )
    .await;

    // (case, the slotTypeId the create sends) — each satisfies the modelled
    // `BuiltInOrCustomSlotTypeId` (len 1..25, pattern
    // `^((AMAZON\.)[a-zA-Z_]+?|[0-9a-zA-Z]+)$`), so each reaches the lookup.
    let refused_rows: [(&str, &str); 4] = [
        (
            "a signature no built-in slot type carries",
            "AMAZON.NotASlotType",
        ),
        ("a built-in intent signature", "AMAZON.HelpIntent"),
        ("another case of a published signature", "AMAZON.NUMBER"),
        ("a plain id no slot type of the locale carries", "ZZZZZZZZZZ"),
    ];

    for (case, slot_type_id) in refused_rows {
        let (status, refused) = call(
            &router,
            "PUT",
            &slots_uri(&bot_id, DRAFT, LOCALE, &intent_id),
            Some(slot_body("Doomed", json!({ "slotTypeId": slot_type_id }))),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), text(&refused, "message")),
            (
                412,
                "PreconditionFailedException",
                state::PARENT_RESOURCE_NOT_FOUND_MESSAGE.to_string()
            ),
            "case {case:?}: expected the sentence for a parent that does not resolve, got \
             {status} {refused:?}"
        );
        let listed = listed_slot_names(&router, &bot_id, LOCALE, &intent_id).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a refused create must leave the intent with no slot, got \
             {listed:?}"
        );
    }

    // Every signature the catalogue publishes IS accepted, and the created slot carries it
    // back. Each gets a name of its own, since a slot name is unique in its intent.
    for (index, built_in) in state::BUILT_IN_SLOT_TYPES.iter().enumerate() {
        let signature = built_in.signature;
        let (status, created) = call(
            &router,
            "PUT",
            &slots_uri(&bot_id, DRAFT, LOCALE, &intent_id),
            Some(slot_body(
                &format!("Captured{index}"),
                json!({ "slotTypeId": signature }),
            )),
        )
        .await;
        assert_eq!(
            (status, text(&created, "slotTypeId")),
            (200, signature.to_string()),
            "case {signature:?}: a published signature must be accepted, got {status} \
             {created:?}"
        );
    }
}

/// Seed one test set, as a completed import leaves one behind, and answer the `testSetId` it
/// was minted under.
fn seed_test_set(engine: &engine::InMemoryEngine, name: &str) -> String {
    let store = state::service_state(engine).expect("the Lex Models V2 store is there");
    let mut store = store.lock();
    let test_set_id = store.mint_test_set_id();
    let now = std::time::SystemTime::now();
    store.test_sets.insert(
        test_set_id.clone(),
        state::TestSet {
            test_set_id: test_set_id.clone(),
            test_set_name: name.to_string(),
            description: None,
            modality: state::TEST_SET_MODALITY_TEXT.to_string(),
            status: state::TEST_SET_STATUS_READY.to_string(),
            role_arn: ROLE_ARN.to_string(),
            storage_location: TestSetStorageLocation {
                s3_bucket_name: "lex-refusal-classes".to_string(),
                s3_path: format!("stored/{name}"),
                kms_key_arn: None,
            },
            records: Vec::new(),
            tags: None,
            creation_date_time: now,
            last_updated_date_time: now,
            pending_status: None,
        },
    );
    test_set_id
}

/// RULE: `UpdateTestSet` resolves the test set its path addresses BEFORE the name its body
/// asks for, so an id this service holds no test set under is refused as the resource it
/// cannot retrieve (the modelled `PreconditionFailedException`, HTTP 412) whatever name the
/// request carried — while a set that IS there is refused only when the name belongs to
/// ANOTHER set, and never for its own name.
///
/// The rows differ in what the body asks for: a name nothing holds, a name another set holds,
/// and the name the deleted set itself carried.
#[tokio::test]
async fn an_update_of_a_test_set_resolves_the_set_before_the_new_name() {
    let (router, engine) = emulator_with_engine();
    let target = seed_test_set(&engine, "RefusalTargetSet");
    let sibling = seed_test_set(&engine, "RefusalSiblingSet");

    // The set the rows address is gone, exactly as a delete leaves it.
    let (status, deleted) = call(&router, "DELETE", &format!("/testsets/{target}"), None).await;
    assert_eq!(
        status, 204,
        "setup DeleteTestSet: expected 204, got {status} {deleted:?}"
    );

    // (case, the testSetName the update asks for)
    let rows: [(&str, &str); 3] = [
        ("a name no test set holds", "RefusalFreeName"),
        ("the name another test set holds", "RefusalSiblingSet"),
        ("the name the deleted set carried", "RefusalTargetSet"),
    ];

    for (case, name) in rows {
        let (status, refused) = call(
            &router,
            "PUT",
            &format!("/testsets/{target}"),
            Some(json!({ "testSetName": name })),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), text(&refused, "message")),
            (
                412,
                "PreconditionFailedException",
                state::RESOURCE_NOT_FOUND_MESSAGE.to_string()
            ),
            "case {case:?}: expected the sentence for a resource this service does not hold, \
             got {status} {refused:?}"
        );
        // The refusal left the sibling exactly as it was.
        let (status, read) = call(&router, "GET", &format!("/testsets/{sibling}"), None).await;
        assert_eq!(
            (status, text(&read, "testSetName")),
            (200, "RefusalSiblingSet".to_string()),
            "case {case:?}: a refused update must change no other set, got {status} {read:?}"
        );
    }

    // A set that IS there is renamed, and only a name ANOTHER set holds is refused — under
    // the name-in-use sentence rather than the not-found one, so the two are told apart by
    // their text.
    let (status, renamed) = call(
        &router,
        "PUT",
        &format!("/testsets/{sibling}"),
        Some(json!({ "testSetName": "RefusalRenamedSet" })),
    )
    .await;
    assert_eq!(
        (status, text(&renamed, "testSetName")),
        (200, "RefusalRenamedSet".to_string()),
        "a set this service holds must be renamed, got {status} {renamed:?}"
    );
    let (status, kept) = call(
        &router,
        "PUT",
        &format!("/testsets/{sibling}"),
        Some(json!({ "testSetName": "RefusalRenamedSet" })),
    )
    .await;
    assert_eq!(
        (status, text(&kept, "testSetName")),
        (200, "RefusalRenamedSet".to_string()),
        "a set does not collide with its own name, got {status} {kept:?}"
    );
    let _occupied = seed_test_set(&engine, "RefusalOccupiedName");
    let (status, refused) = call(
        &router,
        "PUT",
        &format!("/testsets/{sibling}"),
        Some(json!({ "testSetName": "RefusalOccupiedName" })),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused), text(&refused, "message")),
        (
            412,
            "PreconditionFailedException",
            state::name_already_exists(state::TEST_SET_RESOURCE_LABEL, "RefusalOccupiedName")
        ),
        "a rename onto another set's name must state the name it is in use under, got \
         {status} {refused:?}"
    );
}
