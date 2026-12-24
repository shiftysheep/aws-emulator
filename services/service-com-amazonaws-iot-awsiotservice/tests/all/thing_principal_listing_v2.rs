// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the thing-principal relation read from the THING's end WITH
//! the type of each attachment: `ListThingPrincipalsV2`.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name, with the thing in the URI label the model binds
//! it to — so what is asserted is the JSON an AWS SDK client reads and not an internal
//! function's return value.
//!
//! The rule under test: a listing addressed to a thing reports, out of the ONE thing-principal
//! relation the account's state keeps, one row per principal attached to that thing, each
//! naming the principal and the `ThingPrincipalType` ITS OWN attachment was recorded under;
//! `thingPrincipalType` on the request SELECTS which of those attachments are reported and a
//! request naming none reports them all; the paging is over whichever set the request
//! selected, so one page carries at most `maxResults` rows and `nextToken` is present exactly
//! while that set is truncated; and the thing is resolved against the account's registry
//! first, so a name the registry does not hold is refused as a missing resource rather than
//! answered with an empty page. Reading the listing changes nothing.
//!
//! The tables span what the rule generalises over rather than one recorded request: both
//! forms a thing principal is named in (a certificate ARN and an Amazon Cognito identity),
//! several counts of attached principals, every `ThingPrincipalType` an attach may state and
//! an attach that states none, every value the filter admits beside the absent filter, several
//! page sizes including one larger than the listing, and a thing the registry does not hold.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the harness signs for, and the one the emulated ARNs are scoped to.
const REGION: &str = "us-east-1";

/// The values `ThingPrincipalType` admits
/// (`smithy_query(query="shape",shape="ThingPrincipalType")`: `EXCLUSIVE_THING |
/// NON_EXCLUSIVE_THING`), and the one an attach that states no type is recorded under
/// (`ThingPrincipalObject$thingPrincipalType`: "The value defaults to
/// `NON_EXCLUSIVE_THING`").
const EXCLUSIVE: &str = "EXCLUSIVE_THING";
const NON_EXCLUSIVE: &str = "NON_EXCLUSIVE_THING";
const DEFAULT_TYPE: &str = NON_EXCLUSIVE;

/// The list member the answer carries its rows under, and the members of one row
/// (`smithy_query(query="shape",shape="ThingPrincipalObject")`).
const ROWS_MEMBER: &str = "thingPrincipalObjects";
const PRINCIPAL_MEMBER: &str = "principal";
const THING_PRINCIPAL_TYPE_MEMBER: &str = "thingPrincipalType";

/// Amazon Cognito identities of the `<region>:<id>` form `ListThingPrincipalsV2` documents a
/// principal in ("A principal can be an X.509 certificate or an Amazon Cognito ID"), which are
/// principals no record of this account has to exist for — identity pools live in another
/// service — and one of them is scoped to another region, so the form is covered rather than
/// one value.
const COGNITO_IDENTITIES: [&str; 2] = [
    "us-east-1:77777777-7777-7777-7777-777777777777",
    "eu-west-1:88888888-8888-8888-8888-888888888888",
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

    /// The rows the answer reports, as `(principal, thingPrincipalType)` pairs in the order it
    /// reported them, or `None` when the member is ABSENT — the listing reports an empty list
    /// rather than leaving it off, so the two are never flattened together.
    fn rows(&self) -> Option<Vec<(String, Option<String>)>> {
        self.body.get(ROWS_MEMBER).map(|member| {
            member
                .as_array()
                .unwrap_or_else(|| panic!("member {ROWS_MEMBER} must be a list, got {member}"))
                .iter()
                .map(|row| {
                    (
                        row.get(PRINCIPAL_MEMBER)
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

    /// `ListThingPrincipalsV2`: `GET /things/{thingName}/principals-v2`, with the filter and
    /// page the case asked for.
    async fn list_thing_principals_v2(
        &self,
        thing_name: &str,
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
            format!("/things/{thing_name}/principals-v2")
        } else {
            format!("/things/{thing_name}/principals-v2?{}", query.join("&"))
        };
        self.call("GET", &path, None, &[]).await
    }

    /// `ListThingPrincipals`: `GET /things/{thingName}/principals`, the v1 view of the same
    /// relation.
    async fn list_thing_principals(&self, thing_name: &str) -> Reply {
        self.call(
            "GET",
            &format!("/things/{thing_name}/principals"),
            None,
            &[],
        )
        .await
    }
}

/// How a listing of a thing's principals states that the thing it was asked about is one the
/// registry does not hold, as `crate::state::listing_missing_thing_message` words it.
fn missing_thing_message(thing_name: &str) -> String {
    format!(
        "Failed to list principals for thing{thing_name} because the thing does not exist \
         in your account"
    )
}

/// Which form a case names its principal in: a certificate this account issues, or an Amazon
/// Cognito identity, which resolves no further than its form.
#[derive(Debug, Clone, Copy)]
enum PrincipalForm {
    Certificate,
    CognitoIdentity(usize),
}

/// One attachment a case sets up: the form the principal is named in, and the
/// `thingPrincipalType` the attach states, if any.
#[derive(Debug, Clone, Copy)]
struct Attachment {
    form: PrincipalForm,
    thing_principal_type: Option<&'static str>,
}

/// The type the relation RECORDS an attachment under: the one the attach stated, or the
/// documented default where it stated none.
fn recorded_type(thing_principal_type: Option<&str>) -> String {
    thing_principal_type.unwrap_or(DEFAULT_TYPE).to_string()
}

/// The rows a listing must report, in the listing's own ascending order of the principal, less
/// the attachments another `ThingPrincipalType` was selected.
fn expected_rows(
    made: &[(String, Option<&'static str>)],
    selected: Option<&str>,
) -> Vec<(String, Option<String>)> {
    let mut rows: Vec<(String, Option<String>)> = made
        .iter()
        .filter(|(_, stated)| {
            selected.is_none_or(|wanted| recorded_type(stated.as_deref()) == wanted)
        })
        .map(|(principal, stated)| {
            (
                principal.clone(),
                Some(recorded_type(stated.as_deref())),
            )
        })
        .collect();
    rows.sort();
    rows
}

/// Register `thing_name` and attach every principal the case names to it, answering the
/// principals as the relation reports them paired with the type each attach stated.
async fn given_attachments(
    emulator: &Emulator,
    case: &str,
    thing_name: &str,
    attachments: &[Attachment],
) -> Vec<(String, Option<&'static str>)> {
    emulator.create_thing(case, thing_name).await;
    let mut made = Vec::new();
    for attachment in attachments {
        let principal = match attachment.form {
            PrincipalForm::Certificate => emulator.create_certificate(case).await,
            PrincipalForm::CognitoIdentity(index) => COGNITO_IDENTITIES[index].to_string(),
        };
        emulator
            .attach_principal(
                case,
                thing_name,
                &principal,
                attachment.thing_principal_type,
            )
            .await;
        made.push((principal, attachment.thing_principal_type));
    }
    made
}

/// One row of the relation-shape table: a thing and the attachments made to it.
struct ThingCase {
    case: &'static str,
    thing: &'static str,
    attachments: Vec<Attachment>,
}

fn thing_cases() -> Vec<ThingCase> {
    vec![
        ThingCase {
            case: "a thing with nothing attached",
            thing: "tp-v2-empty",
            attachments: vec![],
        },
        ThingCase {
            case: "a thing with one certificate attached without a thingPrincipalType",
            thing: "tp-v2-default-type",
            attachments: vec![Attachment {
                form: PrincipalForm::Certificate,
                thing_principal_type: None,
            }],
        },
        ThingCase {
            case: "a thing held exclusively by one certificate",
            thing: "tp-v2-exclusive-one",
            attachments: vec![Attachment {
                form: PrincipalForm::Certificate,
                thing_principal_type: Some(EXCLUSIVE),
            }],
        },
        ThingCase {
            case: "a thing with three certificates attached, one of each stated type",
            thing: "tp-v2-mixed",
            attachments: vec![
                Attachment {
                    form: PrincipalForm::Certificate,
                    thing_principal_type: Some(EXCLUSIVE),
                },
                Attachment {
                    form: PrincipalForm::Certificate,
                    thing_principal_type: None,
                },
                Attachment {
                    form: PrincipalForm::Certificate,
                    thing_principal_type: Some(NON_EXCLUSIVE),
                },
            ],
        },
        ThingCase {
            case: "a thing with a Cognito identity of this region and a certificate attached",
            thing: "tp-v2-cognito",
            attachments: vec![
                Attachment {
                    form: PrincipalForm::CognitoIdentity(0),
                    thing_principal_type: Some(NON_EXCLUSIVE),
                },
                Attachment {
                    form: PrincipalForm::Certificate,
                    thing_principal_type: Some(EXCLUSIVE),
                },
            ],
        },
        ThingCase {
            case: "a thing with a Cognito identity of another region attached",
            thing: "tp-v2-cognito-other-region",
            attachments: vec![Attachment {
                form: PrincipalForm::CognitoIdentity(1),
                thing_principal_type: None,
            }],
        },
    ]
}

/// The listing reports one row per principal attached to the thing, each naming the type its
/// own attachment was recorded under — whichever form the principal is named in, and without
/// the rows of any other thing. Reading it twice reports the same answer, and the v1 view of
/// the same relation reports the same principals.
#[tokio::test]
async fn the_listing_reports_every_attachment_of_the_thing_with_its_recorded_type() {
    let emulator = Emulator::new();

    for case in thing_cases() {
        let made = given_attachments(&emulator, case.case, case.thing, &case.attachments).await;

        let listed = emulator
            .list_thing_principals_v2(case.thing, None, None, None)
            .await;
        assert_eq!(
            listed.status, 200,
            "case {:?}: the listing must answer 200, got {listed:?}",
            case.case
        );
        assert_eq!(
            listed.rows(),
            Some(expected_rows(&made, None)),
            "case {:?}: expected exactly the recorded attachments, got {listed:?}",
            case.case
        );
        assert_eq!(
            listed.next_token(),
            None,
            "case {:?}: an untruncated listing carries no nextToken, got {listed:?}",
            case.case
        );

        // ONE relation: the v1 listing of the same thing names the same principals, so the two
        // views cannot disagree about what is attached.
        let v1 = emulator.list_thing_principals(case.thing).await;
        let v1_principals: Vec<String> = v1
            .body
            .get("principals")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {:?}: the v1 listing reports principals", case.case))
            .iter()
            .filter_map(|value| value.as_str().map(str::to_string))
            .collect();
        let v2_principals: Vec<String> = listed
            .rows()
            .unwrap_or_default()
            .into_iter()
            .map(|(principal, _)| principal)
            .collect();
        assert_eq!(
            v1_principals, v2_principals,
            "case {:?}: both views of the relation must name the same principals, got \
             {v1:?} and {listed:?}",
            case.case
        );

        // A PURE read: a second listing reports the same answer, so nothing a later caller
        // sees was changed by reading it.
        let again = emulator
            .list_thing_principals_v2(case.thing, None, None, None)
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
    let case = "a thing with four certificates attached, two of each recorded type";
    let thing = "tp-v2-filter";
    let attachments = [
        Attachment {
            form: PrincipalForm::Certificate,
            thing_principal_type: Some(EXCLUSIVE),
        },
        Attachment {
            form: PrincipalForm::Certificate,
            thing_principal_type: None,
        },
        Attachment {
            form: PrincipalForm::Certificate,
            thing_principal_type: Some(NON_EXCLUSIVE),
        },
        Attachment {
            form: PrincipalForm::Certificate,
            thing_principal_type: Some(EXCLUSIVE),
        },
    ];
    let made = given_attachments(&emulator, case, thing, &attachments).await;

    for selected in [None, Some(EXCLUSIVE), Some(NON_EXCLUSIVE)] {
        let listed = emulator
            .list_thing_principals_v2(thing, selected, None, None)
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?} / filter {selected:?}: the listing must answer 200, got {listed:?}"
        );
        assert_eq!(
            listed.rows(),
            Some(expected_rows(&made, selected)),
            "case {case:?} / filter {selected:?}: expected the selected attachments, got \
             {listed:?}"
        );
    }

    // The relation is what the listing reports: an attachment re-recorded under the other
    // type moves between the two selections, and a detached one leaves both.
    let (moved, _) = made[1].clone();
    emulator
        .attach_principal(case, thing, &moved, Some(EXCLUSIVE))
        .await;
    let mut expected_exclusive: Vec<(String, Option<String>)> = made
        .iter()
        .filter(|(principal, stated)| {
            principal == &moved || recorded_type(stated.as_deref()) == EXCLUSIVE
        })
        .map(|(principal, _)| (principal.clone(), Some(EXCLUSIVE.to_string())))
        .collect();
    expected_exclusive.sort();
    let exclusive = emulator
        .list_thing_principals_v2(thing, Some(EXCLUSIVE), None, None)
        .await;
    assert_eq!(
        exclusive.rows(),
        Some(expected_exclusive),
        "case {case:?}: a re-recorded attachment must follow its new type, got {exclusive:?}"
    );

    let (detached, _) = made[2].clone();
    emulator.detach_principal(case, thing, &detached).await;
    let non_exclusive = emulator
        .list_thing_principals_v2(thing, Some(NON_EXCLUSIVE), None, None)
        .await;
    assert_eq!(
        non_exclusive.rows(),
        Some(Vec::new()),
        "case {case:?}: a detached attachment must leave the listing, got {non_exclusive:?}"
    );
}

/// One page carries at most the rows the request asked for, `nextToken` is present exactly
/// while the selected rows are truncated, and the pages together report the whole selection
/// in the listing's own order — at every page size, with and without the filter.
#[tokio::test]
async fn the_pages_together_report_the_whole_selection() {
    let emulator = Emulator::new();
    let case = "a thing with five principals attached, three of them exclusively";
    let thing = "tp-v2-page";
    let attachments = [
        Attachment {
            form: PrincipalForm::Certificate,
            thing_principal_type: Some(EXCLUSIVE),
        },
        Attachment {
            form: PrincipalForm::CognitoIdentity(0),
            thing_principal_type: Some(NON_EXCLUSIVE),
        },
        Attachment {
            form: PrincipalForm::Certificate,
            thing_principal_type: Some(EXCLUSIVE),
        },
        Attachment {
            form: PrincipalForm::CognitoIdentity(1),
            thing_principal_type: None,
        },
        Attachment {
            form: PrincipalForm::Certificate,
            thing_principal_type: Some(EXCLUSIVE),
        },
    ];
    let made = given_attachments(&emulator, case, thing, &attachments).await;

    // 1 is the smallest page `RegistryMaxResults` admits and 250 the largest
    // (`smithy_query(query="operation",operation="ListThingPrincipalsV2")`: range 1..250),
    // with sizes under, at and over the selection's own length between them.
    for page_size in [1, 2, 3, 5, 250] {
        for selected in [None, Some(EXCLUSIVE), Some(NON_EXCLUSIVE)] {
            let expected = expected_rows(&made, selected);
            let mut walked: Vec<(String, Option<String>)> = Vec::new();
            let mut next_token: Option<String> = None;
            let mut pages = 0;
            loop {
                let page = emulator
                    .list_thing_principals_v2(
                        thing,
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

/// A thing the registry does not hold is REFUSED as a missing resource rather than reported as
/// an empty page, and a `nextToken` this listing did not issue for this very selection is an
/// invalid request.
#[tokio::test]
async fn a_thing_the_registry_does_not_hold_is_refused() {
    let emulator = Emulator::new();

    // (case, the thing the request addresses)
    let unknown: [(&str, &str); 3] = [
        ("a thing never registered", "tp-v2-never-registered"),
        ("a name of another resource family", "cert"),
        ("a thing whose name differs only in case", "TP-V2-EMPTY"),
    ];
    emulator
        .create_thing("a registered thing of another name", "tp-v2-empty")
        .await;

    for (case, thing) in unknown {
        let refused = emulator
            .list_thing_principals_v2(thing, None, None, None)
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (404, Some(NOT_FOUND)),
            "case {case:?}: expected 404 {NOT_FOUND}, got {refused:?}"
        );
        assert_eq!(
            refused.message(),
            missing_thing_message(thing),
            "case {case:?}: expected the refusal {:?}, got {:?}",
            missing_thing_message(thing),
            refused.message()
        );
        assert_eq!(
            refused.rows(),
            None,
            "case {case:?}: a refusal reports no rows, got {refused:?}"
        );
    }

    // A token that is not one THIS listing issued for THIS selection is an invalid request:
    // a foreign token, and a token issued for the unfiltered listing of the same thing
    // replayed against a filtered one.
    let case = "a token of another listing";
    let thing = "tp-v2-token";
    given_attachments(
        &emulator,
        case,
        thing,
        &[
            Attachment {
                form: PrincipalForm::Certificate,
                thing_principal_type: Some(EXCLUSIVE),
            },
            Attachment {
                form: PrincipalForm::Certificate,
                thing_principal_type: Some(NON_EXCLUSIVE),
            },
        ],
    )
    .await;
    let first_page = emulator
        .list_thing_principals_v2(thing, None, Some(1), None)
        .await;
    let unfiltered_token = first_page
        .next_token()
        .unwrap_or_else(|| panic!("case {case:?}: a truncated listing issues a nextToken"));

    for (token_case, token, selected) in [
        (
            "a token no listing issued",
            FOREIGN_NEXT_TOKEN.to_string(),
            None,
        ),
        (
            "a token of the unfiltered listing replayed against a filtered one",
            unfiltered_token.clone(),
            Some(EXCLUSIVE),
        ),
        (
            "a token of another thing's listing",
            unfiltered_token.clone(),
            None,
        ),
    ] {
        let listing_thing = if token_case == "a token of another thing's listing" {
            "tp-v2-empty"
        } else {
            thing
        };
        let refused = emulator
            .list_thing_principals_v2(listing_thing, selected, Some(1), Some(&token))
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (400, Some(INVALID_REQUEST)),
            "case {token_case:?}: expected 400 {INVALID_REQUEST}, got {refused:?}"
        );
    }

    // The token the listing DID issue resumes it: the two pages together are the listing.
    let resumed = emulator
        .list_thing_principals_v2(thing, None, Some(1), Some(&unfiltered_token))
        .await;
    assert_eq!(
        resumed.status, 200,
        "case {case:?}: the issued token must resume the listing, got {resumed:?}"
    );
    let mut walked: Vec<(String, Option<String>)> = first_page.rows().unwrap_or_default();
    walked.extend(resumed.rows().unwrap_or_default());
    let whole = emulator
        .list_thing_principals_v2(thing, None, None, None)
        .await;
    assert_eq!(
        Some(walked),
        whole.rows(),
        "case {case:?}: the resumed pages must together be the listing, got {resumed:?}"
    );
}
