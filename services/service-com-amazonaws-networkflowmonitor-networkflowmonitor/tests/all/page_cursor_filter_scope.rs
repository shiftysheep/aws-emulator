// SPDX-License-Identifier: CC0-1.0

//! The SEQUENCE a `nextToken` of this service belongs to, driven end-to-end over the
//! wire through the listings that take a filter: `ListMonitors` (`monitorStatus`) and
//! `ListPerformanceMonitors` (`monitorStatus`, `monitorType`).
//!
//! The rule under test: a cursor names a position inside ONE filtered sequence — the
//! collection walked together with the filters that were in force when a page stopped
//! there — so only a read whose filters are the same ones resumes it, and a read that
//! filters differently (or drops a filter) is refused with the modelled
//! `ValidationException` (HTTP 400) instead of seeking into a sequence the position
//! means nothing in and silently omitting the records ahead of it.
//!
//! Each test asserts that over a SET of inputs: the two listings, and every
//! combination of the filters each one declares — the cursor crossed in both
//! directions, including to and from the unfiltered walk.

use serde_json::{json, Value};

use crate::harness::{await_condition, Answer, Emulator};

/// The sentence every listing of this service refuses a cursor it did not issue with
/// (`state::invalid_next_token`).
const REFUSAL: &str = "NextToken provided isn't valid.";

/// How many records each listing is populated with: enough for a one-record page to
/// stop short of the store twice, so a cursor crossing filters would skip a record
/// that is reported on no page of either walk.
const RECORDS: usize = 3;

/// The listings that take a filter, and so can be paged in more than one sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Listing {
    Monitors,
    PerformanceMonitors,
}

/// Both of them.
const LISTINGS: [Listing; 2] = [Listing::Monitors, Listing::PerformanceMonitors];

/// The list member a page of either listing arrives in, from their output shapes
/// (`monitors`, of `MonitorList` and `PerformanceMonitorSummaryList`).
const MEMBER: &str = "monitors";

/// The member of a summary carrying the record's key: both listings are ordered by
/// it, so it is also what a cursor of either names.
const KEY_MEMBER: &str = "monitorName";

impl Listing {
    /// Every combination of this listing's `@httpQuery` filters that selects the
    /// WHOLE settled store, so each one issues a cursor of its own sequence —
    /// `smithy_query(query="operation",operation="ListMonitors,ListPerformanceMonitors")`:
    /// `ListMonitors` declares `monitorStatus` (MonitorStatus) and
    /// `ListPerformanceMonitors` declares that and `monitorType`
    /// (PerformanceMonitorType, whose one member is `VPC`). The empty row is the
    /// unfiltered walk.
    fn selecting_filters(self) -> Vec<&'static str> {
        match self {
            Listing::Monitors => vec!["", "&monitorStatus=ACTIVE"],
            Listing::PerformanceMonitors => vec![
                "",
                "&monitorStatus=ACTIVE",
                "&monitorType=VPC",
                "&monitorStatus=ACTIVE&monitorType=VPC",
            ],
        }
    }

    /// A filter combination of this listing that selects NO record of the settled
    /// store: its own sequence is empty, so it issued no cursor at all.
    fn empty_filter(self) -> &'static str {
        "&monitorStatus=INACTIVE"
    }

    /// One page of this listing: `max_results` records of the `filter` sequence,
    /// resumed at `token` when one is handed back.
    async fn page(
        self,
        emulator: &Emulator,
        filter: &str,
        max_results: i32,
        token: Option<&str>,
    ) -> Answer {
        let mut query = format!("?maxResults={max_results}{filter}");
        if let Some(cursor) = token {
            query.push_str(&format!("&nextToken={cursor}"));
        }
        match self {
            Listing::Monitors => emulator.list_monitors(&query).await,
            Listing::PerformanceMonitors => emulator.list_performance_monitors(&query).await,
        }
    }

    /// [`RECORDS`] records of this listing's resource, settled to their terminal
    /// status, answered as the keys the listing walks them in.
    async fn populate(self, emulator: &Emulator) -> Vec<String> {
        let names: Vec<String> = (0..RECORDS)
            .map(|index| format!("scoped-{}-{index}", self.name_prefix()))
            .collect();
        for (index, name) in names.iter().enumerate() {
            let created = match self {
                Listing::Monitors => {
                    let scope_arn = emulator.scope_for_monitors().await;
                    emulator
                        .create_monitor(json!({
                            "monitorName": name,
                            "scopeArn": scope_arn,
                            "localResources": [{
                                "type": "AWS::EC2::VPC",
                                "identifier": format!("vpc-{index:017x}"),
                            }],
                        }))
                        .await
                }
                Listing::PerformanceMonitors => {
                    emulator
                        .create_performance_monitor(json!({
                            "monitorName": name,
                            "targets": [{
                                "type": "AWS::EC2::VPC",
                                "identifier": format!(
                                    "arn:aws:ec2:us-west-2:123456789012:vpc/vpc-{index:017x}"
                                ),
                            }],
                        }))
                        .await
                }
            };
            assert!(
                created.status == 200 || created.status == 201,
                "case {self:?} record {name}: the record must be created, got {} with body {}",
                created.status,
                created.body
            );
        }

        // A monitor is PENDING until the clock owes it `ACTIVE` (a performance monitor is
        // served `ACTIVE` by its create), so the status filter below is asserted against a
        // store the clock is done with. The wait is for the CONDITION, looked for again
        // until it holds.
        await_condition(
            || self.page(emulator, "&monitorStatus=ACTIVE", 25, None),
            |answer| keys(answer).len() == RECORDS,
            &format!("{self:?}: every record settled to ACTIVE"),
        )
        .await;

        let mut keys = names;
        keys.sort();
        keys
    }

    /// What this listing's record names start with, so one store's two listings never
    /// share a name.
    fn name_prefix(self) -> &'static str {
        match self {
            Listing::Monitors => "monitor",
            Listing::PerformanceMonitors => "performance",
        }
    }
}

/// The keys one page reports, in page order.
fn keys(answer: &Answer) -> Vec<String> {
    answer
        .member(MEMBER)
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            item.get(KEY_MEMBER)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The cursor a page carried onward, or `None` on the last page.
fn issued(answer: &Answer) -> Option<String> {
    answer
        .member("nextToken")
        .as_str()
        .filter(|token| !token.is_empty())
        .map(ToString::to_string)
}

/// Assert `answer` is the modelled refusal of a cursor the read's own sequence never
/// issued.
fn assert_refused(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case}: expected 400, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        "ValidationException",
        "case {case}: expected ValidationException, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    assert_eq!(
        answer.sentence(),
        REFUSAL,
        "case {case}: expected {REFUSAL:?}, got {:?}",
        answer.sentence()
    );
}

#[tokio::test]
async fn a_cursor_resumes_only_the_filtered_sequence_it_was_taken_in() {
    for listing in LISTINGS {
        let emulator = Emulator::new();
        let stored = listing.populate(&emulator).await;

        // Each row is a sequence of this listing: one filter combination that selects
        // the whole store, so every one of them issues a cursor at the same position
        // of a DIFFERENT walk — plus the combination that selects nothing, which
        // issues none and must still refuse another sequence's cursor rather than
        // answering an empty page.
        let mut sequences = listing.selecting_filters();
        sequences.push(listing.empty_filter());

        for issuer in listing.selecting_filters() {
            let first = listing.page(&emulator, issuer, 1, None).await;
            assert_eq!(
                first.status, 200,
                "case {listing:?} filter {issuer:?}: the first page is answered, got {} with \
                 body {}",
                first.status, first.body
            );
            assert_eq!(
                keys(&first),
                vec![stored[0].clone()],
                "case {listing:?} filter {issuer:?}: expected the first record, got {:?}",
                keys(&first)
            );
            let cursor = issued(&first).unwrap_or_else(|| {
                panic!(
                    "case {listing:?} filter {issuer:?}: a page short of the store must carry a \
                     nextToken, got body {}",
                    first.body
                )
            });

            for taker in &sequences {
                let case = format!("{listing:?}: {issuer:?} cursor replayed under {taker:?}");
                let answer = listing.page(&emulator, taker, 25, Some(&cursor)).await;
                if *taker == issuer {
                    // Its own sequence: the walk resumes behind the record the page
                    // stopped at, so paging it through reports every record once.
                    assert_eq!(
                        answer.status, 200,
                        "case {case}: a cursor of this very sequence is accepted, got {} with \
                         body {}",
                        answer.status, answer.body
                    );
                    assert_eq!(
                        keys(&answer),
                        stored[1..].to_vec(),
                        "case {case}: expected the records behind the cursor, got {:?}",
                        keys(&answer)
                    );
                } else {
                    // Another sequence: the position means nothing in it, and the
                    // records ahead of it would be omitted with no refusal to notice
                    // it by.
                    assert_refused(&case, &answer);
                }
            }
        }

        // The refusals changed nothing: every sequence still walks its whole store.
        for filter in listing.selecting_filters() {
            let answer = listing.page(&emulator, filter, 25, None).await;
            assert_eq!(
                keys(&answer),
                stored,
                "case {listing:?} filter {filter:?}: every record is still listed, got {:?}",
                keys(&answer)
            );
        }
    }
}

#[tokio::test]
async fn paging_one_filtered_sequence_through_omits_no_record_of_it() {
    // The other half of the rule: inside ONE sequence the cursor still resumes, so
    // scoping a cursor to its filters costs a paging client nothing — each filter
    // combination, walked one record at a time, reports exactly the records it
    // selects.
    for listing in LISTINGS {
        let emulator = Emulator::new();
        let stored = listing.populate(&emulator).await;

        for filter in listing.selecting_filters() {
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0usize;
            loop {
                let answer = listing.page(&emulator, filter, 1, token.as_deref()).await;
                assert_eq!(
                    answer.status, 200,
                    "case {listing:?} filter {filter:?} page {pages}: an issued cursor is \
                     accepted, got {} with body {}",
                    answer.status, answer.body
                );
                walked.extend(keys(&answer));
                pages += 1;
                assert!(
                    pages <= RECORDS + 1,
                    "case {listing:?} filter {filter:?}: paging did not terminate after {pages} \
                     pages"
                );
                token = issued(&answer);
                if token.is_none() {
                    break;
                }
            }
            assert_eq!(
                walked, stored,
                "case {listing:?} filter {filter:?}: expected every selected record exactly once \
                 in key order, got {walked:?}"
            );
        }

        // A sequence that selects nothing is an empty page with no cursor onward.
        let empty = listing
            .page(&emulator, listing.empty_filter(), 25, None)
            .await;
        assert_eq!(
            keys(&empty),
            Vec::<String>::new(),
            "case {listing:?} filter {:?}: expected no record, got {:?}",
            listing.empty_filter(),
            keys(&empty)
        );
        assert_eq!(
            issued(&empty),
            None,
            "case {listing:?} filter {:?}: an empty page carries no cursor, got {:?}",
            listing.empty_filter(),
            issued(&empty)
        );
    }
}
