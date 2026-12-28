// SPDX-License-Identifier: CC0-1.0

//! What `GetEmailIdentity` reports for the members an identity has NO value for, end to
//! end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this
//! service registered — so routing, label decoding, the handler and serialization are
//! all exercised, and what a write persisted is read back through `GetEmailIdentity`.
//!
//! The rules these cases pin:
//!
//! * `MailFromAttributes$MailFromDomain` is "the name of a domain that an email identity
//!   uses as a custom MAIL FROM domain" and `MailFromDomainStatus` is where the search
//!   for that domain's MX record stands, so a read reports the two of them only for an
//!   identity a custom MAIL FROM domain was configured on — the object itself is
//!   reported for every identity, because `BehaviorOnMxFailure` states what sending does
//!   when the required MX record cannot be found whether or not one was ever configured.
//!   A configured domain is reported from the write that configured it, starting in the
//!   `PENDING` state its MX search begins in, and disabling the configuration takes both
//!   members away again.
//! * `VerificationInfo$ErrorType` is "the reason for the failure describing why Amazon
//!   SES was not able to successfully verify the identity", so a read reports it beside a
//!   verification that HAS failed — in both states the model states a failure in — and
//!   reports none while SES is still looking for the records, however many searches have
//!   run without finding them, nor for an identity whose verification completed.
//!
//! The rows span what the rules generalise over: both identity kinds, a second-level
//! name, subdomains several labels deep and mixed-case spellings, each state the
//! verification can be read in (running, completed, failed and temporarily failed), and
//! both readings of a failed lookup.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::{
    identity_key, ComAmazonawsSesv2SimpleemailserviceV2State, SesStatus,
};
use service_com_amazonaws_sesv2_simpleemailservice_v2::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// One answered request: the status and the parsed body.
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// `MailFromAttributes` as the read reported it, or `Value::Null` when absent.
    fn mail_from(&self) -> Value {
        self.body
            .get("MailFromAttributes")
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// `VerificationInfo` as the read reported it, or `Value::Null` when absent.
    fn info(&self) -> Value {
        self.body
            .get("VerificationInfo")
            .cloned()
            .unwrap_or(Value::Null)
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

/// The emulated service behind its router, plus the shared engine so a case can put a
/// stored verification in the state it wants to read, or move a due instant, instead of
/// waiting on the wall clock.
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
            Some(json!({ "EmailIdentity": identity })),
        )
        .await
    }

    async fn get(&self, identity: &str) -> Reply {
        self.call("GET", &format!("/v2/email/identities/{identity}"), None)
            .await
    }

    async fn put_mail_from(&self, identity: &str, body: Value) -> Reply {
        self.call(
            "PUT",
            &format!("/v2/email/identities/{identity}/mail-from"),
            Some(body),
        )
        .await
    }

    /// Hold every clock-owed transition of `identity` off, so a case reading the state a
    /// write left behind cannot race the span one of them falls due after.
    fn hold_transitions_pending(&self, identity: &str) {
        let state = self
            .engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
        let mut store = state.lock();
        let record = store
            .identities
            .get_mut(&identity_key(identity))
            .unwrap_or_else(|| panic!("case {identity:?}: the identity must exist in the store"));
        let held = SystemTime::now() + Duration::from_secs(3600);
        record.verification_due_at = held;
        if let Some(mail_from) = record.mail_from.as_mut() {
            mail_from.mx_lookup_due_at = held;
        }
    }

    /// Bring the verification transition's due instant into the past, so the next read
    /// materialises whatever the clock owed it.
    fn make_verification_due(&self, identity: &str) {
        let state = self
            .engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
        let mut store = state.lock();
        let record = store
            .identities
            .get_mut(&identity_key(identity))
            .unwrap_or_else(|| panic!("case {identity:?}: the identity must exist in the store"));
        record.verification_due_at = SystemTime::now() - Duration::from_secs(1);
    }

    /// Put the stored verification of `identity` in `status`, the way the account's
    /// identity registry hands this service an identity whose verification the other SES
    /// surface already settled, and stop the clock owing it a move.
    ///
    /// No search of THIS service's has been made for such an identity, so the attempt it
    /// would report is cleared and the next one held off: what the read reports is the
    /// state the account holds the identity in and nothing this service looked up.
    fn hold_verification_in(&self, identity: &str, status: SesStatus) {
        let state = self
            .engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
        let mut store = state.lock();
        let record = store
            .identities
            .get_mut(&identity_key(identity))
            .unwrap_or_else(|| panic!("case {identity:?}: the identity must exist in the store"));
        record.verification_status = status;
        record.verification_move_owed = false;
        record.last_checked_at = None;
        record.next_check_due_at = SystemTime::now() + Duration::from_secs(3600);
    }
}

/// `MailFromAttributes` as a read reports it for an identity with no custom MAIL FROM
/// domain: the behaviour that applies anyway, and neither of the two members that report
/// a custom domain.
fn behaviour_alone() -> Value {
    json!({ "BehaviorOnMxFailure": "USE_DEFAULT_VALUE" })
}

/// `(the identity, a custom MAIL FROM domain strictly under its own domain)`: both
/// identity kinds, a second-level name, subdomains several labels deep and mixed-case
/// spellings.
const IDENTITIES: &[(&str, &str)] = &[
    ("example.com", "mail.example.com"),
    ("deep.sub.example.net", "bounce.deep.sub.example.net"),
    ("Mixed.Example.ORG", "mail.mixed.example.org"),
    ("sender@example.io", "bounce.example.io"),
    ("Sender@Mail.Example.COM", "feedback.mail.example.com"),
];

#[tokio::test]
async fn an_identity_with_no_custom_mail_from_domain_reports_the_behaviour_alone() {
    for (identity, _) in IDENTITIES {
        let ses = Ses::new();
        let created = ses.create(identity).await;
        assert_eq!(
            created.status, 200,
            "case {identity:?}: expected the identity to be created, got {} {:?}",
            created.status, created.body
        );
        ses.hold_transitions_pending(identity);

        let read = ses.get(identity).await;
        assert_eq!(
            read.status, 200,
            "case {identity:?}: expected the identity to be readable, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.mail_from(),
            behaviour_alone(),
            "case {identity:?}: expected no custom MAIL FROM domain and no MX-search state on an identity nothing configured one on, got {:?}",
            read.mail_from()
        );
    }
}

#[tokio::test]
async fn a_configured_custom_mail_from_domain_is_the_only_one_reported() {
    // The other side of the rule: the two members appear exactly when a custom domain is
    // configured, carry what the write named, and go again when it is disabled.
    for (identity, domain) in IDENTITIES {
        let ses = Ses::new();
        ses.create(identity).await;

        let put = ses
            .put_mail_from(identity, json!({ "MailFromDomain": domain }))
            .await;
        assert_eq!(
            put.status, 200,
            "case ({identity:?}, {domain:?}): expected the configuration to be accepted, got {} {:?}",
            put.status, put.body
        );
        ses.hold_transitions_pending(identity);

        let read = ses.get(identity).await;
        assert_eq!(
            read.mail_from(),
            json!({
                "MailFromDomain": domain,
                // "PENDING - Amazon SES hasn't started searching for the MX record yet."
                "MailFromDomainStatus": "PENDING",
                "BehaviorOnMxFailure": "USE_DEFAULT_VALUE",
            }),
            "case ({identity:?}, {domain:?}): expected the configured domain and the state its MX search starts in, got {:?}",
            read.mail_from()
        );

        // Disabling the configuration leaves the identity with no custom domain again,
        // so the two members go with it.
        let disabled = ses.put_mail_from(identity, json!({})).await;
        assert_eq!(
            disabled.status, 200,
            "case ({identity:?}, {domain:?}): expected the configuration to be disabled, got {} {:?}",
            disabled.status, disabled.body
        );
        let after = ses.get(identity).await;
        assert_eq!(
            after.mail_from(),
            behaviour_alone(),
            "case ({identity:?}, {domain:?}): expected the disabled configuration to report the behaviour alone, got {:?}",
            after.mail_from()
        );
    }
}

#[tokio::test]
async fn a_completed_verification_reports_no_error_type() {
    // The search found what it was looking for and the verification completed, so
    // nothing failed to verify the identity and there is no reason to report.
    for (identity, _) in IDENTITIES {
        let ses = Ses::new();
        ses.create(identity).await;

        ses.make_verification_due(identity);
        let settled = ses.get(identity).await;
        assert_eq!(
            (settled.text("VerificationStatus"), settled.info().get("ErrorType").cloned()),
            ("SUCCESS".to_string(), None),
            "case {identity:?}: expected no ErrorType once the verification completed, got {:?}",
            settled.body
        );
    }
}

#[tokio::test]
async fn a_verification_that_failed_reports_why_and_one_with_no_attempt_yet_does_not() {
    // `(the identity, the reading of a failed lookup its name answers)`: `HOST_NOT_FOUND`
    // for a name no DNS zone can cover ("the queried hostname does not exist"),
    // `TYPE_NOT_FOUND` for a name under a zone that may exist ("the queried hostname
    // exists but does not have the requested type of DNS record"). Source: the values
    // `VerificationError` publishes
    // (`smithy_query(query="shape",shape="VerificationInfo")`).
    let names: &[(&str, &str)] = &[
        ("example.com", "TYPE_NOT_FOUND"),
        ("deep.sub.example.net", "TYPE_NOT_FOUND"),
        ("nowhere.invalid", "HOST_NOT_FOUND"),
        ("Mail.Nowhere.INVALID", "HOST_NOT_FOUND"),
    ];
    // Every state in which the records the search looks for are not there, with no
    // attempt of this service's made for the identity: the identity still waiting on
    // them, and both states the model states a failure in. "The reason for the failure
    // describing why Amazon SES was not able to successfully verify the identity" is
    // reported once SES has either made an attempt or CONCLUDED that it could not verify
    // the identity — so a verification held in one of the two failures reports it with no
    // attempt behind it, while one still under way has neither looked nor concluded and
    // reports none. (What a search that HAS looked and not found the records reports is
    // the verification-info suite's.)
    for status in [
        SesStatus::Pending,
        SesStatus::Failed,
        SesStatus::TemporaryFailure,
    ] {
        for (identity, reading) in names {
            let expected = status.is_failure().then_some(*reading);
            let ses = Ses::new();
            ses.create(identity).await;
            ses.hold_verification_in(identity, status);

            let read = ses.get(identity).await;
            assert_eq!(
                (
                    read.text("VerificationStatus"),
                    read.info()
                        .get("ErrorType")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                ),
                (
                    status.as_str().to_string(),
                    expected.map(str::to_string)
                ),
                "case ({identity:?}, {:?}): expected the read to report {expected:?} as the \
                 reason, got {:?}",
                status.as_str(),
                read.body
            );
        }
    }
}
