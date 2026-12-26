// SPDX-License-Identifier: CC0-1.0

//! The forms a publication leaves a product entitling, read back through the operations
//! that take the entitlement decision.
//!
//! A buyer is named by the members of its customer PAIR that carry a value, and this
//! service pairs those two members in exactly one place. The publication seam writes a
//! product's entitled-customer set through that pairing and `MeterUsage` and
//! `BatchMeterUsage` read the set back through it, so a grant naming its buyer by either
//! member — or by both, or by neither — is written in the same forms a metering call looks
//! itself up by.
//!
//! A `#[path]` child of the `metering_loop` suite, driven through that suite's router and
//! helpers, for the reason stated where it is declared.

use super::*;

use service_com_amazonaws_marketplacemetering_awsmpmeteringservice::state::{
    publish_license_grants, PublishedGrant,
};

/// The product this test's publication publishes — no other suite seeds it, so what
/// entitles a buyer to it is the publication alone.
const GRANTED_PRODUCT: &str = "6mq8w2nd0pl4kx9ry3tzb5uvc";
/// A second published product, granted to another buyer only: the caller meters against
/// it to show the refusal is read from the published set rather than from the request.
const PRODUCT_OF_ANOTHER_BUYER: &str = "4jd7s1pq9wz0xk5mn2bv6cr8t";

/// A buyer whose grant names its AWS account id alone (digits only, as
/// `CustomerAWSAccountId`'s `^[0-9]+$` pattern requires).
const GRANTED_ACCOUNT: &str = "502119344761";
/// A buyer whose grant names its legacy `CustomerIdentifier` alone.
const GRANTED_IDENTIFIER: &str = "Tn6kQw2pRa";
/// The legacy identifier of a buyer whose grant names BOTH of its forms.
const GRANTED_BOTH_IDENTIFIER: &str = "Yh3vLs8mDe";
/// The account id of that same buyer.
const GRANTED_BOTH_ACCOUNT: &str = "771300284516";

/// A grant of `GRANTED_PRODUCT` to the buyer the two members name, over an activation
/// period that is in force now.
fn granted(
    license_arn: &str,
    product_code: &str,
    customer_identifier: &str,
    customer_aws_account_id: &str,
    now: i64,
) -> PublishedGrant {
    PublishedGrant {
        product_code: product_code.to_string(),
        dimensions: DIMENSIONS.iter().map(|d| (*d).to_string()).collect(),
        customer_identifier: customer_identifier.to_string(),
        customer_aws_account_id: customer_aws_account_id.to_string(),
        license_arn: license_arn.to_string(),
        agreement_id: String::new(),
        registration_token: String::new(),
        registration_token_expires_at: None,
        active_from_secs: now - 30 * DAY,
        active_until_secs: None,
    }
}

/// The grants this test publishes: one per way a grant can name its buyer.
fn grants(now: i64) -> Vec<PublishedGrant> {
    vec![
        // The account id alone.
        granted(
            "arn:aws:license-manager::502119344761:license:l-11aa22bb33cc44dd55ee66ff77889900",
            GRANTED_PRODUCT,
            "",
            GRANTED_ACCOUNT,
            now,
        ),
        // The legacy identifier alone.
        granted(
            "arn:aws:license-manager::502119344761:license:l-22bb33cc44dd55ee66ff778899001122",
            GRANTED_PRODUCT,
            GRANTED_IDENTIFIER,
            "",
            now,
        ),
        // Both forms of one buyer.
        granted(
            "arn:aws:license-manager::771300284516:license:l-33cc44dd55ee66ff7788990011223344",
            GRANTED_PRODUCT,
            GRANTED_BOTH_IDENTIFIER,
            GRANTED_BOTH_ACCOUNT,
            now,
        ),
        // Neither form: a grant that names nobody entitles nobody, and puts no empty
        // form in the published set.
        granted(
            "arn:aws:license-manager::771300284516:license:l-44dd55ee66ff778899001122334455aa",
            GRANTED_PRODUCT,
            "",
            "",
            now,
        ),
        // The caller's own account, which is the buyer `MeterUsage` meters for.
        granted(
            "arn:aws:license-manager::771300284516:license:l-55ee66ff778899001122334455aabbcc",
            GRANTED_PRODUCT,
            "",
            &caller_account(),
            now,
        ),
        // The second product, granted to another buyer only.
        granted(
            "arn:aws:license-manager::502119344761:license:l-66ff778899001122334455aabbccddee",
            PRODUCT_OF_ANOTHER_BUYER,
            GRANTED_IDENTIFIER,
            GRANTED_ACCOUNT,
            now,
        ),
    ]
}

/// The buyers a publication leaves a product entitling are the forms that NAME those
/// buyers — every member a grant carries, and nothing for a member it leaves empty — and
/// both metering operations resolve a call's buyer in exactly those forms.
///
/// The rows differ along which member the grant named its buyer by, which member the
/// metering call names it by, whether the two are the same buyer at all, and which
/// operation takes the decision.
#[tokio::test]
async fn a_publication_entitles_every_form_its_grants_name_their_buyers_by() {
    let (router, engine) = seeded();
    let now = now_secs();

    let grants = grants(now);
    let licenses: BTreeSet<String> = grants
        .iter()
        .map(|grant| grant.license_arn.clone())
        .collect();
    let published = publish_license_grants(&*engine, &licenses, grants.clone());
    assert_eq!(
        published,
        Some(grants.len()),
        "every grant must be published, got {published:?}"
    );

    // What the seam wrote: each non-empty member of each grant for the product, and
    // nothing for the grant that named nobody.
    {
        let state = engine.state::<MeteringState>();
        let state = state.lock();
        let product = state
            .products
            .get(GRANTED_PRODUCT)
            .expect("the publication published the product");
        let expected: BTreeSet<String> = [
            GRANTED_ACCOUNT.to_string(),
            GRANTED_IDENTIFIER.to_string(),
            GRANTED_BOTH_IDENTIFIER.to_string(),
            GRANTED_BOTH_ACCOUNT.to_string(),
            caller_account(),
        ]
        .into_iter()
        .collect();
        assert_eq!(
            product.entitled_customers, expected,
            "the published set holds every form the grants name their buyers by, got {:?}",
            product.entitled_customers
        );
    }

    // (case, the record's CustomerIdentifier, its CustomerAWSAccountId, the status the
    // ledger must answer)
    let rows: &[(&str, Option<&str>, Option<&str>, &str)] = &[
        (
            "granted by account id, a record naming that account id",
            None,
            Some(GRANTED_ACCOUNT),
            "Success",
        ),
        (
            "granted by account id, a record naming it beside an unrelated identifier",
            Some(UNENTITLED_IDENTIFIER),
            Some(GRANTED_ACCOUNT),
            "Success",
        ),
        (
            "granted by legacy identifier, a record naming that identifier",
            Some(GRANTED_IDENTIFIER),
            None,
            "Success",
        ),
        (
            "granted in both forms, a record naming the legacy identifier",
            Some(GRANTED_BOTH_IDENTIFIER),
            None,
            "Success",
        ),
        (
            "granted in both forms, a record naming the account id",
            None,
            Some(GRANTED_BOTH_ACCOUNT),
            "Success",
        ),
        (
            "granted in both forms, a record naming both",
            Some(GRANTED_BOTH_IDENTIFIER),
            Some(GRANTED_BOTH_ACCOUNT),
            "Success",
        ),
        (
            "a buyer no grant named, by account id",
            None,
            Some(UNENTITLED_ACCOUNT),
            "CustomerNotSubscribed",
        ),
        (
            "a buyer no grant named, by legacy identifier",
            Some(UNENTITLED_IDENTIFIER),
            None,
            "CustomerNotSubscribed",
        ),
        (
            "a buyer no grant named, in both forms",
            Some(UNENTITLED_IDENTIFIER),
            Some(UNENTITLED_ACCOUNT),
            "CustomerNotSubscribed",
        ),
    ];

    for (index, (case, identifier, account, status)) in rows.iter().enumerate() {
        // Its own reported second per row, so no row's record shares another's
        // de-duplication key and each row is judged on its customer members alone. Every
        // instant stays a minute or so old: inside both operations' backdating bands and
        // inside the open billing month.
        let timestamp = now - 60 - i64::try_from(index).expect("the row index fits in an i64");
        let request = json!({
            "ProductCode": GRANTED_PRODUCT,
            "UsageRecords": [record_naming(timestamp, *identifier, *account, DIMENSIONS[0])],
        });
        let before = ledger_len(&engine);
        let answered = ok_call(&router, "BatchMeterUsage", &request).await;
        let result = &answered["Results"][0];
        assert_eq!(
            result.get("Status").and_then(Value::as_str),
            Some(*status),
            "case {case:?}: expected {status}, got {result}"
        );
        assert_eq!(
            ledger_len(&engine),
            if *status == "Success" {
                before + 1
            } else {
                before
            },
            "case {case:?}: only an entitled buyer's record is metered, got {} after {before}",
            ledger_len(&engine)
        );
    }

    // The other operation off the same set: `MeterUsage` names its buyer by the caller's
    // own account id, which one grant named and the other product's grant did not.
    let metered = ok_call(
        &router,
        "MeterUsage",
        &json!({
            "ProductCode": GRANTED_PRODUCT,
            "UsageDimension": DIMENSIONS[1],
            "UsageQuantity": 3,
            "Timestamp": now - 60,
        }),
    )
    .await;
    assert!(
        !metering_record_id("the caller's own granted product", &metered).is_empty(),
        "a grant published to the caller's account entitles it to meter, got {metered}"
    );
    expect_error(
        &router,
        "a product granted to another buyer only",
        "MeterUsage",
        &json!({
            "ProductCode": PRODUCT_OF_ANOTHER_BUYER,
            "UsageDimension": DIMENSIONS[1],
            "UsageQuantity": 3,
            "Timestamp": now - 60,
        }),
        400,
        "CustomerNotEntitledException",
    )
    .await;
}
