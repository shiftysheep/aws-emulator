// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the Lex Models V2 bot resource generation slice:
//! `StartBotResourceGeneration`, `DescribeBotResourceGeneration` and
//! `ListBotResourceGenerations`.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the modelled constraints and the error envelopes are
//! exercised exactly as a client sees them. The harness, the bot and the locales are the other
//! suites', reused rather than copied.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * a generation request is made FOR one locale of one bot version: a start records one
//!   against the locale the request names and the listing of that locale reports it back,
//!   every member read off the stored record;
//! * the per-request read reports that same record: the prompt it was given, the model the
//!   locale's builder named, the status the clock has made due and the reasons beside it, and
//!   no address for a configuration nothing generated;
//! * a recorded request is `InProgress` until the terminal status the clock owes falls due,
//!   which is the modelled FAILED state carrying the reason the configuration was not
//!   generated,
//!   and the instant that transition fell due is what it then reports as last updated;
//! * the listing is scoped to the triple it names, ordered by the attribute the request asks
//!   for (either member of the modelled sort enum) under either order, and paged;
//! * the descriptive bot builder is a capability the LOCALE turns on, so a start in a locale
//!   that has not enabled it is refused and records nothing;
//! * a triple the store holds no locale under is refused by both operations, with the error
//!   each one's model declares;
//! * a generation request cannot outlive the locale it was made for.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{
    call, create_bot, create_body, emulator, emulator_with_engine, error_code, member, seconds,
    text,
};
use crate::bot_locale::{locale_body, locale_uri, locales_uri};

/// A foundation-model ARN satisfying the modelled `BedrockModelArn` pattern
/// (`smithy_query(query="shape",shape="BedrockModelArn")`).
const BEDROCK_MODEL_ARN: &str =
    "arn:aws:bedrock:us-east-1::foundation-model/anthropic.claude-3-haiku-20240307-v1:0";

/// The bot version every row of this suite works against: the draft a locale is created on.
const DRAFT: &str = "DRAFT";

/// A `botId` of the modelled `Id` shape (len 10..10, pattern `^[0-9a-zA-Z]+$`) that nothing
/// was ever created under: the syntactically valid id of a bot that is not there.
const UNCREATED_BOT_ID: &str = "Zq7Lm4Xb2P";

/// A `generationId` of the same modelled `Id` shape that no start ever minted: the
/// syntactically valid id of a generation request that is not there.
const UNRECORDED_GENERATION_ID: &str = "Wf3Kp8Rt1N";

/// How long a poll for a due status transition may run before the test gives up. Generous on
/// purpose: the loop waits for the CONDITION, and only a host that never applies the
/// transition at all runs it out.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// How far ahead a seeded request's owed transition is put when the case needs one that has
/// NOT fallen due: far enough that no run of this suite reaches it, so the request is still in
/// the transient status however long the host takes.
const STILL_OWED_AFTER: Duration = Duration::from_secs(60 * 60);

/// `StartBotResourceGeneration`'s URI:
/// `PUT /bots/{botId}/botversions/{botVersion}/botlocales/{localeId}/startgeneration`.
fn start_uri(bot_id: &str, bot_version: &str, locale_id: &str) -> String {
    format!("{}/startgeneration", locale_uri(bot_id, bot_version, locale_id))
}

/// `ListBotResourceGenerations`'s URI:
/// `POST /bots/{botId}/botversions/{botVersion}/botlocales/{localeId}/generations`.
fn generations_uri(bot_id: &str, bot_version: &str, locale_id: &str) -> String {
    format!("{}/generations", locale_uri(bot_id, bot_version, locale_id))
}

/// `DescribeBotResourceGeneration`'s URI:
/// `GET /bots/{botId}/botversions/{botVersion}/botlocales/{localeId}/generations/{generationId}`.
fn generation_uri(
    bot_id: &str,
    bot_version: &str,
    locale_id: &str,
    generation_id: &str,
) -> String {
    format!(
        "{}/{generation_id}",
        generations_uri(bot_id, bot_version, locale_id)
    )
}

/// A prompt of exactly `len` characters, which is how a row names a `generationInputPrompt`
/// inside the modelled `GenerationInput` length 100..2000.
fn prompt_of_length(len: usize) -> String {
    "describe the bot "
        .chars()
        .cycle()
        .take(len)
        .collect::<String>()
}

/// The `generativeAISettings` a locale carries to turn the descriptive bot builder ON, naming
/// `model` as the Bedrock model it generates with where a row asks for one.
fn builder_settings(model: Option<&str>) -> Value {
    let mut builder = json!({ "enabled": true });
    if let Some(model) = model {
        builder["bedrockModelSpecification"] = json!({ "modelArn": model });
    }
    json!({ "buildtimeSettings": { "descriptiveBotBuilder": builder } })
}

/// Create a bot with one locale that has the descriptive bot builder turned on, and answer the
/// minted `botId`.
async fn bot_with_builder_locale(
    router: &MultiServiceRouter,
    bot_name: &str,
    locales: &[(&str, Option<&str>)],
) -> String {
    let bot_id = create_bot(router, &create_body(bot_name, 300, json!({}))).await;
    for (locale_id, model) in locales {
        let (status, created) = call(
            router,
            "PUT",
            &locales_uri(&bot_id, DRAFT),
            Some(locale_body(
                locale_id,
                0.4,
                json!({ "generativeAISettings": builder_settings(*model) }),
            )),
        )
        .await;
        assert_eq!(
            status, 202,
            "locale {locale_id}: expected CreateBotLocale to answer 202, got {status} {created:?}"
        );
    }
    bot_id
}

/// Start a generation, assert it was accepted, and answer the whole response.
async fn start(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    locale_id: &str,
    prompt: &str,
) -> Value {
    let (status, started) = call(
        router,
        "PUT",
        &start_uri(bot_id, DRAFT, locale_id),
        Some(json!({ "generationInputPrompt": prompt })),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected StartBotResourceGeneration to answer 202, got {status} \
         {started:?}"
    );
    started
}

/// List the generation requests of one locale; `body` carries the paging and sorting members.
async fn list(
    router: &MultiServiceRouter,
    bot_id: &str,
    bot_version: &str,
    locale_id: &str,
    body: Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &generations_uri(bot_id, bot_version, locale_id),
        Some(body),
    )
    .await
}

/// The summaries of a listing, in the order the response put them.
fn summaries(response: &Value) -> Vec<Value> {
    member(response, "generationSummaries")
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `generationId`s of a listing, in the order the response put them.
fn listed_ids(response: &Value) -> Vec<String> {
    summaries(response)
        .iter()
        .map(|entry| text(entry, "generationId"))
        .collect()
}

/// The listed entry of one generation request, or `Null` when the listing holds none.
fn entry_of(response: &Value, generation_id: &str) -> Value {
    summaries(response)
        .into_iter()
        .find(|entry| text(entry, "generationId") == generation_id)
        .unwrap_or(Value::Null)
}

/// List the generation requests of one locale, asserting the listing was served.
async fn listed(router: &MultiServiceRouter, case: &str, bot_id: &str, locale_id: &str) -> Value {
    let (status, response) = list(router, bot_id, DRAFT, locale_id, json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListBotResourceGenerations to answer 200, got {status} \
         {response:?}"
    );
    response
}

/// Read the listing back until every request it holds has left the transient status, or the
/// deadline passes.
///
/// The transition the clock owes is materialised by the next read, so this looks AGAIN rather
/// than waiting a fixed time for it.
async fn settled_listing(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    locale_id: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let response = listed(router, case, bot_id, locale_id).await;
        let still_running = summaries(&response).into_iter().any(|entry| {
            text(&entry, "generationStatus") == state::GENERATION_STATUS_IN_PROGRESS
        });
        if !still_running {
            return response;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected every generation request to leave {}, got {response:?}",
            state::GENERATION_STATUS_IN_PROGRESS
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Is this a `generationId` of the modelled `Id` shape (len 10..10, pattern `^[0-9a-zA-Z]+$`)?
fn is_generation_id(generation_id: &str) -> bool {
    generation_id.chars().count() == 10
        && generation_id.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Read ONE generation request back.
async fn describe(
    router: &MultiServiceRouter,
    bot_id: &str,
    bot_version: &str,
    locale_id: &str,
    generation_id: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &generation_uri(bot_id, bot_version, locale_id, generation_id),
        None,
    )
    .await
}

/// Read ONE generation request back, asserting the read was served.
async fn described(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    locale_id: &str,
    generation_id: &str,
) -> Value {
    let (status, response) = describe(router, bot_id, DRAFT, locale_id, generation_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeBotResourceGeneration to answer 200, got {status} \
         {response:?}"
    );
    response
}

/// Read ONE request back until it has left the transient status, or the deadline passes.
///
/// The transition the clock owes is materialised by the next read, so this looks AGAIN rather
/// than waiting a fixed time for it.
async fn settled_description(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    locale_id: &str,
    generation_id: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let response = described(router, case, bot_id, locale_id, generation_id).await;
        if text(&response, "generationStatus") != state::GENERATION_STATUS_IN_PROGRESS {
            return response;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the generation request to leave {}, got {response:?}",
            state::GENERATION_STATUS_IN_PROGRESS
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The table every round-trip assertion runs over: rows differ in the locale the generation is
/// requested for, in whether that locale's builder names a Bedrock model, in the length of the
/// prompt (including both published bounds of the modelled `GenerationInput`) and in how many
/// requests the locale is given.
fn generation_cases() -> Vec<(&'static str, &'static str, Option<&'static str>, Vec<usize>)> {
    vec![
        (
            "a locale naming no model, one request at the shortest prompt",
            "en_US",
            None,
            vec![100],
        ),
        (
            "a locale naming a Bedrock model, two requests",
            "en_GB",
            Some(BEDROCK_MODEL_ARN),
            vec![250, 1_000],
        ),
        (
            "another locale, three requests including the longest prompt",
            "de_DE",
            Some(BEDROCK_MODEL_ARN),
            vec![100, 777, 2_000],
        ),
    ]
}

/// What one locale's starts left behind: the case that drove them, the locale they were made
/// for, and each started request as the `generationId` it minted and the response it answered.
type StartedInLocale = (&'static str, &'static str, Vec<(String, Value)>);

#[tokio::test]
async fn a_started_generation_is_recorded_and_listed_through_its_own_locale() {
    let (router, engine) = emulator_with_engine();
    let locales: Vec<(&str, Option<&str>)> = generation_cases()
        .iter()
        .map(|(_, locale_id, model, _)| (*locale_id, *model))
        .collect();
    let bot_id = bot_with_builder_locale(&router, "GenerationRoundTripBot", &locales).await;

    let mut started_per_locale: Vec<StartedInLocale> = Vec::new();
    for (case, locale_id, _, prompts) in generation_cases() {
        let mut started: Vec<(String, Value)> = Vec::new();
        for length in &prompts {
            let prompt = prompt_of_length(*length);
            let response = start(&router, case, &bot_id, locale_id, &prompt).await;

            let generation_id = text(&response, "generationId");
            assert!(
                is_generation_id(&generation_id),
                "case {case:?}: expected a 10-character alphanumeric generationId, got \
                 {response:?}"
            );
            assert_eq!(
                (
                    text(&response, "botId"),
                    text(&response, "botVersion"),
                    text(&response, "localeId"),
                    text(&response, "generationInputPrompt"),
                    text(&response, "generationStatus"),
                ),
                (
                    bot_id.clone(),
                    DRAFT.to_string(),
                    locale_id.to_string(),
                    prompt.clone(),
                    state::GENERATION_STATUS_IN_PROGRESS.to_string(),
                ),
                "case {case:?}: a started request must report the locale and prompt it was \
                 made for, in the transient status, got {response:?}"
            );
            assert!(
                seconds(&response, "creationDateTime") > 0.0,
                "case {case:?}: creationDateTime must be recorded, got {response:?}"
            );
            started.push((generation_id, response));
        }
        started_per_locale.push((case, locale_id, started));
    }

    // Every start minted its own id, so no request took another's.
    let mut ids: Vec<String> = started_per_locale
        .iter()
        .flat_map(|(_, _, started)| started.iter().map(|(id, _)| id.clone()))
        .collect();
    let minted = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(
        ids.len(),
        minted,
        "every start must mint its own generationId, got {ids:?}"
    );

    for (case, locale_id, started) in &started_per_locale {
        let response = settled_listing(&router, case, &bot_id, locale_id).await;
        assert_eq!(
            (
                text(&response, "botId"),
                text(&response, "botVersion"),
                text(&response, "localeId"),
                member(&response, "nextToken"),
            ),
            (
                bot_id.clone(),
                DRAFT.to_string(),
                (*locale_id).to_string(),
                Value::Null,
            ),
            "case {case:?}: the listing must report the locale it was asked about and no \
             token for a page that fits, got {response:?}"
        );

        let mut expected: Vec<String> = started.iter().map(|(id, _)| id.clone()).collect();
        let mut listed_here = listed_ids(&response);
        expected.sort();
        listed_here.sort();
        assert_eq!(
            listed_here, expected,
            "case {case:?}: the listing must report exactly the requests started in this \
             locale, got {response:?}"
        );

        for (generation_id, started_response) in started {
            let entry = entry_of(&response, generation_id);
            let created = seconds(started_response, "creationDateTime");
            assert_eq!(
                text(&entry, "generationStatus"),
                state::GENERATION_STATUS_FAILED,
                "case {case:?}: a settled request reports the terminal status, got {entry:?}"
            );
            assert!(
                (seconds(&entry, "creationDateTime") - created).abs() < 1e-2,
                "case {case:?}: expected the stored creationDateTime {created}, got {entry:?}"
            );
            // The transition fell due a span after the start, and that instant is what the
            // request reports as last updated — not the instant somebody read it.
            let due = created + state::GENERATION_SETTLES_AFTER.as_secs_f64();
            assert!(
                (seconds(&entry, "lastUpdatedDateTime") - due).abs() < 1e-2,
                "case {case:?}: expected lastUpdatedDateTime at the instant the transition \
                 fell due ({due}), got {entry:?}"
            );
        }
    }

    // Listing again reports the same stored records: the summaries are read off state, not
    // minted per call, so nothing a caller sees moves because it looked.
    for (case, locale_id, _) in &started_per_locale {
        let first = listed(&router, case, &bot_id, locale_id).await;
        let again = listed(&router, case, &bot_id, locale_id).await;
        assert_eq!(
            summaries(&again),
            summaries(&first),
            "case {case:?}: a second listing must report the same stored requests, got \
             {again:?}"
        );
    }

    // The terminal status the settled requests carry is the modelled failure state, and the
    // record states WHY: the configuration a generation exists to produce was not generated.
    // The listing's summary has no member for it
    // (`smithy_query(query="shape",shape="GenerationSummary")`), so the reason is read off the
    // record the listing was built from.
    {
        let service_state =
            state::service_state(&*engine).expect("the Lex Models V2 store is there");
        let store = service_state.lock();
        for (case, _, started) in &started_per_locale {
            for (generation_id, _) in started {
                let held = store
                    .bot_resource_generations
                    .get(generation_id)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: the store must hold {generation_id}")
                    });
                assert_eq!(
                    (
                        held.generation_status.as_str(),
                        held.failure_reasons.as_slice(),
                    ),
                    (
                        state::GENERATION_STATUS_FAILED,
                        [state::GENERATION_NOT_PERFORMED_REASON.to_string()].as_slice(),
                    ),
                    "case {case:?}: a settled request must state why no configuration was \
                     generated, got {held:?}"
                );
            }
        }
    }
}

/// One generation request seeded straight into the store, which is what makes the transient
/// and the settled status observable without waiting for either.
struct Seeded {
    generation_id: &'static str,
    /// How long before the seeding the request was created.
    created_ago: Duration,
    /// How long before the seeding the transition the clock owes fell due, where it has
    /// already fallen due; `None` for one still owed.
    due_ago: Option<Duration>,
}

/// The requests the ordering, paging and transient-status cases of this suite run over.
///
/// The rows differ along what the rules generalise over: the instant each was created, whether
/// the transition the clock owes has fallen due at all, and — for the ones that have — the
/// instant it fell due, which is deliberately NOT in the same order as the creation instants,
/// so the two sort attributes order the listing differently.
fn seeded_rows() -> [Seeded; 5] {
    [
        Seeded {
            generation_id: "GEN0000001",
            created_ago: Duration::from_secs(5 * 60),
            due_ago: Some(Duration::from_secs(30)),
        },
        Seeded {
            generation_id: "GEN0000002",
            created_ago: Duration::from_secs(4 * 60),
            due_ago: Some(Duration::from_secs(3 * 60)),
        },
        Seeded {
            generation_id: "GEN0000003",
            created_ago: Duration::from_secs(3 * 60),
            due_ago: Some(Duration::from_secs(2 * 60)),
        },
        Seeded {
            generation_id: "GEN0000004",
            created_ago: Duration::from_secs(2 * 60),
            due_ago: Some(Duration::from_secs(90)),
        },
        Seeded {
            generation_id: "GEN0000005",
            created_ago: Duration::from_secs(60),
            due_ago: None,
        },
    ]
}

/// The ids of [`seeded_rows`] ordered by the instant each request was created, oldest first.
const BY_CREATION_START_TIME: [&str; 5] = [
    "GEN0000001",
    "GEN0000002",
    "GEN0000003",
    "GEN0000004",
    "GEN0000005",
];

/// The same ids ordered by the instant each was last updated: the one request nothing has
/// updated yet reports the instant it was created, and the others the instant their transition
/// fell due.
const BY_LAST_UPDATED_TIME: [&str; 5] = [
    "GEN0000002",
    "GEN0000003",
    "GEN0000004",
    "GEN0000005",
    "GEN0000001",
];

/// The locale the seeded rows belong to.
const SEEDED_LOCALE: &str = "en_US";

/// An emulator holding one bot whose `en_US` locale has the builder on, with [`seeded_rows`]
/// recorded against that locale, and the instant they were seeded at.
async fn seeded() -> (MultiServiceRouter, String, SystemTime) {
    let (router, engine) = emulator_with_engine();
    let bot_id =
        bot_with_builder_locale(&router, "GenerationListingBot", &[(SEEDED_LOCALE, None)]).await;
    let now = SystemTime::now();
    {
        let service_state =
            state::service_state(&*engine).expect("the Lex Models V2 store is there");
        let mut store = service_state.lock();
        for row in seeded_rows() {
            let created = now - row.created_ago;
            let mut generation = state::BotResourceGeneration {
                generation_id: row.generation_id.to_string(),
                bot_id: bot_id.clone(),
                bot_version: DRAFT.to_string(),
                locale_id: SEEDED_LOCALE.to_string(),
                generation_input_prompt: prompt_of_length(100),
                model_arn: None,
                generation_status: state::GENERATION_STATUS_IN_PROGRESS.to_string(),
                failure_reasons: Vec::new(),
                creation_date_time: created,
                last_updated_date_time: created,
                pending_status: None,
            };
            match row.due_ago {
                // A transition the clock made due before this call: the read that comes next
                // is what materialises it.
                Some(due_ago) => {
                    generation.pending_status = Some(state::PendingJobStatus {
                        status: state::GENERATION_STATUS_FAILED.to_string(),
                        // A monotonic clock that has not been running for `due_ago` cannot be
                        // read that far back, and the instant it starts from is already past,
                        // which is what this row needs.
                        due: Instant::now().checked_sub(due_ago).unwrap_or_else(Instant::now),
                        due_at: now - due_ago,
                        failure_reasons: vec![state::GENERATION_NOT_PERFORMED_REASON.to_string()],
                    });
                }
                // One still owed, so nothing may move it.
                None => generation.schedule_status(
                    state::GENERATION_STATUS_FAILED,
                    vec![state::GENERATION_NOT_PERFORMED_REASON.to_string()],
                    STILL_OWED_AFTER,
                    now,
                ),
            }
            store
                .bot_resource_generations
                .insert(row.generation_id.to_string(), generation);
        }
    }
    (router, bot_id, now)
}

/// A stored instant as the epoch seconds the wire renders it in.
fn epoch_seconds(at: SystemTime) -> f64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// The sort bodies this suite walks: no sort at all, and each attribute the modelled enum
/// declares under each modelled order, with the ids the listing must answer in.
fn sorts() -> Vec<(String, Value, Vec<String>)> {
    let by_creation: Vec<String> = BY_CREATION_START_TIME
        .iter()
        .map(|id| (*id).to_string())
        .collect();
    let by_update: Vec<String> = BY_LAST_UPDATED_TIME
        .iter()
        .map(|id| (*id).to_string())
        .collect();
    let mut cases: Vec<(String, Value, Vec<String>)> = vec![(
        "no sort at all".to_string(),
        json!({}),
        by_creation.clone(),
    )];
    for attribute in state::GENERATION_SORT_ATTRIBUTES {
        for order in state::SORT_ORDERS {
            let mut expected = if attribute == state::GENERATION_SORT_BY_CREATION {
                by_creation.clone()
            } else {
                by_update.clone()
            };
            if order == "Descending" {
                expected.reverse();
            }
            cases.push((
                format!("{attribute} {order}"),
                json!({ "sortBy": { "attribute": attribute, "order": order } }),
                expected,
            ));
        }
    }
    cases
}

#[tokio::test]
async fn a_request_is_in_progress_until_the_transition_the_clock_owes_falls_due() {
    let (router, bot_id, seeded_at) = seeded().await;

    let response = listed(&router, "the seeded listing", &bot_id, SEEDED_LOCALE).await;
    for row in seeded_rows() {
        let case = row.generation_id;
        let entry = entry_of(&response, case);
        let (expected_status, expected_updated) = match row.due_ago {
            Some(due_ago) => (
                state::GENERATION_STATUS_FAILED,
                epoch_seconds(seeded_at - due_ago),
            ),
            None => (
                state::GENERATION_STATUS_IN_PROGRESS,
                epoch_seconds(seeded_at - row.created_ago),
            ),
        };
        assert_eq!(
            text(&entry, "generationStatus"),
            expected_status,
            "case {case:?}: a request reports the status the clock has made due, got {entry:?}"
        );
        assert!(
            (seconds(&entry, "lastUpdatedDateTime") - expected_updated).abs() < 1e-2,
            "case {case:?}: expected lastUpdatedDateTime {expected_updated}, got {entry:?}"
        );
        let created = epoch_seconds(seeded_at - row.created_ago);
        assert!(
            (seconds(&entry, "creationDateTime") - created).abs() < 1e-2,
            "case {case:?}: expected the stored creationDateTime {created}, got {entry:?}"
        );
    }
}

#[tokio::test]
async fn the_listing_is_ordered_by_the_attribute_the_request_names() {
    let (router, bot_id, _) = seeded().await;

    for (case, body, expected) in sorts() {
        let (status, response) = list(&router, &bot_id, DRAFT, SEEDED_LOCALE, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {response:?}"
        );
        assert_eq!(
            listed_ids(&response),
            expected,
            "case {case:?}: the listing must be ordered by the attribute asked for, got \
             {response:?}"
        );
    }
}

#[tokio::test]
async fn a_listing_is_paged_by_the_page_size_the_request_asks_for() {
    let (router, bot_id, _) = seeded().await;

    // Rows differ in the page size — one page per entry, sizes that split the listing, a size
    // larger than it and the published maximum of the modelled range — and in the order the
    // pages are walked in.
    for (case, body, expected) in sorts() {
        for page_size in [1_usize, 2, 3, 5, 9, state::MAX_LIST_PAGE] {
            let case = format!("{case} in pages of {page_size}");
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0;
            loop {
                let mut body = body.clone();
                body["maxResults"] = json!(page_size);
                if let Some(token) = &token {
                    body["nextToken"] = json!(token);
                }
                let (status, response) =
                    list(&router, &bot_id, DRAFT, SEEDED_LOCALE, body).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200, got {status} {response:?}"
                );
                let page = listed_ids(&response);
                assert!(
                    page.len() <= page_size,
                    "case {case:?}: a page must hold at most {page_size} entries, got {page:?}"
                );
                walked.extend(page);
                pages += 1;
                assert!(
                    pages <= expected.len() + 1,
                    "case {case:?}: paging must terminate, walked {walked:?}"
                );
                match member(&response, "nextToken").as_str() {
                    Some(next) => token = Some(next.to_string()),
                    None => break,
                }
            }
            assert_eq!(
                walked, expected,
                "case {case:?}: paging must walk the listing once, in order, got {walked:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_locale_nothing_was_generated_for_lists_no_request() {
    let router = emulator();
    // Rows differ in the locale a listing is asked about: one that was never asked for a
    // generation at all, and one of a bot whose OTHER locale was — the listing is scoped to
    // the triple, so neither reports the other's requests.
    let bot_id = bot_with_builder_locale(
        &router,
        "GenerationScopeBot",
        &[("en_US", None), ("de_DE", None)],
    )
    .await;
    start(
        &router,
        "a request in en_US",
        &bot_id,
        "en_US",
        &prompt_of_length(120),
    )
    .await;

    for (case, body) in [
        ("no member at all".to_string(), json!({})),
        ("the smallest page".to_string(), json!({ "maxResults": 1 })),
        (
            "the published maximum page".to_string(),
            json!({ "maxResults": state::MAX_LIST_PAGE }),
        ),
    ] {
        let (status, response) = list(&router, &bot_id, DRAFT, "de_DE", body).await;
        assert_eq!(
            (status, listed_ids(&response), member(&response, "nextToken")),
            (200, Vec::<String>::new(), Value::Null),
            "case {case:?}: a locale nothing was generated for lists none, got {status} \
             {response:?}"
        );
    }
}

#[tokio::test]
async fn a_listing_request_outside_what_the_model_accepts_is_refused() {
    let (router, bot_id, _) = seeded().await;

    // Rows differ in which member is outside what the model or this operation accepts: the
    // page size one past each published bound of the modelled range 1..1000, a token this
    // operation never issued — in the forms a client can send one — and a sort attribute or
    // order outside the modelled enums
    // (`smithy_query(query="shape",shape="GenerationSortByAttribute")`: creationStartTime |
    // lastUpdatedTime; `SortOrder`: Ascending | Descending).
    let rows: Vec<(&str, Value)> = vec![
        (
            "a page size below the published minimum",
            json!({ "maxResults": 0 }),
        ),
        (
            "a page size above the published maximum",
            json!({ "maxResults": state::MAX_LIST_PAGE + 1 }),
        ),
        (
            "a token this operation never issued",
            json!({ "nextToken": "not-a-token" }),
        ),
        (
            "a token that is not even opaque text",
            json!({ "nextToken": "ZZZZ" }),
        ),
        (
            "a token carrying no entry to resume at",
            json!({ "nextToken": state::encode_page_token("000000000000000000000000000000/") }),
        ),
        (
            "a sort attribute the model does not declare",
            json!({ "sortBy": { "attribute": "GenerationStatus", "order": "Ascending" } }),
        ),
        (
            "a sort order the model does not declare",
            json!({ "sortBy": { "attribute": "creationStartTime", "order": "Rising" } }),
        ),
    ];

    for (case, body) in &rows {
        let (status, response) =
            list(&router, &bot_id, DRAFT, SEEDED_LOCALE, body.clone()).await;
        assert_eq!(
            (status, error_code(&response)),
            (400, "ValidationException"),
            "case {case:?}: the request must be refused with 400, got {status} {response:?}"
        );
        assert_eq!(
            member(&response, "generationSummaries"),
            Value::Null,
            "case {case:?}: a refused listing serves no summaries, got {response:?}"
        );
    }

    // A `nextToken` this service did not issue is refused with the one sentence this service
    // states for it, whichever listing was sent it.
    let (status, response) = list(
        &router,
        &bot_id,
        DRAFT,
        SEEDED_LOCALE,
        json!({ "nextToken": "not-a-token" }),
    )
    .await;
    assert_eq!(
        (status, text(&response, "message")),
        (400, "The request contains an invalid next token".to_string()),
        "an unissued token must be refused with the service's one sentence, got {response:?}"
    );

    // Each published bound and each sort the model declares is accepted, which is what makes
    // the rows above a refusal of what lies outside them rather than of the bound itself.
    let mut accepted: Vec<(String, Value)> = vec![
        (
            "the published minimum page size".to_string(),
            json!({ "maxResults": 1 }),
        ),
        (
            "the published maximum page size".to_string(),
            json!({ "maxResults": state::MAX_LIST_PAGE }),
        ),
    ];
    for (case, body, _) in sorts() {
        accepted.push((case, body));
    }
    for (case, body) in accepted {
        let (status, response) = list(&router, &bot_id, DRAFT, SEEDED_LOCALE, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: must be accepted, got {status} {response:?}"
        );
    }
}

/// A generation asked for in a locale that has not turned the descriptive bot builder on is
/// refused, and records nothing.
///
/// RULE: the descriptive bot builder is a buildtime capability of the bot locale, so a
/// generation can be started only where the locale has enabled it; anywhere else the request
/// is refused with the modelled `ValidationException` (HTTP 400) naming the locale, and no
/// generation request is recorded.
#[tokio::test]
async fn a_generation_in_a_locale_without_the_builder_is_refused() {
    let router = emulator();
    let bot_id = create_bot(
        &router,
        &create_body("GenerationBuilderDisabledBot", 300, json!({})),
    )
    .await;

    // Rows differ in HOW the locale fails to enable the builder: it carries no generative AI
    // settings at all, settings with no buildtime section, a builder explicitly disabled, a
    // builder disabled but naming a model, and a buildtime section enabling the OTHER
    // capability the modelled `BuildtimeSettings` carries
    // (`smithy_query(query="shape",shape="BuildtimeSettings")`: descriptiveBotBuilder |
    // sampleUtteranceGeneration).
    let rows: Vec<(&str, &str, Value)> = vec![
        ("no generative AI settings at all", "en_US", json!({})),
        (
            "generative AI settings with no buildtime section",
            "de_DE",
            json!({
                "generativeAISettings": {
                    "runtimeSettings": { "slotResolutionImprovement": { "enabled": true } },
                },
            }),
        ),
        (
            "the builder explicitly disabled",
            "en_GB",
            json!({
                "generativeAISettings": {
                    "buildtimeSettings": { "descriptiveBotBuilder": { "enabled": false } },
                },
            }),
        ),
        (
            "the builder disabled but naming a model",
            "fr_FR",
            json!({
                "generativeAISettings": {
                    "buildtimeSettings": {
                        "descriptiveBotBuilder": {
                            "enabled": false,
                            "bedrockModelSpecification": { "modelArn": BEDROCK_MODEL_ARN },
                        },
                    },
                },
            }),
        ),
        (
            "only the other buildtime capability enabled",
            "es_ES",
            json!({
                "generativeAISettings": {
                    "buildtimeSettings": {
                        "sampleUtteranceGeneration": { "enabled": true },
                    },
                },
            }),
        ),
    ];

    for (case, locale_id, settings) in &rows {
        let (status, created) = call(
            &router,
            "PUT",
            &locales_uri(&bot_id, DRAFT),
            Some(locale_body(locale_id, 0.4, settings.clone())),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected CreateBotLocale to answer 202, got {status} {created:?}"
        );

        let (status, refused) = call(
            &router,
            "PUT",
            &start_uri(&bot_id, DRAFT, locale_id),
            Some(json!({ "generationInputPrompt": prompt_of_length(150) })),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&refused),
                text(&refused, "message"),
                member(&refused, "generationId"),
            ),
            (
                400,
                "ValidationException",
                format!(
                    "descriptive-bot-builder is not enabled within the bot locale \
                     {locale_id}. Please enable it and try again."
                ),
                Value::Null,
            ),
            "case {case:?}: the start must be refused naming the locale, got {status} \
             {refused:?}"
        );

        // Nothing was recorded, so the listing of that locale is still empty.
        let response = listed(&router, case, &bot_id, locale_id).await;
        assert_eq!(
            listed_ids(&response),
            Vec::<String>::new(),
            "case {case:?}: a refused start records nothing, got {response:?}"
        );
    }

    // A locale that HAS enabled the builder is served, which is what makes the refusals above
    // about the capability rather than about the operation.
    let (status, created) = call(
        &router,
        "PUT",
        &locales_uri(&bot_id, DRAFT),
        Some(locale_body(
            "it_IT",
            0.4,
            json!({ "generativeAISettings": builder_settings(Some(BEDROCK_MODEL_ARN)) }),
        )),
    )
    .await;
    assert_eq!(
        status, 202,
        "expected CreateBotLocale to answer 202, got {status} {created:?}"
    );
    let started = start(
        &router,
        "a locale with the builder on",
        &bot_id,
        "it_IT",
        &prompt_of_length(150),
    )
    .await;
    assert!(
        is_generation_id(&text(&started, "generationId")),
        "a locale with the builder on must be served, got {started:?}"
    );
}

#[tokio::test]
async fn a_triple_the_store_holds_no_locale_under_is_refused_by_both_operations() {
    let router = emulator();
    let bot_id = bot_with_builder_locale(&router, "GenerationMissingBot", &[("en_US", None)]).await;

    // Rows differ in which part of the triple names nothing the store holds: the bot, the bot
    // version, and the locale of a bot version that is there.
    let rows: Vec<(&str, String, String, String)> = vec![
        (
            "a bot nothing was created under",
            UNCREATED_BOT_ID.to_string(),
            DRAFT.to_string(),
            "en_US".to_string(),
        ),
        (
            "a version of that bot nothing created",
            bot_id.clone(),
            "7".to_string(),
            "en_US".to_string(),
        ),
        (
            "a locale of the draft nothing created",
            bot_id.clone(),
            DRAFT.to_string(),
            "ja_JP".to_string(),
        ),
    ];

    for (case, bot, version, locale) in &rows {
        let (status, refused) = call(
            &router,
            "PUT",
            &start_uri(bot, version, locale),
            Some(json!({ "generationInputPrompt": prompt_of_length(150) })),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), text(&refused, "message")),
            (
                412,
                "PreconditionFailedException",
                state::PARENT_RESOURCE_NOT_FOUND_MESSAGE.to_string(),
            ),
            "case {case:?}: the start must be refused for a locale that is not there, got \
             {status} {refused:?}"
        );

        let (status, refused) = list(&router, bot, version, locale, json!({})).await;
        assert_eq!(
            (status, error_code(&refused), text(&refused, "message")),
            (
                404,
                "ResourceNotFoundException",
                state::RESOURCE_NOT_FOUND_MESSAGE.to_string(),
            ),
            "case {case:?}: the listing must be refused for a locale that is not there, got \
             {status} {refused:?}"
        );
    }
}

#[tokio::test]
async fn a_generation_request_cannot_outlive_the_locale_it_was_made_for() {
    let router = emulator();
    let bot_id =
        bot_with_builder_locale(&router, "GenerationCascadeBot", &[("en_US", None), ("de_DE", None)])
            .await;
    for locale_id in ["en_US", "de_DE"] {
        start(
            &router,
            "a request to outlive its locale",
            &bot_id,
            locale_id,
            &prompt_of_length(150),
        )
        .await;
    }

    // The locale goes, and the requests made for it go with it: a listing of that locale
    // answers the resource it no longer holds, and a locale created again under the same id
    // holds none of them.
    let (status, deleted) = call(
        &router,
        "DELETE",
        &locale_uri(&bot_id, DRAFT, "en_US"),
        None,
    )
    .await;
    assert_eq!(
        status, 202,
        "expected DeleteBotLocale to answer 202, got {status} {deleted:?}"
    );
    let (status, refused) = list(&router, &bot_id, DRAFT, "en_US", json!({})).await;
    assert_eq!(
        (status, error_code(&refused)),
        (404, "ResourceNotFoundException"),
        "a listing of a deleted locale must be refused, got {status} {refused:?}"
    );

    let (status, created) = call(
        &router,
        "PUT",
        &locales_uri(&bot_id, DRAFT),
        Some(locale_body(
            "en_US",
            0.4,
            json!({ "generativeAISettings": builder_settings(None) }),
        )),
    )
    .await;
    assert_eq!(
        status, 202,
        "expected CreateBotLocale to answer 202, got {status} {created:?}"
    );
    let response = listed(&router, "a locale created again", &bot_id, "en_US").await;
    assert_eq!(
        listed_ids(&response),
        Vec::<String>::new(),
        "a locale created again holds none of the requests of the one that went, got \
         {response:?}"
    );

    // The other locale kept its own request, so the cascade took only the locale's own.
    let response = listed(&router, "the locale that stayed", &bot_id, "de_DE").await;
    assert_eq!(
        listed_ids(&response).len(),
        1,
        "the locale that stayed keeps its own request, got {response:?}"
    );
}

/// A started generation request is read back through its own describe, every member off the
/// record the start wrote.
///
/// RULE: a per-request read of a generation request reports the record that request IS — the
/// locale it was made for, the prompt it was given, the model the locale's builder named, the
/// status the clock has made due and the reasons that status reports — and announces a
/// location for a generated bot locale configuration only where one was generated.
#[tokio::test]
async fn a_started_generation_is_read_back_through_its_own_describe() {
    let router = emulator();
    let locales: Vec<(&str, Option<&str>)> = generation_cases()
        .iter()
        .map(|(_, locale_id, model, _)| (*locale_id, *model))
        .collect();
    let bot_id = bot_with_builder_locale(&router, "GenerationDescribeBot", &locales).await;

    for (case, locale_id, model, prompts) in generation_cases() {
        for length in prompts {
            let case = format!("{case}, a prompt of {length} characters");
            let prompt = prompt_of_length(length);
            let started = start(&router, &case, &bot_id, locale_id, &prompt).await;
            let generation_id = text(&started, "generationId");

            let settled =
                settled_description(&router, &case, &bot_id, locale_id, &generation_id).await;
            assert_eq!(
                (
                    text(&settled, "botId"),
                    text(&settled, "botVersion"),
                    text(&settled, "localeId"),
                    text(&settled, "generationId"),
                    text(&settled, "generationInputPrompt"),
                ),
                (
                    bot_id.clone(),
                    DRAFT.to_string(),
                    locale_id.to_string(),
                    generation_id.clone(),
                    prompt.clone(),
                ),
                "case {case:?}: the read must report the request the start recorded, got \
                 {settled:?}"
            );
            // The model is the LOCALE's — the one its builder names, absent where it names
            // none — so a read reports no model of its own.
            assert_eq!(
                member(&settled, "modelArn"),
                model.map_or(Value::Null, |arn| json!(arn)),
                "case {case:?}: the read must report the model the locale's builder named, \
                 got {settled:?}"
            );
            assert_eq!(
                (
                    text(&settled, "generationStatus"),
                    member(&settled, "failureReasons"),
                    member(&settled, "generatedBotLocaleUrl"),
                ),
                (
                    state::GENERATION_STATUS_FAILED.to_string(),
                    json!([state::GENERATION_NOT_PERFORMED_REASON]),
                    Value::Null,
                ),
                "case {case:?}: a settled request must state why no configuration was \
                 generated and announce no location for one, got {settled:?}"
            );

            let created = seconds(&started, "creationDateTime");
            assert!(
                (seconds(&settled, "creationDateTime") - created).abs() < 1e-2,
                "case {case:?}: expected the stored creationDateTime {created}, got {settled:?}"
            );
            // The transition fell due a span after the start, and that instant is what the
            // request reports as last updated — not the instant somebody read it.
            let due = created + state::GENERATION_SETTLES_AFTER.as_secs_f64();
            assert!(
                (seconds(&settled, "lastUpdatedDateTime") - due).abs() < 1e-2,
                "case {case:?}: expected lastUpdatedDateTime at the instant the transition \
                 fell due ({due}), got {settled:?}"
            );

            // Reading the request again reports the same stored record: nothing a caller
            // sees moves because it looked.
            let again = described(&router, &case, &bot_id, locale_id, &generation_id).await;
            assert_eq!(
                again, settled,
                "case {case:?}: a second read must report the same stored request, got \
                 {again:?}"
            );

            // The listing of the locale is built from that same record, so it reports the
            // same status and the same instants for it.
            let entry = entry_of(
                &listed(&router, &case, &bot_id, locale_id).await,
                &generation_id,
            );
            assert_eq!(
                text(&entry, "generationStatus"),
                text(&settled, "generationStatus"),
                "case {case:?}: the listing and the read must report one record, got {entry:?}"
            );
            for member_name in ["creationDateTime", "lastUpdatedDateTime"] {
                assert!(
                    (seconds(&entry, member_name) - seconds(&settled, member_name)).abs() < 1e-2,
                    "case {case:?}: the listing and the read must report the same \
                     {member_name}, got {entry:?} and {settled:?}"
                );
            }
        }
    }
}

/// A read of ONE request reports the status the clock has made due, and reading it does not
/// make a transition that is still owed fall due.
#[tokio::test]
async fn a_read_of_one_request_reports_the_status_the_clock_has_made_due() {
    let (router, bot_id, seeded_at) = seeded().await;

    for row in seeded_rows() {
        let case = row.generation_id;
        let response = described(&router, case, &bot_id, SEEDED_LOCALE, row.generation_id).await;
        let (expected_status, expected_reasons, expected_updated) = match row.due_ago {
            Some(due_ago) => (
                state::GENERATION_STATUS_FAILED,
                json!([state::GENERATION_NOT_PERFORMED_REASON]),
                epoch_seconds(seeded_at - due_ago),
            ),
            // A request whose transition is still owed carries no reason yet, so the wire
            // shape reports none rather than an empty list.
            None => (
                state::GENERATION_STATUS_IN_PROGRESS,
                Value::Null,
                epoch_seconds(seeded_at - row.created_ago),
            ),
        };
        assert_eq!(
            (
                text(&response, "generationStatus"),
                member(&response, "failureReasons"),
                member(&response, "generatedBotLocaleUrl"),
            ),
            (expected_status.to_string(), expected_reasons, Value::Null),
            "case {case:?}: a read reports the status the clock has made due, got {response:?}"
        );
        assert!(
            (seconds(&response, "lastUpdatedDateTime") - expected_updated).abs() < 1e-2,
            "case {case:?}: expected lastUpdatedDateTime {expected_updated}, got {response:?}"
        );
        let created = epoch_seconds(seeded_at - row.created_ago);
        assert!(
            (seconds(&response, "creationDateTime") - created).abs() < 1e-2,
            "case {case:?}: expected the stored creationDateTime {created}, got {response:?}"
        );

        // Reading it again reports the same record, so a request whose transition is still
        // owed is still in the transient status after a read.
        let again = described(&router, case, &bot_id, SEEDED_LOCALE, row.generation_id).await;
        assert_eq!(
            again, response,
            "case {case:?}: a read must not move the request it reports, got {again:?}"
        );
    }
}

/// A read addressed at a request the triple holds none of is refused.
///
/// RULE: a generation request belongs to one locale of one bot version, so the whole address a
/// read names identifies it; any part of that address naming something the store does not hold
/// is a read of a resource this service does not hold, refused with the modelled
/// `ResourceNotFoundException` (HTTP 404).
#[tokio::test]
async fn a_read_of_a_request_the_triple_holds_none_of_is_refused() {
    let router = emulator();
    let bot_id = bot_with_builder_locale(
        &router,
        "GenerationDescribeMissingBot",
        &[("en_US", None), ("de_DE", None)],
    )
    .await;
    let recorded = text(
        &start(
            &router,
            "a request in en_US",
            &bot_id,
            "en_US",
            &prompt_of_length(150),
        )
        .await,
        "generationId",
    );

    // Rows differ in which part of the address names nothing the store holds: the id, the
    // locale (a locale of the same version that holds no such request), the bot version, the
    // bot, and a locale the bot version never had.
    let rows: Vec<(&str, String, String, String, String)> = vec![
        (
            "an id no start ever minted",
            bot_id.clone(),
            DRAFT.to_string(),
            "en_US".to_string(),
            UNRECORDED_GENERATION_ID.to_string(),
        ),
        (
            "a request of another locale of the same version",
            bot_id.clone(),
            DRAFT.to_string(),
            "de_DE".to_string(),
            recorded.clone(),
        ),
        (
            "a version of that bot nothing created",
            bot_id.clone(),
            "7".to_string(),
            "en_US".to_string(),
            recorded.clone(),
        ),
        (
            "a bot nothing was created under",
            UNCREATED_BOT_ID.to_string(),
            DRAFT.to_string(),
            "en_US".to_string(),
            recorded.clone(),
        ),
        (
            "a locale of the draft nothing created",
            bot_id.clone(),
            DRAFT.to_string(),
            "ja_JP".to_string(),
            recorded.clone(),
        ),
    ];

    for (case, bot, version, locale, generation) in &rows {
        let (status, refused) = describe(&router, bot, version, locale, generation).await;
        assert_eq!(
            (status, error_code(&refused), text(&refused, "message")),
            (
                404,
                "ResourceNotFoundException",
                state::RESOURCE_NOT_FOUND_MESSAGE.to_string(),
            ),
            "case {case:?}: the read must be refused for a request that is not there, got \
             {status} {refused:?}"
        );
        assert_eq!(
            member(&refused, "generationStatus"),
            Value::Null,
            "case {case:?}: a refused read reports no request, got {refused:?}"
        );
    }

    // The request IS served at the address it was recorded at, which is what makes the rows
    // above about the address rather than about the read.
    let served = described(
        &router,
        "the address it was recorded at",
        &bot_id,
        "en_US",
        &recorded,
    )
    .await;
    assert_eq!(
        text(&served, "generationId"),
        recorded,
        "a request must be served at the address it was recorded at, got {served:?}"
    );
}

/// Start a generation against ONE version of the bot — the draft or a published number — and
/// answer the whole response. [`start`] names the draft; this names the version a row asks
/// for, which is the dimension the rows below differ along.
async fn start_in_version(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    bot_version: &str,
    locale_id: &str,
    prompt: &str,
) -> Value {
    let (status, started) = call(
        router,
        "PUT",
        &start_uri(bot_id, bot_version, locale_id),
        Some(json!({ "generationInputPrompt": prompt })),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected StartBotResourceGeneration to answer 202, got {status} \
         {started:?}"
    );
    started
}

/// Read ONE request of one version back until it has left the transient status, or the
/// deadline passes — [`settled_description`] for a version a row names rather than the draft.
///
/// The transition the clock owes is materialised by the next read, so this looks AGAIN rather
/// than waiting a fixed time for it.
async fn settled_description_in_version(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    bot_version: &str,
    locale_id: &str,
    generation_id: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, response) =
            describe(router, bot_id, bot_version, locale_id, generation_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeBotResourceGeneration to answer 200, got {status} \
             {response:?}"
        );
        if text(&response, "generationStatus") != state::GENERATION_STATUS_IN_PROGRESS {
            return response;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the generation request to leave {}, got {response:?}",
            state::GENERATION_STATUS_IN_PROGRESS
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A generation request is read back under the bot version its locale belongs to, whichever
/// version that is, and under no other.
///
/// RULE: a generation request is made FOR one locale of ONE bot version, so the per-request
/// read reports the record that whole address names, off the stored request, for the draft and
/// for a published version alike; a read addressed at a sibling version — one that holds the
/// same locale, snapshotted, and generation requests of its own — reports none of the other
/// version's requests but the modelled `ResourceNotFoundException` (HTTP 404).
#[tokio::test]
async fn a_request_is_read_back_under_the_version_its_locale_belongs_to() {
    let router = emulator();
    let bot_id = bot_with_builder_locale(
        &router,
        "GenerationVersionBot",
        &[("en_US", Some(BEDROCK_MODEL_ARN))],
    )
    .await;

    // Publishing a version snapshots the locale, its descriptive bot builder and all, so the
    // same locale id exists under a second version of the bot — each version holding its own
    // generation requests. The number is the one the service minted, never one this test
    // chose.
    let (status, published) = call(
        &router,
        "PUT",
        &format!("/bots/{bot_id}/botversions"),
        Some(json!({
            "botVersionLocaleSpecification": { "en_US": { "sourceBotVersion": DRAFT } }
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "expected CreateBotVersion to answer 202, got {status} {published:?}"
    );
    let numbered = text(&published, "botVersion");

    // The rows differ in the bot version the request is made against — the draft the locale
    // was created on and the published number it was snapshotted into — and in the length of
    // the prompt, at both published bounds of the modelled `GenerationInput` (length 100..2000).
    let rows: Vec<(&str, String, usize)> = vec![
        (
            "the draft the locale was created on",
            DRAFT.to_string(),
            100,
        ),
        (
            "the published version the locale was snapshotted into",
            numbered.clone(),
            2_000,
        ),
    ];

    // What each row recorded: the case, the version it was recorded under, the id the start
    // minted and the prompt it was given.
    let mut recorded: Vec<(&str, String, String, String)> = Vec::new();
    for (case, bot_version, length) in &rows {
        let prompt = prompt_of_length(*length);
        let started =
            start_in_version(&router, case, &bot_id, bot_version, "en_US", &prompt).await;
        let generation_id = text(&started, "generationId");
        assert!(
            is_generation_id(&generation_id),
            "case {case:?}: expected a minted generationId, got {started:?}"
        );
        assert_eq!(
            text(&started, "botVersion"),
            *bot_version,
            "case {case:?}: the start must record the request for the version it names, got \
             {started:?}"
        );

        let settled = settled_description_in_version(
            &router,
            case,
            &bot_id,
            bot_version,
            "en_US",
            &generation_id,
        )
        .await;
        assert_eq!(
            (
                text(&settled, "botId"),
                text(&settled, "botVersion"),
                text(&settled, "localeId"),
                text(&settled, "generationId"),
                text(&settled, "generationInputPrompt"),
            ),
            (
                bot_id.clone(),
                bot_version.clone(),
                "en_US".to_string(),
                generation_id.clone(),
                prompt.clone(),
            ),
            "case {case:?}: the read must report the request the start recorded, got {settled:?}"
        );
        // The model is the one the LOCALE's builder names, which the snapshot carried into
        // the published version with everything else the locale holds.
        assert_eq!(
            member(&settled, "modelArn"),
            json!(BEDROCK_MODEL_ARN),
            "case {case:?}: the read must report the model the locale's builder named, got \
             {settled:?}"
        );
        // The listing of that version's locale is built from the same record, so it holds
        // exactly the request that version was given.
        let (status, listing) = list(&router, &bot_id, bot_version, "en_US", json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListBotResourceGenerations to answer 200, got {status} \
             {listing:?}"
        );
        assert_eq!(
            listed_ids(&listing),
            vec![generation_id.clone()],
            "case {case:?}: the version's locale must list its own request, got {listing:?}"
        );

        recorded.push((case, bot_version.clone(), generation_id, prompt));
    }

    // Each request is readable ONLY under the version it was made for, even though the
    // sibling version holds the same locale and a request of its own.
    for (case, bot_version, generation_id, _) in &recorded {
        for (_, other_version, _, _) in &recorded {
            if other_version == bot_version {
                continue;
            }
            let (status, refused) =
                describe(&router, &bot_id, other_version, "en_US", generation_id).await;
            assert_eq!(
                (status, error_code(&refused), text(&refused, "message")),
                (
                    404,
                    "ResourceNotFoundException",
                    state::RESOURCE_NOT_FOUND_MESSAGE.to_string(),
                ),
                "case {case:?}: a request recorded under version {bot_version} must not be \
                 read back under version {other_version}, got {status} {refused:?}"
            );
        }
    }

    // A version goes with everything held under it, generation requests included, so the
    // request of the published version is no longer there once that version is deleted while
    // the draft's own request stays.
    let (status, deleted) = call(
        &router,
        "DELETE",
        &format!("/bots/{bot_id}/botversions/{numbered}"),
        None,
    )
    .await;
    assert_eq!(
        status, 202,
        "expected DeleteBotVersion to answer 202, got {status} {deleted:?}"
    );
    for (case, bot_version, generation_id, _) in &recorded {
        let (status, response) =
            describe(&router, &bot_id, bot_version, "en_US", generation_id).await;
        let expected = if *bot_version == numbered { 404 } else { 200 };
        assert_eq!(
            status, expected,
            "case {case:?}: after the published version went, a read of its request under \
             version {bot_version} must answer {expected}, got {status} {response:?}"
        );
    }
}
