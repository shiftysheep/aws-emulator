Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: 853583e7af37c908488337d6ecec4ce0f078956e

# A product's entitled-customer set is built without the licence activation period, so a grant that ran to its end date (or has not started) still entitles its buyer for product-code metering

_Filed: 2026-12-17T19:42:52Z_
_Operation: MeterUsage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `853583e7af37c908488337d6ecec4ce0f078956e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every `CustomerNotEntitledException` / `CustomerNotSubscribed` decision of this crate is read off `Product::entitled_customers`, and that set is written in exactly one place: `settle_entitled_customers` in `src/state/published_grants.rs`. That function collects the buyer forms of EVERY licence this store holds for the product, with no regard to the licence's activation window — it never calls `License::active_at`, the helper the crate already has and that the licence-named path of `BatchMeterUsage` applies through `granted_license`.

So one and the same stored licence answers two opposite things inside this crate:

* a record (or a `MeterUsage` call) that names the product by `ProductCode` is metered, because the buyer is still in `entitled_customers`;
* a record that names the SAME buyer's `LicenseArn` is refused `InvalidLicenseException`, because `License::active_at` rejects the instant.

Two stored shapes reach this: a licence whose `active_until_secs` is already past (the agreement ran to its end date) and a licence whose `active_from_secs` is still in the future (a grant that has not started). In both cases a product-code-named `MeterUsage` call for that buyer is answered 200 and a metering record is written, instead of the `CustomerNotEntitledException` the crate's own publication module says such a grant is owed.

That contradicts the publication module's own stated rule — a grant "run to its end date ... stops being metered" — and the doc on `settle_entitled_customers` itself, which quotes the activation-period clause as the rule it is implementing and then implements only the licence's existence. It is not a missing feature: `License::active_at` exists, `granted_license` calls it, and only the entitled-set path skips it.

## Evidence

The writer of the set, with no activation check — `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state/published_grants.rs:242-257`:

    fn settle_entitled_customers(store: &mut MeteringState, product_code: &str) {
        let buyers: BTreeSet<String> = store
            .licenses
            .values()
            .filter(|license| license.product_code == product_code)
            .flat_map(|license| {
                [
                    license.customer_aws_account_id.clone(),
                    license.customer_identifier.clone(),
                ]
            })
            .filter(|form| !form.is_empty())
            .collect();
        if let Some(product) = store.products.get_mut(product_code) {
            product.entitled_customers = buyers;
        }
    }

Its own doc, quoting the clause it does not apply — `.../src/state/published_grants.rs:236-241`:

    /// A buyer is entitled to a product because a licence grants it: "Ensure the LicenseArn is
    /// valid, matches the customer, and usage is within the license activation period"
    /// (`InvalidLicenseException`), so the licences a publication leaves behind are what says
    /// who may be metered for the product — a buyer whose last licence for it is gone is no
    /// longer entitled, and `CustomerNotEntitledException` is what a metering call for that
    /// buyer gets again.

And the module header of the same file, stating the rule the code breaks — `.../src/state/published_grants.rs:24-27`:

    //! A publication RESTATES rather than appends, for exactly the licences the publisher
    //! names ([`publish_license_grants`]): a grant an agreement no longer makes — cancelled,
    //! replaced, renewed or run to its end date — stops being metered, without a second copy
    //! of the agreement's own state to keep in step here.

The helper the entitled-set path skips, and the sibling path that uses it — `.../src/state/licenses.rs:60-67`:

    /// Whether usage at `at_secs` falls inside the license's activation period.
    #[must_use]
    pub fn active_at(&self, at_secs: i64) -> bool {
        at_secs >= self.active_from_secs
            && self
                .active_until_secs
                .is_none_or(|active_until| at_secs <= active_until)
    }

and `.../src/state/licenses.rs:91-95`:

    pub fn granted_license(&self, usage: LicensedUsage<'_>) -> Option<&License> {
        let license = self.licenses.get(usage.license_arn?)?;
        (license.names_customer(usage.customer) && license.active_at(usage.timestamp_secs))
            .then_some(license)
    }

Where the un-filtered set is read as the entitlement answer — `.../src/ops/meter_usage.rs:359-361`:

    if let Some(refusal) = product.entitlement_refusal(caller, &input.product_code) {
        return Err(MeterUsageErrorModeled::CustomerNotEntitledException(refusal).into());
    }

which resolves to `.../src/state/entitlement.rs:22-25`:

    pub fn entitles(&self, customer: CustomerIdentity<'_>) -> bool {
        customer.in_set(&self.entitled_customers)
    }

and the same set read by the sibling handler's product-code path — `.../src/ops/batch_meter_usage.rs:486`:

    if license_arn.is_none() && !identity.in_set(&entitled_customers) {

The model text the two answers are measured against: `CustomerNotEntitledException` — "Exception thrown when the customer does not have a valid subscription for the product." (`smithy_query(query="operation", operation="MeterUsage")`), and `UsageRecordResultStatus` for `CustomerNotSubscribed` — "The customer identifier provided in the metering record does not have an active agreement or subscription with this product." (`smithy_query(query="shape", shape="UsageRecordResult")`).

Test coverage: nothing pins this. `src/state/published_grants.rs:299-358` publishes only grants with `active_until_secs: None` or `Some(1_900_000_000)` (a future instant), and its entitlement assertions at `:411-418` / `:655-671` only check presence/withdrawal, never an elapsed or unstarted window. The wire suite seeds `entitled_customers` by hand instead of publishing (`tests/all/metering_loop.rs:205-228`), so it never exercises `settle_entitled_customers` at all — while `tests/all/metering_loop.rs:2551-2564` does seed an `EXPIRED_LICENSE` and a `NOT_YET_ACTIVE_LICENSE` for the licence-named path only.

## Steps to Reproduce

1. Mount the service on the shared in-memory engine and publish ONE grant through the cross-service seam `crate::state::publish_license_grants` (as `src/state/published_grants.rs:381` does): product code P, dimension "Users", buyer account 315241236658, licence ARN L, with `active_until_secs: Some(now - 2 * 86400)` — an agreement that ran to its end date.
2. Read the store: `products[P].entitled_customers` holds "315241236658", because `settle_entitled_customers` (`src/state/published_grants.rs:242`) collected the licence's buyer without consulting `License::active_at`.
3. POST `AWSMPMeteringService.BatchMeterUsage` with `{"ProductCode": P, "UsageRecords": [{"Timestamp": now - 60, "CustomerAWSAccountId": "315241236658", "Dimension": "Users", "Quantity": 1}]}` (no LicenseArn). Observe `Status: "Success"` and a metering record written for a buyer whose only grant has ended.
4. POST the SAME usage naming the agreement instead — `{"UsageRecords": [{"Timestamp": now - 60, "CustomerAWSAccountId": "315241236658", "Dimension": "Users", "Quantity": 1, "LicenseArn": L}]}`. Observe HTTP 400 `InvalidLicenseException` ("Provide valid, active LicenseArns for a single product and retry."), because `granted_license` applied `active_at`. The two paths of this crate disagree about the same stored licence.
5. POST `AWSMPMeteringService.MeterUsage` signed with a security token, as the licence's buyer account, for product P and dimension "Users". Observe 200 with a `MeteringRecordId` instead of `CustomerNotEntitledException`.
6. Repeat the whole sequence with `active_from_secs: Some(now + 7 * 86400)` (a grant that has not started) and `active_until_secs: None`: the product-code path meters it, the licence path refuses it.
