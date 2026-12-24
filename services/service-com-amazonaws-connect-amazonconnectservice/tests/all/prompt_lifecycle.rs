// SPDX-License-Identifier: CC0-1.0

//! `CreatePrompt` and the read of what it stored, driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with — with this emulator's own Amazon S3
//! mounted beside Connect on one engine, because a prompt IS an audio file of the
//! account's object store.
//!
//! RULE: a prompt is created FROM the object its `S3Uri` names ("The URI for the S3 bucket
//! where the prompt is stored"), so the location is resolved against the account's object
//! store before anything is minted: a location that store answers it holds nothing at is
//! refused `InvalidRequestException` (HTTP 400) carrying the store's own sentence for the
//! part of the address it holds nothing of — the key (`NoSuchKey`, "The specified key does
//! not exist.") or the bucket (`NoSuchBucket`, "The specified bucket does not exist.") —
//! with no prompt stored, while a location the store HOLDS mints a prompt whose identifier
//! and ARN a later read reports back.
//!
//! The rows differ along what the rule generalises over: whether the object is there,
//! WHICH part of the address is absent (the key, the bucket, the bucket's very name), and
//! the shape of the key (flat, nested, deeper, a prefix of a staged key, an extension of
//! one). Every object a row reads is staged through Amazon S3's own
//! `CreateBucket`/`PutObject`, so what is read is what that service holds.
//!
//! What a `DeletePrompt` of such a prompt leaves behind is the other end of that lifecycle,
//! so it is pinned here too: the ingested file is WITHDRAWN from the storage its announced
//! address named, and every operation of this plane that addresses the prompt afterwards
//! states the modelled 404 NAMING the prompt that is gone (`Prompt not found: <PromptId>`),
//! with the identifier the request URI carried.

use serde_json::{json, Value};

use super::harness::{connect_managed, wave_chunk, wave_file, wave_format, Answer, Connect};

/// The bucket this suite stages its audio files in.
const BUCKET: &str = "connect-prompt-files";

/// A bucket no `CreateBucket` is made for, so this emulator's Amazon S3 holds no record of
/// it at all.
const UNHELD_BUCKET: &str = "prompts-of-another-account";

/// Amazon S3's own sentences for the two parts of an object address it can hold nothing of,
/// from its published list of error responses (`NoSuchKey`, `NoSuchBucket`), written out
/// here rather than read off the implementation so the suite pins the text itself.
const NO_SUCH_KEY: &str = "The specified key does not exist.";
/// See [`NO_SUCH_KEY`].
const NO_SUCH_BUCKET: &str = "The specified bucket does not exist.";

/// The keys this suite stages in [`BUCKET`]: a flat one, a nested one, and a deeper one
/// whose last segment carries the punctuation a language-tagged file name does.
const STAGED_KEYS: [&str; 3] = [
    "welcome.wav",
    "nested/holiday/greeting.wav",
    "prompts/2026/en-US_v2.wav",
];

/// One sample of the audio a staged file holds: an 8-bit WAVE sample is unsigned, so this
/// is one constant tone above the mid-point silence sits at.
const AUDIO_SAMPLE: u8 = 0xC0;

/// How many samples a staged audio file holds.
const AUDIO_SAMPLES: usize = 64;

/// An identifier of the form this service mints that names nothing.
const ABSENT_ID: &str = "11111111-2222-3333-4444-555555555555";

/// The sentence every paginated operation of this service states for a cursor it never
/// issued, written out here rather than read off the implementation so the suite pins the
/// text itself.
const INVALID_NEXT_TOKEN: &str = "Invalid NextToken. The value of NextToken in the request must be the value of the NextToken returned in the response from the previous request.";

impl Connect {
    /// `DescribePrompt`: `GET /prompts/{InstanceId}/{PromptId}`.
    async fn describe_prompt(&self, instance_id: &str, prompt_id: &str) -> Answer {
        self.send_answer("GET", &format!("/prompts/{instance_id}/{prompt_id}"), None)
            .await
    }

    /// `DeletePrompt`: `DELETE /prompts/{InstanceId}/{PromptId}`.
    async fn delete_prompt(&self, instance_id: &str, prompt_id: &str) -> Answer {
        self.send_answer("DELETE", &format!("/prompts/{instance_id}/{prompt_id}"), None)
            .await
    }

    /// `ListPrompts`: `GET /prompts-summary/{InstanceId}`, with `query` already carrying
    /// its leading `?` when there is one.
    async fn list_prompts(&self, instance_id: &str, query: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!("/prompts-summary/{instance_id}{query}"),
            None,
        )
        .await
    }
}

/// Connect and Amazon S3 on one engine, with an instance created and every key of
/// [`STAGED_KEYS`] held in [`BUCKET`] — handing back the emulator and that instance.
async fn staged() -> (Connect, String) {
    let connect = Connect::with_object_store();
    let (instance_id, _) = connect.create_instance(connect_managed("prompts")).await;
    connect
        .s3_ok("the bucket", "PUT", &format!("/{BUCKET}"), &[])
        .await;
    // A real audio file: 8 kHz mono 8-bit unsigned PCM, one sample repeated, which is what a
    // prompt is created FROM.
    let audio = wave_file(1, 1, 8_000, 8, &[AUDIO_SAMPLE; AUDIO_SAMPLES]);
    for key in STAGED_KEYS {
        connect
            .s3_ok(key, "PUT", &format!("/{BUCKET}/{key}"), &audio)
            .await;
    }
    (connect, instance_id)
}

/// The `Message` member of an answered error — the member name the model gives it.
fn message_of(body: &Value) -> String {
    body["Message"].as_str().unwrap_or_default().to_string()
}

/// What one row expects of its create.
enum Expected {
    /// The prompt is minted, and a read of it reports it.
    Created,
    /// The create is refused with this status, error code and message, and nothing is
    /// stored.
    Refused(u16, &'static str, &'static str),
}

/// RULE: the location is resolved against the account's object store, and only a location
/// that store holds an object at mints a prompt — the rest are refused in the store's own
/// words, with nothing stored.
#[tokio::test]
async fn a_prompt_is_created_only_from_an_object_the_store_holds() {
    let (connect, instance_id) = staged().await;

    let rows: Vec<(&str, String, Expected)> = vec![
        (
            "an object at the bucket root",
            format!("s3://{BUCKET}/welcome.wav"),
            Expected::Created,
        ),
        (
            "a nested key the store holds",
            format!("s3://{BUCKET}/nested/holiday/greeting.wav"),
            Expected::Created,
        ),
        (
            "a deeper key whose name carries punctuation",
            format!("s3://{BUCKET}/prompts/2026/en-US_v2.wav"),
            Expected::Created,
        ),
        (
            "a key the bucket holds nothing under",
            format!("s3://{BUCKET}/absent.wav"),
            Expected::Refused(400, "InvalidRequestException", NO_SUCH_KEY),
        ),
        (
            "a key under a prefix the bucket does hold objects under",
            format!("s3://{BUCKET}/nested/holiday/absent.wav"),
            Expected::Refused(400, "InvalidRequestException", NO_SUCH_KEY),
        ),
        (
            "a key that is a prefix of a staged one",
            format!("s3://{BUCKET}/welcome.wa"),
            Expected::Refused(400, "InvalidRequestException", NO_SUCH_KEY),
        ),
        (
            "a key that extends a staged one",
            format!("s3://{BUCKET}/welcome.wav.bak"),
            Expected::Refused(400, "InvalidRequestException", NO_SUCH_KEY),
        ),
        (
            "a bucket the account does not hold",
            format!("s3://{UNHELD_BUCKET}/welcome.wav"),
            Expected::Refused(400, "InvalidRequestException", NO_SUCH_BUCKET),
        ),
        (
            "an authority Amazon S3 holds no bucket under, so no object anywhere",
            "s3://Connect-Prompt-Files/welcome.wav".to_string(),
            Expected::Refused(400, "InvalidParameterException", "Invalid parameter: S3Uri"),
        ),
    ];

    for (index, (case, s3_uri, expected)) in rows.into_iter().enumerate() {
        // One name per row, so a row's outcome is never decided by an earlier row's
        // prompt: a name already taken is a conflict of its own (asserted below).
        let name = format!("prompt-{index}");
        let answer = connect
            .create_prompt(
                &instance_id,
                json!({ "Name": name.clone(), "S3Uri": s3_uri.clone() }),
            )
            .await;
        match expected {
            Expected::Created => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?} ({s3_uri}): expected HTTP 200, got {} {}",
                    answer.status, answer.body
                );
                let prompt_id = answer.body["PromptId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a create answers a PromptId, got {}", answer.body)
                    })
                    .to_string();
                let read = connect.describe_prompt(&instance_id, &prompt_id).await;
                assert_eq!(
                    read.body["Prompt"]["Name"].as_str(),
                    Some(name.as_str()),
                    "case {case:?}: the prompt reads back, got {}",
                    read.body
                );
            }
            Expected::Refused(status, code, message) => {
                let actual = message_of(&answer.body);
                assert_eq!(
                    answer.status, status,
                    "case {case:?} ({s3_uri}): expected HTTP {status}, got {} {}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.error_code, code,
                    "case {case:?} ({s3_uri}): expected error code {code:?}, got {:?} {}",
                    answer.error_code, answer.body
                );
                assert_eq!(
                    actual, message,
                    "case {case:?} ({s3_uri}): expected message {message:?}, got {actual:?}"
                );
                assert!(
                    answer.body.get("PromptId").is_none(),
                    "case {case:?}: a refused create mints nothing, got {}",
                    answer.body
                );
                // Nothing was stored under that name: the same name is still free for a
                // create whose object the store does hold, which a name already taken
                // would be refused as a conflict.
                let retried = connect
                    .create_prompt(
                        &instance_id,
                        json!({ "Name": name.clone(), "S3Uri": format!("s3://{BUCKET}/welcome.wav") }),
                    )
                    .await;
                assert_eq!(
                    retried.status, 200,
                    "case {case:?}: the refused create stored no prompt under {name:?}, got {} {}",
                    retried.status, retried.body
                );
            }
        }
    }
}

/// RULE (the stored prompt): what a create wrote is what a read of it reports — the
/// identifier and ARN it answered, the name and description the request carried, the tags
/// it carried, and the Region the request was signed for; the ARN hangs off the instance's
/// own.
#[tokio::test]
async fn a_created_prompt_reads_back_as_it_was_created() {
    let (connect, instance_id) = staged().await;
    let instance = connect
        .send_answer("GET", &format!("/instance/{instance_id}"), None)
        .await;
    let instance_arn = instance.body["Instance"]["Arn"]
        .as_str()
        .expect("the instance reports its ARN")
        .to_string();

    let created = connect
        .create_prompt(
            &instance_id,
            json!({
                "Name": "closed-for-the-holiday",
                "Description": "played when the queue is closed",
                "S3Uri": format!("s3://{BUCKET}/nested/holiday/greeting.wav"),
                "Tags": { "owner": "support", "channel": "voice" },
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the create is served, got {} {}",
        created.status, created.body
    );
    let prompt_id = created.body["PromptId"]
        .as_str()
        .expect("a create answers a PromptId")
        .to_string();
    let prompt_arn = created.body["PromptARN"]
        .as_str()
        .expect("a create answers a PromptARN")
        .to_string();
    assert_eq!(
        prompt_arn,
        format!("{instance_arn}/prompt/{prompt_id}"),
        "the prompt ARN hangs off the instance's own, got {prompt_arn}"
    );

    let read = connect.describe_prompt(&instance_id, &prompt_id).await;
    assert_eq!(
        read.status, 200,
        "the read is served, got {} {}",
        read.status, read.body
    );
    let prompt = &read.body["Prompt"];
    let members: [(&str, &str); 5] = [
        ("PromptId", prompt_id.as_str()),
        ("PromptARN", prompt_arn.as_str()),
        ("Name", "closed-for-the-holiday"),
        ("Description", "played when the queue is closed"),
        ("LastModifiedRegion", "us-east-1"),
    ];
    for (member, expected) in members {
        let actual = prompt[member].as_str();
        assert_eq!(
            actual,
            Some(expected),
            "member {member:?}: expected {expected:?}, got {actual:?}"
        );
    }
    assert_eq!(
        prompt["Tags"],
        json!({ "owner": "support", "channel": "voice" }),
        "the tags read back as they were written, got {}",
        read.body
    );
    assert!(
        prompt["LastModifiedTime"].is_number(),
        "the prompt reports when it was last modified, got {}",
        read.body
    );
}

/// One row of the refusal table below: the case, the HTTP method and URI the operation
/// travels as, the request body, and the status, error code and message it is refused with.
struct RefusalRow {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    status: u16,
    code: &'static str,
    message: String,
}

/// RULE (what a create and a read refuse beside the location): a label this service could
/// never have minted is a parameter fault, an instance or a prompt this account does not
/// hold is the fixed not-found sentence, and a name this instance's prompts already carry
/// is a conflict.
#[tokio::test]
async fn the_prompt_plane_refuses_what_it_cannot_resolve() {
    let (connect, instance_id) = staged().await;
    let held = format!("s3://{BUCKET}/welcome.wav");
    let first = connect
        .create_prompt(
            &instance_id,
            json!({ "Name": "welcome", "S3Uri": held.clone() }),
        )
        .await;
    assert_eq!(
        first.status, 200,
        "the first create is served, got {} {}",
        first.status, first.body
    );
    let prompt_id = first.body["PromptId"]
        .as_str()
        .expect("a create answers a PromptId")
        .to_string();

    let rows: Vec<RefusalRow> = vec![
        RefusalRow {
            case: "CreatePrompt with a name this instance already holds",
            method: "PUT",
            uri: format!("/prompts/{instance_id}"),
            body: Some(json!({ "Name": "welcome", "S3Uri": held.clone() })),
            status: 409,
            code: "DuplicateResourceException",
            message: "A prompt with name: welcome already exists in Amazon Connect".to_string(),
        },
        RefusalRow {
            case: "CreatePrompt against an instance this account does not hold",
            method: "PUT",
            uri: format!("/prompts/{ABSENT_ID}"),
            body: Some(json!({ "Name": "welcome", "S3Uri": held.clone() })),
            status: 404,
            code: "ResourceNotFoundException",
            message: "Resource not found".to_string(),
        },
        RefusalRow {
            case: "CreatePrompt with a label the service could never have minted",
            method: "PUT",
            uri: "/prompts/not-an-identifier".to_string(),
            body: Some(json!({ "Name": "welcome", "S3Uri": held.clone() })),
            status: 400,
            code: "InvalidParameterException",
            message: "Invalid parameter: InstanceId".to_string(),
        },
        RefusalRow {
            case: "DescribePrompt of a prompt this instance does not hold",
            method: "GET",
            uri: format!("/prompts/{instance_id}/{ABSENT_ID}"),
            body: None,
            status: 404,
            code: "ResourceNotFoundException",
            message: "Resource not found".to_string(),
        },
        RefusalRow {
            case: "DescribePrompt against an instance this account does not hold",
            method: "GET",
            uri: format!("/prompts/{ABSENT_ID}/{prompt_id}"),
            body: None,
            status: 404,
            code: "ResourceNotFoundException",
            message: "Resource not found".to_string(),
        },
        RefusalRow {
            case: "DescribePrompt with a prompt label the service could never have minted",
            method: "GET",
            uri: format!("/prompts/{instance_id}/not-an-identifier"),
            body: None,
            status: 400,
            code: "InvalidParameterException",
            message: "Invalid parameter: PromptId".to_string(),
        },
    ];

    for row in rows {
        let RefusalRow {
            case,
            method,
            uri,
            body,
            status,
            code,
            message,
        } = row;
        let answer = connect.send_answer(method, &uri, body).await;
        let actual = message_of(&answer.body);
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code, code,
            "case {case:?}: expected error code {code:?}, got {:?} {}",
            answer.error_code, answer.body
        );
        assert_eq!(
            actual, message,
            "case {case:?}: expected message {message:?}, got {actual:?}"
        );
    }

    // Every refusal above left the prompt that IS there alone: it still reads back.
    let read = connect.describe_prompt(&instance_id, &prompt_id).await;
    assert_eq!(
        read.body["Prompt"]["PromptId"].as_str(),
        Some(prompt_id.as_str()),
        "the created prompt still reads back, got {}",
        read.body
    );
}

/// RULE (no object store to ask): with nothing mounted beside Connect to resolve the
/// location, the store has answered nothing about it — so the location stands as given and
/// the prompt is created, rather than being refused for a store that was never asked.
#[tokio::test]
async fn a_location_nothing_answered_about_is_not_refused() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("no-store")).await;
    let answer = connect
        .create_prompt(
            &instance_id,
            json!({ "Name": "welcome", "S3Uri": format!("s3://{BUCKET}/welcome.wav") }),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "with no object store to ask, the location is judged against nothing, got {} {}",
        answer.status, answer.body
    );
}

/// RULE (the listing): every prompt an instance holds is listed once, in prompt-id order,
/// and a page carries at most the requested number of them with a cursor onto the rest.
#[tokio::test]
async fn the_prompts_an_instance_holds_are_listed_and_paged() {
    let (connect, instance_id) = staged().await;
    let mut created: Vec<String> = Vec::new();
    for (index, key) in STAGED_KEYS.iter().enumerate() {
        let answer = connect
            .create_prompt(
                &instance_id,
                json!({
                    "Name": format!("greeting-{index}"),
                    "S3Uri": format!("s3://{BUCKET}/{key}"),
                }),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "the create of {key} is served, got {} {}",
            answer.status, answer.body
        );
        created.push(
            answer.body["PromptId"]
                .as_str()
                .expect("a create answers a PromptId")
                .to_string(),
        );
    }
    created.sort();

    let listed = connect.list_prompts(&instance_id, "").await;
    assert_eq!(
        listed.status, 200,
        "the listing is served, got {} {}",
        listed.status, listed.body
    );
    assert_eq!(
        ids_in(&listed),
        created,
        "every prompt is listed once, in prompt-id order, got {}",
        listed.body
    );
    assert!(
        listed.body["NextToken"].is_null(),
        "the only page carries no cursor, got {}",
        listed.body
    );
    for summary in listed.body["PromptSummaryList"]
        .as_array()
        .expect("a summary list")
    {
        for member in ["Id", "Arn", "Name", "LastModifiedRegion"] {
            assert!(
                summary[member].is_string(),
                "a summary reports {member:?}, got {summary}"
            );
        }
    }

    // One page of two, then the cursor onto the rest: the pages partition the listing in
    // the same order, and the last page carries no cursor.
    let first = connect.list_prompts(&instance_id, "?maxResults=2").await;
    assert_eq!(
        ids_in(&first),
        created[..2].to_vec(),
        "the first page carries the first two, got {}",
        first.body
    );
    let token = first.body["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a truncated page carries a cursor, got {}", first.body))
        .to_string();
    let second = connect
        .list_prompts(&instance_id, &format!("?maxResults=2&nextToken={token}"))
        .await;
    assert_eq!(
        ids_in(&second),
        created[2..].to_vec(),
        "the second page carries the rest, got {}",
        second.body
    );
    assert!(
        second.body["NextToken"].is_null(),
        "the last page carries no cursor, got {}",
        second.body
    );

    // An instance with no prompts lists none, and the listing's own refusals are this
    // service's.
    let (empty_id, _) = connect.create_instance(connect_managed("no-prompts")).await;
    let empty = connect.list_prompts(&empty_id, "").await;
    assert_eq!(
        empty.body["PromptSummaryList"].as_array().map(Vec::len),
        Some(0),
        "an instance holding no prompt lists none, got {}",
        empty.body
    );
    let absent = connect.list_prompts(ABSENT_ID, "").await;
    assert_eq!(
        (
            absent.status,
            absent.error_code.as_str(),
            message_of(&absent.body).as_str()
        ),
        (404, "ResourceNotFoundException", "Resource not found"),
        "an instance this account does not hold lists nothing, got {} {}",
        absent.status,
        absent.body
    );
    let bogus = connect
        .list_prompts(&instance_id, "?nextToken=not-a-cursor")
        .await;
    assert_eq!(
        (
            bogus.status,
            bogus.error_code.as_str(),
            message_of(&bogus.body).as_str()
        ),
        (400, "InvalidParameterException", INVALID_NEXT_TOKEN),
        "a cursor this service never issued is refused, got {} {}",
        bogus.status,
        bogus.body
    );
}

/// RULE (the bound on the store): an instance already holding as many prompts as the store
/// keeps takes no more — the create is refused `LimitExceededException` (HTTP 429) in this
/// service's one sentence for an exceeded limit, and what the instance holds is left alone.
#[tokio::test]
async fn an_instance_at_the_prompt_quota_takes_no_more() {
    use service_com_amazonaws_connect_amazonconnectservice::state;

    let (connect, instance_id) = staged().await;
    // The bound is what is under test, not the thousand creates that would reach it, so the
    // records that fill it are put straight into the SHARED store the handlers read — the
    // same store a create writes to — rather than driven over HTTP one at a time.
    let (seeded_id, seeded_name) = {
        let held = state::service_state(connect.engine()).expect("the Connect store");
        let mut store = held.lock();
        let instance = store
            .instances
            .get_mut(&instance_id)
            .expect("the created instance");
        for index in 0..state::PROMPTS_PER_INSTANCE_QUOTA {
            let id = format!("11111111-2222-3333-4444-{index:012}");
            instance.prompts.insert(
                id.clone(),
                state::PromptRecord {
                    arn: state::prompt_arn(&instance.arn, &id),
                    id,
                    name: format!("seeded-{index}"),
                    description: None,
                    s3_uri: format!("s3://{BUCKET}/welcome.wav"),
                    tags: std::collections::BTreeMap::new(),
                    last_modified_time: std::time::SystemTime::now(),
                    last_modified_region: "us-east-1".to_string(),
                },
            );
        }
        let first = instance
            .prompts
            .values()
            .next()
            .expect("the seeded prompts");
        (first.id.clone(), first.name.clone())
    };

    let refused = connect
        .create_prompt(
            &instance_id,
            json!({ "Name": "one-too-many", "S3Uri": format!("s3://{BUCKET}/welcome.wav") }),
        )
        .await;
    let message = message_of(&refused.body);
    assert_eq!(
        (refused.status, refused.error_code.as_str()),
        (429, "LimitExceededException"),
        "an instance at the bound takes no more, got {} {} {}",
        refused.status,
        refused.error_code,
        refused.body
    );
    assert_eq!(
        message, "The API has throttled due to throttling limit exceeded",
        "the refusal carries this service's one sentence for an exceeded limit, got {message:?}"
    );

    // Nothing was stored for it, and the prompts the instance holds are untouched: one of
    // them still reads back under the name it was stored with.
    let read = connect.describe_prompt(&instance_id, &seeded_id).await;
    assert_eq!(
        read.body["Prompt"]["Name"].as_str(),
        Some(seeded_name.as_str()),
        "the prompts the instance holds are untouched, got {}",
        read.body
    );
    let listed = connect.list_prompts(&instance_id, "?maxResults=1000").await;
    assert_eq!(
        listed.body["PromptSummaryList"].as_array().map(Vec::len),
        Some(state::PROMPTS_PER_INSTANCE_QUOTA),
        "the refused create added nothing, got {}",
        listed.body
    );
}

/// The `Id` of every summary one listing answered, in the order it listed them.
fn ids_in(answer: &Answer) -> Vec<String> {
    answer.body["PromptSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("the listing carries a summary list, got {}", answer.body))
        .iter()
        .map(|summary| summary["Id"].as_str().expect("a summary Id").to_string())
        .collect()
}

/// RULE (the announced address): `GetPromptFile` announces the address the prompt's audio
/// file is fetched from — the file Amazon Connect INGESTED the prompt from, in its own
/// object storage — so fetching that address serves the prompt in Connect's prompt audio
/// format rather than the source object the prompt was created from. What that format is,
/// over every source encoding, is `prompt_audio_ingestion`'s subject; this row is the one
/// lifecycle step.
#[tokio::test]
async fn the_announced_address_serves_the_ingested_prompt_file() {
    let (connect, instance_id) = staged().await;
    let created = connect
        .create_prompt(
            &instance_id,
            json!({
                "Name": "closed-for-the-holiday",
                "S3Uri": format!("s3://{BUCKET}/nested/holiday/greeting.wav"),
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the create is served, got {} {}",
        created.status, created.body
    );
    let prompt_id = created.body["PromptId"]
        .as_str()
        .expect("a create answers a PromptId")
        .to_string();

    let announced = connect.get_prompt_file(&instance_id, &prompt_id).await;
    assert_eq!(
        announced.status, 200,
        "the announcement is served, got {} {}",
        announced.status, announced.body
    );
    let url = announced.body["PromptPresignedUrl"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "the announcement carries an address, got {}",
                announced.body
            )
        })
        .to_string();
    assert!(
        url.contains(&format!("/prompts/{prompt_id}")),
        "the address names the prompt's own stored file, got {url}"
    );
    assert!(
        !url.contains("nested/holiday/greeting.wav"),
        "the address does not re-announce the source object, got {url}"
    );
    assert!(
        url.contains("X-Amz-Signature="),
        "the address is pre-signed, got {url}"
    );
    assert_eq!(
        announced.body["LastModifiedRegion"].as_str(),
        Some("us-east-1"),
        "the announcement reports where the prompt was last modified, got {}",
        announced.body
    );

    // The address leads back to this emulator and the object store answers it with the
    // ingested file — so what was announced is fetchable rather than a URL nothing serves,
    // and what it serves is the prompt format rather than the source object's own encoding.
    let (status, bytes) = connect.fetch(&url).await;
    assert_eq!(
        status,
        200,
        "the announced address is served, got {status} {}",
        String::from_utf8_lossy(&bytes)
    );
    let format = wave_format(&bytes);
    assert_eq!(
        format,
        Some((7, 1, 8_000, 8_000, 1, 8)),
        "the address serves the prompt audio format, got {format:?}"
    );
    let data = wave_chunk(&bytes, b"data").map(<[u8]>::to_vec);
    assert_eq!(
        data.as_ref().map(Vec::len),
        Some(AUDIO_SAMPLES),
        "the served file holds one code per source sample, got {:?}",
        data.as_ref().map(Vec::len)
    );

    // And the announcement's own refusals are this service's.
    let absent = connect.get_prompt_file(&instance_id, ABSENT_ID).await;
    assert_eq!(
        (
            absent.status,
            absent.error_code.as_str(),
            message_of(&absent.body).as_str()
        ),
        (404, "ResourceNotFoundException", "Resource not found"),
        "a prompt this instance does not hold has no address, got {} {}",
        absent.status,
        absent.body
    );
}

/// The sentence a prompt an earlier `DeletePrompt` retired is reported missing in, written
/// out here rather than read off the implementation so the suite pins the text itself: fixed
/// words plus the one variable part, the `PromptId` the request URI carried.
fn prompt_not_found(prompt_id: &str) -> String {
    format!("Prompt not found: {prompt_id}")
}

/// RULE (what a delete leaves behind): the prompt a `DeletePrompt` removed is gone with the
/// audio this service ingested for it — the address announced while it was there serves that
/// file no longer — and every operation of this plane that ADDRESSES a prompt (the read of
/// the record, the read of the download address, a second delete) then states the modelled
/// `ResourceNotFoundException` (HTTP 404) NAMING the prompt that is gone, carrying the
/// `PromptId` of the request that asked rather than a constant.
///
/// The rows differ along what the rule generalises over: which prompt of the several the
/// instance holds is asked about — so each refusal names the identifier ITS request carried
/// — the shape of the key its audio was ingested from, how many prompts the instance still
/// holds while it is asked, and which of the three operations addresses it.
#[tokio::test]
async fn a_deleted_prompt_is_named_on_every_path_and_its_file_is_withdrawn() {
    let (connect, instance_id) = staged().await;

    // One prompt per staged key, so the instance holds several at once, each with a file of
    // its own and an address announced while it is there.
    let mut held: Vec<(String, String, String)> = Vec::new();
    for (index, key) in STAGED_KEYS.iter().enumerate() {
        let created = connect
            .create_prompt(
                &instance_id,
                json!({ "Name": format!("greeting-{index}"), "S3Uri": format!("s3://{BUCKET}/{key}") }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {key:?}: the create is served, got {} {}",
            created.status, created.body
        );
        let prompt_id = created.body["PromptId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {key:?}: a create answers a PromptId, got {}",
                    created.body
                )
            })
            .to_string();

        let announced = connect.get_prompt_file(&instance_id, &prompt_id).await;
        let url = announced.body["PromptPresignedUrl"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {key:?}: the announcement carries an address, got {}",
                    announced.body
                )
            })
            .to_string();
        let (status, bytes) = connect.fetch(&url).await;
        let samples = wave_chunk(&bytes, b"data").map(<[u8]>::len);
        assert_eq!(
            (status, samples),
            (200, Some(AUDIO_SAMPLES)),
            "case {key:?}: the address serves the ingested file while the prompt is there, \
             got {status} and {samples:?} sample(s)"
        );

        held.push(((*key).to_string(), prompt_id, url));
    }

    let mut retired: Vec<String> = Vec::new();
    for (key, prompt_id, url) in &held {
        let dropped = connect.delete_prompt(&instance_id, prompt_id).await;
        assert_eq!(
            dropped.status, 200,
            "case {key:?}: the delete is served, got {} {}",
            dropped.status, dropped.body
        );
        retired.push(prompt_id.clone());

        // Each operation of the plane reports the identifier IT was given, so a refusal
        // names the prompt the request asked about and not the one deleted last.
        for identifier in &retired {
            let expected = prompt_not_found(identifier);
            let asked: [(&str, Answer); 3] = [
                (
                    "DescribePrompt",
                    connect.describe_prompt(&instance_id, identifier).await,
                ),
                (
                    "GetPromptFile",
                    connect.get_prompt_file(&instance_id, identifier).await,
                ),
                (
                    "a second DeletePrompt",
                    connect.delete_prompt(&instance_id, identifier).await,
                ),
            ];
            for (operation, answer) in asked {
                let message = message_of(&answer.body);
                assert_eq!(
                    (answer.status, answer.error_code.as_str(), message.as_str()),
                    (404, "ResourceNotFoundException", expected.as_str()),
                    "case {key:?}: {operation} of the retired prompt {identifier}: got {} {} {}",
                    answer.status,
                    answer.error_code,
                    answer.body
                );
            }
        }

        // The audio ingested for the prompt went with it: the address announced while the
        // prompt was there serves that file no longer.
        let (status, bytes) = connect.fetch(url).await;
        assert_eq!(
            status,
            404,
            "case {key:?}: the withdrawn file is served no longer, got {status} {}",
            String::from_utf8_lossy(&bytes)
        );

        // And the prompts the instance still holds are untouched: each of them reads back
        // and the listing projects exactly them.
        let still_held: Vec<String> = held
            .iter()
            .map(|(_, id, _)| id.clone())
            .filter(|id| !retired.contains(id))
            .collect();
        for id in &still_held {
            let read = connect.describe_prompt(&instance_id, id).await;
            assert_eq!(
                read.body["Prompt"]["PromptId"].as_str(),
                Some(id.as_str()),
                "case {key:?}: the prompt {id} the instance still holds reads back, got {}",
                read.body
            );
        }
        let mut listed = ids_in(&connect.list_prompts(&instance_id, "").await);
        listed.sort();
        let mut want = still_held;
        want.sort();
        assert_eq!(
            listed, want,
            "case {key:?}: the listing projects the prompts the instance still holds, got \
             {listed:?}"
        );
    }
}
