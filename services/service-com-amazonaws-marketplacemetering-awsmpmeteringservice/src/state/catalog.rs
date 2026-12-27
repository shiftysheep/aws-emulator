// SPDX-License-Identifier: CC0-1.0

//! Resolving a request's `ProductCode` against the catalog its seller published, and what
//! a code no seller published here is refused with.
//!
//! One decision, reached from the same lookup by every operation that resolves a product
//! code — `MeterUsage`, `RegisterUsage` and `BatchMeterUsage` — so it lives here rather
//! than in each of them: looking the code up in the published catalog and answering
//! `InvalidProductCodeException` for a code the catalog does not hold is single-homed
//! exactly like the neighbouring [`Product::entitlement_refusal`], and neither the lookup
//! nor the sentence it carries can be changed in one handler alone.
//!
//! A request that named no code at all reaches this lookup only from the operation that is
//! served one: `RegisterUsage` reports no usage, so a member of no characters is carried into
//! its judgements and answered here in the same sentence over the code it named. The two
//! operations that REPORT usage are refused before it, because a usage report must NAME the
//! product it meters ([`crate::service::required_members`]).
//!
//! The class has a second sentence, for the OTHER thing that can be wrong with a product
//! code — that the caller named one at all, for usage it reports under agreements
//! ([`UNSUPPORTED_PRODUCT_CODE_MESSAGE`]). It is worded here beside the first so the two
//! stay one decision: a request on the license integration is refused for the member, before
//! any code is looked up, and only a request that identifies its product BY the code reaches
//! the catalog.

use super::{ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState as MeteringState, Product};
use crate::ops::types::InvalidProductCodeException;

impl MeteringState {
    /// The published product a `ProductCode` names, or the refusal owed to a code this
    /// catalog does not hold: the one place the `InvalidProductCodeException` of this
    /// service is decided and worded.
    ///
    /// `InvalidProductCodeException` is thrown when "the product code passed does not
    /// match the product code used for publishing the product", so what the seller
    /// published is the whole of the decision — a code the catalog holds resolves to that
    /// product, and every other code is refused, whichever operation asked and whether the
    /// code came from the request's own member or from the licence its records named.
    ///
    /// No `#[must_use]`: a `Result` return already carries one, and this crate's clippy
    /// refuses the second (`clippy::double_must_use`).
    pub fn published_product(
        &self,
        product_code: &str,
    ) -> Result<&Product, InvalidProductCodeException> {
        self.products
            .get(product_code)
            .ok_or_else(|| InvalidProductCodeException {
                message: Some(invalid_product_code_message(product_code)),
            })
    }
}

/// What a caller whose request names a product no seller published here is told.
///
/// The one wording for the whole service, so the three operations that resolve a product
/// code cannot word their `InvalidProductCodeException` differently: the member that named
/// the product, the code it carried, and the verdict — including the EMPTY code, which the
/// member's shape admits and which `RegisterUsage` carries this far, where it names no
/// published product like any other code this catalog does not hold.
#[must_use]
pub fn invalid_product_code_message(product_code: &str) -> String {
    format!("ProductCode: {product_code} is invalid")
}

/// What a caller that named a `ProductCode` for usage it reports under agreements is told.
///
/// The other sentence of this error class, and the only one of the two that is wholly fixed:
/// it names no value because nothing about the submitted code is what was rejected — the
/// member itself is the one the license integration does not take.
/// `BatchMeterUsageRequest$ProductCode` is explicit about that: "For new integrations using
/// `LicenseArn` (Concurrent Agreements), do NOT include `ProductCode` at the request level.
/// The `LicenseArn` in each `UsageRecord` identifies both the product and the specific
/// agreement." So the remedy the sentence states — drop the code, keep the ARNs — is the
/// whole of what the caller is told, whichever code it sent.
pub const UNSUPPORTED_PRODUCT_CODE_MESSAGE: &str =
    "ProductCode is not supported for this product. Provide LicenseArn and retry";

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use bytes::Bytes;
    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    use super::{invalid_product_code_message, MeteringState};
    use crate::state::{Product, PublicKeyEntry};

    /// The dimension the published product of this module's store accepts.
    const DIMENSION: &str = "Users";
    /// The public-key version that product is published with, so `RegisterUsage` reaches
    /// the catalog lookup and then succeeds for it.
    const KEY_VERSION: i32 = 1;

    /// The product this store holds — every other code in the rows below is one nobody
    /// published.
    const PUBLISHED_PRODUCT: &str = "7xkh1qv0ab2cd3ef4gh5ij6kl";

    /// The account the caller's credentials belong to: the buyer every row meters for.
    fn caller_account() -> String {
        ::engine::emulator_account_id().to_string()
    }

    /// One `ProductCode` a request may carry, and whether the catalog holds it.
    struct Row {
        case: &'static str,
        product_code: String,
        published: bool,
    }

    /// The codes the three operations are driven with. The rows differ along what the
    /// lookup generalises over: whether the catalog holds the code, and the FORM of a code
    /// it does not hold — the usual 25-character form, the published code in another case,
    /// a code spelling every punctuation character `ProductCode`'s
    /// `^[-a-zA-Z0-9/=:_.@]*$` pattern allows, and a code at that member's `@length`
    /// maximum of 255 (`smithy_query(query="shape", shape="ProductCode")`).
    fn rows() -> Vec<Row> {
        vec![
            Row {
                case: "the code the seller published",
                product_code: PUBLISHED_PRODUCT.to_string(),
                published: true,
            },
            Row {
                case: "a code nobody published",
                product_code: "2wk6r4xq7mlfeab3cd4ef5gh6".to_string(),
                published: false,
            },
            Row {
                case: "the published code in another case",
                product_code: PUBLISHED_PRODUCT.to_uppercase(),
                published: false,
            },
            Row {
                case: "a code spelling every punctuation the pattern allows",
                product_code: "-prod/code=1:2_3.4@5".to_string(),
                published: false,
            },
            Row {
                case: "a code at the modelled maximum length",
                product_code: "z".repeat(255),
                published: false,
            },
        ]
    }

    /// A router serving this one service over an engine holding the published product.
    fn seeded() -> MultiServiceRouter {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        {
            let state = engine.state::<MeteringState>();
            let mut state = state.lock();
            let mut public_key_versions = BTreeMap::new();
            public_key_versions.insert(
                KEY_VERSION,
                PublicKeyEntry {
                    rotation_timestamp: SystemTime::now() + Duration::from_secs(90 * 24 * 3600),
                },
            );
            state.products.insert(
                PUBLISHED_PRODUCT.to_string(),
                Product {
                    dimensions: [DIMENSION.to_string()].into_iter().collect(),
                    entitled_customers: [caller_account()].into_iter().collect(),
                    public_key_versions,
                },
            );
        }

        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// Call one operation over the wire, signed as software running on a supported compute
    /// platform (the metering operations are served only to such a caller).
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
            .header("x-amz-target", format!("AWSMPMeteringService.{operation}"))
            .header(
                "x-amz-security-token",
                "IQoJb3JpZ2luX2VjEXAMPLEPLATFORMROLESESSION",
            )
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

    /// The error code of a refusal, as the awsJson error channel spells it.
    fn error_code(body: &Value) -> &str {
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
    }

    /// The sentence a refusal carries.
    fn error_message(body: &Value) -> &str {
        body.get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// Every operation that resolves a product code reaches the SAME lookup: it serves a
    /// code the catalog holds and refuses every other one with the same error and the same
    /// sentence.
    #[tokio::test]
    async fn every_operation_resolves_a_product_code_through_one_lookup() {
        let router = seeded();
        // Inside both operations' reported-usage windows, and in the units an awsJson
        // timestamp travels in.
        let timestamp = crate::state::now_epoch_secs() - 60;

        for row in rows() {
            let case = row.case;
            let code = row.product_code.as_str();
            let requests: [(&str, Value); 3] = [
                (
                    "MeterUsage",
                    json!({
                        "ProductCode": code,
                        "UsageDimension": DIMENSION,
                        "UsageQuantity": 3,
                        "Timestamp": timestamp,
                    }),
                ),
                (
                    "RegisterUsage",
                    json!({
                        "ProductCode": code,
                        "PublicKeyVersion": KEY_VERSION,
                        "Nonce": case,
                    }),
                ),
                (
                    "BatchMeterUsage",
                    json!({
                        "ProductCode": code,
                        "UsageRecords": [{
                            "Timestamp": timestamp,
                            "CustomerAWSAccountId": caller_account(),
                            "Dimension": DIMENSION,
                            "Quantity": 3,
                        }],
                    }),
                ),
            ];

            for (operation, body) in &requests {
                let (status, answered) = call(&router, operation, body).await;
                if row.published {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: expected {operation} to serve a published code, got {status}: {answered}"
                    );
                    continue;
                }
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400 from {operation}, got {status}: {answered}"
                );
                assert!(
                    error_code(&answered).contains("InvalidProductCodeException"),
                    "case {case:?}: expected InvalidProductCodeException from {operation}, got {}",
                    error_code(&answered)
                );
                let expected = format!("ProductCode: {code} is invalid");
                assert_eq!(
                    error_message(&answered),
                    expected,
                    "case {case:?}: expected {operation} to refuse with {expected:?}, got {:?}",
                    error_message(&answered)
                );
            }
        }
    }

    /// The accessor behind those refusals, read directly: a code the catalog holds resolves
    /// to the product the seller published, and every other code carries the service's one
    /// sentence.
    #[test]
    fn the_catalog_resolves_only_the_codes_it_holds() {
        let mut state = MeteringState::default();
        state.products.insert(
            PUBLISHED_PRODUCT.to_string(),
            Product {
                dimensions: [DIMENSION.to_string()].into_iter().collect(),
                entitled_customers: BTreeSet::new(),
                public_key_versions: BTreeMap::new(),
            },
        );

        for row in rows() {
            let case = row.case;
            let code = row.product_code.as_str();
            let resolved = state.published_product(code);
            assert_eq!(
                resolved.is_ok(),
                row.published,
                "case {case:?}: expected the catalog to resolve == {}, got {resolved:?}",
                row.published
            );
            match resolved {
                Ok(product) => assert!(
                    product.dimensions.contains(DIMENSION),
                    "case {case:?}: expected the published product, got {product:?}"
                ),
                Err(refusal) => assert_eq!(
                    refusal.message.as_deref(),
                    Some(invalid_product_code_message(code).as_str()),
                    "case {case:?}: expected the one product-code sentence, got {refusal:?}"
                ),
            }
        }
    }
}
