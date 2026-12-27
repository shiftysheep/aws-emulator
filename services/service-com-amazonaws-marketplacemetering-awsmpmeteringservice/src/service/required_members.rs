// SPDX-License-Identifier: CC0-1.0

//! What a `@required` member of this service is held to: the constraints its shape declares,
//! and the one requirement the API enforces beyond them.
//!
//! Every member this service's operations declare `@required` is enforced by the framework's
//! own validating walk against the model, before any handler of this crate runs: a request
//! that leaves such a member out is refused with the shared `ValidationException` envelope and
//! the clause that names the member and the requirement it broke (`Member must not be null`),
//! inflected and prefixed by the framework exactly as every other boundary clause of this
//! service is ([`crate::service::stated_refusal`] states only how two of that clause's slots
//! are RENDERED, never which requirements there are).
//!
//! Beyond that walk, the two operations that REPORT usage hold the member naming the metered
//! product to a value of at least one character. The published shape does not state that
//! requirement — `smithy_query(query="shape", shape="ProductCode")` declares `@length(0..255)`
//! and `^[-a-zA-Z0-9/=:_.@]*$`, which both admit a value of no characters, and
//! `BatchMeterUsageRequest$ProductCode` carries a `""` `@addedDefault` — and the API enforces
//! it: a usage report whose product-naming member carries nothing is refused as the malformed
//! request it is, with the framework's own constraint clause for the form the member arrived
//! in ([`unnamed_product_clause`]), ahead of every judgement about the caller and about what
//! the seller published.
//!
//! The scope is the two operations that REPORT usage. `RegisterUsage` holds its own
//! `ProductCode` to the model alone: that operation's recorded answer to a member of no
//! characters is its modelled refusal for where the call was made from
//! ([`super::caller_platform`]), so the member reaches the operation's own judgements there
//! rather than a clause about its length.
//!
//! Which form the member arrived in is what the clause states, and the two forms are the two
//! the request can be in: `BatchMeterUsage` declares the member optional, so a batch may leave
//! it out, and a member that was never sent is refused as the absent member it is; every other
//! usage report carries the member, so one carrying no characters is refused for its length.
//! Neither sentence is spelled here: both come from the framework's own clause for the
//! constraint ([`Violation::message`]), the same sentence the walk states when it finds the
//! same constraint broken.

use ::aws_smithy_schema_server::{Violation, ViolationKind};

/// The member a metering request names its product by, as the API spells that parameter in a
/// clause about it: the lowerCamel member path the framework's own walk reports it under.
pub const PRODUCT_CODE_MEMBER: &str = "productCode";

/// The fewest characters the product-naming member of a usage report may carry.
///
/// Not a bound the published shape declares — it states a floor of none — but the one the API
/// enforces for a usage report, which is what the clause below quotes.
pub const PRODUCT_CODE_MIN_LENGTH: i64 = 1;

/// How a usage report whose product-naming member names no product at all is refused, or
/// `None` for a member that names one.
///
/// `submitted` is the member as the request carried it: `None` for a member the request never
/// sent (only `BatchMeterUsage` declares one that may be left out) and `Some(value)` for one it
/// sent, whatever that value holds. So the clause states the constraint the submitted FORM
/// broke — an absent member is not null-and-too-short, it is absent — and both sentences are
/// the framework's own for those constraints rather than wording of this crate's, built through
/// [`Violation::message`] exactly as the validating walk builds the clause it states for the
/// same constraint found in the same member.
#[must_use]
pub fn unnamed_product_clause(member: &str, submitted: Option<&str>) -> Option<String> {
    let kind = match submitted {
        None => ViolationKind::MissingRequiredMember,
        Some("") => ViolationKind::MinLength(PRODUCT_CODE_MIN_LENGTH),
        Some(_) => return None,
    };
    Some(
        Violation {
            path: member.to_string(),
            kind,
            value: submitted.map(str::to_string),
            sensitive: false,
        }
        .message(),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bytes::Bytes;
    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    /// A router serving this one service over an empty store: an absent `@required` member is
    /// answered before any handler reads the store, so nothing needs to be in it.
    fn mounted() -> MultiServiceRouter {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// Call one operation over the wire, signed as software running on a supported compute
    /// platform so the two operations a platform binds reach the walk's verdict rather than
    /// their own.
    async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20250818/us-east-1/aws-marketplace/aws4_request, \
                 SignedHeaders=host;x-amz-date;x-amz-target, Signature=0000",
            )
            .header("host", "metering.marketplace.us-east-1.amazonaws.com")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-security-token", "IQoJb3JpZ2luX2VjEXAMPLEPLATFORMROLESESSION")
            .header("x-amz-target", format!("AWSMPMeteringService.{operation}"))
            .body(Bytes::from(
                ::serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                panic!(
                    "{operation} answered a body that is not JSON ({e}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// The sentence a refusal carries, in either member one travels in.
    fn error_message(body: &Value) -> &str {
        body.get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// A request that leaves a `@required` member out is refused by the framework's walk
    /// against the model, naming that member and the one requirement it broke — whichever
    /// operation declared it, and whatever else the request carries.
    ///
    /// The rows span every member this service's operations declare `@required`
    /// (`smithy_query(query="operation", operation="RegisterUsage,MeterUsage,BatchMeterUsage")`
    /// and `ResolveCustomer`), each left out of an otherwise complete body, so each row states
    /// exactly one clause.
    #[tokio::test]
    async fn a_required_member_left_out_is_refused_by_the_walk_that_enforces_the_model() {
        let router = mounted();
        let now = crate::state::now_epoch_secs();

        // (the operation, the member the body omits, the body without it)
        let rows: &[(&str, &str, Value)] = &[
            (
                "RegisterUsage",
                "productCode",
                json!({"PublicKeyVersion": 1}),
            ),
            (
                "RegisterUsage",
                "publicKeyVersion",
                json!({"ProductCode": "7xkh1qv0ab2cd3ef4gh5ij6kl"}),
            ),
            (
                "MeterUsage",
                "productCode",
                json!({"UsageDimension": "Users", "UsageQuantity": 1, "Timestamp": now - 60}),
            ),
            (
                "MeterUsage",
                "usageDimension",
                json!({"ProductCode": "7xkh1qv0ab2cd3ef4gh5ij6kl", "UsageQuantity": 1,
                       "Timestamp": now - 60}),
            ),
            (
                "MeterUsage",
                "timestamp",
                json!({"ProductCode": "7xkh1qv0ab2cd3ef4gh5ij6kl", "UsageDimension": "Users",
                       "UsageQuantity": 1}),
            ),
            (
                "BatchMeterUsage",
                "usageRecords",
                json!({"ProductCode": "7xkh1qv0ab2cd3ef4gh5ij6kl"}),
            ),
            ("ResolveCustomer", "registrationToken", json!({})),
        ];

        for (operation, member, body) in rows {
            let case = format!("{operation} without its {member}");
            let (status, answered) = call(&router, operation, body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status}: {answered}"
            );
            assert!(
                answered
                    .get("__type")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .ends_with("ValidationException"),
                "case {case:?}: expected ValidationException, got {answered}"
            );
            let expected = format!(
                "1 validation error detected: Value null at '{member}' failed to satisfy \
                 constraint: Member must not be null"
            );
            assert_eq!(
                error_message(&answered),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                error_message(&answered)
            );
        }
    }

    /// The clause a usage report naming no product is refused with states the constraint the
    /// SUBMITTED FORM of the member broke, names the member it is about, and is the
    /// framework's own sentence for that constraint; a member that names a product yields no
    /// clause at all.
    ///
    /// The rows differ along the form the member arrived in — never sent, sent with no
    /// characters, and sent with a value — and, for a value, along its length against the
    /// bounds the shape publishes (one character, the usual 25-character code, and the
    /// maximum of 255) and the characters it spells from the set
    /// `^[-a-zA-Z0-9/=:_.@]*$` admits (`smithy_query(query="shape", shape="ProductCode")`).
    #[test]
    fn the_clause_states_the_constraint_the_submitted_form_broke() {
        // A code at the maximum the shape publishes, held outside the rows so a row can
        // borrow it.
        let longest = "z".repeat(255);

        // (case, the member as the request carried it, the clause owed for it)
        let rows: &[(&str, Option<&str>, Option<String>)] = &[
            (
                "a member the request never sent",
                None,
                Some(
                    "Value null at 'productCode' failed to satisfy constraint: Member must \
                     not be null"
                        .to_string(),
                ),
            ),
            (
                "a member sent with no characters",
                Some(""),
                Some(
                    "Value '' at 'productCode' failed to satisfy constraint: Member must have \
                     length greater than or equal to 1"
                        .to_string(),
                ),
            ),
            ("a member of one character", Some("a"), None),
            (
                "the usual 25-character code",
                Some("7xkh1qv0ab2cd3ef4gh5ij6kl"),
                None,
            ),
            (
                "a code spelling every punctuation the pattern allows",
                Some("-prod/code=1:2_3.4@5"),
                None,
            ),
            (
                "a code at the published maximum length",
                Some(longest.as_str()),
                None,
            ),
        ];

        for (case, submitted, expected) in rows {
            let stated =
                super::unnamed_product_clause(super::PRODUCT_CODE_MEMBER, *submitted);
            assert_eq!(
                &stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }

        // The member the clause is about is the one it is asked about, never a name of this
        // module's own.
        let stated = super::unnamed_product_clause("someOtherMember", Some(""));
        assert_eq!(
            stated,
            Some(
                "Value '' at 'someOtherMember' failed to satisfy constraint: Member must have \
                 length greater than or equal to 1"
                    .to_string()
            ),
            "case \"another member of no characters\": expected the clause to name it, got \
             {stated:?}"
        );
    }
}
