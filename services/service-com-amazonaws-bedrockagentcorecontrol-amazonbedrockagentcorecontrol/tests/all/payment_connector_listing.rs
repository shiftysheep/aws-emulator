// SPDX-License-Identifier: CC0-1.0

//! `ListPaymentConnectors` — the payment connectors ONE payment manager holds, reported
//! from the records the creates and deletes beside it wrote.
//!
//! THE RULE UNDER TEST: a paginated listing nested under a parent reports exactly the
//! children that parent holds right now, each rendered from the SAME stored record every
//! read of that child answers from and carrying exactly the members its summary shape
//! declares (`paymentConnectorId`, `name`, `type`, `provisionMode`, `status` and
//! `lastUpdatedAt` — `smithy_query(query="shape", shape="PaymentConnectorSummary")`), in
//! ascending identifier order whatever order the creates came in, at most `maxResults`
//! per page — the modelled range 1..100, defaulting to that maximum — handing back an
//! opaque `nextToken` exactly while children are left over, which resumes strictly after
//! the one the page ended on; a `nextToken` outside the codec this service issues is the
//! modelled HTTP 400 `ValidationException` carrying this plane's fixed sentence, judged
//! before the parent is resolved, and — this operation modelling no not-found error and
//! its `paymentConnectors` being `@required` — a parent this account does not hold has no
//! child to report, so the answer is the modelled success with an empty page. The listing
//! itself writes nothing: what it reports changes only when a create or a delete changes
//! the store, and a child whose removal the clock already owes is gone from the page
//! exactly when a read of it is.
//!
//! The rows span what the rule generalises over: how many connectors the manager holds
//! (none, one, several), the payment provider each integrates with and the
//! `credentialProviderConfigurations` member that provider's configuration is carried in,
//! how each was provisioned (both `PaymentConnectorProvisionMode` values, and a request
//! that names none), the shape of the names they were created under (the shortest and the
//! longest `PaymentConnectorName` admits, both letter cases, digits and underscore) and
//! the order the creates came in, the page size (each published bound of `maxResults`, and
//! sizes below, at and above the number held), the form of the `nextToken` (none, one this
//! service issued, several it never did, one that resumes past everything held), which
//! manager the page is of (one holding connectors, one holding none, one this account does
//! not hold) and the point in a connector's life the page is taken at (settling, settled,
//! going away, gone).
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised. Secrets Manager is mounted
//! beside this service on ONE engine, the shape `core/router/src/lib.rs` mounts them in, so
//! every credential provider a `MANUAL` connector names is one this account really holds.
//! Every wait below polls for the CONDITION it is about until it holds or a generous
//! deadline passes, so nothing here depends on how fast the host runs.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::state::encode_page_token;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request in this suite is signed for.
const REGION: &str = "us-east-1";

/// How long a wait for a clock-owed transition or removal may take before the test gives
/// up. Far longer than the span the service gives either, so a loaded host cannot fail a
/// row; every wait below waits for the CONDITION, never for a span to pass.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The published bounds of `maxResults` (range 1..100, `smithy_query(query="operation",
/// operation="ListPaymentConnectors")`).
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 100;

/// `PaymentConnectorStatus` members this suite expects (`smithy_query(query="shape",
/// shape="PaymentConnectorStatus")`).
const STATUS_CREATING: &str = "CREATING";
const STATUS_DELETING: &str = "DELETING";
const STATUS_READY: &str = "READY";
const STATUS_PENDING_AUTHENTICATION: &str = "PENDING_AUTHENTICATION";

/// `PaymentConnectorProvisionMode`'s full value list, `MANUAL | QUICK_CREATE`
/// (`smithy_query(query="shape", shape="PaymentConnectorProvisionMode")`).
const MODE_MANUAL: &str = "MANUAL";
const MODE_QUICK_CREATE: &str = "QUICK_CREATE";

/// `PaymentConnectorType`'s full value list, `CoinbaseCDP | StripePrivy | Stripe | PayPal |
/// AmazonPay | AwsBilling` (`smithy_query(query="shape", shape="PaymentConnectorType")`),
/// and the `CredentialsProviderConfiguration` union member each type's configuration is
/// carried in (`smithy_query(query="shape", shape="CredentialsProviderConfiguration")`) —
/// `AwsBilling` authenticating through the account's own Marketplace role and so naming no
/// credential provider at all.
const TYPE_COINBASE_CDP: &str = "CoinbaseCDP";
const TYPE_STRIPE_PRIVY: &str = "StripePrivy";
const TYPE_AWS_BILLING: &str = "AwsBilling";
const MEMBER_COINBASE_CDP: &str = "coinbaseCDP";
const MEMBER_STRIPE_PRIVY: &str = "stripePrivy";

/// `PaymentCredentialProviderVendorType`'s full value list (`smithy_query(query="shape",
/// shape="PaymentCredentialProviderVendorType")`) — the vendors this account's token vault
/// holds a payment credential provider for.
const VENDORS: [&str; 2] = [TYPE_COINBASE_CDP, TYPE_STRIPE_PRIVY];

/// The members `PaymentConnectorSummary` declares, which are what one row of a page
/// carries — and no more, the summary shape declaring neither the description nor the
/// credential provider configurations the connector was created with.
const SUMMARY_MEMBERS: [&str; 6] = [
    "paymentConnectorId",
    "name",
    "type",
    "provisionMode",
    "status",
    "lastUpdatedAt",
];

/// The longest `PaymentConnectorName` the model admits: the pattern
/// `^[a-zA-Z][a-zA-Z0-9_]{0,47}$` is one leading letter and up to 47 more characters
/// (`smithy_query(query="operation", operation="CreatePaymentConnector")`).
const MAX_NAME_LEN: usize = 48;

/// A payment manager id inside the modelled `PaymentManagerId` constraints (len 12..211,
/// pattern `^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$`) that this account holds no manager
/// under, so the request reaches the handler and the answer is about the manager being
/// absent rather than about the id's grammar.
const ABSENT_MANAGER: &str = "absentmanager-0123456789";

/// The whole of the sentence this plane answers a pagination token it never issued with.
/// Written out rather than computed, so the expectation pins the words a caller reads.
const UNISSUED_PAGE_TOKEN: &str = "The pagination token is invalid or expired. Please start \
                                   a new request without the token to get the first page of \
                                   results.";

/// The modelled maximum length of `nextToken` (len 1..2048, pattern `^\S*$`).
const MODELLED_TOKEN_MAX: usize = 2048;

/// A Coinbase CDP `apiKeySecret` in the key format that vendor issues one in: the base64 of
/// an Ed25519 private key, which `CreatePaymentCredentialProvider` refuses a managed value
/// outside of.
const CDP_API_KEY_SECRET: &str =
    "YWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjZA==";

/// An IAM role ARN inside the modelled `RoleArn` pattern
/// `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$` (`smithy_query(query="operation",
/// operation="CreatePaymentManager")`).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/PaymentManagerRole";

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

/// This service and Secrets Manager over one shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router }
    }

    /// One `restJson1` request of this service, signed for [`REGION`].
    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
        });
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", authorization())
            .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let request = request.body(payload).expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            body: if response.body().is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(response.body()).unwrap_or(Value::Null)
            },
        }
    }

    /// `CreatePaymentManager`: `POST /payments/managers`, and the id it minted.
    async fn create_manager(&self, name: &str) -> String {
        let created = self
            .call(
                "POST",
                "/payments/managers",
                Some(&json!({"name": name, "authorizerType": "AWS_IAM", "roleArn": ROLE_ARN})),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "setup: the payment manager {name:?} must be created, got {} ({})",
            created.status, created.body
        );
        text(&created.body, "paymentManagerId")
    }

    /// `CreatePaymentCredentialProvider` for `vendor`, and the ARN the created provider
    /// reports — the only place a configuration's `credentialProviderArn` comes from.
    async fn create_credential_provider(&self, name: &str, vendor: &str) -> String {
        let configuration = if vendor == TYPE_COINBASE_CDP {
            json!({"coinbaseCdpConfiguration": {
                "apiKeyId": format!("{name}-api-key"),
                "apiKeySecret": CDP_API_KEY_SECRET,
                "walletSecret": "d2FsbGV0LXNlY3JldA==",
            }})
        } else {
            json!({"stripePrivyConfiguration": {
                "appId": format!("{name}-app"),
                "authorizationId": format!("{name}-authorization"),
                "appSecret": "cHJpdnktYXBwLXNlY3JldA==",
                "authorizationPrivateKey": crate::payment_credential_key_material::PRIVY_AUTHORIZATION_PRIVATE_KEY_PREFIXED.as_str(),
            }})
        };
        let created = self
            .call(
                "POST",
                "/identities/CreatePaymentCredentialProvider",
                Some(&json!({
                    "name": name,
                    "credentialProviderVendor": vendor,
                    "providerConfigurationInput": configuration,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "setup: the {vendor} credential provider {name:?} must be created, got {} ({})",
            created.status, created.body
        );
        text(&created.body, "credentialProviderArn")
    }

    /// `CreatePaymentConnector`: `POST /payments/managers/{paymentManagerId}/connectors`,
    /// and the id it minted.
    async fn create_connector(&self, payment_manager_id: &str, row: &Row, arns: &Arns) -> String {
        let mut body = json!({"name": row.name, "type": row.connector_type});
        if let Some(mode) = row.provision_mode {
            body["provisionMode"] = json!(mode);
        }
        if let Some(member) = row.member {
            body["credentialProviderConfigurations"] =
                json!([{ member: {"credentialProviderArn": arns.of(row.connector_type)} }]);
        }
        let created = self
            .call(
                "POST",
                &format!("/payments/managers/{payment_manager_id}/connectors"),
                Some(&body),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "setup ({}): the connector {:?} must be created, got {} ({})",
            row.case, row.name, created.status, created.body
        );
        text(&created.body, "paymentConnectorId")
    }

    /// `GetPaymentConnector`: `GET
    /// /payments/managers/{paymentManagerId}/connectors/{paymentConnectorId}`.
    async fn get_connector(&self, payment_manager_id: &str, payment_connector_id: &str) -> Answer {
        self.call(
            "GET",
            &format!("/payments/managers/{payment_manager_id}/connectors/{payment_connector_id}"),
            None,
        )
        .await
    }

    /// `DeletePaymentConnector`: `DELETE
    /// /payments/managers/{paymentManagerId}/connectors/{paymentConnectorId}`.
    async fn delete_connector(
        &self,
        payment_manager_id: &str,
        payment_connector_id: &str,
    ) -> Answer {
        self.call(
            "DELETE",
            &format!("/payments/managers/{payment_manager_id}/connectors/{payment_connector_id}"),
            None,
        )
        .await
    }

    /// `ListPaymentConnectors`: `POST
    /// /payments/managers/{paymentManagerId}/connectors-list`, with the page size and the
    /// resume cursor in the query string, as the model binds them.
    async fn list(
        &self,
        payment_manager_id: &str,
        max_results: Option<i64>,
        next_token: Option<&str>,
    ) -> Answer {
        let mut query: Vec<String> = Vec::new();
        if let Some(max_results) = max_results {
            query.push(format!("maxResults={max_results}"));
        }
        if let Some(token) = next_token {
            query.push(format!("nextToken={token}"));
        }
        let path = format!("/payments/managers/{payment_manager_id}/connectors-list");
        let uri = if query.is_empty() {
            path
        } else {
            format!("{path}?{}", query.join("&"))
        };
        self.call("POST", &uri, Some(&json!({}))).await
    }

    /// One page this suite expects to be SERVED, asserted as such so a refusal never reads
    /// as a page of nothing.
    async fn page(
        &self,
        case: &str,
        payment_manager_id: &str,
        max_results: Option<i64>,
        next_token: Option<&str>,
    ) -> Value {
        let listed = self.list(payment_manager_id, max_results, next_token).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200 from ListPaymentConnectors, got {} ({})",
            listed.status, listed.body
        );
        listed.body
    }

    /// Read the connector again until it reports `wanted`, or the generous
    /// [`POLL_DEADLINE`] passes. The transition is owed by the clock, so this waits for the
    /// CONDITION rather than for a span.
    async fn poll_until_status(
        &self,
        case: &str,
        payment_manager_id: &str,
        payment_connector_id: &str,
        wanted: &str,
    ) -> Value {
        let deadline = tokio::time::Instant::now() + POLL_DEADLINE;
        loop {
            let read = self
                .get_connector(payment_manager_id, payment_connector_id)
                .await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected HTTP 200 from GetPaymentConnector for \
                 {payment_connector_id:?}, got {} ({})",
                read.status, read.body
            );
            if text(&read.body, "status") == wanted {
                return read.body;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "case {case:?}: the connector {payment_connector_id:?} never reached {wanted}, \
                 last status {:?}",
                text(&read.body, "status")
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// A SigV4 `Authorization` header for this service: what the router routes on, and what the
/// handlers read the ARN Region from.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// The ARN of one held payment credential provider per vendor, which is what a
/// configuration of a connector of that vendor's type names.
struct Arns {
    coinbase_cdp: String,
    stripe_privy: String,
}

impl Arns {
    async fn created(emulator: &Emulator, seed: &str) -> Self {
        let mut arns = Vec::new();
        for vendor in VENDORS {
            arns.push(
                emulator
                    .create_credential_provider(&format!("{seed}-{vendor}"), vendor)
                    .await,
            );
        }
        Self {
            coinbase_cdp: arns[0].clone(),
            stripe_privy: arns[1].clone(),
        }
    }

    fn of(&self, connector_type: &str) -> &str {
        match connector_type {
            TYPE_COINBASE_CDP => &self.coinbase_cdp,
            TYPE_STRIPE_PRIVY => &self.stripe_privy,
            other => panic!("the suite holds no credential provider for {other:?}"),
        }
    }
}

/// One connector the rows create: how the create addresses it, and what the listing must
/// then report of it.
struct Row {
    case: &'static str,
    name: String,
    /// The payment provider the connector integrates with.
    connector_type: &'static str,
    /// The `CredentialsProviderConfiguration` member the configuration is carried in, or
    /// `None` for a connector that names no credential provider: a `QUICK_CREATE` one,
    /// whose provider the service provisions after consent, and an `AwsBilling` one, which
    /// authenticates through the account's own Marketplace role.
    member: Option<&'static str>,
    /// The mode the request spells out, or `None` to leave it to its documented default.
    provision_mode: Option<&'static str>,
    /// The `provisionMode` the listing must report, which is that default where the request
    /// named none.
    reported_mode: &'static str,
    /// The status the connector settles into, which is where it STAYS: a connector waiting
    /// for an end user's consent waits for no clock.
    settled_status: &'static str,
}

/// The connectors every row creates, deliberately out of ascending id order: the id a
/// create mints is the name lower-cased plus a suffix, so the order the listing must report
/// is nothing like the order these are created in.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Coinbase CDP connector carrying the caller's own credentials",
            name: "zuluConnector".to_string(),
            connector_type: TYPE_COINBASE_CDP,
            member: Some(MEMBER_COINBASE_CDP),
            provision_mode: Some(MODE_MANUAL),
            reported_mode: MODE_MANUAL,
            settled_status: STATUS_READY,
        },
        Row {
            case: "a Stripe Privy connector whose credentials the service provisions",
            name: "Alpha".to_string(),
            connector_type: TYPE_STRIPE_PRIVY,
            member: None,
            provision_mode: Some(MODE_QUICK_CREATE),
            reported_mode: MODE_QUICK_CREATE,
            settled_status: STATUS_PENDING_AUTHENTICATION,
        },
        Row {
            case: "an Amazon Web Services Billing connector under the shortest name",
            name: "b".to_string(),
            connector_type: TYPE_AWS_BILLING,
            member: None,
            // The request names no mode: "If you don't specify a value, the default is
            // MANUAL" (`smithy_query(query="doc", shape="CreatePaymentConnectorRequest",
            // member="provisionMode")`).
            provision_mode: None,
            reported_mode: MODE_MANUAL,
            settled_status: STATUS_READY,
        },
        Row {
            case: "a Stripe Privy connector under the longest name the model admits",
            name: format!("m{}", "o".repeat(MAX_NAME_LEN - 1)),
            connector_type: TYPE_STRIPE_PRIVY,
            member: Some(MEMBER_STRIPE_PRIVY),
            provision_mode: Some(MODE_MANUAL),
            reported_mode: MODE_MANUAL,
            settled_status: STATUS_READY,
        },
        Row {
            case: "an Amazon Web Services Billing connector named with digits and underscore",
            name: "mixed_Case9".to_string(),
            connector_type: TYPE_AWS_BILLING,
            member: None,
            provision_mode: Some(MODE_MANUAL),
            reported_mode: MODE_MANUAL,
            settled_status: STATUS_READY,
        },
    ]
}

/// Every form of `nextToken` outside the codec this service issues, inside the member's
/// modelled `@length` 1..2048 and `@pattern ^\S*$` so each one reaches the handler.
fn foreign_tokens() -> Vec<(String, String)> {
    vec![
        (
            "a sentence of a token".to_string(),
            "not-a-token-this-service-issued".to_string(),
        ),
        ("no hex digit at all".to_string(), "zzzz".to_string()),
        ("an odd number of hex digits".to_string(), "0".to_string()),
        ("hex that decodes to no text".to_string(), "ffff".to_string()),
        (
            format!("the modelled maximum of {MODELLED_TOKEN_MAX} characters"),
            "z".repeat(MODELLED_TOKEN_MAX),
        ),
    ]
}

/// The error code `restJson1` puts in `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The rows of one page.
fn entries(body: &Value) -> Vec<Value> {
    body.get("paymentConnectors")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The ids one page reports, in the order it reported them.
fn listed_ids(body: &Value) -> Vec<String> {
    entries(body)
        .iter()
        .map(|entry| text(entry, "paymentConnectorId"))
        .collect()
}

/// Walk the listing of one manager from its first page to its last at `page_size`,
/// following each `nextToken`, and return the ids in page order together with how many
/// pages it took.
async fn walk(
    emulator: &Emulator,
    case: &str,
    payment_manager_id: &str,
    page_size: Option<i64>,
) -> (Vec<String>, usize) {
    let mut walked: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0_usize;
    loop {
        let page = emulator
            .page(case, payment_manager_id, page_size, token.as_deref())
            .await;
        let ids = listed_ids(&page);
        if let Some(limit) = page_size {
            assert!(
                i64::try_from(ids.len()).unwrap_or(i64::MAX) <= limit,
                "case {case:?} (page {pages}): a page holds at most {limit} rows, got {} ({page})",
                ids.len()
            );
        }
        walked.extend(ids);
        pages += 1;
        assert!(
            pages <= walked.len() + 2,
            "case {case:?}: the walk must terminate, got {pages} pages and {walked:?}"
        );
        match page["nextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    (walked, pages)
}

/// Assert one `lastUpdatedAt`: a JSON STRING in the canonical RFC 3339 form naming a real
/// instant. The member targets `DateTimestamp`, which carries
/// `@timestampFormat("date-time")` (`smithy_query(query="shape",
/// shape="PaymentConnectorSummary")`), so an epoch-seconds number is not the modelled type.
fn assert_date_time(case: &str, value: &Value) {
    let rendered = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: lastUpdatedAt must be an RFC 3339 date-time string, got {value:?}")
    });
    let parsed = DateTime::from_str(rendered, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: lastUpdatedAt must parse as a date-time ({error}), got {rendered:?}")
    });
    assert!(
        parsed.secs() > 0,
        "case {case:?}: lastUpdatedAt must name a real instant, got {rendered:?}"
    );
}

/// The members one row carries, as a set, for the assertion that a row carries exactly the
/// ones the summary shape declares.
fn members(entry: &Value) -> BTreeSet<String> {
    entry
        .as_object()
        .map(|object| object.keys().cloned().collect())
        .unwrap_or_default()
}

/// The members [`SUMMARY_MEMBERS`] names, as a set.
fn declared_members() -> BTreeSet<String> {
    SUMMARY_MEMBERS
        .iter()
        .map(|member| (*member).to_string())
        .collect()
}

/// A manager holding no connectors lists an empty page, and so does an id this account
/// holds no manager under: `paymentConnectors` is `@required`, so it is present and empty,
/// and nothing is left over to resume from.
#[tokio::test]
async fn a_manager_with_no_connectors_lists_an_empty_page() {
    let emulator = Emulator::new();
    let manager_id = emulator.create_manager("emptyManager").await;

    for (whose, manager) in [
        ("a manager this account holds", manager_id.as_str()),
        ("a manager this account does not hold", ABSENT_MANAGER),
    ] {
        for (sized, max_results) in [
            ("no maxResults at all", None),
            ("the smallest page the model admits", Some(MAX_RESULTS_MIN)),
            ("the largest page the model admits", Some(MAX_RESULTS_MAX)),
        ] {
            let case = format!("{whose}, {sized}");
            let page = emulator.page(&case, manager, max_results, None).await;
            assert_eq!(
                page["paymentConnectors"],
                json!([]),
                "case {case:?}: expected the required paymentConnectors present and empty, got {}",
                page["paymentConnectors"]
            );
            assert!(
                page["nextToken"].is_null(),
                "case {case:?}: an empty page carries no nextToken, got {}",
                page["nextToken"]
            );
        }
    }
}

/// Every connector the manager holds is reported once, in ascending `paymentConnectorId`
/// order whatever order the creates came in, and each row carries exactly the members the
/// summary shape declares with the values the read of that same connector answers with.
#[tokio::test]
async fn the_listing_reports_every_connector_from_its_own_record() {
    let emulator = Emulator::new();
    let arns = Arns::created(&emulator, "listing").await;
    let manager_id = emulator.create_manager("listingManager").await;

    let rows = rows();
    let mut created: Vec<(String, &Row)> = Vec::new();
    for row in &rows {
        let id = emulator.create_connector(&manager_id, row, &arns).await;
        created.push((id, row));
    }

    // Every connector is a row of the page from the instant its create was accepted — one
    // the clock still owes a transition is listed too, reporting the status it is in right
    // now, rather than withheld until it settles.
    let case = "every connector of the manager, taken straight after the creates";
    let page = emulator.page(case, &manager_id, None, None).await;
    let mut expected: Vec<String> = created.iter().map(|(id, _)| id.clone()).collect();
    expected.sort();
    assert_eq!(
        listed_ids(&page),
        expected,
        "case {case:?}: expected every created connector once, in ascending id order, got {page}"
    );
    for (id, row) in &created {
        let entry = entries(&page)
            .into_iter()
            .find(|entry| &text(entry, "paymentConnectorId") == id)
            .unwrap_or_else(|| panic!("case {case:?}: the page must hold {id:?}, got {page}"));
        // Which of the two it reports depends on whether the clock has made the create's
        // transition due yet, which is not this suite's to decide.
        let admitted = if row.settled_status == STATUS_PENDING_AUTHENTICATION {
            vec![STATUS_PENDING_AUTHENTICATION]
        } else {
            vec![STATUS_CREATING, STATUS_READY]
        };
        assert!(
            admitted.contains(&text(&entry, "status").as_str()),
            "case {:?}: a connector just created reports one of {admitted:?}, got {entry}",
            row.case
        );
    }

    // Settled, every row still reports what the read of that same connector reports.
    for (id, row) in &created {
        let read = emulator
            .poll_until_status(row.case, &manager_id, id, row.settled_status)
            .await;
        let page = emulator.page(row.case, &manager_id, None, None).await;
        let entry = entries(&page)
            .into_iter()
            .find(|entry| &text(entry, "paymentConnectorId") == id)
            .unwrap_or_else(|| {
                panic!("case {:?}: the page must hold {id:?}, got {page}", row.case)
            });
        assert_eq!(
            members(&entry),
            declared_members(),
            "case {:?}: a row carries exactly the members PaymentConnectorSummary declares, \
             got {entry}",
            row.case
        );
        assert_eq!(
            text(&entry, "name"),
            row.name,
            "case {:?}: expected the name the create persisted, got {entry}",
            row.case
        );
        assert_eq!(
            text(&entry, "type"),
            row.connector_type,
            "case {:?}: expected the payment provider the create persisted, got {entry}",
            row.case
        );
        assert_eq!(
            text(&entry, "provisionMode"),
            row.reported_mode,
            "case {:?}: expected the provision mode the create persisted, got {entry}",
            row.case
        );
        assert_eq!(
            text(&entry, "status"),
            row.settled_status,
            "case {:?}: expected the status the read of this connector reports, got {entry}",
            row.case
        );
        assert_eq!(
            entry["lastUpdatedAt"], read["lastUpdatedAt"],
            "case {:?}: expected the lastUpdatedAt the read of this connector reports ({}), \
             got {entry}",
            row.case, read["lastUpdatedAt"]
        );
        assert_date_time(row.case, &entry["lastUpdatedAt"]);
    }
}

/// A page holds at most `maxResults` rows and hands back a cursor exactly while connectors
/// are left over; walking it at any page size reports every connector once, in the one
/// order, and a cursor that resumes past everything held reports an empty page.
#[tokio::test]
async fn pages_resume_strictly_after_the_row_they_ended_on() {
    let emulator = Emulator::new();
    let arns = Arns::created(&emulator, "paging").await;
    let manager_id = emulator.create_manager("pagingManager").await;

    let rows = rows();
    let mut expected: Vec<String> = Vec::new();
    for row in &rows {
        expected.push(emulator.create_connector(&manager_id, row, &arns).await);
    }
    expected.sort();
    let held = expected.len();

    for (case, page_size) in [
        ("no maxResults at all", None),
        ("the smallest page the model admits", Some(MAX_RESULTS_MIN)),
        ("a page smaller than the manager holds", Some(2)),
        (
            "a page exactly as large as the manager holds",
            Some(i64::try_from(held).expect("the row count fits an i64")),
        ),
        (
            "a page larger than the manager holds",
            Some(i64::try_from(held + 1).expect("the row count fits an i64")),
        ),
        ("the largest page the model admits", Some(MAX_RESULTS_MAX)),
    ] {
        let (walked, pages) = walk(&emulator, case, &manager_id, page_size).await;
        assert_eq!(
            walked, expected,
            "case {case:?}: a walk reports every connector once in ascending id order, got \
             {walked:?} over {pages} pages"
        );
        let wanted_pages = page_size.map_or(1, |size| {
            let size = usize::try_from(size).expect("a positive page size");
            held.div_ceil(size).max(1)
        });
        assert_eq!(
            pages, wanted_pages,
            "case {case:?}: expected {wanted_pages} page(s) for {held} connectors, got {pages}"
        );
    }

    // A cursor in the codec this service issues that names the LAST connector held resumes
    // past everything: the page is empty and carries no further cursor, the walk having
    // nothing after that row to report.
    let case = "a cursor that resumes past everything held";
    let last = expected.last().expect("the manager holds a connector");
    let page = emulator
        .page(case, &manager_id, None, Some(&encode_page_token(last)))
        .await;
    assert_eq!(
        page["paymentConnectors"],
        json!([]),
        "case {case:?}: expected the required paymentConnectors present and empty, got {page}"
    );
    assert!(
        page["nextToken"].is_null(),
        "case {case:?}: a page with nothing after it carries no nextToken, got {page}"
    );
}

/// A `nextToken` this service did not issue is the modelled 400 `ValidationException`
/// carrying this plane's fixed sentence and naming the member at fault — whether or not the
/// manager the page would be of exists, the cursor being a fault of the REQUEST.
#[tokio::test]
async fn a_cursor_this_service_never_issued_is_refused() {
    let emulator = Emulator::new();
    let manager_id = emulator.create_manager("cursorManager").await;

    for (whose, manager) in [
        ("a manager this account holds", manager_id.as_str()),
        ("a manager this account does not hold", ABSENT_MANAGER),
    ] {
        for (form, token) in foreign_tokens() {
            let case = format!("{whose}, {form}");
            let refused = emulator.list(manager, None, Some(&token)).await;
            assert_eq!(
                refused.status, 400,
                "case {case:?}: expected HTTP 400 for a cursor this service never issued, got \
                 {} ({})",
                refused.status, refused.body
            );
            assert_eq!(
                error_code(&refused.body),
                "ValidationException",
                "case {case:?}: expected the modelled ValidationException, got {}",
                refused.body
            );
            assert_eq!(
                text(&refused.body, "message"),
                UNISSUED_PAGE_TOKEN,
                "case {case:?}: expected this plane's fixed sentence, got {}",
                refused.body
            );
            assert_eq!(
                refused
                    .body
                    .get("fieldList")
                    .and_then(Value::as_array)
                    .and_then(|fields| fields.first())
                    .map(|field| text(field, "name")),
                Some("nextToken".to_string()),
                "case {case:?}: expected the refusal to name nextToken, got {}",
                refused.body
            );
        }
    }
}

/// The listing is scoped to the manager its path names: a connector of one manager is no
/// row of another manager's page, however many either holds.
#[tokio::test]
async fn the_listing_reports_only_the_connectors_of_its_own_manager() {
    let emulator = Emulator::new();
    let arns = Arns::created(&emulator, "scoped").await;
    let first = emulator.create_manager("firstManager").await;
    let second = emulator.create_manager("secondManager").await;

    let rows = rows();
    let mut held_by_first: Vec<String> = Vec::new();
    for row in rows.iter().take(2) {
        held_by_first.push(emulator.create_connector(&first, row, &arns).await);
    }
    held_by_first.sort();
    let mut held_by_second: Vec<String> = Vec::new();
    for row in rows.iter().skip(2) {
        held_by_second.push(emulator.create_connector(&second, row, &arns).await);
    }
    held_by_second.sort();

    for (case, manager, wanted) in [
        ("the manager holding the first two", &first, &held_by_first),
        ("the manager holding the rest", &second, &held_by_second),
    ] {
        let page = emulator.page(case, manager, None, None).await;
        assert_eq!(
            &listed_ids(&page),
            wanted,
            "case {case:?}: expected only the connectors this manager holds, got {page}"
        );
    }
}

/// A connector whose deletion has been accepted stays in its manager's page reporting
/// `DELETING` while the removal the clock owes it is still owed, and leaves the page exactly
/// when a read of it reports the connector gone — the connectors beside it untouched.
#[tokio::test]
async fn a_connector_going_away_is_listed_until_the_clock_removes_it() {
    let emulator = Emulator::new();
    let arns = Arns::created(&emulator, "deleted").await;
    let manager_id = emulator.create_manager("deletingManager").await;

    let rows = rows();
    let deleted_row = &rows[0];
    let kept_row = &rows[2];
    let deleted = emulator
        .create_connector(&manager_id, deleted_row, &arns)
        .await;
    let kept = emulator.create_connector(&manager_id, kept_row, &arns).await;
    emulator
        .poll_until_status(deleted_row.case, &manager_id, &deleted, STATUS_READY)
        .await;

    let case = "a connector whose deletion has been accepted";
    let accepted = emulator.delete_connector(&manager_id, &deleted).await;
    assert_eq!(
        (accepted.status, text(&accepted.body, "status").as_str()),
        (202, STATUS_DELETING),
        "case {case:?}: an accepted deletion answers 202 {STATUS_DELETING}, got {} ({})",
        accepted.status,
        accepted.body
    );

    // Until the removal comes due the connector is still a row of the page, reporting that
    // it is going away; once it is due the row is gone, and the read of it agrees.
    let deadline = tokio::time::Instant::now() + POLL_DEADLINE;
    loop {
        let page = emulator.page(case, &manager_id, None, None).await;
        let ids = listed_ids(&page);
        assert!(
            ids.contains(&kept),
            "case {case:?}: the connector beside the deleted one stays listed, got {page}"
        );
        if !ids.contains(&deleted) {
            let read = emulator.get_connector(&manager_id, &deleted).await;
            assert_eq!(
                read.status, 404,
                "case {case:?}: a connector gone from the page reads back as gone, got {} ({})",
                read.status, read.body
            );
            break;
        }
        let entry = entries(&page)
            .into_iter()
            .find(|entry| text(entry, "paymentConnectorId") == deleted)
            .unwrap_or_else(|| panic!("case {case:?}: the page must hold {deleted:?}"));
        assert_eq!(
            text(&entry, "status"),
            STATUS_DELETING,
            "case {case:?}: a connector going away is listed as {STATUS_DELETING}, got {entry}"
        );
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the connector {deleted:?} was never removed from the page"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // The listing itself wrote nothing: the connector beside the deleted one is still there,
    // reporting what its own read reports, however many times the page was taken.
    let case = "the connectors left after the removal";
    let page = emulator.page(case, &manager_id, None, None).await;
    assert_eq!(
        listed_ids(&page),
        vec![kept.clone()],
        "case {case:?}: expected only the connector nobody deleted, got {page}"
    );
    let read = emulator.get_connector(&manager_id, &kept).await;
    assert_eq!(
        text(&entries(&page)[0], "status"),
        text(&read.body, "status"),
        "case {case:?}: the page and the read of {kept:?} report one status, got {page} and {}",
        read.body
    );
}
