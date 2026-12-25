// SPDX-License-Identifier: CC0-1.0

//! Which identity a send is AUTHORISED by when the request names one, end to end over HTTP.
//!
//! The rule these cases pin: **`FromEmailAddressIdentityArn` is "the ARN of the identity
//! that is associated with the sending authorization policy that permits you to use the
//! email address specified in the FromEmailAddress parameter", and
//! `FeedbackForwardingEmailAddressIdentityArn` says the same of the address bounce and
//! complaint notifications are forwarded to — so each member names the identity its address
//! is used under, and that address is weighed on THAT identity: the send is served when the
//! named identity is one the account holds in the Region, it authorises the address beside
//! it (an address identity authorises itself, a domain identity every address in that domain
//! and in any of its subdomains), and its OWN verification is through — an identity still
//! working through its own verification holds no policy to lend, however it would itself be
//! sendable from. A value naming no such identity authorises nothing, and the address fails
//! the verification check.**
//!
//! And, ahead of that: **the pairing of the two members is something the request ASSERTS, so
//! a request pairing an address with the ARN of an identity that would not authorise it
//! contradicts itself and is refused as the caller's input — `BadRequestException`, HTTP
//! 400, "The address '<address>' does not align with the given ARN '<arn>'." with both
//! values exactly as the request spelled them — decided off the request's own values, with
//! no identity of the account looked up for it, and therefore before and instead of the
//! verification check.**
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so routing, deserialization, the handler and serialization are all
//! exercised, and both send paths are driven, since both models carry the two members.
//!
//! Nothing here waits on the wall clock: the evidence an identity's verification waits on (a
//! domain's Easy DKIM records in its own DNS, a mailbox owner's confirmation) is stood in for
//! by moving the stored due instant, the way every suite of this crate that needs a verified
//! identity does.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::{
    identity_key, unverified_identities_message, ComAmazonawsSesv2SimpleemailserviceV2State,
    VERIFICATION_SETTLE,
};
use service_com_amazonaws_sesv2_simpleemailservice_v2::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, which is the Region the ARNs name a resource
/// of.
const HOME: &str = "us-east-1";

/// The domain identity whose verification authorises the senders below, and an address under
/// it whose OWN verification is held pending throughout.
const AUTHORISED_DOMAIN: &str = "authorised.example.com";
const COVERED_ADDRESS: &str = "sender@authorised.example.com";
/// An address under the same domain whose own verification IS brought through.
const VERIFIED_ADDRESS: &str = "self@authorised.example.com";
/// An address under a SUBDOMAIN of that domain, which the account holds no identity of its
/// own for.
const SUBDOMAIN_ADDRESS: &str = "post@mail.authorised.example.com";
/// That subdomain itself, which the account holds no identity for either.
const SUBDOMAIN: &str = "mail.authorised.example.com";

/// A second verified domain identity, which authorises nothing in the domain above.
const OTHER_DOMAIN: &str = "other.example.net";

/// A domain identity whose own verification is never brought through.
const PENDING_DOMAIN: &str = "pending.example.org";
const PENDING_ADDRESS: &str = "sender@pending.example.org";

/// A configuration set the account holds, so a row can name a resource of ANOTHER kind.
const CONFIGURATION_SET: &str = "authorisation-set";

/// The recipient every send addresses.
const RECIPIENT: &str = "reader@recipient.example";

/// One answered request: the status and the parsed body.
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// A string at `pointer`, or `""` when the body carries nothing there.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The message the error carried.
    fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulated service behind its router, plus the shared engine so a case can move a stored
/// due instant instead of waiting on the wall clock.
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

    /// One call, signed for [`HOME`]: the credential scope is what the handler reads the
    /// Region of the call from.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://email.{HOME}.amazonaws.com{path}"))
            .header("host", format!("email.{HOME}.amazonaws.com"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIAEMULATOR0000000/20260101/{HOME}/ses/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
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

    async fn create_identity(&self, identity: &str) -> Reply {
        self.call(
            "POST",
            "/v2/email/identities",
            Some(json!({"EmailIdentity": identity})),
        )
        .await
    }

    /// Bring `identity`'s own verification through, the way every suite of this crate that
    /// needs a verified identity does: the stored due instant is moved into the past and the
    /// read that materialises the transition is made here.
    async fn verify(&self, identity: &str) {
        self.move_due_instant(
            identity,
            SystemTime::now()
                .checked_sub(Duration::from_millis(1))
                .expect("an instant just before now"),
        );
        let read = self
            .call("GET", &format!("/v2/email/identities/{identity}"), None)
            .await;
        assert_eq!(
            read.text("/VerificationStatus"),
            "SUCCESS",
            "case {identity:?}: expected the verification to have been materialised, got {:?}",
            read.body
        );
    }

    /// Hold `identity`'s OWN clock-owed verification off, so the authority a case is weighed
    /// on is the one the request names and nothing else.
    fn hold_own_verification_pending(&self, identity: &str) {
        self.move_due_instant(
            identity,
            SystemTime::now() + VERIFICATION_SETTLE + Duration::from_secs(3600),
        );
    }

    fn move_due_instant(&self, identity: &str, due: SystemTime) {
        let state = self
            .engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
        let mut store = state.lock();
        let record = store
            .identities
            .get_mut(&identity_key(identity))
            .unwrap_or_else(|| panic!("case {identity:?}: the identity must exist in the store"));
        record.verification_due_at = due;
    }

    /// Give the account production access, so a send is weighed on its sending identity
    /// alone and the rows below are about the identity the request names.
    fn given_production_access(&self) {
        crate::send_sandbox_destination_gate::given_production_access(&self.engine);
    }

    /// How many messages the account's outbound log holds, which is what an accepted send
    /// appends to and a refused one does not.
    fn logged_messages(&self) -> usize {
        self.engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>()
            .lock()
            .sent_messages
            .len()
    }
}

/// The ARN each resource is addressed by, minted the way this service mints one.
fn resource_arn(resource_type: &str, name: &str) -> String {
    format!(
        "arn:aws:ses:{HOME}:{}:{resource_type}/{name}",
        ::engine::emulator_account_id()
    )
}

/// The account every row starts from: the verified domain, an address under it whose own
/// verification is held pending, a second verified domain, an unverified domain with an
/// address under it, and a configuration set.
async fn seeded() -> Ses {
    let ses = Ses::new();
    ses.given_production_access();
    for domain in [AUTHORISED_DOMAIN, OTHER_DOMAIN] {
        let created = ses.create_identity(domain).await;
        assert_eq!(
            created.status, 200,
            "the domain {domain} must be created first, got {} {:?}",
            created.status, created.body
        );
        ses.verify(domain).await;
    }
    for identity in [PENDING_DOMAIN, COVERED_ADDRESS, PENDING_ADDRESS] {
        let created = ses.create_identity(identity).await;
        assert_eq!(
            created.status, 200,
            "the identity {identity} must be created first, got {} {:?}",
            created.status, created.body
        );
        // Neither the unverified domain nor either address is brought through its own
        // verification: what authorises a send below is the identity the request names.
        ses.hold_own_verification_pending(identity);
    }
    // One address under the authorised domain IS brought through its own verification, so a
    // row can name an identity that holds an authority of its own.
    let created = ses.create_identity(VERIFIED_ADDRESS).await;
    assert_eq!(
        created.status, 200,
        "the identity {VERIFIED_ADDRESS} must be created first, got {} {:?}",
        created.status, created.body
    );
    ses.verify(VERIFIED_ADDRESS).await;
    let set = ses
        .call(
            "POST",
            "/v2/email/configuration-sets",
            Some(json!({"ConfigurationSetName": CONFIGURATION_SET})),
        )
        .await;
    assert_eq!(
        set.status, 200,
        "the configuration set must be created first, got {} {:?}",
        set.status, set.body
    );
    ses
}

/// Each send operation, so both readings of the two members are pinned.
#[derive(Debug, Clone, Copy)]
enum Operation {
    Single,
    Bulk,
}

impl Operation {
    /// Send `from`, naming `identity_arn` as the identity the address is used under.
    async fn send(self, ses: &Ses, from: &str, identity_arn: Option<&str>) -> Reply {
        let mut body = match self {
            Operation::Single => json!({
                "FromEmailAddress": from,
                "Destination": {"ToAddresses": [RECIPIENT]},
                "Content": {"Simple": {
                    "Subject": {"Data": "hi"},
                    "Body": {"Text": {"Data": "hello"}},
                }},
            }),
            Operation::Bulk => json!({
                "FromEmailAddress": from,
                "DefaultContent": {"Template": {
                    "TemplateContent": {"Subject": "hi", "Text": "hello"},
                    "TemplateData": "{}",
                }},
                "BulkEmailEntries": [{"Destination": {"ToAddresses": [RECIPIENT]}}],
            }),
        };
        if let Some(identity_arn) = identity_arn {
            body["FromEmailAddressIdentityArn"] = json!(identity_arn);
        }
        let path = match self {
            Operation::Single => "/v2/email/outbound-emails",
            Operation::Bulk => "/v2/email/outbound-bulk-emails",
        };
        ses.call("POST", path, Some(body)).await
    }

    /// Whether `reply` reports one accepted message: a `MessageId` on the single path, and
    /// one `SUCCESS` entry carrying a `MessageId` on the bulk path.
    fn accepted(self, reply: &Reply) -> bool {
        match self {
            Operation::Single => !reply.text("/MessageId").is_empty(),
            Operation::Bulk => {
                reply.text("/BulkEmailEntryResults/0/Status") == "SUCCESS"
                    && !reply.text("/BulkEmailEntryResults/0/MessageId").is_empty()
            }
        }
    }
}

/// How a row's send is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The send is served: the identity the request names authorises the address and holds
    /// an authority of its own to lend.
    Served,
    /// The PAIRING the request states does not hold: the ARN names an identity the address
    /// does not fall under, so the request contradicts itself and is refused on its own
    /// values, whatever the account holds.
    Misaligned,
    /// The pairing holds, but the identity the request asked SES to use is none this
    /// account has verified for sending in the Region.
    Unverified,
}

/// One send weighed on the identity the request names.
struct Row {
    case: &'static str,
    /// The `From` address of the send.
    from: &'static str,
    /// The resource the `FromEmailAddressIdentityArn` addresses, as
    /// `(resource type, name)` — `None` for a send that names no identity at all.
    names: Option<(&'static str, &'static str)>,
    /// A value that is no ARN of this Region's own SES resources, used instead of
    /// [`Self::names`] when it is set. `<account>` in it stands for the emulator's account
    /// id, which only the test run knows.
    verbatim: Option<&'static str>,
    /// How the send is answered.
    outcome: Outcome,
}

/// The rows span what the two rules generalise over: WHICH identity the request names (the
/// address's own, another mailbox of the same domain, the domain above it, a domain above a
/// subdomain, a subdomain of the address's own domain, a domain its domain merely ends with,
/// one that covers nothing of it, one the account does not hold at all), whether that
/// identity's own verification is through, the letter case the ARN spells it in, the kind of
/// resource the ARN addresses, and a value that is no ARN — beside the baseline send that
/// names no identity at all.
const ROWS: &[Row] = &[
    Row {
        case: "the address identity's own ARN, its own verification through",
        from: VERIFIED_ADDRESS,
        names: Some(("identity", VERIFIED_ADDRESS)),
        verbatim: None,
        outcome: Outcome::Served,
    },
    Row {
        case: "the address identity's own ARN, while its own verification is pending",
        from: COVERED_ADDRESS,
        names: Some(("identity", COVERED_ADDRESS)),
        verbatim: None,
        // The address IS sendable under the domain above it — the row below names that
        // domain and is served — but the identity this row nominates holds no authority of
        // its own to lend. The pairing itself holds: the ARN names the address's own
        // identity.
        outcome: Outcome::Unverified,
    },
    Row {
        case: "the ARN of the verified domain above the address",
        from: COVERED_ADDRESS,
        names: Some(("identity", AUTHORISED_DOMAIN)),
        verbatim: None,
        outcome: Outcome::Served,
    },
    Row {
        case: "the ARN of the verified domain above an address in a subdomain of it",
        from: SUBDOMAIN_ADDRESS,
        names: Some(("identity", AUTHORISED_DOMAIN)),
        verbatim: None,
        outcome: Outcome::Served,
    },
    Row {
        case: "the ARN spells the domain in another case",
        from: COVERED_ADDRESS,
        names: Some(("identity", "Authorised.Example.COM")),
        verbatim: None,
        outcome: Outcome::Served,
    },
    Row {
        case: "no identity named at all",
        from: COVERED_ADDRESS,
        names: None,
        verbatim: None,
        outcome: Outcome::Served,
    },
    Row {
        case: "a verified identity that does not authorise the address",
        from: COVERED_ADDRESS,
        names: Some(("identity", OTHER_DOMAIN)),
        verbatim: None,
        outcome: Outcome::Misaligned,
    },
    Row {
        case: "an identity no account holds, naming neither the address nor a domain above it",
        from: COVERED_ADDRESS,
        names: Some(("identity", "absent.example.com")),
        verbatim: None,
        outcome: Outcome::Misaligned,
    },
    Row {
        case: "the ARN of another mailbox of the address's own domain",
        from: COVERED_ADDRESS,
        names: Some(("identity", VERIFIED_ADDRESS)),
        verbatim: None,
        // An address identity authorises itself and nothing else, however verified it is.
        outcome: Outcome::Misaligned,
    },
    Row {
        case: "the ARN of a subdomain of the address's own domain",
        from: COVERED_ADDRESS,
        names: Some(("identity", SUBDOMAIN)),
        verbatim: None,
        // A domain identity reaches DOWN into its subdomains, never up into its parent.
        outcome: Outcome::Misaligned,
    },
    Row {
        case: "the ARN of a domain the address's domain merely ends with",
        from: COVERED_ADDRESS,
        names: Some(("identity", "ised.example.com")),
        verbatim: None,
        outcome: Outcome::Misaligned,
    },
    Row {
        case: "the ARN of a subdomain above the address, which the account does not hold",
        from: SUBDOMAIN_ADDRESS,
        names: Some(("identity", SUBDOMAIN)),
        verbatim: None,
        // The pairing holds — the subdomain covers the address — so the send is weighed on
        // that identity, and the account holds none under it.
        outcome: Outcome::Unverified,
    },
    Row {
        case: "the address identity's ARN while nothing above it is verified",
        from: PENDING_ADDRESS,
        names: Some(("identity", PENDING_ADDRESS)),
        verbatim: None,
        outcome: Outcome::Unverified,
    },
    Row {
        case: "the ARN of the unverified domain above the address",
        from: PENDING_ADDRESS,
        names: Some(("identity", PENDING_DOMAIN)),
        verbatim: None,
        outcome: Outcome::Unverified,
    },
    Row {
        // The member names an email IDENTITY, so a value addressing a resource of another
        // kind names no identity for the pairing to be read against at all.
        case: "an ARN addressing a resource of another kind",
        from: COVERED_ADDRESS,
        names: Some(("configuration-set", CONFIGURATION_SET)),
        verbatim: None,
        outcome: Outcome::Unverified,
    },
    Row {
        case: "a value that is no ARN at all",
        from: COVERED_ADDRESS,
        names: None,
        verbatim: Some(AUTHORISED_DOMAIN),
        outcome: Outcome::Unverified,
    },
    Row {
        // An email identity is a regional resource, so an ARN of another Region names no
        // identity this call can be authorised by — the pairing it states holds, since the
        // ARN names the domain above the address.
        case: "the ARN of the verified domain in another Region",
        from: COVERED_ADDRESS,
        names: None,
        verbatim: Some("arn:aws:ses:eu-west-1:<account>:identity/authorised.example.com"),
        outcome: Outcome::Unverified,
    },
];

/// How SES refuses a request whose address does not fall under the identity its
/// sending-authorization ARN names, written out here rather than read from the crate, so the
/// fixed text and the two values it takes from the request are pinned by the test.
fn does_not_align(address: &str, identity_arn: &str) -> String {
    format!("The address '{address}' does not align with the given ARN '{identity_arn}'.")
}

#[tokio::test]
async fn a_send_is_weighed_on_the_identity_its_sending_authorization_arn_names() {
    for operation in [Operation::Single, Operation::Bulk] {
        for row in ROWS {
            let case = format!("{operation:?} / {}", row.case);
            let ses = seeded().await;
            let named = row
                .verbatim
                .map(|value| value.replace("<account>", ::engine::emulator_account_id()))
                .or_else(|| row.names.map(|(kind, name)| resource_arn(kind, name)));
            let reply = operation.send(&ses, row.from, named.as_deref()).await;

            match row.outcome {
                Outcome::Served => {
                    assert!(
                        operation.accepted(&reply),
                        "case {case:?}: expected the send from {} to be served, got {} {:?}",
                        row.from,
                        reply.status,
                        reply.body
                    );
                    assert_eq!(
                        ses.logged_messages(),
                        1,
                        "case {case:?}: expected the served send to be logged once, got {}",
                        ses.logged_messages()
                    );
                    continue;
                }
                Outcome::Misaligned => {
                    // The refusal is about the PAIRING the request states, and quotes the
                    // two values the request spelled and nothing of the account.
                    let arn = named.clone().expect("a misaligned row names an ARN");
                    assert_eq!(
                        (reply.status, reply.message().as_str()),
                        (400, does_not_align(row.from, &arn).as_str()),
                        "case {case:?}: expected the send from {} to be refused for the \
                         pairing with {arn}, got {} {:?}",
                        row.from,
                        reply.status,
                        reply.body
                    );
                }
                Outcome::Unverified => {
                    // The refusal names the identity the request asked SES to USE for the
                    // address: the identity it nominated, as it spelled it, and the address
                    // itself only for a send that nominated none.
                    let asked = named.clone().unwrap_or_else(|| row.from.to_string());
                    assert_eq!(
                        (reply.status, reply.message().as_str()),
                        (
                            400,
                            unverified_identities_message(HOME, &[&asked]).as_str()
                        ),
                        "case {case:?}: expected the send from {} to be refused as unverified \
                         naming {asked}, got {} {:?}",
                        row.from,
                        reply.status,
                        reply.body
                    );
                }
            }
            assert_eq!(
                ses.logged_messages(),
                0,
                "case {case:?}: expected the refused send to be logged nowhere, got {}",
                ses.logged_messages()
            );
        }
    }
}

#[tokio::test]
async fn a_misaligned_pairing_is_refused_ahead_of_everything_the_account_holds() {
    // The pairing is read off the request's own two values, so it is refused whatever state
    // the account is in: with its sending switched off, with no identity of its own at all,
    // and with the sender's own domain verified — each of which would otherwise decide the
    // answer, and none of which the refusal mentions. The address is spelled in both the bare
    // and the display-name form, since the refusal quotes the member as the request wrote it.
    for from in [COVERED_ADDRESS, "Sender Name <sender@authorised.example.com>"] {
        for (case, prepare) in [
            ("an account holding nothing", None),
            (
                "the sender's own domain verified",
                Some(Preparation::VerifiedSenderDomain),
            ),
            (
                "the account's sending switched off",
                Some(Preparation::SendingPaused),
            ),
        ] {
            for operation in [Operation::Single, Operation::Bulk] {
                let case = format!("{operation:?} / {case} / {from}");
                let ses = Ses::new();
                ses.given_production_access();
                match prepare {
                    None => {}
                    Some(Preparation::VerifiedSenderDomain) => {
                        let created = ses.create_identity(AUTHORISED_DOMAIN).await;
                        assert_eq!(
                            created.status, 200,
                            "case {case:?}: the domain must be created first, got {} {:?}",
                            created.status, created.body
                        );
                        ses.verify(AUTHORISED_DOMAIN).await;
                    }
                    Some(Preparation::SendingPaused) => {
                        let paused = ses
                            .call(
                                "PUT",
                                "/v2/email/account/sending",
                                Some(json!({"SendingEnabled": false})),
                            )
                            .await;
                        assert_eq!(
                            paused.status, 200,
                            "case {case:?}: the account's sending must be switched off \
                             first, got {} {:?}",
                            paused.status, paused.body
                        );
                    }
                }

                let arn = resource_arn("identity", OTHER_DOMAIN);
                let reply = operation.send(&ses, from, Some(&arn)).await;
                assert_eq!(
                    (reply.status, reply.message().as_str()),
                    (400, does_not_align(from, &arn).as_str()),
                    "case {case:?}: expected the misaligned pairing to be refused on the \
                     request's own values, got {} {:?}",
                    reply.status,
                    reply.body
                );
                assert_eq!(
                    ses.logged_messages(),
                    0,
                    "case {case:?}: expected the refused send to be logged nowhere, got {}",
                    ses.logged_messages()
                );
            }
        }
    }
}

/// What a case does to the account before the send, so a misaligned pairing can be refused
/// over accounts whose state would otherwise decide the answer.
#[derive(Debug, Clone, Copy)]
enum Preparation {
    /// The domain above the sending address is created and verified.
    VerifiedSenderDomain,
    /// The account's own ability to send is switched off.
    SendingPaused,
}

#[tokio::test]
async fn a_send_references_the_identity_it_is_sent_under() {
    // The identity a send is sent UNDER is the identity it NOMINATES when it nominates one,
    // and otherwise the identity the sender resolves to: the verified domain identity that
    // covers the mailbox, whether or not the account also holds a record for the address
    // itself, and the address's own record only where no verified domain covers it
    // (`send_tenant_resource_gate.rs` pins that resolution on its own). What that identity IS
    // is read through the tenant gate, which refuses a send naming the ARN of every resource
    // the tenant holds no association to — a tenant holding nothing names the sending identity
    // and nothing else here, since these sends name no configuration set and no stored
    // template.
    const TENANT: &str = "authorisation-tenant";
    for (case, from, names, referenced) in [
        (
            "an address whose own verification is pending, under the verified domain",
            COVERED_ADDRESS,
            None,
            AUTHORISED_DOMAIN,
        ),
        (
            "an address whose own verification is through, under the verified domain",
            VERIFIED_ADDRESS,
            None,
            AUTHORISED_DOMAIN,
        ),
        (
            "an address with no identity of its own, under the verified domain",
            SUBDOMAIN_ADDRESS,
            None,
            AUTHORISED_DOMAIN,
        ),
        (
            "an address no verified domain covers resolves to its own identity",
            PENDING_ADDRESS,
            None,
            PENDING_ADDRESS,
        ),
        (
            "the domain identity the request nominates",
            VERIFIED_ADDRESS,
            Some(AUTHORISED_DOMAIN),
            AUTHORISED_DOMAIN,
        ),
        (
            "the address identity the request nominates",
            VERIFIED_ADDRESS,
            Some(VERIFIED_ADDRESS),
            VERIFIED_ADDRESS,
        ),
    ] {
        let ses = seeded().await;
        let tenant = ses
            .call(
                "POST",
                "/v2/email/tenants",
                Some(json!({"TenantName": TENANT})),
            )
            .await;
        assert_eq!(
            tenant.status, 200,
            "case {case:?}: the tenant must be created first, got {} {:?}",
            tenant.status, tenant.body
        );

        let mut body = json!({
            "FromEmailAddress": from,
            "TenantName": TENANT,
            "Destination": {"ToAddresses": [RECIPIENT]},
            "Content": {"Simple": {
                "Subject": {"Data": "hi"},
                "Body": {"Text": {"Data": "hello"}},
            }},
        });
        if let Some(identity) = names {
            body["FromEmailAddressIdentityArn"] = json!(resource_arn("identity", identity));
        }
        let refused = ses.call("POST", "/v2/email/outbound-emails", Some(body)).await;
        assert_eq!(
            (refused.status, refused.message().as_str()),
            (
                400,
                format!(
                    "Tenant not associated with resources [{}].",
                    resource_arn("identity", referenced)
                )
                .as_str()
            ),
            "case {case:?}: expected the refusal to name {referenced} as the identity the \
             send is sent under, got {} {:?}",
            refused.status,
            refused.body
        );
    }
}

#[tokio::test]
async fn the_feedback_address_is_weighed_on_the_identity_its_own_arn_names() {
    // While the account is in the SANDBOX the address feedback is forwarded to is weighed
    // too, and `FeedbackForwardingEmailAddressIdentityArn` names the identity THAT address is
    // used under: the rows differ in which identity it names, and the answer is about that
    // identity rather than about the sender, which passes on its own ARN throughout. A row
    // that nominates NO identity for the feedback address leaves it on the account's own
    // identities, where the verified domain above it authorises it — and a row whose ARN
    // names an identity the feedback address does not fall under is refused for that pairing,
    // exactly as the sender's own pairing is.
    for (case, feedback_arn, outcome) in [
        (
            "the verified domain above the feedback address",
            Some(("identity", AUTHORISED_DOMAIN)),
            Outcome::Served,
        ),
        (
            "no identity nominated for the feedback address",
            None,
            Outcome::Served,
        ),
        (
            "a verified identity that does not authorise the feedback address",
            Some(("identity", OTHER_DOMAIN)),
            Outcome::Misaligned,
        ),
        (
            "an identity no account holds, naming nothing the feedback address falls under",
            Some(("identity", "absent.example.com")),
            Outcome::Misaligned,
        ),
        (
            "the subdomain above the feedback address, which the account does not hold",
            Some(("identity", SUBDOMAIN)),
            Outcome::Unverified,
        ),
    ] {
        let ses = Ses::new();
        for domain in [AUTHORISED_DOMAIN, OTHER_DOMAIN] {
            let created = ses.create_identity(domain).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the domain {domain} must be created first, got {} {:?}",
                created.status, created.body
            );
            ses.verify(domain).await;
        }
        let mut body = json!({
            "FromEmailAddress": COVERED_ADDRESS,
            "FromEmailAddressIdentityArn": resource_arn("identity", AUTHORISED_DOMAIN),
            // The mailbox simulator belongs to no account and needs no identity, so the
            // sandbox weighs the sender and the feedback address alone.
            "Destination": {"ToAddresses": ["success@simulator.amazonses.com"]},
            "FeedbackForwardingEmailAddress": SUBDOMAIN_ADDRESS,
            "Content": {"Simple": {
                "Subject": {"Data": "hi"},
                "Body": {"Text": {"Data": "hello"}},
            }},
        });
        if let Some((kind, name)) = feedback_arn {
            body["FeedbackForwardingEmailAddressIdentityArn"] = json!(resource_arn(kind, name));
        }
        let reply = ses.call("POST", "/v2/email/outbound-emails", Some(body)).await;

        let named = feedback_arn.map(|(kind, name)| resource_arn(kind, name));
        match outcome {
            Outcome::Served => assert!(
                !reply.text("/MessageId").is_empty(),
                "case {case:?}: expected the send to be served, got {} {:?}",
                reply.status,
                reply.body
            ),
            Outcome::Misaligned => {
                let arn = named.expect("a misaligned row names an ARN");
                assert_eq!(
                    (reply.status, reply.message().as_str()),
                    (400, does_not_align(SUBDOMAIN_ADDRESS, &arn).as_str()),
                    "case {case:?}: expected the refusal to be about the pairing of the \
                     feedback address with {arn}, got {} {:?}",
                    reply.status,
                    reply.body
                );
            }
            Outcome::Unverified => {
                let asked = named.unwrap_or_else(|| SUBDOMAIN_ADDRESS.to_string());
                assert_eq!(
                    (reply.status, reply.message().as_str()),
                    (400, unverified_identities_message(HOME, &[&asked]).as_str()),
                    "case {case:?}: expected the refusal to name {asked}, got {} {:?}",
                    reply.status,
                    reply.body
                );
            }
        }
    }
}
