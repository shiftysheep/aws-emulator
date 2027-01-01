// SPDX-License-Identifier: CC0-1.0

//! The SINGLE-HOLDER invariant of an exclusively attached thing principal, end to end over
//! the wire.
//!
//! The rule under test: `AttachThingPrincipal$thingPrincipalType` documents
//! `EXCLUSIVE_THING` as "Attaches the specified principal to the specified thing,
//! exclusively. The thing will be the ONLY thing that's attached to the principal"
//! (`smithy_query(query="operation",operation="AttachThingPrincipal")`), so a principal that
//! already holds a thing exclusively takes no second thing: the second attach is refused with
//! the modelled `InvalidRequestException` (HTTP 400) naming the principal and the thing that
//! holds it, nothing is attached to the second thing, and the attachment that stands is
//! left exactly as it was. `NON_EXCLUSIVE_THING` — "Multiple things can be attached to the
//! principal" — is the complement: a principal attached that way, or attached with no type at
//! all, takes further things.
//!
//! The table spans what the rule generalises over rather than one recorded request: which
//! `thingPrincipalType` the SECOND attach asks for (absent, `NON_EXCLUSIVE_THING`,
//! `EXCLUSIVE_THING` — the whole enum plus the default), which type the FIRST attach recorded
//! (the same three), and both forms a thing principal is named in — a certificate ARN and an
//! Amazon Cognito identity (`AttachThingPrincipal$principal`: "a certificate ARN (as returned
//! from the CreateCertificate operation) or an Amazon Cognito ID").

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the harness signs for, and the one the emulated ARNs are scoped to.
const REGION: &str = "us-east-1";

/// The two values `ThingPrincipalType` admits
/// (`smithy_query(query="shape",shape="ThingPrincipalType")`).
const EXCLUSIVE: &str = "EXCLUSIVE_THING";
const NON_EXCLUSIVE: &str = "NON_EXCLUSIVE_THING";

/// The modelled error a refused attach carries (`@httpError 400`).
const INVALID_REQUEST: &str = "InvalidRequestException";

/// An Amazon Cognito identity of the `<region>:<id>` form the member documents: a principal
/// no record of this account has to exist for.
const COGNITO_IDENTITY: &str = "us-east-1:55555555-5555-5555-5555-555555555555";

/// The sentence AWS IoT refuses the second thing with, written out here rather than taken
/// from the code under test: the two halves of fixed text, around the principal the request
/// carried and the thing whose exclusive attachment stands.
fn exclusive_holder_sentence(principal: &str, thing_name: &str) -> String {
    format!(
        "Principal already has an exclusive Thing attached to it. Principal: {principal} \
         Attached Exclusive Thing Name: {thing_name}"
    )
}

/// A SigV4 `Authorization` header naming the `iot` signing name and the region.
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
    body: Value,
}

impl Reply {
    fn text(&self, name: &str) -> Option<String> {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    fn string_list(&self, name: &str) -> Vec<String> {
        self.body
            .get(name)
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .map(|entry| entry.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it.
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
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply { status, body }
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

    /// `CreateKeysAndCertificate`: the certificate ARN a thing principal is named by.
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

    /// `AttachThingPrincipal`: `PUT /things/{thingName}/principals`.
    async fn attach(
        &self,
        thing_name: &str,
        principal: &str,
        thing_principal_type: Option<&str>,
    ) -> Reply {
        let path = match thing_principal_type {
            Some(principal_type) => {
                format!("/things/{thing_name}/principals?thingPrincipalType={principal_type}")
            }
            None => format!("/things/{thing_name}/principals"),
        };
        self.call("PUT", &path, None, &[("x-amzn-principal", principal)])
            .await
    }

    /// `ListThingPrincipals`: the principals attached to one thing, and which of them hold it
    /// exclusively.
    async fn list_principals(&self, thing_name: &str) -> Reply {
        self.call(
            "GET",
            &format!("/things/{thing_name}/principals"),
            None,
            &[],
        )
        .await
    }

    /// `ListPrincipalThings`: the things one principal is attached to.
    async fn list_things(&self, principal: &str) -> Reply {
        self.call(
            "GET",
            "/principals/things",
            None,
            &[("x-amzn-principal", principal)],
        )
        .await
    }
}

/// Which form a case names its principal in.
#[derive(Debug, Clone, Copy)]
enum PrincipalForm {
    /// A certificate this account issues, named by its ARN.
    Certificate,
    /// An Amazon Cognito identity, which resolves no further than its form.
    CognitoIdentity,
}

/// One row: the type the FIRST attach records, the type the SECOND attach asks for, the form
/// the principal is named in, and whether the second attach is accepted.
struct Case {
    label: &'static str,
    first: Option<&'static str>,
    second: Option<&'static str>,
    form: PrincipalForm,
    accepted: bool,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "exclusive first, then an attach stating no type",
            first: Some(EXCLUSIVE),
            second: None,
            form: PrincipalForm::Certificate,
            accepted: false,
        },
        Case {
            label: "exclusive first, then NON_EXCLUSIVE_THING",
            first: Some(EXCLUSIVE),
            second: Some(NON_EXCLUSIVE),
            form: PrincipalForm::Certificate,
            accepted: false,
        },
        Case {
            label: "exclusive first, then EXCLUSIVE_THING again on another thing",
            first: Some(EXCLUSIVE),
            second: Some(EXCLUSIVE),
            form: PrincipalForm::Certificate,
            accepted: false,
        },
        Case {
            label: "an exclusively held Cognito identity, then another thing",
            first: Some(EXCLUSIVE),
            second: Some(NON_EXCLUSIVE),
            form: PrincipalForm::CognitoIdentity,
            accepted: false,
        },
        Case {
            label: "non-exclusive first, then an attach stating no type",
            first: Some(NON_EXCLUSIVE),
            second: None,
            form: PrincipalForm::Certificate,
            accepted: true,
        },
        Case {
            label: "no type first, then NON_EXCLUSIVE_THING",
            first: None,
            second: Some(NON_EXCLUSIVE),
            form: PrincipalForm::Certificate,
            accepted: true,
        },
        Case {
            label: "no type first, then EXCLUSIVE_THING on the second thing",
            first: None,
            second: Some(EXCLUSIVE),
            form: PrincipalForm::Certificate,
            accepted: true,
        },
        Case {
            label: "a Cognito identity attached to two things non-exclusively",
            first: Some(NON_EXCLUSIVE),
            second: None,
            form: PrincipalForm::CognitoIdentity,
            accepted: true,
        },
    ]
}

/// RULE: a principal that holds a thing EXCLUSIVELY takes no second thing, whichever relation
/// the second attach asks for; one attached any other way takes further things.
#[tokio::test]
async fn an_exclusively_attached_principal_holds_exactly_one_thing() {
    for case in cases() {
        let emulator = Emulator::new();
        let label = case.label;
        let first_thing = "holder";
        let second_thing = "second-holder";
        emulator.create_thing(label, first_thing).await;
        emulator.create_thing(label, second_thing).await;
        let principal = match case.form {
            PrincipalForm::Certificate => emulator.create_certificate(label).await,
            PrincipalForm::CognitoIdentity => COGNITO_IDENTITY.to_string(),
        };

        let first = emulator.attach(first_thing, &principal, case.first).await;
        assert_eq!(
            first.status, 200,
            "case {label:?}: the first attach must succeed, got {first:?}"
        );

        let second = emulator.attach(second_thing, &principal, case.second).await;
        let held_by_second = emulator.list_principals(second_thing).await;
        let things = emulator.list_things(&principal).await;

        if case.accepted {
            assert_eq!(
                second.status, 200,
                "case {label:?}: the second attach must succeed, got {second:?}"
            );
            assert_eq!(
                held_by_second.string_list("principals"),
                vec![principal.clone()],
                "case {label:?}: the second thing must hold the principal, got \
                 {held_by_second:?}"
            );
            let mut reported = things.string_list("things");
            reported.sort();
            assert_eq!(
                reported,
                vec![first_thing.to_string(), second_thing.to_string()],
                "case {label:?}: the principal must be attached to both things, got {things:?}"
            );
            continue;
        }

        assert_eq!(
            second.status, 400,
            "case {label:?}: the second attach must be refused 400, got {second:?}"
        );
        assert_eq!(
            second.text("__type").as_deref(),
            Some(INVALID_REQUEST),
            "case {label:?}: expected {INVALID_REQUEST}, got {second:?}"
        );
        assert_eq!(
            second.text("message"),
            Some(exclusive_holder_sentence(&principal, first_thing)),
            "case {label:?}: expected the exclusive-holder sentence, got {second:?}"
        );
        // Nothing was attached to the second thing, and the attachment that stands is the
        // one the first attach made.
        assert_eq!(
            held_by_second.string_list("principals"),
            Vec::<String>::new(),
            "case {label:?}: a refused attach must attach nothing, got {held_by_second:?}"
        );
        assert_eq!(
            things.string_list("things"),
            vec![first_thing.to_string()],
            "case {label:?}: the principal must still hold exactly its one thing, got \
             {things:?}"
        );
        let held_by_first = emulator.list_principals(first_thing).await;
        assert_eq!(
            (
                held_by_first.string_list("principals"),
                held_by_first.string_list("principalsWithExclusiveAttachment"),
            ),
            (vec![principal.clone()], vec![principal.clone()]),
            "case {label:?}: the exclusive attachment must be left as it was, got \
             {held_by_first:?}"
        );
    }
}

/// RULE: the exclusive attachment itself is IDEMPOTENT — recording the same pair again
/// leaves the same one attachment — and a principal released from its thing may be attached
/// exclusively to another, so what the refusal guards is the single holder and not the
/// principal for ever.
#[tokio::test]
async fn the_exclusive_attachment_is_idempotent_and_released_by_a_detach() {
    let emulator = Emulator::new();
    let case = "one certificate, two things, a detach between them";
    emulator.create_thing(case, "first-device").await;
    emulator.create_thing(case, "second-device").await;
    let principal = emulator.create_certificate(case).await;

    for repeat in ["the exclusive attach", "the same attach again"] {
        let attached = emulator
            .attach("first-device", &principal, Some(EXCLUSIVE))
            .await;
        assert_eq!(
            attached.status, 200,
            "case {case:?} / {repeat}: must succeed, got {attached:?}"
        );
    }
    let held = emulator.list_principals("first-device").await;
    assert_eq!(
        (
            held.string_list("principals"),
            held.string_list("principalsWithExclusiveAttachment"),
        ),
        (vec![principal.clone()], vec![principal.clone()]),
        "case {case:?}: the repeat must leave the same one attachment, got {held:?}"
    );

    // Released: the detach takes the exclusive attachment away, so the principal may hold
    // another thing exclusively afterwards.
    let detached = emulator
        .call(
            "DELETE",
            "/things/first-device/principals",
            None,
            &[("x-amzn-principal", principal.as_str())],
        )
        .await;
    assert_eq!(
        detached.status, 200,
        "case {case:?}: the detach must succeed, got {detached:?}"
    );
    let reattached = emulator
        .attach("second-device", &principal, Some(EXCLUSIVE))
        .await;
    assert_eq!(
        reattached.status, 200,
        "case {case:?}: a released principal must be attachable again, got {reattached:?}"
    );
    assert_eq!(
        emulator
            .list_things(&principal)
            .await
            .string_list("things"),
        vec!["second-device".to_string()],
        "case {case:?}: the principal must hold exactly the thing it was re-attached to"
    );
}
