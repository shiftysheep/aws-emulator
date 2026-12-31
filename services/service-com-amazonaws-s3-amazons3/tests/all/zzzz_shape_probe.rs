// SPDX-License-Identifier: CC0-1.0

//! The SHAPES a journal table's `RecordExpiration` can be stated in, and WHICH sentence each of
//! the two requests that carry one states for a shape S3 cannot carry out.
//!
//! Every assertion drives a real HTTP request through the router (the harness
//! [`super::bucket_lifecycle`] owns), so what is pinned is the wire behaviour — the status, the
//! `<Code>` and the `<Message>` — rather than any handler's internals.
//!
//! The rule under test: **the pair a `RecordExpiration` states is judged by ONE rule, and the
//! two requests that carry one word the refusal of a day count BELOW ZERO differently.**
//! "Specifies whether journal table record expiration is enabled or disabled"
//! (`RecordExpiration$Expiration`) and "if you enable journal table record expiration, you can
//! set the number of days to retain your journal table records. Journal table records must be
//! retained for a minimum of 7 days. To set this value, specify any whole number from `7` to
//! `2147483647`" (`RecordExpiration$Days`): the day count is the retention of an expiration that
//! is ENABLED, so the two members have to agree, and every disagreement is HTTP 400
//! `InvalidRequest`. A count below zero states no span of days at all, which the CREATE that
//! settles a whole configuration answers with the terse sentence it answers every document it
//! cannot carry out with, where the journal table's own UPDATE states the member's published
//! sentence — recorded behaviour on each; every other disagreement is that member's sentence on
//! both.
//!
//! The rows span what the rule generalises over: each state the expiration can be in, a count
//! inside the published range, each published bound of it, one below the floor, zero, a count
//! below zero, and no count at all.

use service_com_amazonaws_s3_amazons3::state::{
    DISABLED_RECORD_EXPIRATION_DAYS_MESSAGE, INVALID_RECORD_EXPIRATION_MESSAGE,
    INVALID_REQUEST_CODE, MAX_METADATA_RECORD_EXPIRATION_DAYS,
    MIN_METADATA_RECORD_EXPIRATION_DAYS, TERSE_INVALID_REQUEST_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, Answer};
use super::object_and_tagging_roundtrip::text;

/// The `RecordExpiration` element a row states.
fn record_expiration(expiration: &str, days: Option<i64>) -> String {
    let days = days
        .map(|days| format!("<Days>{days}</Days>"))
        .unwrap_or_default();
    format!("<RecordExpiration><Expiration>{expiration}</Expiration>{days}</RecordExpiration>")
}

/// `POST /<bucket>?metadataConfiguration` — `CreateBucketMetadataConfiguration`, whose journal
/// table carries the pair under test.
async fn create_configuration(
    router: &MultiServiceRouter,
    bucket: &str,
    expiration: &str,
    days: Option<i64>,
) -> Answer {
    let body = format!(
        "<MetadataConfiguration><JournalTableConfiguration>{}\
         </JournalTableConfiguration></MetadataConfiguration>",
        record_expiration(expiration, days)
    );
    send(
        router,
        "POST",
        &format!("/{bucket}?metadataConfiguration"),
        &[],
        &body,
    )
    .await
}

/// `PUT /<bucket>?metadataJournalTable` — `UpdateBucketMetadataJournalTableConfiguration`,
/// which carries the same pair. The pair is a statement the REQUEST makes, so it is judged
/// ahead of the configuration the call would change
/// ([`super::metadata_configuration_precondition`] pins that order), which is why these rows
/// need no configuration standing behind them.
async fn update_journal_table(
    router: &MultiServiceRouter,
    bucket: &str,
    expiration: &str,
    days: Option<i64>,
) -> Answer {
    let body = format!(
        "<JournalTableConfiguration>{}</JournalTableConfiguration>",
        record_expiration(expiration, days)
    );
    send(
        router,
        "PUT",
        &format!("/{bucket}?metadataJournalTable"),
        &[],
        &body,
    )
    .await
}

/// One row: the case, the state the expiration names, the day count beside it, and the sentence
/// the CREATE and the UPDATE each refuse it with — `None` where the pair breaks no rule.
type Row = (&'static str, &'static str, Option<i64>, Option<&'static str>, Option<&'static str>);

/// Every pair under test, with the sentence each request words it in.
fn rows() -> Vec<Row> {
    let long = Some(INVALID_RECORD_EXPIRATION_MESSAGE);
    vec![
        (
            "enabled for a count inside the range",
            "ENABLED",
            Some(30),
            None,
            None,
        ),
        (
            "enabled at the published minimum",
            "ENABLED",
            Some(MIN_METADATA_RECORD_EXPIRATION_DAYS as i64),
            None,
            None,
        ),
        (
            "enabled at the published maximum",
            "ENABLED",
            Some(MAX_METADATA_RECORD_EXPIRATION_DAYS as i64),
            None,
            None,
        ),
        (
            "enabled one day below the published minimum",
            "ENABLED",
            Some(MIN_METADATA_RECORD_EXPIRATION_DAYS as i64 - 1),
            long,
            long,
        ),
        ("enabled for no days at all", "ENABLED", Some(0), long, long),
        (
            "enabled for a count below zero",
            "ENABLED",
            Some(-1),
            Some(TERSE_INVALID_REQUEST_MESSAGE),
            long,
        ),
        (
            "enabled far below zero",
            "ENABLED",
            Some(-2_147_483_648),
            Some(TERSE_INVALID_REQUEST_MESSAGE),
            long,
        ),
        (
            "enabled naming no count at all",
            "ENABLED",
            None,
            long,
            long,
        ),
        (
            "disabled beside a count",
            "DISABLED",
            Some(30),
            Some(DISABLED_RECORD_EXPIRATION_DAYS_MESSAGE),
            Some(DISABLED_RECORD_EXPIRATION_DAYS_MESSAGE),
        ),
        ("disabled naming no count", "DISABLED", None, None, None),
    ]
}

/// Assert `answer` carries the refusal `sentence` names, or is served where it names none.
fn assert_answered(answer: &Answer, case: &str, sentence: Option<&str>) {
    let Some(sentence) = sentence else {
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the pair breaks no rule, so the request is served, got {} with body \
             {:?}",
            answer.status,
            text(answer)
        );
        return;
    };
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        INVALID_REQUEST_CODE,
        "case {case:?}: expected the code {INVALID_REQUEST_CODE:?}, got {:?} with body {:?}",
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        sentence,
        "case {case:?}: expected the sentence {sentence:?}, got {:?}",
        answer.error_message()
    );
}

#[tokio::test]
async fn the_record_expiration_pair_is_worded_by_the_request_that_carries_it() {
    let router = router();
    for (index, (case, expiration, days, created_with, updated_with)) in
        rows().into_iter().enumerate()
    {
        // One bucket per row, so a served row's configuration cannot decide the next one's
        // answer.
        let bucket = format!("record-expiration-wording-{index}");
        let created = create_bucket(&router, &bucket, None, None).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the bucket must exist first, got {} with body {:?}",
            created.status,
            text(&created)
        );

        let update = format!("the update: {case}");
        let answered = update_journal_table(&router, &bucket, expiration, days).await;
        match updated_with {
            // A pair the rule ADMITS reaches the configuration the update would change, which
            // this bucket has none of — a state of its own, pinned beside this suite — so only
            // the refusals are asserted here.
            None => assert_eq!(
                answered.status, 404,
                "case {update:?}: a pair that breaks no rule is answered about the configuration \
                 that is not there, got {} with body {:?}",
                answered.status,
                text(&answered)
            ),
            Some(sentence) => assert_answered(&answered, &update, Some(sentence)),
        }

        let create = format!("the create: {case}");
        let answered = create_configuration(&router, &bucket, expiration, days).await;
        assert_answered(&answered, &create, created_with);
    }
}
