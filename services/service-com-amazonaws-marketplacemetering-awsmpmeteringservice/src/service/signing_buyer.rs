// SPDX-License-Identifier: CC0-1.0

//! WHO a signed metering call meters for, and which of a buyer's two customer forms names
//! that buyer.
//!
//! The two operations served only to software running inside the buyer's own compute
//! ([`super::caller_platform`]) are signed by the buyer's own credentials, so what they
//! report is metered against the CALLER's account: the one canonical account this emulator
//! vends. Such a call carries no legacy `CustomerIdentifier` of its own — that form
//! "represents an individual buyer in your application", which only a record submitted FOR
//! a buyer can name — so the buyer of a signed call is named by the account-id form alone
//! and the legacy form of its identity carries nothing.
//!
//! That is ONE reading feeding the same decisions in both handlers: the entitlement verdict
//! ([`crate::state::ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::entitlement_refusal_at`]),
//! the ledger's de-duplication index, and the buyer a written ledger record names. So it
//! lives here and nowhere else, exactly like the pairing of the two forms it produces
//! ([`crate::state::CustomerIdentity`]) and the verdict it feeds: spelled once per handler,
//! one of them could come to name its buyer by both forms and the two operations would then
//! disagree about whose usage the ledger holds.

use crate::state::CustomerIdentity;

/// The buyer a signed metering call meters for, holding the account id its
/// [`CustomerIdentity`] is read over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SigningBuyer {
    account_id: String,
}

impl SigningBuyer {
    /// The buyer whose credentials signed the call being served.
    #[must_use]
    pub fn of_this_call() -> Self {
        Self {
            account_id: ::engine::emulator_account_id().to_string(),
        }
    }

    /// The caller's AWS account id — the value a registration's token names its customer
    /// by, and the one form the identity below carries.
    #[must_use]
    pub fn account_id(&self) -> &str {
        &self.account_id
    }

    /// The identity every decision about whose usage a signed call reports is taken over:
    /// the account-id form, with the legacy form empty.
    #[must_use]
    pub fn identity(&self) -> CustomerIdentity<'_> {
        CustomerIdentity::new(None, Some(&self.account_id))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use bytes::Bytes;
    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    use super::SigningBuyer;
    use crate::state::{
        ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState as MeteringState, Product,
        PublicKeyEntry,
    };

    /// The dimension every product in this module's store is published with.
    const DIMENSION: &str = "Users";
    /// The public-key version every product here is published with, so `RegisterUsage`
    /// reaches the decision this reading feeds rather than stopping before it.
    const KEY_VERSION: i32 = 1;
    /// The security token a caller signing with the compute platform's own role presents,
    /// which both operations require.
    const PLATFORM_SECURITY_TOKEN: &str = "IQoJb3JpZ2luX2VjEXAMPLEPLATFORMROLESESSION";

    /// One product, and the buyers its seller published it for.
    struct Row {
        case: &'static str,
        product_code: &'static str,
        /// The buyers the seller entitled, beside the caller's own account where
        /// `entitles_caller`.
        entitled: &'static [&'static str],
        /// Whether that set holds the account the caller's credentials belong to.
        entitles_caller: bool,
    }

    /// The products both operations are driven against. The rows differ along what the
    /// buyer of a signed call is read against: a set holding the caller's account, a set
    /// holding other buyers in EITHER customer form (a legacy identifier and another
    /// account id), and a set holding nobody at all.
    fn rows() -> Vec<Row> {
        vec![
            Row {
                case: "a product the seller entitled this caller for",
                product_code: "8ndq2wk6r4xq7mlfe1ab2cd3e",
                entitled: &[],
                entitles_caller: true,
            },
            Row {
                case: "a product entitled for other buyers in either form",
                product_code: "prod-4gh5ij6kl7mn8op9q",
                entitled: &["Lp8TgKBdc2w", "315241236658"],
                entitles_caller: false,
            },
            Row {
                case: "a product entitled for nobody",
                product_code: "zz9plural-z-alpha",
                entitled: &[],
                entitles_caller: false,
            },
        ]
    }

    /// A router serving this one service over an engine holding the rows' products, beside
    /// the engine itself so the store can be read back.
    fn seeded() -> (MultiServiceRouter, Arc<::engine::InMemoryEngine>) {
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
            for row in rows() {
                let mut entitled_customers: BTreeSet<String> =
                    row.entitled.iter().map(|buyer| (*buyer).to_string()).collect();
                if row.entitles_caller {
                    entitled_customers.insert(SigningBuyer::of_this_call().account_id().to_string());
                }
                state.products.insert(
                    row.product_code.to_string(),
                    Product {
                        dimensions: [DIMENSION.to_string()].into_iter().collect(),
                        entitled_customers,
                        public_key_versions: public_key_versions.clone(),
                    },
                );
            }
        }

        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        (router, engine)
    }

    /// Call one operation over the wire, signed as software running on a supported compute
    /// platform (such a credential presents a security token beside the key id).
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
            .header("x-amz-security-token", PLATFORM_SECURITY_TOKEN)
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

    /// The `sub` claim of an unsecured JWT — who the token was minted for.
    fn subject_of(signature: &str) -> String {
        let claims = signature
            .split('.')
            .nth(1)
            .expect("a JWT carries a claims segment");
        let decoded = ::service_common::jwt::decode_base64url(claims)
            .expect("the claims segment is base64url");
        let claims: Value =
            ::serde_json::from_slice(&decoded).expect("the claims segment holds JSON");
        claims
            .get("sub")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// Both operations whose caller signs as the buyer meter for the ONE buyer this reading
    /// names, in the one customer form it names it by: the same account id is what the
    /// registration's token is minted for, what the ledger record names its buyer by, and
    /// what a product that entitles nobody else refuses both calls about.
    #[tokio::test]
    async fn both_signed_metering_operations_meter_for_the_buyer_this_reading_names() {
        let (router, engine) = seeded();
        let buyer = SigningBuyer::of_this_call();
        let timestamp = crate::state::now_epoch_secs() - 60;

        for row in rows() {
            let case = row.case;
            let (meter_status, metered) = call(
                &router,
                "MeterUsage",
                &json!({
                    "ProductCode": row.product_code,
                    "UsageDimension": DIMENSION,
                    "UsageQuantity": 7,
                    "Timestamp": timestamp,
                }),
            )
            .await;
            let (register_status, registered) = call(
                &router,
                "RegisterUsage",
                &json!({
                    "ProductCode": row.product_code,
                    "PublicKeyVersion": KEY_VERSION,
                    "Nonce": case,
                }),
            )
            .await;

            if !row.entitles_caller {
                // Neither handler may name a buyer of its own: both are refused about the
                // account this reading names, in the one sentence the verdict carries —
                // "Exception thrown when the customer does not have a valid subscription for
                // the product" (`CustomerNotEntitledException`), naming the buyer and the
                // product code the request carried.
                let expected = format!(
                    "Customer {} does not have a valid subscription for product {}",
                    buyer.account_id(),
                    row.product_code
                );
                for (operation, status, body) in [
                    ("MeterUsage", meter_status, &metered),
                    ("RegisterUsage", register_status, &registered),
                ] {
                    assert_eq!(
                        status, 400,
                        "case {case:?}: expected HTTP 400 from {operation}, got {status}: {body}"
                    );
                    assert_eq!(
                        error_message(body),
                        expected,
                        "case {case:?}: expected {operation} to refuse with {expected:?}, got {:?}",
                        error_message(body)
                    );
                }
                continue;
            }

            assert_eq!(
                meter_status, 200,
                "case {case:?}: expected MeterUsage to meter for the signing buyer, got \
                 {meter_status}: {metered}"
            );
            assert_eq!(
                register_status, 200,
                "case {case:?}: expected RegisterUsage to register the signing buyer, got \
                 {register_status}: {registered}"
            );

            // What each handler WROTE for that buyer: the registration's token is minted for
            // the account id, and the ledger record names the same buyer by that form alone.
            let signature = registered
                .get("Signature")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: expected a Signature, got {registered}"));
            assert_eq!(
                subject_of(signature),
                buyer.account_id(),
                "case {case:?}: expected the registration to be minted for {:?}, got {:?}",
                buyer.account_id(),
                subject_of(signature)
            );

            let state = engine.state::<MeteringState>();
            let state = state.lock();
            let record = state
                .metering_records
                .iter()
                .find(|record| record.product_code == row.product_code)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected the ledger to hold the metered usage")
                });
            assert_eq!(
                record.customer(),
                buyer.identity(),
                "case {case:?}: expected the ledger record to name {:?}, got {:?}",
                buyer.identity(),
                record.customer()
            );
        }
    }

    /// A stored registration is read back only by the buyer it was made FOR. Every component
    /// of its key is a value the request carries, so what makes a stored entry this caller's
    /// registration — the one whose token it may read back, and whose startup checks a later
    /// call skips — is the buyer that token was minted over.
    ///
    /// The rows differ along what the judgement generalises over: the buyer asking (the one
    /// it was minted for, another account, a legacy identifier, nobody at all) and the key it
    /// is asked under.
    #[test]
    fn a_registration_is_read_back_only_for_the_buyer_it_was_minted_for() {
        let buyer = SigningBuyer::of_this_call();
        let key = (
            "8ndq2wk6r4xq7mlfe1ab2cd3e".to_string(),
            KEY_VERSION,
            "instance-1".to_string(),
        );
        let registered_at = SystemTime::now();
        let registration = crate::state::Registration {
            signature: crate::state::registration_signature(
                &key.0,
                key.1,
                &key.2,
                buyer.account_id(),
                crate::state::epoch_secs(registered_at),
            ),
            public_key_rotation_timestamp: registered_at,
            registered_at,
        };

        assert!(
            registration.minted_for(buyer.account_id(), &key),
            "expected the registration to be read back for {:?}, the buyer it was minted for",
            buyer.account_id()
        );
        for other in ["315241236658", "Lp8TgKBdc2w", ""] {
            assert!(
                !registration.minted_for(other, &key),
                "case {other:?}: expected a registration made for another buyer not to be read \
                 back"
            );
        }
        // The same buyer under a key naming another running software instance holds no
        // registration either.
        let other_instance = (key.0.clone(), key.1, "instance-2".to_string());
        assert!(
            !registration.minted_for(buyer.account_id(), &other_instance),
            "case {other_instance:?}: expected the registration of one instance not to answer \
             for another"
        );
    }

    /// The reading itself: the caller's account, named by the account-id form ALONE — the
    /// legacy `CustomerIdentifier` form of a signed call's buyer carries nothing, so the
    /// identity yields exactly one key for every index and set it is read over.
    #[test]
    fn the_signing_buyer_is_named_by_the_account_id_form_alone() {
        let buyer = SigningBuyer::of_this_call();
        let identity = buyer.identity();

        assert_eq!(
            identity.customer_aws_account_id,
            buyer.account_id(),
            "expected the account-id form to carry {:?}, got {:?}",
            buyer.account_id(),
            identity.customer_aws_account_id
        );
        assert_eq!(
            identity.customer_identifier, "",
            "expected the legacy form to carry nothing, got {:?}",
            identity.customer_identifier
        );
        assert_eq!(
            identity.forms().collect::<Vec<_>>(),
            vec![buyer.account_id()],
            "expected the one form to name this buyer, got {:?}",
            identity.forms().collect::<Vec<_>>()
        );
        assert!(
            identity.names(buyer.account_id()),
            "expected {identity:?} to name the caller's account"
        );
        assert!(
            !identity.names_nobody(),
            "expected {identity:?} to name a buyer"
        );
        assert_eq!(
            identity.named_form(),
            Some(buyer.account_id()),
            "expected a sentence about this buyer to name it by its account id, got {:?}",
            identity.named_form()
        );
    }
}
