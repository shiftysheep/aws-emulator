// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the thing-principal relation read from the PRINCIPAL's end
//! WITH the type of each attachment: `ListPrincipalThingsV2`.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name, with the principal in the `x-amzn-principal`
//! header the model binds it to — so what is asserted is the JSON an AWS SDK client reads
//! and not an internal function's return value.
//!
//! The rule under test: a listing addressed to a principal reports, out of the ONE
//! thing-principal relation the account's state keeps, one row per thing that principal is
//! attached to, each naming the thing and the `ThingPrincipalType` ITS OWN attachment was
//! recorded under; `thingPrincipalType` on the request SELECTS which of those attachments
//! are reported and a request naming none reports them all; the paging is over whichever set
//! the request selected, so one page carries at most `maxResults` rows and `nextToken` is
//! present exactly while that set is truncated; and the principal is resolved against the
//! account's state first, so a value that is no principal address at all is refused as an
//! invalid request and a well-formed address naming no principal of the account as a missing
//! resource, never as an empty page. Reading the listing changes nothing.
//!
//! The tables span what the rule generalises over rather than one recorded request: both
//! forms a thing principal is named in (a certificate ARN and an Amazon Cognito identity),
//! several counts of attached things, every `ThingPrincipalType` an attach may state and an
//! attach that states none, every value the filter admits beside the absent filter, several
//! page sizes including one larger than the listing, and every class of value that names no
//! principal of the account.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the harness signs for, and the one the emulated ARNs are scoped to.
const REGION: &str = "us-east-1";

/// The values `ThingPrincipalType` admits
/// (`smithy_query(query="shape",shape="ThingPrincipalType")`: `EXCLUSIVE_THING |
/// NON_EXCLUSIVE_THING`), and the one an attach that states no type is recorded under
/// (`PrincipalThingObject$thingPrincipalType`: "The value defaults to
/// `NON_EXCLUSIVE_THING`").
const EXCLUSIVE: &str = "EXCLUSIVE_THING";
const NON_EXCLUSIVE: &str = "NON_EXCLUSIVE_THING";
const DEFAULT_TYPE: &str = NON_EXCLUSIVE;

/// The list member the answer carries its rows under, and the members of one row
/// (`smithy_query(query="shape",shape="PrincipalThingObject")`).
const ROWS_MEMBER: &str = "principalThingObjects";
const THING_NAME_MEMBER: &str = "thingName";
const THING_PRINCIPAL_TYPE_MEMBER: &str = "thingPrincipalType";

/// Amazon Cognito identities of the `<region>:<id>` form `ListPrincipalThingsV2$principal`
/// documents for a principal ("A principal can be an X.509 certificate or an Amazon Cognito
/// ID"), which are principals no record of this account has to exist for — identity pools
/// live in another service — and one of them is scoped to another region, so the form is
/// covered rather than one value.
const COGNITO_IDENTITIES: [&str; 2] = [
    "us-east-1:55555555-5555-5555-5555-555555555555",
    "eu-west-1:66666666-6666-6666-6666-666666666666",
];

/// A `nextToken` no listing of this emulator ever issued, in the hex alphabet a continuation
/// token of one is spelled in.
const FOREIGN_NEXT_TOKEN: &str = "6e6f742d612d746f6b656e";

/// The `x-amzn-errortype` this service answers `InvalidRequestException` under: the shape
/// name with the Coral locator AWS IoT appends to it.
const INVALID_REQUEST: &str = "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/";

/// The `x-amzn-errortype` this service answers `ResourceNotFoundException` under.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// A SigV4 `Authorization` header whose credential scope names the `iot` signing name and
/// the region: the scope is how the router picks the claiming service, and how the service
/// picks the region its ARNs are scoped to. The signature itself is never checked here —
/// the harness turns request authentication off, exactly as an unauthenticated emulator
/// runs.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    /// A string member of the body, or `None` when it is absent or not a string.
    fn text(&self, name: &str) -> Option<String> {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    /// The `message` of an error body.
    fn message(&self) -> String {
        self.text("message").unwrap_or_default()
    }

    /// The `nextToken` the answer carries, absent when the listing is not truncated.
    fn next_token(&self) -> Option<String> {
        self.text("nextToken")
    }

    /// The rows the answer reports, as `(thingName, thingPrincipalType)` pairs in the order
    /// it reported them, or `None` when the member is ABSENT — the listing reports an empty
    /// list rather than leaving it off, so the two are never flattened together.
    fn rows(&self) -> Option<Vec<(String, Option<String>)>> {
        self.body.get(ROWS_MEMBER).map(|member| {
            member
                .as_array()
                .unwrap_or_else(|| panic!("member {ROWS_MEMBER} must be a list, got {member}"))
                .iter()
                .map(|row| {
                    (
                        row.get(THING_NAME_MEMBER)
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        row.get(THING_PRINCIPAL_TYPE_MEMBER)
                            .and_then(Value::as_str)
                            .map(str::to_string),
                    )
                })
                .collect()
        })
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it, reached
/// the way the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// One request, with any number of extra headers — a thing principal is carried in one
    /// of them (`principal` is bound to `x-amzn-principal`).
    async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        headers: &[(&str, &str)],
    ) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json");
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// `CreateThing`: `POST /things/{thingName}`.
    async fn create_thing(&self, case: &str, thing_name: &str) {
        let created = self
            .call("POST", &format!("/things/{thing_name}"), Some(&json!({})), &[])
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: registering thing {thing_name} must succeed, got {created:?}"
        );
    }

    /// `CreateKeysAndCertificate`: `POST /keys-and-certificate`, answered as the certificate
    /// ARN a thing principal is named by.
    async fn create_certificate(&self, case: &str) -> String {
        let issued = self
            .call("POST", "/keys-and-certificate?setAsActive=true", None, &[])
            .await;
        assert_eq!(
            issued.status, 200,
            "case {case:?}: issuing a certificate must succeed, got {issued:?}"
        );
        issued
            .text("certificateArn")
            .unwrap_or_else(|| panic!("case {case:?}: the issued certificate reports an ARN"))
    }

    /// `AttachThingPrincipal`: `PUT /things/{thingName}/principals`, with
    /// `thingPrincipalType` in the query member the model binds it to when the case states
    /// one.
    async fn attach_principal(
        &self,
        case: &str,
        thing_name: &str,
        principal: &str,
        thing_principal_type: Option<&str>,
    ) {
        let path = match thing_principal_type {
            Some(principal_type) => {
                format!("/things/{thing_name}/principals?thingPrincipalType={principal_type}")
            }
            None => format!("/things/{thing_name}/principals"),
        };
        let attached = self
            .call("PUT", &path, None, &[("x-amzn-principal", principal)])
            .await;
        assert_eq!(
            attached.status, 200,
            "case {case:?}: attaching {principal} to {thing_name} as \
             {thing_principal_type:?} must succeed, got {attached:?}"
        );
    }

    /// `DetachThingPrincipal`: `DELETE /things/{thingName}/principals`.
    async fn detach_principal(&self, case: &str, thing_name: &str, principal: &str) {
        let detached = self
            .call(
                "DELETE",
                &format!("/things/{thing_name}/principals"),
                None,
                &[("x-amzn-principal", principal)],
            )
            .await;
        assert_eq!(
            detached.status, 200,
            "case {case:?}: detaching {principal} from {thing_name} must succeed, got \
             {detached:?}"
        );
    }

    /// `ListPrincipalThingsV2`: `GET /principals/things-v2`, with the principal in the header
    /// the model binds it to and the filter and page the case asked for.
    async fn list_principal_things_v2(
        &self,
        principal: &str,
        thing_principal_type: Option<&str>,
        max_results: Option<i32>,
        next_token: Option<&str>,
    ) -> Reply {
        let mut query: Vec<String> = Vec::new();
        if let Some(principal_type) = thing_principal_type {
            query.push(format!("thingPrincipalType={principal_type}"));
        }
        if let Some(max) = max_results {
            query.push(format!("maxResults={max}"));
        }
        if let Some(token) = next_token {
            query.push(format!("nextToken={token}"));
        }
        let path = if query.is_empty() {
            "/principals/things-v2".to_string()
        } else {
            format!("/principals/things-v2?{}", query.join("&"))
        };
        self.call("GET", &path, None, &[("x-amzn-principal", principal)])
            .await
    }
}

/// How this service states that the value a listing was asked for the things of names no
/// principal the account holds, as `crate::state::listing_missing_principal_message` words
/// it.
fn missing_principal_message(principal: &str) -> String {
    format!(
        "Failed to list things for principal {principal} because the principal does not \
         exist in your account"
    )
}

/// How this service states that a value bound where it takes a thing principal is no
/// principal address at all, as `crate::state::invalid_principal_type_message` words it.
fn invalid_principal_type_message(principal: &str) -> String {
    format!("Invalid principal type: {principal}")
}

/// Which form a case names its principal in: a certificate this account issues, or an Amazon
/// Cognito identity, which resolves no further than its form.
#[derive(Debug, Clone, Copy)]
enum PrincipalForm {
    Certificate,
    CognitoIdentity(usize),
}

/// One attachment a case sets up: the thing it is made to, and the `thingPrincipalType` the
/// attach states, if any.
#[derive(Debug, Clone, Copy)]
struct Attachment {
    thing: &'static str,
    thing_principal_type: Option<&'static str>,
}

/// The type the relation RECORDS this attachment under: the one the attach stated, or the
/// documented default where it stated none.
fn recorded_type(attachment: &Attachment) -> String {
    attachment
        .thing_principal_type
        .unwrap_or(DEFAULT_TYPE)
        .to_string()
}

/// The rows a listing of `attachments` must report, in the listing's own ascending order of
/// the thing name, less the attachments another `ThingPrincipalType` was selected.
fn expected_rows(
    attachments: &[Attachment],
    selected: Option<&str>,
) -> Vec<(String, Option<String>)> {
    let mut rows: Vec<(String, Option<String>)> = attachments
        .iter()
        .filter(|attachment| selected.is_none_or(|wanted| recorded_type(attachment) == wanted))
        .map(|attachment| (attachment.thing.to_string(), Some(recorded_type(attachment))))
        .collect();
    rows.sort();
    rows
}

/// Register every thing a case names and attach `principal` to each as the case states.
///
/// A principal holds at most ONE thing EXCLUSIVELY — `EXCLUSIVE_THING` makes its thing "the
/// only thing that's attached to the principal" — so a case that attaches one principal to
/// several things states an exclusive relation for at most one of them, and that one alone.
async fn given_attachments(
    emulator: &Emulator,
    case: &str,
    principal: &str,
    attachments: &[Attachment],
) {
    for attachment in attachments {
        emulator.create_thing(case, attachment.thing).await;
        emulator
            .attach_principal(
                case,
                attachment.thing,
                principal,
                attachment.thing_principal_type,
            )
            .await;
    }
}

/// One row of the principal-form table.
struct PrincipalCase {
    case: &'static str,
    form: PrincipalForm,
    attachments: Vec<Attachment>,
}

fn principal_cases() -> Vec<PrincipalCase> {
    vec![
        PrincipalCase {
            case: "a certificate attached to nothing",
            form: PrincipalForm::Certificate,
            attachments: vec![],
        },
        PrincipalCase {
            case: "a certificate attached to one thing without a thingPrincipalType",
            form: PrincipalForm::Certificate,
            attachments: vec![Attachment {
                thing: "v2-default-type",
                thing_principal_type: None,
            }],
        },
        PrincipalCase {
            case: "a certificate holding one thing exclusively",
            form: PrincipalForm::Certificate,
            attachments: vec![Attachment {
                thing: "v2-exclusive-one",
                thing_principal_type: Some(EXCLUSIVE),
            }],
        },
        PrincipalCase {
            case: "a certificate attached to three things, none of them exclusively",
            form: PrincipalForm::Certificate,
            attachments: vec![
                Attachment {
                    thing: "v2-mixed-z",
                    thing_principal_type: Some(NON_EXCLUSIVE),
                },
                Attachment {
                    thing: "v2-mixed-a",
                    thing_principal_type: None,
                },
                Attachment {
                    thing: "v2-mixed-m",
                    thing_principal_type: Some(NON_EXCLUSIVE),
                },
            ],
        },
        PrincipalCase {
            case: "a Cognito identity of this region attached to two things",
            form: PrincipalForm::CognitoIdentity(0),
            attachments: vec![
                Attachment {
                    thing: "v2-cognito-b",
                    thing_principal_type: Some(NON_EXCLUSIVE),
                },
                Attachment {
                    thing: "v2-cognito-a",
                    thing_principal_type: None,
                },
            ],
        },
        PrincipalCase {
            case: "a Cognito identity of another region attached to one thing",
            form: PrincipalForm::CognitoIdentity(1),
            attachments: vec![Attachment {
                thing: "v2-cognito-other-region",
                thing_principal_type: None,
            }],
        },
    ]
}

/// The principal a case lists, in the form the listing resolves it by.
async fn given_principal(emulator: &Emulator, case: &PrincipalCase) -> String {
    match case.form {
        PrincipalForm::Certificate => emulator.create_certificate(case.case).await,
        PrincipalForm::CognitoIdentity(index) => COGNITO_IDENTITIES[index].to_string(),
    }
}

/// The listing reports one row per thing the principal is attached to, each naming the type
/// its own attachment was recorded under — whichever form the principal is named in, and
/// without the rows of any other principal. Reading it twice reports the same answer.
#[tokio::test]
async fn the_listing_reports_every_attachment_of_the_principal_with_its_recorded_type() {
    let emulator = Emulator::new();

    for case in principal_cases() {
        let principal = given_principal(&emulator, &case).await;
        given_attachments(&emulator, case.case, &principal, &case.attachments).await;

        let listed = emulator
            .list_principal_things_v2(&principal, None, None, None)
            .await;
        assert_eq!(
            listed.status, 200,
            "case {:?}: the listing must answer 200, got {listed:?}",
            case.case
        );
        assert_eq!(
            listed.rows(),
            Some(expected_rows(&case.attachments, None)),
            "case {:?}: expected exactly the recorded attachments, got {listed:?}",
            case.case
        );
        assert_eq!(
            listed.next_token(),
            None,
            "case {:?}: an untruncated listing carries no nextToken, got {listed:?}",
            case.case
        );

        // A PURE read: a second listing reports the same answer, so nothing a later caller
        // sees was changed by reading it.
        let again = emulator
            .list_principal_things_v2(&principal, None, None, None)
            .await;
        assert_eq!(
            again.body, listed.body,
            "case {:?}: a second listing must report the same answer, got {again:?}",
            case.case
        );
    }
}

/// `thingPrincipalType` selects which attachments the listing reports, over every value the
/// enum admits beside the absent filter — and the selection is of the RECORDED type, so an
/// attach that stated none is selected by the documented default.
#[tokio::test]
async fn the_thing_principal_type_selects_which_attachments_are_reported() {
    let emulator = Emulator::new();
    let case = "a certificate attached to four things, none of them exclusively";
    // A principal holds at most ONE thing exclusively, so a principal attached to four
    // things holds every one of them non-exclusively; the exclusive selection is then made
    // by RE-RECORDING one of those attachments below.
    let attachments = [
        Attachment {
            thing: "v2-filter-d",
            thing_principal_type: Some(NON_EXCLUSIVE),
        },
        Attachment {
            thing: "v2-filter-a",
            thing_principal_type: None,
        },
        Attachment {
            thing: "v2-filter-c",
            thing_principal_type: Some(NON_EXCLUSIVE),
        },
        Attachment {
            thing: "v2-filter-b",
            thing_principal_type: None,
        },
    ];
    let principal = emulator.create_certificate(case).await;
    given_attachments(&emulator, case, &principal, &attachments).await;

    for selected in [None, Some(EXCLUSIVE), Some(NON_EXCLUSIVE)] {
        let listed = emulator
            .list_principal_things_v2(&principal, selected, None, None)
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?} / filter {selected:?}: the listing must answer 200, got {listed:?}"
        );
        assert_eq!(
            listed.rows(),
            Some(expected_rows(&attachments, selected)),
            "case {case:?} / filter {selected:?}: expected the selected attachments, got \
             {listed:?}"
        );
    }

    // The relation is what the listing reports: an attachment re-recorded under the other
    // type moves between the two selections, and a detached one leaves both.
    emulator
        .attach_principal(case, "v2-filter-a", &principal, Some(EXCLUSIVE))
        .await;
    let exclusive = emulator
        .list_principal_things_v2(&principal, Some(EXCLUSIVE), None, None)
        .await;
    assert_eq!(
        exclusive.rows(),
        Some(vec![(
            "v2-filter-a".to_string(),
            Some(EXCLUSIVE.to_string())
        )]),
        "case {case:?}: a re-recorded attachment must follow its new type, got {exclusive:?}"
    );

    emulator
        .detach_principal(case, "v2-filter-c", &principal)
        .await;
    let non_exclusive = emulator
        .list_principal_things_v2(&principal, Some(NON_EXCLUSIVE), None, None)
        .await;
    assert_eq!(
        non_exclusive.rows(),
        Some(vec![
            ("v2-filter-b".to_string(), Some(NON_EXCLUSIVE.to_string())),
            ("v2-filter-d".to_string(), Some(NON_EXCLUSIVE.to_string())),
        ]),
        "case {case:?}: a detached attachment must leave the listing, got {non_exclusive:?}"
    );
}

/// One page carries at most the rows the request asked for, `nextToken` is present exactly
/// while the selected rows are truncated, and the pages together report the whole selection
/// in the listing's own order — at every page size, with and without the filter.
#[tokio::test]
async fn the_pages_together_report_the_whole_selection() {
    let emulator = Emulator::new();
    let case = "a certificate attached to five things, one of them exclusively";
    // The exclusive attachment is recorded LAST: a principal that already holds a thing
    // exclusively takes no second one, so the four non-exclusive attachments are made first.
    let attachments = [
        Attachment {
            thing: "v2-page-b",
            thing_principal_type: Some(NON_EXCLUSIVE),
        },
        Attachment {
            thing: "v2-page-d",
            thing_principal_type: Some(NON_EXCLUSIVE),
        },
        Attachment {
            thing: "v2-page-a",
            thing_principal_type: None,
        },
        Attachment {
            thing: "v2-page-c",
            thing_principal_type: Some(NON_EXCLUSIVE),
        },
        Attachment {
            thing: "v2-page-e",
            thing_principal_type: Some(EXCLUSIVE),
        },
    ];
    let principal = emulator.create_certificate(case).await;
    given_attachments(&emulator, case, &principal, &attachments).await;

    // 1 is the smallest page `RegistryMaxResults` admits and 250 the largest
    // (`smithy_query(query="operation",operation="ListPrincipalThingsV2")`: range 1..250),
    // with sizes under, at and over the selection's own length between them.
    for page_size in [1, 2, 3, 5, 250] {
        for selected in [None, Some(EXCLUSIVE), Some(NON_EXCLUSIVE)] {
            let expected = expected_rows(&attachments, selected);
            let mut walked: Vec<(String, Option<String>)> = Vec::new();
            let mut next_token: Option<String> = None;
            let mut pages = 0;
            loop {
                let page = emulator
                    .list_principal_things_v2(
                        &principal,
                        selected,
                        Some(page_size),
                        next_token.as_deref(),
                    )
                    .await;
                assert_eq!(
                    page.status, 200,
                    "case {case:?} / size {page_size} / filter {selected:?}: page {pages} \
                     must answer 200, got {page:?}"
                );
                let rows = page.rows().unwrap_or_else(|| {
                    panic!(
                        "case {case:?} / size {page_size} / filter {selected:?}: page \
                         {pages} must report {ROWS_MEMBER}"
                    )
                });
                assert!(
                    rows.len() <= page_size as usize,
                    "case {case:?} / size {page_size} / filter {selected:?}: page {pages} \
                     must carry at most {page_size} rows, got {rows:?}"
                );
                walked.extend(rows);
                pages += 1;
                next_token = page.next_token();
                let remaining = expected.len().saturating_sub(walked.len());
                assert_eq!(
                    next_token.is_some(),
                    remaining > 0,
                    "case {case:?} / size {page_size} / filter {selected:?}: page {pages} \
                     must carry a nextToken exactly while rows remain, got {page:?}"
                );
                if next_token.is_none() {
                    break;
                }
                assert!(
                    pages <= expected.len(),
                    "case {case:?} / size {page_size} / filter {selected:?}: the walk must \
                     end within {} pages, got {pages}",
                    expected.len()
                );
            }
            assert_eq!(
                walked, expected,
                "case {case:?} / size {page_size} / filter {selected:?}: the pages together \
                 must report the whole selection"
            );
        }
    }
}

/// A value that names no principal of the account is REFUSED rather than reported as an
/// empty page: a value that is no principal address at all as an invalid request, a
/// well-formed address the account holds no principal under as a missing resource. A
/// `nextToken` this listing did not issue for this very selection is an invalid request too.
#[tokio::test]
async fn a_value_that_names_no_principal_of_the_account_is_refused() {
    let emulator = Emulator::new();

    let account = ::engine::emulator_account_id();
    let unknown_certificate =
        format!("arn:aws:iot:{REGION}:{account}:cert/{}", "a".repeat(64));
    let thing_arn = format!("arn:aws:iot:{REGION}:{account}:thing/some-thing");

    // (case, the value sent as the principal, the status, the error code, the message)
    let rows: Vec<(&str, String, u16, &str, String)> = vec![
        (
            "a value that is no ARN and no Cognito identity",
            "not-a-principal".to_string(),
            400,
            INVALID_REQUEST,
            invalid_principal_type_message("not-a-principal"),
        ),
        (
            "an empty-looking identity that is no address either",
            "::".to_string(),
            400,
            INVALID_REQUEST,
            invalid_principal_type_message("::"),
        ),
        (
            "a well-formed certificate ARN naming no certificate of the account",
            unknown_certificate.clone(),
            404,
            NOT_FOUND,
            missing_principal_message(&unknown_certificate),
        ),
        (
            "an ARN of a resource that is no principal of a thing",
            thing_arn.clone(),
            404,
            NOT_FOUND,
            missing_principal_message(&thing_arn),
        ),
    ];

    for (case, principal, status, code, message) in rows {
        let refused = emulator
            .list_principal_things_v2(&principal, None, None, None)
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (status, Some(code)),
            "case {case:?}: expected {status} {code}, got {refused:?}"
        );
        assert_eq!(
            refused.message(),
            message,
            "case {case:?}: expected the refusal {message:?}, got {:?}",
            refused.message()
        );
        assert_eq!(
            refused.rows(),
            None,
            "case {case:?}: a refusal reports no rows, got {refused:?}"
        );
    }

    // A token that is not one THIS listing issued for THIS selection is an invalid request:
    // a foreign token, and a token issued for the unfiltered listing of the same principal
    // replayed against a filtered one.
    let case = "a token of another listing";
    let principal = emulator.create_certificate(case).await;
    given_attachments(
        &emulator,
        case,
        &principal,
        &[
            Attachment {
                thing: "v2-token-b",
                thing_principal_type: Some(NON_EXCLUSIVE),
            },
            // Recorded last, for the reason the paging fixture records its exclusive
            // attachment last.
            Attachment {
                thing: "v2-token-a",
                thing_principal_type: Some(EXCLUSIVE),
            },
        ],
    )
    .await;
    let first_page = emulator
        .list_principal_things_v2(&principal, None, Some(1), None)
        .await;
    let unfiltered_token = first_page
        .next_token()
        .unwrap_or_else(|| panic!("case {case:?}: a truncated listing issues a nextToken"));

    for (token_case, token, selected) in [
        ("a token no listing issued", FOREIGN_NEXT_TOKEN.to_string(), None),
        (
            "a token of the unfiltered listing replayed against a filtered one",
            unfiltered_token.clone(),
            Some(EXCLUSIVE),
        ),
    ] {
        let refused = emulator
            .list_principal_things_v2(&principal, selected, Some(1), Some(&token))
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (400, Some(INVALID_REQUEST)),
            "case {token_case:?}: expected 400 {INVALID_REQUEST}, got {refused:?}"
        );
    }

    // The token the listing DID issue resumes it.
    let resumed = emulator
        .list_principal_things_v2(&principal, None, Some(1), Some(&unfiltered_token))
        .await;
    assert_eq!(
        resumed.rows(),
        Some(vec![(
            "v2-token-b".to_string(),
            Some(NON_EXCLUSIVE.to_string())
        )]),
        "case {case:?}: the issued token must resume the listing, got {resumed:?}"
    );
}
