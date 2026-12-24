// SPDX-License-Identifier: CC0-1.0

//! WHICH member of a `UsageRecord` names its buyer, read through the two decisions that
//! resolve one: the seller's entitlement list, and the licence an agreement-style record
//! names.
//!
//! A `#[path]` child of the `metering_loop` suite, driven through that suite's router and
//! helpers, for the reason stated where it is declared.

use super::*;

/// A record identifies ONE buyer with a PAIR of members — `CustomerIdentifier`
/// "represents an individual buyer" and `CustomerAWSAccountId` "specifies the AWS account
/// ID of the buyer" — so the seller's entitlement list names that buyer when ANY form the
/// record carries is a form the list holds, never only the first form the record happens
/// to spell.
///
/// The rows differ along which form the product is published entitling, which forms the
/// record names its buyer by, and whether the forms it names are entitled: a record naming
/// both forms is honored wherever either form is entitled, and refused only where neither
/// is.
#[tokio::test]
async fn entitlement_reads_both_customer_members_a_record_names() {
    let (router, engine) = seeded();
    let now = now_secs();
    {
        let state = engine.state::<MeteringState>();
        let mut state = state.lock();
        state.products.insert(
            PRODUCT_ENTITLING_THE_ACCOUNT.to_string(),
            product_entitling(CUSTOMER_BY_ACCOUNT),
        );
        state.products.insert(
            PRODUCT_ENTITLING_THE_IDENTIFIER.to_string(),
            product_entitling(CUSTOMER_BY_IDENTIFIER),
        );
    }

    // (case, the product, the record's CustomerIdentifier, its CustomerAWSAccountId, the
    // status the ledger must answer)
    let rows: &[IdentityRow<&str>] = &[
        (
            "entitled by account id, a record naming that account id alone",
            PRODUCT_ENTITLING_THE_ACCOUNT,
            None,
            Some(CUSTOMER_BY_ACCOUNT),
            "Success",
        ),
        (
            "entitled by account id, a record naming BOTH forms of that buyer",
            PRODUCT_ENTITLING_THE_ACCOUNT,
            Some(CUSTOMER_BY_IDENTIFIER),
            Some(CUSTOMER_BY_ACCOUNT),
            "Success",
        ),
        (
            "entitled by account id, a record naming an unresolved identifier beside it",
            PRODUCT_ENTITLING_THE_ACCOUNT,
            Some(UNENTITLED_IDENTIFIER),
            Some(CUSTOMER_BY_ACCOUNT),
            "Success",
        ),
        (
            "entitled by account id, a record naming the legacy identifier alone",
            PRODUCT_ENTITLING_THE_ACCOUNT,
            Some(CUSTOMER_BY_IDENTIFIER),
            None,
            "CustomerNotSubscribed",
        ),
        (
            "entitled by account id, a record naming neither entitled form",
            PRODUCT_ENTITLING_THE_ACCOUNT,
            Some(UNENTITLED_IDENTIFIER),
            Some(UNENTITLED_ACCOUNT),
            "CustomerNotSubscribed",
        ),
        (
            "entitled by legacy identifier, a record naming that identifier alone",
            PRODUCT_ENTITLING_THE_IDENTIFIER,
            Some(CUSTOMER_BY_IDENTIFIER),
            None,
            "Success",
        ),
        (
            "entitled by legacy identifier, a record naming BOTH forms of that buyer",
            PRODUCT_ENTITLING_THE_IDENTIFIER,
            Some(CUSTOMER_BY_IDENTIFIER),
            Some(CUSTOMER_BY_ACCOUNT),
            "Success",
        ),
        (
            "entitled by legacy identifier, a record naming an unentitled account beside it",
            PRODUCT_ENTITLING_THE_IDENTIFIER,
            Some(CUSTOMER_BY_IDENTIFIER),
            Some(UNENTITLED_ACCOUNT),
            "Success",
        ),
        (
            "entitled by legacy identifier, a record naming the account id alone",
            PRODUCT_ENTITLING_THE_IDENTIFIER,
            None,
            Some(CUSTOMER_BY_ACCOUNT),
            "CustomerNotSubscribed",
        ),
        (
            "entitled in both forms, a record naming both",
            PRODUCT,
            Some(CUSTOMER_BY_IDENTIFIER),
            Some(CUSTOMER_BY_ACCOUNT),
            "Success",
        ),
    ];

    for (index, (case, product, identifier, account, status)) in rows.iter().enumerate() {
        // A dimension of its own per row, so no row's record shares another's
        // de-duplication key and every row is judged on its customer members alone. The
        // reported instant stays a minute old for every row: a record is dated inside the
        // open billing month, which the window's grace rule requires of one dated in a
        // month that has ended.
        let dimension = DIMENSIONS[index % DIMENSIONS.len()];
        let request = json!({
            "ProductCode": product,
            "UsageRecords": [record_naming(now - 60, *identifier, *account, dimension)],
        });
        let before = ledger_len(&engine);
        let answered = ok_call(&router, "BatchMeterUsage", &request).await;
        let result = &answered["Results"][0];
        assert_eq!(
            result.get("Status").and_then(Value::as_str),
            Some(*status),
            "case {case:?}: expected {status}, got {result}"
        );

        if *status == "Success" {
            let id = metering_record_id_of(case, result);
            assert_eq!(
                ledger_len(&engine),
                before + 1,
                "case {case:?}: an honored record is written to the ledger, got {} records after {before}",
                ledger_len(&engine)
            );
            {
                let state = engine.state::<MeteringState>();
                let state = state.lock();
                let stored = state
                    .metering_records
                    .back()
                    .expect("the honored record is in the ledger");
                assert_eq!(
                    stored.metering_record_id, id,
                    "case {case:?}: the reported MeteringRecordId is the id the record is stored under, got {stored:?}"
                );
                assert_eq!(
                    stored.product_code, *product,
                    "case {case:?}: the usage is metered against the named product, got {stored:?}"
                );
            }
            // Read back over the wire: "identical requests are idempotent", so the retry
            // replays the id the first call stored rather than metering again.
            let retried = ok_call(&router, "BatchMeterUsage", &request).await;
            assert_eq!(
                metering_record_id_of(case, &retried["Results"][0]),
                id,
                "case {case:?}: a retry replays the stored MeteringRecordId, got {retried}"
            );
            assert_eq!(
                ledger_len(&engine),
                before + 1,
                "case {case:?}: a retry stores no second record, got {} records after {before}",
                ledger_len(&engine)
            );
        } else {
            assert!(
                result.get("MeteringRecordId").is_none(),
                "case {case:?}: an unhonored record reports no MeteringRecordId, got {result}"
            );
            assert_eq!(
                ledger_len(&engine),
                before,
                "case {case:?}: an unhonored record writes nothing, got {} records after {before}",
                ledger_len(&engine)
            );
        }
    }
}

/// A granted license naming its buyer ONLY by the legacy `CustomerIdentifier`, the form
/// the seeded `LICENSE_BY_ACCOUNT` leaves empty.
const LICENSE_BY_IDENTIFIER_ALONE: &str =
    "arn:aws:license-manager::315241236658:license:l-77665544332211009988aabbccddeeff";

/// The same pair rule on the license path: a license names the record's buyer when any
/// form the license holds is a form the record named, so a record naming both forms meters
/// under a license granted in either one, and a license holding neither form the record
/// named resolves nothing.
///
/// The rows differ along which form the license was granted in, which forms the record
/// names, and whether they are the same buyer at all.
#[tokio::test]
async fn a_license_names_the_buyer_by_either_member_of_a_record() {
    let (router, engine) = seeded();
    let now = now_secs();
    {
        let state = engine.state::<MeteringState>();
        let mut state = state.lock();
        state.licenses.insert(
            LICENSE_BY_IDENTIFIER_ALONE.to_string(),
            License {
                product_code: PRODUCT.to_string(),
                customer_aws_account_id: String::new(),
                customer_identifier: CUSTOMER_BY_IDENTIFIER.to_string(),
                active_from_secs: now - 30 * DAY,
                active_until_secs: None,
            },
        );
    }

    // (case, the license the record names, its CustomerIdentifier, its
    // CustomerAWSAccountId, whether the license names the record's buyer)
    let rows: &[IdentityRow<bool>] = &[
        (
            "granted to the account alone, a record naming that account id",
            LICENSE_BY_ACCOUNT,
            None,
            Some(CUSTOMER_BY_ACCOUNT),
            true,
        ),
        (
            "granted to the account alone, a record naming BOTH forms of that buyer",
            LICENSE_BY_ACCOUNT,
            Some(CUSTOMER_BY_IDENTIFIER),
            Some(CUSTOMER_BY_ACCOUNT),
            true,
        ),
        (
            "granted to the legacy identifier alone, a record naming that identifier",
            LICENSE_BY_IDENTIFIER_ALONE,
            Some(CUSTOMER_BY_IDENTIFIER),
            None,
            true,
        ),
        (
            "granted to the legacy identifier alone, a record naming BOTH forms",
            LICENSE_BY_IDENTIFIER_ALONE,
            Some(CUSTOMER_BY_IDENTIFIER),
            Some(CUSTOMER_BY_ACCOUNT),
            true,
        ),
        (
            "granted in both forms, a record naming both",
            LICENSE_BY_IDENTIFIER,
            Some(CUSTOMER_BY_IDENTIFIER),
            Some(CUSTOMER_BY_ACCOUNT),
            true,
        ),
        (
            "granted to the legacy identifier alone, a record naming an account it does not hold",
            LICENSE_BY_IDENTIFIER_ALONE,
            None,
            Some(CUSTOMER_BY_ACCOUNT),
            false,
        ),
        (
            "granted to another buyer, a record naming both forms of this one",
            LICENSE_OF_ANOTHER_BUYER,
            Some(CUSTOMER_BY_IDENTIFIER),
            Some(CUSTOMER_BY_ACCOUNT),
            false,
        ),
        (
            "granted to the account alone, a record naming neither of that buyer's forms",
            LICENSE_BY_ACCOUNT,
            Some(UNENTITLED_IDENTIFIER),
            Some(UNENTITLED_ACCOUNT),
            false,
        ),
    ];

    for (index, (case, license_arn, identifier, account, names_the_buyer)) in
        rows.iter().enumerate()
    {
        let dimension = DIMENSIONS[index % DIMENSIONS.len()];
        let mut record = record_naming(now - 60, *identifier, *account, dimension);
        record["LicenseArn"] = json!(license_arn);
        // The license style names no `ProductCode` at all: the ARN identifies the product.
        let request = json!({"UsageRecords": [record]});
        let before = ledger_len(&engine);

        if *names_the_buyer {
            let answered = ok_call(&router, "BatchMeterUsage", &request).await;
            let result = &answered["Results"][0];
            assert_eq!(
                result.get("Status").and_then(Value::as_str),
                Some("Success"),
                "case {case:?}: a license that names the record's buyer honors it, got {result}"
            );
            let id = metering_record_id_of(case, result);
            {
                let state = engine.state::<MeteringState>();
                let state = state.lock();
                let stored = state
                    .metering_records
                    .back()
                    .expect("the honored record is in the ledger");
                assert_eq!(
                    stored.metering_record_id, id,
                    "case {case:?}: the reported MeteringRecordId is the id the record is stored under, got {stored:?}"
                );
                assert_eq!(
                    stored.license_arn.as_deref(),
                    Some(*license_arn),
                    "case {case:?}: the ledger records the agreement the usage was metered under, got {stored:?}"
                );
                assert_eq!(
                    stored.product_code, PRODUCT,
                    "case {case:?}: the usage is metered against the product the license grants, got {stored:?}"
                );
            }
            assert_eq!(
                ledger_len(&engine),
                before + 1,
                "case {case:?}: exactly one record is written, got {} after {before}",
                ledger_len(&engine)
            );
            // Read back over the wire: the retry replays the stored id.
            let retried = ok_call(&router, "BatchMeterUsage", &request).await;
            assert_eq!(
                metering_record_id_of(case, &retried["Results"][0]),
                id,
                "case {case:?}: a retry replays the stored MeteringRecordId, got {retried}"
            );
        } else {
            let (status, answered) = call(&router, "BatchMeterUsage", &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status}: {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "InvalidLicenseException",
                "case {case:?}: expected InvalidLicenseException, got {}",
                error_code(&answered)
            );
            assert_eq!(
                error_message(&answered),
                "Provide valid, active LicenseArns for a single product and retry.",
                "case {case:?}: expected the license sentence, got {:?}",
                error_message(&answered)
            );
        }
        assert_eq!(
            ledger_len(&engine),
            if *names_the_buyer { before + 1 } else { before },
            "case {case:?}: only a record whose license names its buyer is metered, got {} after {before}",
            ledger_len(&engine)
        );
    }
}
