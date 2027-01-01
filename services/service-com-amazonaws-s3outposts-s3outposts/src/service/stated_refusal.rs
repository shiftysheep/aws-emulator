// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a request the framework refused before any handler ran.
//!
//! # The rule
//!
//! The framework walks the modelled constraints and hands `service.rs` the refusal
//! STRUCTURALLY — one [`Violation`] per offending value, carrying the path it sits at, what
//! it failed and what it held — and leaves the words to the service, because no model records
//! them. Every clause this service states is the framework's own, down to the envelope, the
//! member path, the quoted value and the requirement sentence. ONE thing is this service's,
//! and nothing else about a refusal moves:
//!
//! * the VALUE SET an enumerated type's clause lists is the set the SERVICE accepts for that
//!   type, in the order it states them ([`STATED_ENUM_VALUE_SETS`]) — not the values the
//!   published model happens to declare. A refusal reports what the service takes, and a
//!   service may accept a member value it does not publish in its model, so a caller probing
//!   which values a member admits has to be told the accepted set: told the narrower,
//!   published one it cannot tell a value the service rejects from one the service takes and
//!   the model omits.
//!
//! Which values a member ADMITS is unchanged and stays the model's: the framework's walk
//! refuses what the declared enum refuses, and this only decides what the refusal SAYS the
//! service accepts.
//!
//! Nothing here is keyed to an operation or to one request: the rule is applied to whatever
//! violation the walk produces, so it holds for every member targeting that type on every
//! operation of this service. A refusal with nothing of this service's own in it keeps the
//! framework's own wording, which is also what restores the value a clause quotes
//! ([`super::submitted_values`]).

use ::service_common::validation_message::{self, StatedEnumValueSets};
use ::smithy_server_runtime::{Refusal, Refused, Violation};

/// The error code this service answers an input-constraint violation with: the
/// `ValidationException` its model declares (`httpError 400`, one `Message` member), which is
/// also the code the framework's own boundary refusal names. Restated because
/// `override_refusal` replaces code and message TOGETHER, so a chosen message never travels
/// under another code.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The enumerated types this service states a value set of its own for: the values the MODEL
/// declares, matched as a set, against the values the SERVICE lists and the order it lists
/// them in.
///
/// One row, for `EndpointAccessType` — the type `CreateEndpointRequest$AccessType` targets,
/// whose published values are `Private` and `CustomerOwnedIp`
/// (`smithy_query(query="shape",shape="EndpointAccessType")`). The service accepts a third,
/// `Substrate`, which the published model does not carry, and a refusal of this member
/// reports all three; the two published values keep the positions the model gives them, after
/// it.
const STATED_ENUM_VALUE_SETS: &StatedEnumValueSets<'static> = &[(
    &["Private", "CustomerOwnedIp"],
    &["Substrate", "Private", "CustomerOwnedIp"],
)];

/// `violation` with an enumerated type's value set stated as this service lists it, and any
/// other violation returned unchanged.
fn stated(violation: &Violation) -> Violation {
    validation_message::in_stated_enum_order(violation, STATED_ENUM_VALUE_SETS)
}

/// How this service states `refusal`, or `None` to keep the framework's own wording.
///
/// Only an input-constraint refusal is reworded: an authentication refusal is a different
/// failure with a different code and status, nothing about which is this service's to word.
/// A constraint refusal in which nothing moved is left to the framework as well — its
/// envelope, its clauses and its code are already what AWS states, and the value each clause
/// quotes is the one the request carried ([`super::submitted_values`]).
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    let restated: Vec<Violation> = violations.iter().map(stated).collect();
    if restated == *violations {
        return None;
    }
    // The CLAUSES and the envelope stay the framework's: only what goes into one clause's
    // value set moved, so the member path, the quoted value, the requirement's wording and
    // the counted envelope all keep coming from the one place that writes them.
    let clauses: Vec<String> = restated.iter().map(Violation::message).collect();
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message: validation_message::envelope_over(&clauses)?,
    })
}

#[cfg(test)]
mod tests {
    //! What this service answers a refused request, over the router — the same path a client
    //! takes, so each case exercises routing, the boundary walk, this wording seam and the
    //! handler's own refusals.

    use ::serde_json::{json, Value};
    use ::smithy_server_runtime::MultiServiceRouter;
    use ::std::sync::Arc;

    use crate::state::INVALID_NEXT_TOKEN_MESSAGE;

    /// The Region these cases sign for.
    const REGION: &str = "us-east-1";

    /// One emulator over a store nothing is provisioned in: every case below is refused
    /// before any record is read, so no Outpost has to exist for it.
    fn emulator() -> MultiServiceRouter {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// What the emulator answered: the status, the wire error code and the sentence.
    struct Answer {
        status: u16,
        code: String,
        message: String,
    }

    /// Call `method uri` on this service and read the answer.
    async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
        let payload = body.map(|value| value.to_string()).unwrap_or_default();
        let mut builder = ::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("s3-outposts.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3-outposts/\
                     aws4_request, SignedHeaders=host, Signature=abc"
                ),
            );
        if !payload.is_empty() {
            builder = builder.header("content-type", "application/json");
        }
        let request = builder
            .body(::bytes::Bytes::from(payload))
            .expect("the test request is well formed");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body: Value = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        // A modelled error renders its own member name (`Message`), the boundary validator the
        // protocol's generic `message`; a client reads whichever is present, so this does too.
        let message = body["Message"]
            .as_str()
            .or_else(|| body["message"].as_str())
            .unwrap_or_default()
            .to_string();
        Answer {
            status,
            code: body["__type"].as_str().unwrap_or_default().to_string(),
            message,
        }
    }

    /// A `CreateEndpoint` body whose ids satisfy every pattern their members declare, with
    /// `AccessType` set to `access_type` — so the only thing wrong with it is that value.
    fn create_with_access_type(access_type: &str) -> Value {
        json!({
            "OutpostId": "op-0123456789abcdef0",
            "SubnetId": "subnet-01234567",
            "SecurityGroupId": "sg-01234567",
            "AccessType": access_type,
        })
    }

    /// RULE: a clause reporting a value outside an enumerated type's set lists the values the
    /// SERVICE accepts for that type, in the order it states them — which for
    /// `EndpointAccessType` is wider than the set the published model declares.
    ///
    /// The rows vary the rejected value along what the rule generalises over: a value of
    /// another form, one differing only in case from a published member, one that is a
    /// published member of ANOTHER of this model's enumerated positions, and the empty
    /// string.
    #[tokio::test]
    async fn an_enum_clause_lists_the_value_set_the_service_accepts() {
        let router = emulator();
        // The set as the service states it, which the clause of every row below quotes.
        let value_set = "[Substrate, Private, CustomerOwnedIp]";
        let cases = [
            ("a value of another form", "Public"),
            ("a published member in another case", "private"),
            ("a value from another position", "Available"),
            ("the empty string", ""),
        ];

        for (case, value) in cases {
            let answer = call(
                &router,
                "POST",
                "/S3Outposts/CreateEndpoint",
                Some(create_with_access_type(value)),
            )
            .await;
            assert_eq!(
                (answer.status, answer.code.as_str()),
                (400, "ValidationException"),
                "case {case:?}: an AccessType outside the accepted set is a 400 \
                 ValidationException, got {} {:?} with {:?}",
                answer.status,
                answer.code,
                answer.message
            );
            assert_eq!(
                answer.message,
                format!(
                    "1 validation error detected: Value '{value}' at 'accessType' failed to \
                     satisfy constraint: Member must satisfy enum value set: {value_set}"
                ),
                "case {case:?}: expected the clause to quote the submitted value and the \
                 accepted value set, got {:?}",
                answer.message
            );
        }
    }

    /// RULE: a clause quotes the value the request carried IN FULL, however long it was —
    /// never a prefix of it, and never a byte count the caller never sent.
    ///
    /// The rows span the lengths the rule generalises over: one character past the declared
    /// maximum, well past it, and past the framework's own 256-byte echo ceiling while still
    /// inside the maximum (where the value breaks the member's `@pattern` instead, so the
    /// quoting rule is read at a second constraint class).
    #[tokio::test]
    async fn a_length_clause_quotes_the_whole_submitted_value() {
        let router = emulator();
        // `NextToken` is modelled `@length` 1..1024 (`smithy_query(query="shape",
        // shape="NextToken")`), which is the bound the clause states.
        const MAX: usize = 1024;
        let cases = [
            ("one character past the maximum", "A".repeat(MAX + 1)),
            ("far past the maximum", "B".repeat(2 * MAX)),
        ];

        for (case, token) in cases {
            let answer = call(
                &router,
                "GET",
                &format!("/S3Outposts/ListEndpoints?nextToken={token}"),
                None,
            )
            .await;
            assert_eq!(
                (answer.status, answer.code.as_str()),
                (400, "ValidationException"),
                "case {case:?}: a token past the declared maximum is a 400 \
                 ValidationException, got {} {:?} with {:?}",
                answer.status,
                answer.code,
                answer.message
            );
            assert_eq!(
                answer.message,
                format!(
                    "1 validation error detected: Value '{token}' at 'nextToken' failed to \
                     satisfy constraint: Member must have length less than or equal to {MAX}"
                ),
                "case {case:?}: expected the whole submitted value quoted and the declared \
                 bound stated, got {:?}",
                answer.message
            );
            assert!(
                !answer.message.contains("bytes]") && !answer.message.contains("..."),
                "case {case:?}: no elision marker belongs in a clause, got {:?}",
                answer.message
            );
        }
    }

    /// RULE: a pagination token this service did not issue is refused with ONE fixed
    /// sentence, whichever listing was asked to resume from it, and nothing of the token or
    /// of the listing is interpolated into it.
    ///
    /// The rows span both cursor forms this service mints and the ways a token can name no
    /// position in a walk: a token of another form altogether, one whose form is right but
    /// whose Outpost half names nothing this walk orders, and one carrying a character the
    /// cursor forms never use.
    #[tokio::test]
    async fn an_unissued_pagination_token_is_refused_with_one_fixed_sentence() {
        let router = emulator();
        let outpost = "op-0123456789abcdef0";
        let endpoint = "0123456789abcdefghi";
        let cases: Vec<(&str, String)> = vec![
            (
                "the endpoint cursor form naming an unknown Outpost",
                format!("/S3Outposts/ListEndpoints?nextToken={outpost}/{endpoint}"),
            ),
            (
                "a token of no cursor form at all",
                "/S3Outposts/ListEndpoints?nextToken=Qm9ndXM".to_string(),
            ),
            (
                "a token carrying a character no cursor form uses",
                "/S3Outposts/ListOutpostsWithS3?nextToken=Qm9ndXM@".to_string(),
            ),
            (
                "the inventory cursor form in a listing of endpoints",
                format!("/S3Outposts/ListEndpoints?nextToken={outpost}"),
            ),
            (
                "an endpoint listing scoped to one Outpost",
                format!(
                    "/S3Outposts/ListSharedEndpoints?outpostId={outpost}&nextToken=Qm9ndXM@"
                ),
            ),
        ];

        for (case, uri) in cases {
            let answer = call(&router, "GET", &uri, None).await;
            assert_eq!(
                (answer.status, answer.code.as_str()),
                (400, "ValidationException"),
                "case {case:?}: a token this service never issued is a 400 \
                 ValidationException, got {} {:?} with {:?}",
                answer.status,
                answer.code,
                answer.message
            );
            assert_eq!(
                answer.message, INVALID_NEXT_TOKEN_MESSAGE,
                "case {case:?}: expected the one fixed sentence, got {:?}",
                answer.message
            );
            assert!(
                !answer.message.contains("Qm9ndXM") && !answer.message.contains("List"),
                "case {case:?}: the sentence interpolates neither the token nor the \
                 listing, got {:?}",
                answer.message
            );
        }
    }

    /// A refusal with nothing of this service's own in it keeps the framework's own wording:
    /// `refused` answers `None` so the walk's clause, envelope and code stand.
    #[test]
    fn a_refusal_this_service_states_nothing_of_keeps_the_framework_wording() {
        use ::smithy_server_runtime::{Refusal, Violation, ViolationKind};

        let cases: Vec<(&str, Refusal)> = vec![
            (
                "an absent required member",
                Refusal::Invalid(vec![Violation {
                    path: "outpostId".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                }]),
            ),
            (
                "a value outside a declared pattern",
                Refusal::Invalid(vec![Violation {
                    path: "subnetId".to_string(),
                    kind: ViolationKind::Pattern("^subnet-([0-9a-f]{8})$".to_string()),
                    value: Some("subnet-nope".to_string()),
                    sensitive: false,
                }]),
            ),
            (
                "an enumerated type this service states no set of",
                Refusal::Invalid(vec![Violation {
                    path: "status".to_string(),
                    kind: ViolationKind::EnumValue(vec!["Pending".to_string()]),
                    value: Some("Nope".to_string()),
                    sensitive: false,
                }]),
            ),
            ("an unauthenticated caller", Refusal::Unauthenticated),
        ];

        for (case, refusal) in cases {
            assert!(
                super::refused(&refusal).is_none(),
                "case {case:?}: expected the framework's own wording, got {:?}",
                super::refused(&refusal)
            );
        }
    }
}
