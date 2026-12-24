// SPDX-License-Identifier: CC0-1.0

//! The ONE decision every paginated listing of this service makes about an incoming
//! `nextToken` (`state::resume_at`), driven end-to-end through each listing that asks
//! it: `ListScopes`, `ListMonitors` and `ListPerformanceMonitors`.
//!
//! The rule: a request carrying no cursor is answered the first page, a cursor a page
//! of THAT listing issued resumes the walk behind the record that page stopped at, and
//! every other value is refused with the modelled `ValidationException` (HTTP 400) in
//! this service's one sentence for a cursor it did not issue. The cases span the three
//! listings and the forms an incoming cursor arrives in.

use serde_json::json;

use crate::harness::{extra_region, targets, Answer, Emulator};

/// The sentence every listing of this service refuses an unissued cursor with
/// (`state::invalid_next_token`).
const REFUSAL: &str = "NextToken provided isn't valid.";

/// The listings the rule covers — each one asked the decision for itself before it
/// was stated once beside the cursor codec.
#[derive(Debug, Clone, Copy)]
enum Listing {
    Scopes,
    Monitors,
    PerformanceMonitors,
}

/// Every listing of this service.
const LISTINGS: [Listing; 3] = [
    Listing::Scopes,
    Listing::Monitors,
    Listing::PerformanceMonitors,
];

impl Listing {
    /// The list member a page arrives in, from each operation's output shape.
    fn member(self) -> &'static str {
        match self {
            Listing::Scopes => "scopes",
            Listing::Monitors | Listing::PerformanceMonitors => "monitors",
        }
    }

    /// The member of a summary carrying the record's key: the listing is ordered by
    /// it, so it is also what a cursor names.
    fn key_member(self) -> &'static str {
        match self {
            Listing::Scopes => "scopeId",
            Listing::Monitors | Listing::PerformanceMonitors => "monitorName",
        }
    }

    /// The cursor tag this listing seals its own tokens under (`state::SCOPES_PAGE_TAG`,
    /// `state::MONITORS_PAGE_TAG`, `state::PERFORMANCE_MONITORS_PAGE_TAG`).
    fn tag(self) -> &'static str {
        match self {
            Listing::Scopes => "scopes/1:",
            Listing::Monitors => "monitors/1:",
            Listing::PerformanceMonitors => "performance-monitors/1:",
        }
    }

    /// One page of this listing, one record wide, asked for with `token`.
    async fn page(self, emulator: &Emulator, token: Option<&str>) -> Answer {
        let mut query = "?maxResults=1".to_string();
        if let Some(cursor) = token {
            query.push_str(&format!("&nextToken={cursor}"));
        }
        match self {
            Listing::Scopes => emulator.list_scopes(&query).await,
            Listing::Monitors => emulator.list_monitors(&query).await,
            Listing::PerformanceMonitors => emulator.list_performance_monitors(&query).await,
        }
    }

    /// Two records of this listing's resource, answered as the keys the listing walks
    /// them in — enough for one page to stop short of the store and hand a cursor on.
    async fn populate(self, emulator: &Emulator) -> Vec<String> {
        let mut keys = Vec::new();
        for index in 0..2usize {
            let answer = match self {
                // The account holds one scope per Region (`state::SCOPE_QUOTA`), so
                // each scope of one store is created in its own Region.
                Listing::Scopes => {
                    let region = extra_region(index);
                    let account = format!("{:012}", 200_000_000_000u64 + index as u64);
                    emulator
                        .create_scope_in(
                            region,
                            json!({ "targets": targets(&[(account.as_str(), region)]) }),
                        )
                        .await
                }
                Listing::Monitors => {
                    let scope_arn = emulator.scope_for_monitors().await;
                    emulator
                        .create_monitor(json!({
                            "monitorName": format!("resume-monitor-{index}"),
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
                            "monitorName": format!("resume-performance-{index}"),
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
                answer.status == 200 || answer.status == 201,
                "case {self:?} record #{index}: the record must be created, got {} with body {}",
                answer.status,
                answer.body
            );
            keys.push(answer.text(self.key_member()));
        }
        keys.sort();
        keys
    }
}

/// The keys one page reports, in page order.
fn keys(listing: Listing, answer: &Answer) -> Vec<String> {
    answer
        .member(listing.member())
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            item.get(listing.key_member())
                .and_then(|value| value.as_str())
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

#[tokio::test]
async fn every_listing_answers_an_incoming_cursor_by_the_one_rule() {
    for listing in LISTINGS {
        let emulator = Emulator::new();
        let stored = listing.populate(&emulator).await;

        // No cursor: the first page of the walk.
        let first = listing.page(&emulator, None).await;
        assert_eq!(
            first.status, 200,
            "case {listing:?}: a request carrying no cursor is answered, got {} with body {}",
            first.status, first.body
        );
        assert_eq!(
            keys(listing, &first),
            vec![stored[0].clone()],
            "case {listing:?}: expected the first record, got {:?}",
            keys(listing, &first)
        );
        let cursor = issued(&first).unwrap_or_else(|| {
            panic!(
                "case {listing:?}: the first of two records must carry a nextToken, got body {}",
                first.body
            )
        });

        // The cursor that page issued: the walk resumes behind the record it stopped at.
        let resumed = listing.page(&emulator, Some(&cursor)).await;
        assert_eq!(
            resumed.status, 200,
            "case {listing:?}: an issued cursor is accepted, got {} with body {}",
            resumed.status, resumed.body
        );
        assert_eq!(
            keys(listing, &resumed),
            vec![stored[1].clone()],
            "case {listing:?}: expected the walk to continue at {:?}, got {:?}",
            stored[1],
            keys(listing, &resumed)
        );

        // Every value this listing did not issue, differing along what a client can
        // hand back: a value that is no cursor at all, this listing's own cursor
        // re-spelled, and the tag and a stored key spelled in the clear.
        let unissued = [
            ("not a cursor at all", "not-a-token".to_string()),
            (
                "this listing's cursor re-spelled in upper-case hex",
                cursor.to_uppercase(),
            ),
            (
                "this listing's tag and a stored key, in the clear",
                ::hex::encode(format!("{}{}", listing.tag(), stored[0])),
            ),
        ];
        for (row, token) in unissued {
            // An upper-case re-spelling of a cursor whose hex carries no letters is
            // that same cursor, which this listing did issue.
            if token == cursor {
                continue;
            }
            let case = format!("{listing:?}: {row} ({token:?})");
            let answer = listing.page(&emulator, Some(&token)).await;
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
    }
}
