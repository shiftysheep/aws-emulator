// SPDX-License-Identifier: CC0-1.0

//! Whether a published product entitles the buyer a metering call names AT the instant it
//! meters, and what a buyer it does not entitle is told.
//!
//! One decision, reached from the same store by every operation that refuses an
//! unentitled buyer — `MeterUsage` and `RegisterUsage` with
//! `CustomerNotEntitledException`, `BatchMeterUsage` with the `CustomerNotSubscribed`
//! record status — so it lives here rather than in each of them: what counts as entitled
//! and the sentence the refusal carries are single-homed exactly like the neighbouring
//! [`super::invalid_product_code_message`], and neither can be changed in one handler
//! alone.
//!
//! Entitlement has a WHEN as well as a who. A buyer is entitled to a product because a
//! grant of that product to that buyer is in force: the `CustomerNotSubscribed` status is
//! owed when the buyer "does not have an active agreement or subscription with this
//! product" (`UsageRecordResult$Status`) and `CustomerNotEntitledException` when it "does
//! not have a valid subscription for the product", while the agreement itself states the
//! activation period usage must fall inside ("usage is within the license activation
//! period", `InvalidLicenseException`). So the product's published set says WHO holds a
//! grant and the granted licences this store holds for that pair say WHEN those grants are
//! in force — a buyer whose every grant for the product has run to its end date, or whose
//! only grant has not started yet, is not entitled at that instant, however the call names
//! the product.
//!
//! Who is entitled is read over the WHOLE pair of members a call names its buyer by
//! ([`super::CustomerIdentity`]), because a seller's set holds its buyers in either form.

use super::{
    ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState as MeteringState, CustomerIdentity,
    Product,
};
use crate::ops::types::CustomerNotEntitledException;

impl Product {
    /// Whether this product's seller published a grant of it to the buyer a request names —
    /// true when ANY form the request names its buyer by is a form the published set holds.
    ///
    /// This is the WHO of the decision alone. Whether such a grant is in force at the
    /// instant a call meters is [`MeteringState::entitles_at`], which is what a handler
    /// takes the whole decision through.
    #[must_use]
    pub fn entitles(&self, customer: CustomerIdentity<'_>) -> bool {
        customer.in_set(&self.entitled_customers)
    }

    /// The refusal this product owes a caller it published no grant for, and `None` for a
    /// caller it did.
    ///
    /// The WHO half of [`MeteringState::entitlement_refusal_at`], which is what every
    /// handler calls: a grant outside its activation period is refused there, with this
    /// same sentence.
    #[must_use]
    pub fn entitlement_refusal(
        &self,
        customer: CustomerIdentity<'_>,
        product_code: &str,
    ) -> Option<CustomerNotEntitledException> {
        if self.entitles(customer) {
            return None;
        }
        Some(not_entitled(customer, product_code))
    }
}

impl MeteringState {
    /// Whether a grant of `product_code` to `customer` is in force for usage at `at_secs`:
    /// the buyer holds a published grant of the product AND an activation period of one of
    /// those grants covers that instant.
    ///
    /// The one entitlement predicate of this service, so a call naming the product by
    /// `ProductCode` and a record naming the buyer's agreement by `LicenseArn` cannot
    /// answer two different things about the same stored grant.
    #[must_use]
    pub fn entitles_at(
        &self,
        product_code: &str,
        customer: CustomerIdentity<'_>,
        at_secs: i64,
    ) -> bool {
        self.products
            .get(product_code)
            .is_some_and(|product| product.entitles(customer))
            && self.grant_in_force_at(product_code, customer, at_secs)
    }

    /// The refusal a metering call for `customer` against `product_code` at `at_secs` is
    /// owed, and `None` for one it is not: the one place the `CustomerNotEntitledException`
    /// of this service is decided and worded.
    ///
    /// `CustomerNotEntitledException` is "thrown when the customer does not have a valid
    /// subscription for the product", so the sentence names the two things that decided it:
    /// the buyer, as the request named it, and the product code the request carried.
    #[must_use]
    pub fn entitlement_refusal_at(
        &self,
        product_code: &str,
        customer: CustomerIdentity<'_>,
        at_secs: i64,
    ) -> Option<CustomerNotEntitledException> {
        (!self.entitles_at(product_code, customer, at_secs))
            .then(|| not_entitled(customer, product_code))
    }

    /// Whether an activation period of the grants this store holds of `product_code` to
    /// `customer` covers `at_secs`.
    ///
    /// A buyer may hold several grants of one product (Concurrent Agreements), so ANY of
    /// them covering the instant is enough — and a grant this store records no licence for
    /// carries no activation period to fall outside of, which is what a product published
    /// with its entitled buyers but without their licences means.
    fn grant_in_force_at(
        &self,
        product_code: &str,
        customer: CustomerIdentity<'_>,
        at_secs: i64,
    ) -> bool {
        let mut recorded = false;
        for license in self.licenses.values() {
            if license.product_code != product_code || !license.names_customer(customer) {
                continue;
            }
            if license.active_at(at_secs) {
                return true;
            }
            recorded = true;
        }
        !recorded
    }
}

/// The `CustomerNotEntitledException` a buyer the named product does not entitle is owed,
/// worded once for the whole service.
fn not_entitled(
    customer: CustomerIdentity<'_>,
    product_code: &str,
) -> CustomerNotEntitledException {
    CustomerNotEntitledException {
        message: Some(not_entitled_message(
            customer.named_form().unwrap_or_default(),
            product_code,
        )),
    }
}

/// What a caller the named product does not entitle is told.
///
/// The one wording for the whole service, so the operations that resolve a product code
/// cannot word their `CustomerNotEntitledException` differently: the buyer, the product it
/// is not subscribed to, and the verdict.
#[must_use]
pub fn not_entitled_message(customer: &str, product_code: &str) -> String {
    format!("Customer {customer} does not have a valid subscription for product {product_code}")
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use bytes::Bytes;
    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    use super::{CustomerIdentity, Product};
    use crate::state::{
        publish_license_grants,
        ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState as MeteringState, PublicKeyEntry,
        PublishedGrant,
    };

    /// A buyer named by `CustomerIdentifier` (the legacy form).
    const BUYER_BY_IDENTIFIER: &str = "Lp8TgKBdc2w";
    /// A buyer named by `CustomerAWSAccountId` (digits only, as the member's `^[0-9]+$`
    /// pattern requires).
    const BUYER_BY_ACCOUNT: &str = "315241236658";

    /// The dimension every product in this module's store is published with.
    const DIMENSION: &str = "Users";
    /// The public-key version every product in this module's store is published with, so
    /// `RegisterUsage` reaches the entitlement decision rather than stopping before it.
    const KEY_VERSION: i32 = 1;

    /// The account the caller's credentials belong to: the buyer `MeterUsage` and
    /// `RegisterUsage` meter against.
    fn caller_account() -> String {
        ::engine::emulator_account_id().to_string()
    }

    /// One published product, and whether its seller entitled the caller.
    struct Row {
        case: &'static str,
        product_code: &'static str,
        /// The buyers the seller published the product for.
        entitled: &'static [&'static str],
        /// Whether those buyers include the caller.
        entitles_caller: bool,
    }

    /// The products both operations are driven against. The rows differ along what the
    /// entitlement rule generalises over: the product code, and whether the published set
    /// holds the caller, nobody at all, or only other buyers.
    fn rows() -> Vec<Row> {
        vec![
            Row {
                case: "a product published for this caller",
                product_code: "7xkh1qv0ab2cd3ef4gh5ij6kl",
                entitled: &[],
                entitles_caller: true,
            },
            Row {
                case: "a product published for nobody",
                product_code: "zz9plural-z-alpha",
                entitled: &[],
                entitles_caller: false,
            },
            Row {
                case: "a product published for other buyers only",
                product_code: "prod-2wk6r4xq7mlfe",
                entitled: &[BUYER_BY_IDENTIFIER, BUYER_BY_ACCOUNT],
                entitles_caller: false,
            },
        ]
    }

    /// A router serving this one service over an engine holding the rows' products.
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
            for row in rows() {
                let mut entitled_customers: BTreeSet<String> =
                    row.entitled.iter().map(|b| (*b).to_string()).collect();
                if row.entitles_caller {
                    entitled_customers.insert(caller_account());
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
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// Call one operation over the wire, signed as software running on a supported compute
    /// platform (the temporary credential both operations require presents a security
    /// token beside the key id).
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

    /// Now, as whole epoch seconds — the units an awsJson timestamp goes on the wire in.
    fn now_secs() -> i64 {
        crate::state::now_epoch_secs()
    }

    /// Both operations that take this decision read it from the SAME product record and
    /// refuse a buyer the seller did not entitle with the same code and the same sentence.
    #[tokio::test]
    async fn both_metering_operations_refuse_an_unentitled_buyer_alike() {
        let router = seeded();

        for row in rows() {
            let case = row.case;
            let meter = json!({
                "ProductCode": row.product_code,
                "UsageDimension": DIMENSION,
                "UsageQuantity": 7,
                "Timestamp": now_secs(),
            });
            let register = json!({
                "ProductCode": row.product_code,
                "PublicKeyVersion": KEY_VERSION,
                "Nonce": case,
            });

            let (meter_status, meter_body) = call(&router, "MeterUsage", &meter).await;
            let (register_status, register_body) = call(&router, "RegisterUsage", &register).await;

            if row.entitles_caller {
                assert_eq!(
                    meter_status, 200,
                    "case {case:?}: expected MeterUsage to meter for an entitled buyer, got {meter_status}: {meter_body}"
                );
                assert!(
                    meter_body.get("MeteringRecordId").and_then(Value::as_str).is_some_and(|id| !id.is_empty()),
                    "case {case:?}: expected a MeteringRecordId, got {meter_body}"
                );
                assert_eq!(
                    register_status, 200,
                    "case {case:?}: expected RegisterUsage to register an entitled buyer, got {register_status}: {register_body}"
                );
                assert!(
                    register_body.get("Signature").and_then(Value::as_str).is_some_and(|signature| !signature.is_empty()),
                    "case {case:?}: expected a Signature, got {register_body}"
                );
                continue;
            }

            // The sentence a caller the product does not entitle is told, with the buyer and
            // the product code taken from the request and the store.
            let expected = format!(
                "Customer {} does not have a valid subscription for product {}",
                caller_account(),
                row.product_code
            );
            for (operation, status, body) in [
                ("MeterUsage", meter_status, &meter_body),
                ("RegisterUsage", register_status, &register_body),
            ] {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400 from {operation}, got {status}: {body}"
                );
                let code = body
                    .get("__type")
                    .and_then(Value::as_str)
                    .unwrap_or("<no __type>");
                assert!(
                    code.contains("CustomerNotEntitledException"),
                    "case {case:?}: expected CustomerNotEntitledException from {operation}, got {code}"
                );
                let message = body
                    .get("message")
                    .or_else(|| body.get("Message"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected {operation} to refuse with {expected:?}, got {message:?}"
                );
            }
        }
    }

    /// The predicate behind that refusal, over the forms a call names its buyer by: a
    /// seller's set holds its buyers in either form, so either form names the buyer.
    #[test]
    fn a_product_entitles_a_buyer_named_in_either_form() {
        let product = Product {
            dimensions: [DIMENSION.to_string()].into_iter().collect(),
            entitled_customers: [BUYER_BY_IDENTIFIER.to_string(), BUYER_BY_ACCOUNT.to_string()]
                .into_iter()
                .collect(),
            public_key_versions: BTreeMap::new(),
        };

        // The rows differ along which form the call named its buyer by.
        let rows: &[(&str, Option<&str>, Option<&str>, bool)] = &[
            (
                "the legacy identifier alone",
                Some(BUYER_BY_IDENTIFIER),
                None,
                true,
            ),
            ("the account id alone", None, Some(BUYER_BY_ACCOUNT), true),
            (
                "both forms of the same buyer",
                Some(BUYER_BY_IDENTIFIER),
                Some(BUYER_BY_ACCOUNT),
                true,
            ),
            (
                "one entitled form beside an unpublished one",
                Some("Qb2rXy9"),
                Some(BUYER_BY_ACCOUNT),
                true,
            ),
            (
                "neither form published",
                Some("Qb2rXy9"),
                Some("991112223334"),
                false,
            ),
            ("no buyer named at all", None, None, false),
        ];

        for (case, identifier, account_id, entitled) in rows {
            let customer = CustomerIdentity::new(*identifier, *account_id);
            assert_eq!(
                product.entitles(customer),
                *entitled,
                "case {case:?}: expected entitles == {entitled}, got {:?} for {customer:?}",
                product.entitles(customer)
            );
            let refusal = product.entitlement_refusal(customer, "7xkh1qv0ab2cd3ef4gh5ij6kl");
            assert_eq!(
                refusal.is_none(),
                *entitled,
                "case {case:?}: a refusal is owed exactly to a buyer the product does not entitle, got {refusal:?}"
            );
            if let Some(refusal) = refusal {
                // The sentence names the buyer the call named and the product code it
                // carried.
                let expected = format!(
                    "Customer {} does not have a valid subscription for product {}",
                    customer.named_form().unwrap_or_default(),
                    "7xkh1qv0ab2cd3ef4gh5ij6kl"
                );
                assert_eq!(
                    refusal.message.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: expected the refusal to carry {expected:?}, got {refusal:?}"
                );
            }
        }
    }

    /// A day, in seconds — the unit the activation periods below are spelled in.
    const DAY: i64 = 24 * 3600;

    /// The second dimension every grant below publishes, so the product-code-named
    /// `BatchMeterUsage` record of a row shares no de-duplication key with its `MeterUsage`
    /// call and each answer is the entitlement decision alone.
    const BATCH_DIMENSION: &str = "Hosts";

    /// One grant's activation period, as offsets in seconds from the instant the metering
    /// calls below report their usage at.
    struct Period {
        /// When the period begins, relative to the usage instant.
        from: i64,
        /// When it ends, relative to the usage instant; `None` for a grant with no end.
        until: Option<i64>,
        /// Whether this one grant's period covers the usage instant.
        covers: bool,
    }

    /// One published product, the grants its buyer holds of it, and whether the buyer may
    /// be metered for it at the usage instant.
    struct WindowRow {
        case: &'static str,
        product_code: &'static str,
        periods: Vec<Period>,
        /// Whether a grant of the product to the buyer is in force at the usage instant.
        entitled: bool,
    }

    impl WindowRow {
        /// The `LicenseArn` the row's `index`th grant is granted under.
        fn license_arn(&self, index: usize) -> String {
            format!(
                "arn:aws:license-manager::315241236658:license:l-{}-{index}",
                self.product_code
            )
        }

        /// The grants this row publishes, with every period placed around `usage_secs`.
        fn grants(&self, usage_secs: i64) -> Vec<PublishedGrant> {
            self.periods
                .iter()
                .enumerate()
                .map(|(index, period)| PublishedGrant {
                    product_code: self.product_code.to_string(),
                    dimensions: vec![DIMENSION.to_string(), BATCH_DIMENSION.to_string()],
                    customer_identifier: String::new(),
                    customer_aws_account_id: caller_account(),
                    license_arn: self.license_arn(index),
                    agreement_id: String::new(),
                    registration_token: String::new(),
                    registration_token_expires_at: None,
                    active_from_secs: usage_secs + period.from,
                    active_until_secs: period.until.map(|until| usage_secs + until),
                })
                .collect()
        }
    }

    /// The grants the activation-period rule is driven over. The rows differ along what the
    /// rule generalises over: where the period lies relative to the usage instant (around
    /// it, already ended, not yet begun), each published bound and one second past it, and
    /// how many grants of the product the buyer holds.
    fn window_rows() -> Vec<WindowRow> {
        vec![
            WindowRow {
                case: "an open-ended grant that started a month ago",
                product_code: "7xkh1qv0ab2cd3ef4gh5ij6kl",
                periods: vec![Period {
                    from: -30 * DAY,
                    until: None,
                    covers: true,
                }],
                entitled: true,
            },
            WindowRow {
                case: "a grant that ran to its end date two days ago",
                product_code: "prod-2wk6r4xq7mlfe",
                periods: vec![Period {
                    from: -60 * DAY,
                    until: Some(-2 * DAY),
                    covers: false,
                }],
                entitled: false,
            },
            WindowRow {
                case: "a grant that has not started yet",
                product_code: "prod-emulatorsaas",
                periods: vec![Period {
                    from: 7 * DAY,
                    until: None,
                    covers: false,
                }],
                entitled: false,
            },
            WindowRow {
                case: "a grant whose last instant is the usage instant",
                product_code: "prod-emulatorami",
                periods: vec![Period {
                    from: -DAY,
                    until: Some(0),
                    covers: true,
                }],
                entitled: true,
            },
            WindowRow {
                case: "a grant whose first instant is the usage instant",
                product_code: "prod-emulatorcontainer",
                periods: vec![Period {
                    from: 0,
                    until: None,
                    covers: true,
                }],
                entitled: true,
            },
            WindowRow {
                case: "a grant that ended one second before the usage instant",
                product_code: "zz9plural-z-alpha",
                periods: vec![Period {
                    from: -DAY,
                    until: Some(-1),
                    covers: false,
                }],
                entitled: false,
            },
            WindowRow {
                case: "a grant that starts one second after the usage instant",
                product_code: "prod-lk3mn5pq7rs9t",
                periods: vec![Period {
                    from: 1,
                    until: None,
                    covers: false,
                }],
                entitled: false,
            },
            WindowRow {
                case: "two grants, one ended and one still open",
                product_code: "prod-renewed4u8v2w",
                periods: vec![
                    Period {
                        from: -90 * DAY,
                        until: Some(-10 * DAY),
                        covers: false,
                    },
                    Period {
                        from: -10 * DAY,
                        until: None,
                        covers: true,
                    },
                ],
                entitled: true,
            },
            WindowRow {
                case: "two grants, one ended and the next not started",
                product_code: "prod-gap9x8y7z6a5b",
                periods: vec![
                    Period {
                        from: -90 * DAY,
                        until: Some(-10 * DAY),
                        covers: false,
                    },
                    Period {
                        from: 10 * DAY,
                        until: None,
                        covers: false,
                    },
                ],
                entitled: false,
            },
        ]
    }

    /// A router serving this one service over an engine the rows' grants were PUBLISHED
    /// into, through the same seam the service holding the agreement publishes them with —
    /// so the entitled set under test is the one a publication wrote.
    fn published(rows: &[WindowRow], usage_secs: i64) -> MultiServiceRouter {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let grants: Vec<PublishedGrant> = rows
            .iter()
            .flat_map(|row| row.grants(usage_secs))
            .collect();
        let licenses: BTreeSet<String> = grants
            .iter()
            .map(|grant| grant.license_arn.clone())
            .collect();
        let taken = publish_license_grants(&*engine, &licenses, grants.clone());
        assert_eq!(
            taken,
            Some(grants.len()),
            "publishing every grant must store every grant, got {taken:?}"
        );

        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// The `Status` and `MeteringRecordId` the first record of a `BatchMeterUsage` answer
    /// carries.
    fn first_result(body: &Value) -> (String, Option<String>) {
        let result = &body["Results"][0];
        (
            result
                .get("Status")
                .and_then(Value::as_str)
                .unwrap_or("<no Status>")
                .to_string(),
            result
                .get("MeteringRecordId")
                .and_then(Value::as_str)
                .map(ToString::to_string),
        )
    }

    /// A buyer may be metered for a product only while a grant of that product to it is in
    /// force: a grant that ran to its end date, or that has not started, entitles nobody at
    /// the instant the usage is reported at, whichever member names the product.
    #[tokio::test]
    async fn a_grant_entitles_its_buyer_only_inside_its_activation_period() {
        // One instant inside the backdating window both operations accept, placed once so
        // every row's period is laid out around the SAME instant the calls report.
        let usage_secs = now_secs() - 60;
        let rows = window_rows();
        let router = published(&rows, usage_secs);
        let buyer = caller_account();

        for row in &rows {
            let case = row.case;
            let meter = json!({
                "ProductCode": row.product_code,
                "UsageDimension": DIMENSION,
                "UsageQuantity": 1,
                "Timestamp": usage_secs,
            });
            let batch = json!({
                "ProductCode": row.product_code,
                "UsageRecords": [{
                    "Timestamp": usage_secs,
                    "CustomerAWSAccountId": buyer,
                    "Dimension": BATCH_DIMENSION,
                    "Quantity": 1,
                }],
            });

            let (meter_status, meter_body) = call(&router, "MeterUsage", &meter).await;
            let (batch_status, batch_body) = call(&router, "BatchMeterUsage", &batch).await;
            assert_eq!(
                batch_status, 200,
                "case {case:?}: BatchMeterUsage answers per record, got {batch_status}: {batch_body}"
            );
            let (status, record_id) = first_result(&batch_body);

            if row.entitled {
                assert_eq!(
                    meter_status, 200,
                    "case {case:?}: expected MeterUsage to meter a buyer whose grant is in force, got {meter_status}: {meter_body}"
                );
                assert!(
                    meter_body
                        .get("MeteringRecordId")
                        .and_then(Value::as_str)
                        .is_some_and(|id| !id.is_empty()),
                    "case {case:?}: expected a MeteringRecordId, got {meter_body}"
                );
                assert_eq!(
                    status, "Success",
                    "case {case:?}: expected the record honored, got {status:?}: {batch_body}"
                );
                assert!(
                    record_id.as_deref().is_some_and(|id| !id.is_empty()),
                    "case {case:?}: expected the honored record to carry an id, got {record_id:?}"
                );
                continue;
            }

            // The sentence a buyer no grant of the product entitles at this instant is
            // told: the buyer as the request named it, and the product code it carried.
            let expected = format!(
                "Customer {buyer} does not have a valid subscription for product {}",
                row.product_code
            );
            assert_eq!(
                meter_status, 400,
                "case {case:?}: expected HTTP 400 from MeterUsage, got {meter_status}: {meter_body}"
            );
            let code = meter_body
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or("<no __type>");
            assert!(
                code.contains("CustomerNotEntitledException"),
                "case {case:?}: expected CustomerNotEntitledException from MeterUsage, got {code}"
            );
            let message = meter_body
                .get("message")
                .or_else(|| meter_body.get("Message"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected MeterUsage to refuse with {expected:?}, got {message:?}"
            );
            assert_eq!(
                status, "CustomerNotSubscribed",
                "case {case:?}: expected the record unhonored, got {status:?}: {batch_body}"
            );
            assert!(
                record_id.is_none(),
                "case {case:?}: an unhonored record is metered nowhere, got {record_id:?}"
            );
        }
    }

    /// The same stored grant answers the same thing whichever member a record identifies it
    /// by: a record naming the agreement by `LicenseArn` is honored exactly when that
    /// grant's activation period covers the instant it reports.
    #[tokio::test]
    async fn the_licence_named_path_reads_the_same_activation_period() {
        let usage_secs = now_secs() - 60;
        let rows = window_rows();
        let router = published(&rows, usage_secs);
        let buyer = caller_account();

        for row in &rows {
            for (index, period) in row.periods.iter().enumerate() {
                let case = format!("{} / grant {index}", row.case);
                let body = json!({
                    "UsageRecords": [{
                        "Timestamp": usage_secs,
                        "CustomerAWSAccountId": buyer,
                        "Dimension": DIMENSION,
                        "Quantity": 1,
                        "LicenseArn": row.license_arn(index),
                    }],
                });

                let (http_status, answer) = call(&router, "BatchMeterUsage", &body).await;
                if period.covers {
                    assert_eq!(
                        http_status, 200,
                        "case {case:?}: expected a grant in force to be metered, got {http_status}: {answer}"
                    );
                    let (status, record_id) = first_result(&answer);
                    assert_eq!(
                        status, "Success",
                        "case {case:?}: expected the record honored, got {status:?}: {answer}"
                    );
                    assert!(
                        record_id.as_deref().is_some_and(|id| !id.is_empty()),
                        "case {case:?}: expected the honored record to carry an id, got {record_id:?}"
                    );
                    continue;
                }
                assert_eq!(
                    http_status, 400,
                    "case {case:?}: expected a grant outside its period to be refused, got {http_status}: {answer}"
                );
                let code = answer
                    .get("__type")
                    .and_then(Value::as_str)
                    .unwrap_or("<no __type>");
                assert!(
                    code.contains("InvalidLicenseException"),
                    "case {case:?}: expected InvalidLicenseException, got {code}: {answer}"
                );
            }
        }
    }
}
