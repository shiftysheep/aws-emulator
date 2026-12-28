// SPDX-License-Identifier: CC0-1.0

//! `GetEmailIdentity`'s `VerificationInfo`, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this
//! service registered — so routing, label decoding, the handler and serialization are
//! all exercised, and reads the engine's own state where a response cannot show what
//! was persisted.
//!
//! The rule these cases pin: a domain identity is verified by the Easy DKIM records
//! published in that domain's own DNS zone, so every read of one reports where the
//! search for those records stands — when it last ran, when it last succeeded, and the
//! reason it could not verify the identity. `ErrorType` is "the reason for the failure
//! describing why Amazon SES was not able to successfully verify the identity" beside
//! `LastCheckedTimestamp`, "the last time a verification ATTEMPT was made", so it
//! reports what that attempt answered: a search that has looked for the records and not
//! found them reports its reading straight away, beside a `VerificationStatus` that is
//! still `PENDING` while SES keeps searching, and the same reading stands beside the
//! failure. It is absent only before SES has attempted anything — which is what a read
//! in the same breath as the create answers — and once the records are found, since
//! nothing then failed to verify the identity. Which reading it is is the model's two
//! readings of a failed lookup: `HOST_NOT_FOUND` ("the queried hostname does not
//! exist") for a name no zone can cover, `TYPE_NOT_FOUND` ("the queried hostname exists
//! but does not have the requested type of DNS record") for a name under a zone that may
//! exist, and the two never collapse to one value.
//!
//! What the search DOES to the verification is pinned here too: "if the required DNS
//! records aren't detected within 72 hours" the setup does not complete, so the window
//! running out with the records not found FAILS the verification — for a name whose zone
//! resolves exactly as for one no zone can cover — and only the records being found
//! completes it. Every identity has a verification state to report, so the object itself
//! is always there; an identity no zone was searched for carries it with every member
//! unset. The half where the search finds the records in the account's own DNS is the
//! cross-service suite's
//! (`core/router/tests/all/sesv2_domain_identity_dkim_publication.rs`).

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::{
    identity_key, ComAmazonawsSesv2SimpleemailserviceV2State, EmailIdentityRecord,
    DKIM_RECORD_SEARCH_WINDOW, VERIFICATION_PROBE_INTERVAL, VERIFICATION_SETTLE,
};
use service_com_amazonaws_sesv2_simpleemailservice_v2::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// One answered request: the status and the parsed body.
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// The `VerificationInfo` object the read reported, or `Value::Null` when the
    /// member was absent.
    fn info(&self) -> Value {
        self.body
            .get("VerificationInfo")
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// `VerificationInfo$ErrorType`, or `""` when the member is absent.
    fn error_type(&self) -> String {
        self.info()
            .get("ErrorType")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// A timestamp member of `VerificationInfo`, as the epoch seconds the protocol
    /// renders it with.
    fn stamp(&self, member: &str) -> Option<f64> {
        self.info().get(member).and_then(Value::as_f64)
    }

    /// A string member of the body, or `""` when absent.
    fn text(&self, member: &str) -> String {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulated service behind its router, plus the shared engine so a case can move
/// a stored due instant instead of waiting on the wall clock.
struct Ses {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Ses {
    fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise handler behaviour, not SigV4.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { engine, router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://email.us-east-1.amazonaws.com{path}"))
            .header("host", "email.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIAEMULATOR0000000/20260101/us-east-1/ses/aws4_request, SignedHeaders=host, Signature=00",
            )
            .body(payload)
            .expect("build request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }

    async fn create(&self, identity: &str) -> Reply {
        self.call(
            "POST",
            "/v2/email/identities",
            Some(json!({"EmailIdentity": identity})),
        )
        .await
    }

    async fn get(&self, identity: &str) -> Reply {
        self.call("GET", &format!("/v2/email/identities/{identity}"), None)
            .await
    }

    /// When `identity` was created, as the store recorded it.
    fn created_at(&self, identity: &str) -> SystemTime {
        let state = self
            .engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
        let store = state.lock();
        store
            .identities
            .get(&identity_key(identity))
            .unwrap_or_else(|| panic!("case {identity:?}: the identity must exist in the store"))
            .created_at
    }

    /// Hold the clock-owed verification transition off, so an assertion about the
    /// state the search reports while the records have not been found cannot race the
    /// span.
    fn hold_verification_pending(&self, identity: &str) {
        self.move_verification_due(
            identity,
            SystemTime::now() + VERIFICATION_SETTLE + Duration::from_secs(3600),
        );
    }

    /// Bring the verification transition's due instant into the past, so the next
    /// read materialises it.
    fn make_verification_due(&self, identity: &str) {
        self.move_verification_due(
            identity,
            SystemTime::now()
                .checked_sub(Duration::from_millis(1))
                .expect("an instant just before now"),
        );
    }

    fn move_verification_due(&self, identity: &str, due_at: SystemTime) {
        let state = self
            .engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
        let mut store = state.lock();
        let record = store
            .identities
            .get_mut(&identity_key(identity))
            .unwrap_or_else(|| panic!("case {identity:?}: the identity must exist in the store"));
        record.verification_due_at = due_at;
    }

    /// Put the identity back where it stands before SES has looked for its records at
    /// all: no search materialised, and the next one not due yet.
    fn hold_search_unrun(&self, identity: &str) {
        self.with_record(identity, |record| {
            record.last_checked_at = None;
            record.next_check_due_at = SystemTime::now() + Duration::from_secs(3600);
        });
    }

    /// Hold the NEXT search off, leaving the one already made where it is, so two reads
    /// cannot race the cadence over which search they report.
    fn hold_next_search_off(&self, identity: &str) {
        self.with_record(identity, |record| {
            record.next_check_due_at = SystemTime::now() + Duration::from_secs(3600);
        });
    }

    /// Apply `change` to the stored record of `identity`.
    fn with_record(&self, identity: &str, change: impl FnOnce(&mut EmailIdentityRecord)) {
        let state = self
            .engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
        let mut store = state.lock();
        let record = store
            .identities
            .get_mut(&identity_key(identity))
            .unwrap_or_else(|| panic!("case {identity:?}: the identity must exist in the store"));
        change(record);
    }

    /// Bring the next search's due instant into the past, so the next read
    /// materialises a fresh one.
    fn make_search_due(&self, identity: &str) {
        self.with_record(identity, |record| {
            record.next_check_due_at = SystemTime::now()
                .checked_sub(Duration::from_millis(1))
                .expect("an instant just before now");
        });
    }

    /// When the FIRST search of `identity`'s records falls due, as the span after the
    /// create the stored record carries.
    fn first_search_span(&self, identity: &str) -> Duration {
        let state = self
            .engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
        let store = state.lock();
        let record = store
            .identities
            .get(&identity_key(identity))
            .unwrap_or_else(|| panic!("case {identity:?}: the identity must exist in the store"));
        record
            .next_check_due_at
            .duration_since(record.created_at)
            .unwrap_or_default()
    }

    /// Put the identity where it stands once the window Amazon SES searches for its
    /// records in has RUN OUT with them not found: created that long ago, with the
    /// verification move still owed at the far end of that window, which is where a
    /// search that never found the records leaves it.
    fn run_the_search_window_out(&self, identity: &str) {
        self.with_record(identity, |record| {
            record.created_at = SystemTime::now()
                .checked_sub(DKIM_RECORD_SEARCH_WINDOW + Duration::from_secs(1))
                .expect("an instant a search window before now");
            record.verification_due_at = record.created_at + DKIM_RECORD_SEARCH_WINDOW;
        });
    }
}

/// One domain identity the rule has to hold for: its name, and the reading of a
/// failed lookup that name answers with.
///
/// The rows span both readings and, within each, the shapes a name can take: a
/// second-level name and a subdomain of one, in either case, under a top-level
/// domain that is delegated and under the one that is reserved for names that cannot
/// exist (RFC 6761 section 6.4). `example.com` and its siblings are reserved SECOND-
/// level names, which are delegated and resolve, so they take the delegated reading.
const DOMAIN_CASES: &[(&str, &str)] = &[
    ("example.com", "TYPE_NOT_FOUND"),
    ("mail.example.org", "TYPE_NOT_FOUND"),
    ("Sub.Mixed.Example.NET", "TYPE_NOT_FOUND"),
    ("marketing.example.io", "TYPE_NOT_FOUND"),
    ("nowhere.invalid", "HOST_NOT_FOUND"),
    ("mail.nowhere.invalid", "HOST_NOT_FOUND"),
    ("Mixed.INVALID", "HOST_NOT_FOUND"),
];

#[tokio::test]
async fn a_read_before_the_first_attempt_reports_no_reason_and_no_attempt() {
    for (identity, _) in DOMAIN_CASES {
        let ses = Ses::new();
        let created = ses.create(identity).await;
        assert_eq!(
            created.status, 200,
            "case {identity:?}: expected the identity to be created, got {} {:?}",
            created.status, created.body
        );
        // Amazon SES starts looking when the verification starts, so the first ATTEMPT
        // it has to report is a search cadence out and is never owed at the instant of
        // the create: a caller that creates an identity and reads it in the same breath
        // is told of no attempt, and so of no reason one failed.
        let first_search = ses.first_search_span(identity);
        assert!(
            first_search > Duration::ZERO,
            "case {identity:?}: expected the first search to fall due after the create, got \
             {first_search:?}"
        );
        ses.hold_verification_pending(identity);
        ses.hold_search_unrun(identity);

        let read = ses.get(identity).await;
        assert_eq!(
            read.status, 200,
            "case {identity:?}: expected the identity to be readable, got {} {:?}",
            read.status, read.body
        );
        // Nothing has looked for the records and nothing has concluded that it could not
        // verify the identity, so there is no attempt and no reason to report — and the
        // identity cannot send.
        assert_eq!(
            (
                read.text("VerificationStatus"),
                read.info().get("ErrorType").cloned(),
                read.info().get("LastCheckedTimestamp").cloned(),
                read.body
                    .get("VerifiedForSendingStatus")
                    .and_then(Value::as_bool)
                    .unwrap_or(true)
            ),
            ("PENDING".to_string(), None, None, false),
            "case {identity:?}: expected no attempt and no reason reported before SES has \
             looked, got {:?}",
            read.body
        );
        // "An object that contains information about the start of authority (SOA)
        // record associated with the identity" is read out of the zone, and nothing
        // here reads a zone.
        assert_eq!(
            read.info().get("SOARecord"),
            None,
            "case {identity:?}: expected no SOARecord, got {:?}",
            read.info()
        );
        // Nothing has succeeded yet, so there is no success to report.
        assert_eq!(
            read.info().get("LastSuccessTimestamp"),
            None,
            "case {identity:?}: expected no LastSuccessTimestamp while the records are not found, got {:?}",
            read.info()
        );
    }
}

#[tokio::test]
async fn a_search_that_has_not_found_the_records_reports_its_reading_while_pending() {
    // What `ErrorType` reports is the outcome of the last ATTEMPT, not the conclusion of
    // the process it feeds: once a search has looked for the records and not found them,
    // the reading it answered with is reported straight away — beside a verification that
    // is still `PENDING`, because SES goes on searching for the rest of the window.
    for (identity, expected) in DOMAIN_CASES {
        let ses = Ses::new();
        ses.create(identity).await;
        ses.hold_verification_pending(identity);
        ses.make_search_due(identity);

        let read = ses.get(identity).await;
        assert_eq!(
            (
                read.text("VerificationStatus"),
                read.error_type(),
                read.body
                    .get("VerifiedForSendingStatus")
                    .and_then(Value::as_bool)
                    .unwrap_or(true)
            ),
            ("PENDING".to_string(), expected.to_string(), false),
            "case {identity:?}: expected the failed search to be reported while the \
             verification is still running, got {:?}",
            read.body
        );
        // "The last time a verification attempt was made for this identity": the search
        // that answered that reading, at or after the create.
        let created_at = ses
            .created_at(identity)
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_secs_f64();
        let last_checked = read.stamp("LastCheckedTimestamp").unwrap_or_else(|| {
            panic!(
                "case {identity:?}: expected a LastCheckedTimestamp, got {:?}",
                read.info()
            )
        });
        assert!(
            last_checked >= created_at,
            "case {identity:?}: expected the last search to be at or after the create at {created_at}, got {last_checked}"
        );
        // Nothing has succeeded, and nothing read a zone.
        assert_eq!(
            (
                read.info().get("LastSuccessTimestamp"),
                read.info().get("SOARecord")
            ),
            (None, None),
            "case {identity:?}: expected no success and no SOARecord beside the failed \
             search, got {:?}",
            read.info()
        );
    }
}

#[tokio::test]
async fn the_search_window_running_out_with_the_records_not_found_fails_the_verification() {
    // "If the required DNS records aren't detected within 72 hours" the Easy DKIM setup
    // does not complete: while the window is open the identity stays `PENDING` with the
    // reading the search answered, and the window running out with the records not found
    // ENDS the verification in failure — for a name whose zone resolves exactly as for one
    // no zone can cover, since neither has the records SES looked for.
    for (identity, expected) in DOMAIN_CASES {
        for window_run_out in [false, true] {
            let ses = Ses::new();
            ses.create(identity).await;
            if window_run_out {
                ses.run_the_search_window_out(identity);
            } else {
                ses.hold_verification_pending(identity);
            }
            ses.make_search_due(identity);

            let read = ses.get(identity).await;
            let expected_status = if window_run_out { "FAILED" } else { "PENDING" };
            assert_eq!(
                (
                    read.text("VerificationStatus"),
                    read.error_type(),
                    read.body
                        .get("VerifiedForSendingStatus")
                        .and_then(Value::as_bool)
                        .unwrap_or(true)
                ),
                (expected_status.to_string(), expected.to_string(), false),
                "case ({identity:?}, window run out {window_run_out}): expected \
                 {expected_status} with the failed search reported, got {:?}",
                read.body
            );
        }
    }
}

#[tokio::test]
async fn a_name_no_zone_can_cover_fails_its_verification_and_says_why() {
    // The verification transition the clock owes is materialised — its due instant is
    // brought into the past — and the identity's verification FAILS rather than
    // completing, because the records it is waiting for cannot be published under that
    // name: the read reports the failure and the reason the lookup failed.
    for (identity, expected) in DOMAIN_CASES {
        if *expected != "HOST_NOT_FOUND" {
            continue;
        }
        let ses = Ses::new();
        ses.create(identity).await;
        ses.make_verification_due(identity);

        let read = ses.get(identity).await;
        assert_eq!(
            (
                read.text("VerificationStatus"),
                read.error_type(),
                read.body
                    .get("VerifiedForSendingStatus")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            ),
            ("FAILED".to_string(), expected.to_string(), false),
            "case {identity:?}: expected the verification to have failed with the failed search reported, got {:?}",
            read.body
        );
    }
}

#[tokio::test]
async fn a_search_that_succeeds_reports_the_success_and_no_error() {
    // What COMPLETES a domain identity's verification is the search FINDING the Easy DKIM
    // records in the account's own DNS, which this suite serves none of: it stands in for
    // that publication the way every other suite of this crate does, by bringing the
    // verification instant the record carries into the past. Once the verification has
    // completed, nothing failed to verify the identity, so no reason is reported.
    for (identity, expected) in DOMAIN_CASES {
        if *expected != "TYPE_NOT_FOUND" {
            continue;
        }
        let ses = Ses::new();
        ses.create(identity).await;
        ses.make_verification_due(identity);
        ses.make_search_due(identity);

        let read = ses.get(identity).await;
        assert_eq!(
            read.text("VerificationStatus"),
            "SUCCESS",
            "case {identity:?}: expected the verification to complete, got {:?}",
            read.body
        );
        assert_eq!(
            read.info().get("ErrorType"),
            None,
            "case {identity:?}: expected no ErrorType once the records are found, got {:?}",
            read.info()
        );
        let success = read.stamp("LastSuccessTimestamp").unwrap_or_else(|| {
            panic!(
                "case {identity:?}: expected a LastSuccessTimestamp, got {:?}",
                read.info()
            )
        });
        let checked = read.stamp("LastCheckedTimestamp").unwrap_or_else(|| {
            panic!(
                "case {identity:?}: expected a LastCheckedTimestamp, got {:?}",
                read.info()
            )
        });
        assert!(
            success <= checked,
            "case {identity:?}: expected the last success at or before the last search, got {success} against {checked}"
        );
    }
}

#[tokio::test]
async fn two_reads_report_one_search_until_the_next_is_due() {
    // The search is a transition the CLOCK owes, so a read reports the one that was
    // owed and never runs an extra search of its own: two reads in the same breath
    // report the same instant, and a read after the next search falls due reports a
    // later one.
    let identity = "cadence.example.com";
    let ses = Ses::new();
    ses.create(identity).await;
    ses.hold_verification_pending(identity);
    ses.make_search_due(identity);

    let first = ses.get(identity).await;
    ses.hold_next_search_off(identity);
    let again = ses.get(identity).await;
    assert_eq!(
        first.info(),
        again.info(),
        "case stable: expected two reads to report one search, got {:?} against {:?}",
        first.info(),
        again.info()
    );
    assert!(
        VERIFICATION_PROBE_INTERVAL > Duration::ZERO,
        "case stable: the search cadence must not be zero, got {VERIFICATION_PROBE_INTERVAL:?}"
    );

    ses.make_search_due(identity);
    let later = ses.get(identity).await;
    assert!(
        later.stamp("LastCheckedTimestamp") >= first.stamp("LastCheckedTimestamp"),
        "case due: expected the next search to report a later instant, got {:?} against {:?}",
        later.info(),
        first.info()
    );
    assert_eq!(
        later.error_type(),
        first.error_type(),
        "case due: expected the reading of the failed lookup to be unchanged, got {:?}",
        later.info()
    );
}

#[tokio::test]
async fn an_address_identity_reports_the_search_of_the_domain_that_covers_it() {
    // An email-address identity is verified by the recipient following the link in
    // the verification message, so there is no DNS search to report — the object is
    // still there, with every member unset, because the identity has a verification
    // state whether or not a zone was searched for it. Where a domain identity covers
    // the address, the search of THAT domain's zone — the one its DKIM records are
    // published in — is what the read reports.
    let ses = Ses::new();
    ses.create("solo@uncovered.example.com").await;
    let solo = ses.get("solo@uncovered.example.com").await;
    assert_eq!(
        solo.info(),
        json!({}),
        "case uncovered: expected a VerificationInfo with no member set for an address no domain identity covers, got {:?}",
        solo.info()
    );

    ses.create("covered.invalid").await;
    ses.create("user@mail.covered.invalid").await;
    ses.hold_verification_pending("covered.invalid");
    ses.make_search_due("covered.invalid");
    let parent = ses.get("covered.invalid").await;
    ses.hold_next_search_off("covered.invalid");
    let child = ses.get("user@mail.covered.invalid").await;
    assert_eq!(
        child.info(),
        parent.info(),
        "case covered: expected the address to report the covering domain's search, got {:?} against {:?}",
        child.info(),
        parent.info()
    );
    assert_eq!(
        child.error_type(),
        "HOST_NOT_FOUND",
        "case covered: expected the covering domain's reading of the failed search, got {:?}",
        child.info()
    );

    // And once that domain's verification has ended in failure, that reading is what the
    // address reports too.
    ses.make_verification_due("covered.invalid");
    let failed = ses.get("user@mail.covered.invalid").await;
    assert_eq!(
        failed.error_type(),
        "HOST_NOT_FOUND",
        "case covered: expected the covering domain's reading of the failed lookup, got {:?}",
        failed.info()
    );
}
