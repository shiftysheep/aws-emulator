// SPDX-License-Identifier: CC0-1.0

//! The grants the metering loop resolves against, as the service that GRANTS them
//! publishes them.
//!
//! Nothing the four metering operations resolve is a resource of this API: the model
//! declares no operation that publishes a product, registers a buyer or grants a
//! licence, so a metering call can only ever READ the three. In AWS all three come out
//! of the PURCHASE — a buyer accepts an AWS Marketplace agreement, which entitles that
//! buyer's account to the product the agreement is for, grants the licence
//! `AgreementEntitlement$licenseArn` names ("the Amazon Resource Name (ARN) of the AWS
//! License Manager license associated with the entitlement"), and mints the
//! `AgreementEntitlement$registrationToken`, "a short-lived token required by acceptors
//! to register their account with the product provider", which is the token the buyer
//! then submits to `ResolveCustomer`.
//!
//! The service that holds the agreement is therefore the one that creates them, and it
//! publishes each grant into the stores that OWN it — the product entitlement into the
//! Marketplace Entitlement Service, the licence into License Manager, and, through this
//! module, the published product, the granted licence and the registration token into
//! this service, which is what the metering loop reads. So the whole loop is reachable
//! from a client that bought the product, and nothing in it depends on a fixture.
//!
//! A publication RESTATES rather than appends, for exactly the licences the publisher
//! names ([`publish_license_grants`]): a grant an agreement no longer makes — cancelled,
//! replaced, renewed or run to its end date — stops being metered, without a second copy
//! of the agreement's own state to keep in step here. What is NOT published stays
//! refused, which is what keeps every modelled refusal of this service reachable: a
//! product nobody published is an `InvalidProductCodeException`, a licence nobody
//! granted an `InvalidLicenseException`, and a token nobody minted an
//! `InvalidTokenException`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use super::{
    ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState as MeteringState, License,
    PublicKeyEntry, TokenEntry,
};
use crate::ops::types::Metadata;

/// The public-key version the metering key of a published product is registered under.
///
/// `RegisterUsageRequest$PublicKeyVersion` is "Public Key Version provided by Amazon Web
/// Services Marketplace", `@range(min: 1)`, so the first version of a product's key is 1
/// and that is the version a product published here carries. A caller naming any other
/// version names a key nobody published, which stays its own modelled refusal.
pub const PUBLISHED_PUBLIC_KEY_VERSION: i32 = 1;

/// How long the published key version stays current.
///
/// CHOSEN, not cited: AWS publishes no rotation schedule for a product's metering public
/// key. The value is observable only through `RegisterUsageResult$PublicKeyRotationTimestamp`,
/// "(Optional) Only included when public key version has expired" — so a span no emulator
/// run reaches is what says "this key has not been rotated out". The instant is stored when
/// the product is first published and never moved afterwards, so two registrations of one
/// product report the same thing.
pub const PUBLISHED_PUBLIC_KEY_LIFETIME: Duration = Duration::from_secs(365 * 24 * 3600);

/// The most published products this store holds, and the most granted licences.
///
/// CHOSEN, not cited, on the same footing as the other ceilings of this store (see
/// [`super::MAX_METERING_RECORDS`]): a publication is driven by the agreements another
/// service holds, which bounds its own store, and this is what stops the catalog growing
/// without end whatever that publisher does. Past it a grant naming a product or a licence
/// this store does not hold yet is left unpublished — whole, so what the store already held
/// for its licence stands — while a grant restating a licence this store holds keeps the
/// slot it already occupies and is stored; the publisher is told how many grants were taken,
/// so it can publish the rest once the store has room.
pub const MAX_PUBLISHED_GRANTS: usize = 1_024;

/// One grant as this service holds it: the product the buyer may meter usage against, the
/// licence that usage may be metered under, and the registration token the buyer resolves
/// its registration with.
#[derive(Debug, Clone, Default)]
pub struct PublishedGrant {
    /// The product the grant is for, as the `ProductCode` every metering call names it by.
    pub product_code: String,
    /// The dimensions the product may be metered on — "one of the fcp dimension name
    /// provided during the publishing of the product" (`MeterUsageRequest$UsageDimension`),
    /// so these are the product's PUBLISHED dimensions rather than the capacity one buyer
    /// bought: a dimension published once stays published for the product, as a seller's
    /// catalog does, and a later grant adds the dimensions it names to it.
    pub dimensions: Vec<String>,
    /// The buyer's legacy `CustomerIdentifier`, EMPTY for a grant that names none.
    pub customer_identifier: String,
    /// The buyer's AWS account id — digits only, as `CustomerAWSAccountId`'s `^[0-9]+$`
    /// pattern requires. EMPTY for a grant that names none.
    pub customer_aws_account_id: String,
    /// The granted licence's ARN, which is what the grant is keyed and reconciled by.
    pub license_arn: String,
    /// The agreement that granted it, which `ResolveCustomer` reports as
    /// `Metadata$AgreementId` — "the metadata associated with the resolved customer,
    /// including the AgreementId of the Amazon Web Services Marketplace agreement the
    /// customer accepted". EMPTY for a grant that names no agreement, for which the member
    /// is left out.
    pub agreement_id: String,
    /// The registration token the buyer submits to `ResolveCustomer`, EMPTY for a grant
    /// that was minted none (which then resolves through no token).
    pub registration_token: String,
    /// When that token stops resolving, `None` for one that does not expire.
    pub registration_token_expires_at: Option<SystemTime>,
    /// When the licence's activation period began, in epoch seconds.
    pub active_from_secs: i64,
    /// When it ends, in epoch seconds, `None` for a licence with no end.
    pub active_until_secs: Option<i64>,
}

/// Make what this service holds for the licences `licenses` names exactly the grants
/// `grants` now make.
///
/// The one place the three stores a metering call resolves against are written, so the
/// publisher cannot leave them disagreeing: a licence named that these grants no longer
/// make is dropped with the registration token that resolved through it, each grant is
/// then stored whole — its product published with the dimensions it names and its first
/// metering key version, its licence granted over the agreement's own window, its token
/// resolving to that registration, each replacing what this store held for that licence —
/// and each product the publication touched is left entitling exactly the buyers the
/// licences this store now holds for it were granted to. A product itself stays published
/// once published: the catalog is the seller's, and one buyer's agreement ending does not
/// unpublish the product it was for.
///
/// A grant the ceiling turns away is left WHOLE: what this store already holds for its
/// licence is dropped only as that grant is stored, never before the ceiling is read.
///
/// Answers `None` when `engine` is not the shared [`::engine::InMemoryEngine`] (so there is
/// no store to publish into), otherwise how many of `grants` were stored — fewer than were
/// offered only when [`MAX_PUBLISHED_GRANTS`] is reached.
pub fn publish_license_grants<Eng, I>(
    engine: &Eng,
    licenses: &BTreeSet<String>,
    grants: I,
) -> Option<usize>
where
    Eng: Send + Sync + 'static,
    I: IntoIterator<Item = PublishedGrant>,
{
    let grants: Vec<PublishedGrant> = grants.into_iter().collect();
    // The licences these grants still make. A licence the publisher names and restates is
    // not withdrawn up front: what this store holds for it is replaced by the grant itself,
    // as that grant is stored, so a grant the ceiling turns away keeps what it had.
    let restated: BTreeSet<&str> = grants
        .iter()
        .map(|grant| grant.license_arn.as_str())
        .collect();

    let state = super::service_state(engine)?;
    let mut store = state.lock();

    // Which products this publication has to settle the entitled buyers of: those the
    // withdrawn licences named as well as those these grants name, so a buyer whose grant
    // is gone stops being entitled to the product it was for.
    let mut touched: BTreeSet<String> = BTreeSet::new();
    // The single use each withdrawn token had already been put to, keyed by the token and the
    // licence it resolved through, so a restatement of the SAME grant does not hand a redeemed
    // token back unredeemed while a token value minted for another licence starts unspent.
    let mut already_redeemed: BTreeMap<(String, String), SystemTime> = BTreeMap::new();
    for license_arn in licenses {
        if restated.contains(license_arn.as_str()) {
            continue;
        }
        withdraw_license(&mut store, license_arn, &mut touched, &mut already_redeemed);
    }

    let mut published = 0;
    for grant in &grants {
        // Each grant takes at most one licence slot and at most one product slot, and only
        // for a licence or a product this store does not hold yet: a restatement keeps the
        // slot its licence already occupies. The ceiling is read against both stores before
        // anything this store holds for the grant is dropped, so a grant that does not fit
        // is left for a later publication whole, and the grants that do fit are stored.
        let fresh_license = !store.licenses.contains_key(&grant.license_arn);
        let fresh_product = !store.products.contains_key(&grant.product_code);
        if (fresh_license && store.licenses.len() >= MAX_PUBLISHED_GRANTS)
            || (fresh_product && store.products.len() >= MAX_PUBLISHED_GRANTS)
        {
            continue;
        }
        if licenses.contains(&grant.license_arn) {
            // This grant is the restatement of its licence: what the store held for it goes
            // now that the grant replacing it is being stored.
            withdraw_license(
                &mut store,
                &grant.license_arn,
                &mut touched,
                &mut already_redeemed,
            );
        }
        let product = store.products.entry(grant.product_code.clone()).or_default();
        product.dimensions.extend(grant.dimensions.iter().cloned());
        product
            .public_key_versions
            .entry(PUBLISHED_PUBLIC_KEY_VERSION)
            .or_insert_with(|| PublicKeyEntry {
                rotation_timestamp: SystemTime::now() + PUBLISHED_PUBLIC_KEY_LIFETIME,
            });
        store.licenses.insert(
            grant.license_arn.clone(),
            License {
                product_code: grant.product_code.clone(),
                customer_aws_account_id: grant.customer_aws_account_id.clone(),
                customer_identifier: grant.customer_identifier.clone(),
                active_from_secs: grant.active_from_secs,
                active_until_secs: grant.active_until_secs,
            },
        );
        if !grant.registration_token.is_empty() {
            // Whether the buyer has already submitted this token is a fact about the
            // BUYER, not about the publication, so it survives a restatement of the grant
            // that minted it: a token redeemed before this publication stays redeemed after
            // it. It is the grant's OWN token that carries the fact over — a token value
            // this store holds for another licence says nothing about this one.
            let redeemed_at = already_redeemed
                .get(&(
                    grant.registration_token.clone(),
                    grant.license_arn.clone(),
                ))
                .copied()
                .or_else(|| {
                    store
                        .registration_tokens
                        .get(&grant.registration_token)
                        .filter(|minted| {
                            minted.license_arn.as_deref() == Some(grant.license_arn.as_str())
                        })
                        .and_then(|minted| minted.redeemed_at)
                });
            store.registration_tokens.insert(
                grant.registration_token.clone(),
                TokenEntry {
                    customer_identifier: grant.customer_identifier.clone(),
                    customer_aws_account_id: grant.customer_aws_account_id.clone(),
                    product_code: grant.product_code.clone(),
                    license_arn: Some(grant.license_arn.clone()),
                    metadata: (!grant.agreement_id.is_empty()).then(|| Metadata {
                        agreement_id: Some(grant.agreement_id.clone()),
                    }),
                    expires_at: grant.registration_token_expires_at,
                    redeemed_at,
                },
            );
        }
        touched.insert(grant.product_code.clone());
        published += 1;
    }

    for product_code in touched {
        settle_entitled_customers(&mut store, &product_code);
    }
    Some(published)
}

/// Drop what this store holds for the licence `license_arn`: the granted licence and every
/// registration token that resolved through it.
///
/// Reports the product that licence was granted for into `touched`, so the product's
/// entitled buyers are settled once the publication is done, and each dropped token's single
/// use into `already_redeemed`, keyed by the token value and the licence it resolved
/// through, so a grant restating that same licence can carry the buyer's submission over.
fn withdraw_license(
    store: &mut MeteringState,
    license_arn: &str,
    touched: &mut BTreeSet<String>,
    already_redeemed: &mut BTreeMap<(String, String), SystemTime>,
) {
    if let Some(withdrawn) = store.licenses.remove(license_arn) {
        touched.insert(withdrawn.product_code);
    }
    store.registration_tokens.retain(|value, token| {
        if token.license_arn.as_deref() != Some(license_arn) {
            return true;
        }
        if let Some(redeemed_at) = token.redeemed_at {
            already_redeemed.insert((value.clone(), license_arn.to_string()), redeemed_at);
        }
        false
    });
}

/// Leave the published product `product_code` entitling exactly the buyers the licences
/// this store now holds for it were granted to, in every form those licences name them by.
///
/// A buyer is entitled to a product because a licence grants it, so the licences a
/// publication leaves behind are what says who may be metered for the product — a buyer
/// whose last licence for it is gone is no longer entitled, and
/// `CustomerNotEntitledException` is what a metering call for that buyer gets again.
///
/// This is the WHO of the entitlement decision, not the WHEN: a grant's activation period
/// ("usage is within the license activation period", `InvalidLicenseException`) is read
/// against the instant a call meters rather than against the instant it was published, so
/// the licence this set is built from is what answers that at metering time
/// ([`MeteringState::entitles_at`]). A grant published before it starts therefore enters
/// the set and entitles nobody until it does, and one that ran to its end date entitles
/// nobody afterwards without a republication.
fn settle_entitled_customers(store: &mut MeteringState, product_code: &str) {
    let buyers: BTreeSet<String> = store
        .licenses
        .values()
        .filter(|license| license.product_code == product_code)
        // Which forms name the licence's buyer is the identity type's rule, not this
        // seam's: the set is written in exactly the forms a metering call's entitlement
        // decision reads it in ([`License::customer`] -> `CustomerIdentity::forms`).
        .flat_map(|license| license.customer().forms().map(ToString::to_string))
        .collect();
    if let Some(product) = store.products.get_mut(product_code) {
        product.entitled_customers = buyers;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    /// A buyer's account id, digits only as `CustomerAWSAccountId` requires.
    const BUYER_ACCOUNT: &str = "315241236658";
    /// A second buyer of the same product, so a grant withdrawn for one leaves the other.
    const OTHER_ACCOUNT: &str = "408211309955";

    /// A product code of the shape AWS Marketplace product codes take.
    const PRODUCT: &str = "7xkh1qv0ab2cd3ef4gh5ij6kl";

    /// One grant row and what the rule says this store then holds for it.
    struct Row {
        case: &'static str,
        grant: PublishedGrant,
    }

    /// A grant naming `license_arn`, for `product_code`, granted to `account`.
    fn grant(license_arn: &str, product_code: &str, account: &str) -> PublishedGrant {
        PublishedGrant {
            product_code: product_code.to_string(),
            dimensions: vec!["Users".to_string()],
            customer_identifier: String::new(),
            customer_aws_account_id: account.to_string(),
            license_arn: license_arn.to_string(),
            agreement_id: "agmt-3kd82ha0zq1".to_string(),
            registration_token: format!("token-for-{license_arn}"),
            registration_token_expires_at: None,
            active_from_secs: 1_700_000_000,
            active_until_secs: None,
        }
    }

    /// The rows the publication rule generalises over: how many dimensions a grant
    /// publishes, whether its licence has an end, which forms it names its buyer by,
    /// whether a token was minted for it and whether that token has an expiry.
    fn rows() -> Vec<Row> {
        vec![
            Row {
                case: "one dimension, open-ended licence, account id only",
                grant: grant("arn:aws:license-manager:us-east-1:315241236658:license/l-1", PRODUCT, BUYER_ACCOUNT),
            },
            Row {
                case: "several dimensions and an end date",
                grant: PublishedGrant {
                    dimensions: vec![
                        "Users".to_string(),
                        "Storage".to_string(),
                        "DataTransfer".to_string(),
                    ],
                    active_until_secs: Some(1_900_000_000),
                    ..grant(
                        "arn:aws:license-manager:us-east-1:315241236658:license/l-2",
                        "prod-emulatorsaas",
                        BUYER_ACCOUNT,
                    )
                },
            },
            Row {
                case: "no dimension published at all",
                grant: PublishedGrant {
                    dimensions: Vec::new(),
                    ..grant(
                        "arn:aws:license-manager:us-east-1:315241236658:license/l-3",
                        "prod-emulatorami",
                        BUYER_ACCOUNT,
                    )
                },
            },
            Row {
                case: "a buyer named in both forms, with an expiring token",
                grant: PublishedGrant {
                    customer_identifier: "Lp8TgKBdc2w".to_string(),
                    registration_token_expires_at: Some(
                        SystemTime::now() + Duration::from_secs(1800),
                    ),
                    ..grant(
                        "arn:aws:license-manager:us-east-1:408211309955:license/l-4",
                        "prod-emulatorcontainer",
                        OTHER_ACCOUNT,
                    )
                },
            },
            Row {
                case: "a second buyer of a product already published, with no token",
                grant: PublishedGrant {
                    registration_token: String::new(),
                    dimensions: vec!["Hosts".to_string()],
                    ..grant(
                        "arn:aws:license-manager:us-east-1:408211309955:license/l-5",
                        PRODUCT,
                        OTHER_ACCOUNT,
                    )
                },
            },
        ]
    }

    /// Every licence ARN a set of grants names.
    fn license_set(grants: &[PublishedGrant]) -> BTreeSet<String> {
        grants
            .iter()
            .map(|grant| grant.license_arn.clone())
            .collect()
    }

    /// The grants a set of rows makes.
    fn grants_of(rows: &[Row]) -> Vec<PublishedGrant> {
        rows.iter().map(|row| row.grant.clone()).collect()
    }

    /// An engine the publication writes into, and the rows published into it — the SAME
    /// rows the assertions read, so a row carrying an instant is compared against what
    /// was published rather than against a second reading of the clock.
    fn published() -> (Arc<::engine::InMemoryEngine>, Vec<Row>) {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let rows = rows();
        let grants = grants_of(&rows);
        let taken = publish_license_grants(&*engine, &license_set(&grants), grants.clone());
        assert_eq!(
            taken,
            Some(grants.len()),
            "publishing every grant must store every grant, got {taken:?}"
        );
        (engine, rows)
    }

    #[test]
    fn a_published_grant_is_what_the_metering_loop_resolves() {
        let (engine, rows) = published();
        let state = super::super::service_state(&*engine).expect("the shared engine holds a store");
        let store = state.lock();

        for row in rows {
            let case = row.case;
            let grant = row.grant;

            let product = store
                .products
                .get(&grant.product_code)
                .unwrap_or_else(|| panic!("case {case:?}: the product must be published"));
            for dimension in &grant.dimensions {
                assert!(
                    product.dimensions.contains(dimension),
                    "case {case:?}: expected the dimension {dimension:?} published, got {:?}",
                    product.dimensions
                );
            }
            assert!(
                product
                    .entitled_customers
                    .contains(&grant.customer_aws_account_id),
                "case {case:?}: expected the buyer {:?} entitled, got {:?}",
                grant.customer_aws_account_id,
                product.entitled_customers
            );
            assert_eq!(
                product
                    .public_key_versions
                    .keys()
                    .copied()
                    .collect::<Vec<i32>>(),
                vec![PUBLISHED_PUBLIC_KEY_VERSION],
                "case {case:?}: a published product carries its first metering key version, got {:?}",
                product.public_key_versions
            );
            assert!(
                product
                    .public_key_versions
                    .get(&PUBLISHED_PUBLIC_KEY_VERSION)
                    .is_some_and(|key| key.rotation_timestamp > SystemTime::now()),
                "case {case:?}: the published key version has not been rotated out, got {:?}",
                product.public_key_versions
            );

            let license = store
                .licenses
                .get(&grant.license_arn)
                .unwrap_or_else(|| panic!("case {case:?}: the licence must be granted"));
            assert_eq!(
                license.product_code, grant.product_code,
                "case {case:?}: the licence names the product it grants, got {license:?}"
            );
            assert!(
                license.names_customer(super::super::CustomerIdentity::new(
                    Some(grant.customer_identifier.as_str()),
                    Some(grant.customer_aws_account_id.as_str()),
                )),
                "case {case:?}: the licence names the buyer it was granted to, got {license:?}"
            );
            assert!(
                license.active_at(grant.active_from_secs),
                "case {case:?}: the licence is active from the instant it was granted, got {license:?}"
            );
            assert!(
                !license.active_at(grant.active_from_secs - 1),
                "case {case:?}: usage before the activation period is outside it, got {license:?}"
            );
            if let Some(active_until) = grant.active_until_secs {
                assert!(
                    license.active_at(active_until) && !license.active_at(active_until + 1),
                    "case {case:?}: the activation period ends with the agreement, got {license:?}"
                );
            }

            match store.registration_tokens.get(&grant.registration_token) {
                Some(token) => {
                    assert!(
                        !grant.registration_token.is_empty(),
                        "case {case:?}: no token was minted, so none may resolve"
                    );
                    assert_eq!(
                        (
                            token.product_code.as_str(),
                            token.license_arn.as_deref(),
                            token.customer_aws_account_id.as_str(),
                            token
                                .metadata
                                .as_ref()
                                .and_then(|metadata| metadata.agreement_id.as_deref()),
                            token.expires_at,
                        ),
                        (
                            grant.product_code.as_str(),
                            Some(grant.license_arn.as_str()),
                            grant.customer_aws_account_id.as_str(),
                            Some(grant.agreement_id.as_str()),
                            grant.registration_token_expires_at,
                        ),
                        "case {case:?}: the token resolves to the grant it was minted for, got {token:?}"
                    );
                }
                None => assert!(
                    grant.registration_token.is_empty(),
                    "case {case:?}: the token the grant was minted with must resolve"
                ),
            }
        }
    }

    #[test]
    fn publishing_the_same_grants_again_writes_the_same_store() {
        let (engine, rows) = published();
        let grants = grants_of(&rows);
        let state = super::super::service_state(&*engine).expect("the shared engine holds a store");
        let before = format!("{:?}", *state.lock());
        let taken = publish_license_grants(&*engine, &license_set(&grants), grants.clone());
        assert_eq!(
            taken,
            Some(grants.len()),
            "republishing stores every grant again, got {taken:?}"
        );
        assert_eq!(
            format!("{:?}", *state.lock()),
            before,
            "case republished: a publication of the same grants leaves the same store"
        );
    }

    #[test]
    fn a_token_already_redeemed_stays_redeemed_across_a_republication() {
        let (engine, rows) = published();
        let grants = grants_of(&rows);
        let state = super::super::service_state(&*engine).expect("the shared engine holds a store");

        // The buyer submits the token of each grant that was minted one: the redemption
        // the submission spends is what this publication must not hand back.
        let redeemed_at = SystemTime::now();
        {
            let mut store = state.lock();
            for grant in &grants {
                if let Some(token) = store.registration_tokens.get_mut(&grant.registration_token) {
                    token.redeemed_at = Some(redeemed_at);
                }
            }
        }

        let taken = publish_license_grants(&*engine, &license_set(&grants), grants.clone());
        assert_eq!(
            taken,
            Some(grants.len()),
            "republishing stores every grant again, got {taken:?}"
        );

        let store = state.lock();
        for grant in &grants {
            if grant.registration_token.is_empty() {
                continue;
            }
            let token = store
                .registration_tokens
                .get(&grant.registration_token)
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the token the grant was minted with must still resolve",
                        grant.license_arn
                    )
                });
            assert_eq!(
                token.redeemed_at,
                Some(redeemed_at),
                "case {:?}: a restatement of the grant leaves the buyer's submission spent, got \
                 {token:?}",
                grant.license_arn
            );
        }
    }

    #[test]
    fn a_token_value_minted_for_another_licence_starts_unspent() {
        let (engine, rows) = published();
        let grants = grants_of(&rows);
        let state = super::super::service_state(&*engine).expect("the shared engine holds a store");

        // The buyer submits the token of the first grant that was minted one.
        let minted = grants
            .iter()
            .find(|grant| !grant.registration_token.is_empty())
            .expect("a grant was minted a token")
            .clone();
        {
            let mut store = state.lock();
            let token = store
                .registration_tokens
                .get_mut(&minted.registration_token)
                .expect("the minted token resolves");
            token.redeemed_at = Some(SystemTime::now());
        }

        // Another licence is granted carrying a token of the SAME value: a submission of the
        // earlier licence's token is no submission of this one.
        let reused = PublishedGrant {
            license_arn: "arn:aws:license-manager:us-east-1:315241236658:license/l-reused"
                .to_string(),
            ..minted.clone()
        };
        let taken = publish_license_grants(
            &*engine,
            &license_set(std::slice::from_ref(&reused)),
            vec![reused.clone()],
        );
        assert_eq!(
            taken,
            Some(1),
            "the grant carrying the reused token value is stored, got {taken:?}"
        );

        let store = state.lock();
        let token = store
            .registration_tokens
            .get(&reused.registration_token)
            .expect("case reused token value: the token the grant was minted with must resolve");
        assert_eq!(
            (token.license_arn.as_deref(), token.redeemed_at),
            (Some(reused.license_arn.as_str()), None),
            "case reused token value: the token resolves through the licence that minted it and \
             awaits its own single use, got {token:?}"
        );
    }

    #[test]
    fn a_grant_the_publisher_no_longer_makes_stops_being_metered() {
        let (engine, rows) = published();
        let grants = grants_of(&rows);
        let state = super::super::service_state(&*engine).expect("the shared engine holds a store");

        // The whole set is restated, with the two grants of the FIRST product reduced to
        // the second buyer's: the first buyer's agreement is no longer making its grant.
        let withdrawn = grants[0].clone();
        let kept: Vec<PublishedGrant> = grants
            .iter()
            .filter(|grant| grant.license_arn != withdrawn.license_arn)
            .cloned()
            .collect();
        let taken = publish_license_grants(&*engine, &license_set(&grants), kept.clone());
        assert_eq!(
            taken,
            Some(kept.len()),
            "the restated publication stores the grants still made, got {taken:?}"
        );

        let store = state.lock();
        assert!(
            !store.licenses.contains_key(&withdrawn.license_arn),
            "case withdrawn: the licence is no longer granted, got {:?}",
            store.licenses.keys().collect::<Vec<&String>>()
        );
        assert!(
            !store
                .registration_tokens
                .contains_key(&withdrawn.registration_token),
            "case withdrawn: the token that resolved through it no longer resolves"
        );
        let product = store
            .products
            .get(&withdrawn.product_code)
            .expect("case withdrawn: the product stays published");
        assert!(
            !product
                .entitled_customers
                .contains(&withdrawn.customer_aws_account_id),
            "case withdrawn: the buyer is no longer entitled, got {:?}",
            product.entitled_customers
        );
        assert!(
            product.entitled_customers.contains(OTHER_ACCOUNT),
            "case withdrawn: the other buyer of the product keeps its entitlement, got {:?}",
            product.entitled_customers
        );
        assert!(
            product.dimensions.contains("Users"),
            "case withdrawn: a published dimension stays published, got {:?}",
            product.dimensions
        );
        for grant in &kept {
            assert!(
                store.licenses.contains_key(&grant.license_arn),
                "case withdrawn: the licences still granted are untouched, got {:?}",
                store.licenses.keys().collect::<Vec<&String>>()
            );
        }
    }

    #[test]
    fn the_catalog_a_publication_grows_is_bounded() {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let offered: Vec<PublishedGrant> = (0..MAX_PUBLISHED_GRANTS + 8)
            .map(|index| {
                grant(
                    &format!("arn:aws:license-manager:us-east-1:315241236658:license/l-{index}"),
                    &format!("prod-bounded{index}"),
                    BUYER_ACCOUNT,
                )
            })
            .collect();
        let taken = publish_license_grants(&*engine, &license_set(&offered), offered.clone());
        assert_eq!(
            taken,
            Some(MAX_PUBLISHED_GRANTS),
            "case over the ceiling: only what fits is published, got {taken:?}"
        );
        let state = super::super::service_state(&*engine).expect("the shared engine holds a store");
        let store = state.lock();
        assert_eq!(
            (store.products.len(), store.licenses.len()),
            (MAX_PUBLISHED_GRANTS, MAX_PUBLISHED_GRANTS),
            "case over the ceiling: neither store grows past it, got {} products and {} licences",
            store.products.len(),
            store.licenses.len()
        );
    }

    /// A store at its ceiling: `MAX_PUBLISHED_GRANTS` grants, each naming its own licence and
    /// its own product, so neither store has a slot to spare, with the grants it holds.
    fn at_ceiling() -> (Arc<::engine::InMemoryEngine>, Vec<PublishedGrant>) {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let filled: Vec<PublishedGrant> = (0..MAX_PUBLISHED_GRANTS)
            .map(|index| {
                grant(
                    &format!("arn:aws:license-manager:us-east-1:315241236658:license/l-held{index}"),
                    &format!("prod-held{index}"),
                    BUYER_ACCOUNT,
                )
            })
            .collect();
        let taken = publish_license_grants(&*engine, &license_set(&filled), filled.clone());
        assert_eq!(
            taken,
            Some(MAX_PUBLISHED_GRANTS),
            "the store must start at its ceiling, got {taken:?}"
        );
        (engine, filled)
    }

    /// Mark the token a grant was minted with as submitted by the buyer, so a publication
    /// that hands it back unspent is visible.
    fn redeem(engine: &::engine::InMemoryEngine, grant: &PublishedGrant, at: SystemTime) {
        let state = super::super::service_state(engine).expect("the shared engine holds a store");
        let mut store = state.lock();
        store
            .registration_tokens
            .get_mut(&grant.registration_token)
            .expect("the token the grant was minted with resolves")
            .redeemed_at = Some(at);
    }

    #[test]
    fn a_restated_grant_keeps_the_slot_its_licence_already_occupies() {
        /// One publication offered to a store already at its ceiling: how many grants naming
        /// a licence the store does not hold — each wanting the very slot the restatement
        /// beside them already occupies — are offered, and where the restatement sits.
        struct Row {
            case: &'static str,
            fresh: usize,
            position: usize,
        }

        let rows = [
            Row {
                case: "the restatement offered alone",
                fresh: 0,
                position: 0,
            },
            Row {
                case: "the restatement offered after one fresh grant",
                fresh: 1,
                position: 1,
            },
            Row {
                case: "the restatement offered before the fresh grants",
                fresh: 2,
                position: 0,
            },
            Row {
                case: "the restatement offered last of several",
                fresh: 3,
                position: 3,
            },
        ];

        for row in rows {
            let case = row.case;
            let (engine, filled) = at_ceiling();
            let state =
                super::super::service_state(&*engine).expect("the shared engine holds a store");
            let held = filled[7].clone();
            let redeemed_at = SystemTime::now();
            redeem(&engine, &held, redeemed_at);

            // The publisher restates the grant with something new to say about it: a further
            // published dimension and an end date the agreement now has.
            let restated = PublishedGrant {
                dimensions: vec!["Users".to_string(), "Hosts".to_string()],
                active_until_secs: Some(1_900_000_000),
                ..held.clone()
            };
            let mut offered: Vec<PublishedGrant> = (0..row.fresh)
                .map(|index| fresh_grant(&index.to_string(), &filled[index].product_code))
                .collect();
            offered.insert(row.position, restated.clone());

            let taken = publish_license_grants(&*engine, &license_set(&offered), offered.clone());
            assert_eq!(
                taken,
                Some(1),
                "case {case:?}: expected only the restatement to be stored, got {taken:?}"
            );

            let store = state.lock();
            let license = store
                .licenses
                .get(&restated.license_arn)
                .unwrap_or_else(|| panic!("case {case:?}: the restated licence must stay granted"));
            assert_eq!(
                (license.product_code.as_str(), license.active_until_secs),
                (restated.product_code.as_str(), restated.active_until_secs),
                "case {case:?}: expected the licence the restatement now makes, got {license:?}"
            );
            let token = store
                .registration_tokens
                .get(&restated.registration_token)
                .unwrap_or_else(|| panic!("case {case:?}: the grant's token must still resolve"));
            assert_eq!(
                (token.license_arn.as_deref(), token.redeemed_at),
                (Some(restated.license_arn.as_str()), Some(redeemed_at)),
                "case {case:?}: expected the token still resolving through its licence and still \
                 spent, got {token:?}"
            );
            let product = store
                .products
                .get(&restated.product_code)
                .unwrap_or_else(|| panic!("case {case:?}: the product must stay published"));
            assert!(
                product.entitled_customers.contains(BUYER_ACCOUNT),
                "case {case:?}: expected the buyer {BUYER_ACCOUNT:?} still entitled, got {:?}",
                product.entitled_customers
            );
            assert!(
                product.dimensions.contains("Hosts"),
                "case {case:?}: expected the restated dimension published, got {:?}",
                product.dimensions
            );
            assert_eq!(
                (store.licenses.len(), store.products.len()),
                (MAX_PUBLISHED_GRANTS, MAX_PUBLISHED_GRANTS),
                "case {case:?}: expected neither store past its ceiling, got {} licences and {} \
                 products",
                store.licenses.len(),
                store.products.len()
            );
            for fresh in offered
                .iter()
                .filter(|offer| offer.license_arn != restated.license_arn)
            {
                assert!(
                    !store.licenses.contains_key(&fresh.license_arn),
                    "case {case:?}: expected the grant needing a slot the store has not got left \
                     unpublished, got the licence {:?} granted",
                    fresh.license_arn
                );
            }
        }
    }

    /// A grant naming a licence a store at its ceiling does not hold, for a product it does:
    /// the one slot it wants is a licence slot, the very slot a restatement beside it occupies.
    fn fresh_grant(tag: &str, product_code: &str) -> PublishedGrant {
        grant(
            &format!("arn:aws:license-manager:us-east-1:408211309955:license/l-fresh{tag}"),
            product_code,
            OTHER_ACCOUNT,
        )
    }

    #[test]
    fn a_grant_the_ceiling_turns_away_leaves_its_licence_whole() {
        let (engine, filled) = at_ceiling();
        let state = super::super::service_state(&*engine).expect("the shared engine holds a store");
        let held = filled[3].clone();
        let redeemed_at = SystemTime::now();
        redeem(&engine, &held, redeemed_at);
        let before = format!("{:?}", *state.lock());

        // The restatement moves the grant to a product the catalog does not hold, so it needs
        // a product slot this store has not got: the ceiling turns it away.
        let moved = PublishedGrant {
            product_code: "prod-notinthecatalog".to_string(),
            ..held.clone()
        };
        let taken = publish_license_grants(
            &*engine,
            &license_set(std::slice::from_ref(&moved)),
            vec![moved.clone()],
        );
        assert_eq!(
            taken,
            Some(0),
            "case turned away: expected the grant needing a product slot left unpublished, got \
             {taken:?}"
        );
        assert_eq!(
            format!("{:?}", *state.lock()),
            before,
            "case turned away: expected the store the publication found, left whole"
        );

        let store = state.lock();
        assert!(
            !store.products.contains_key(&moved.product_code),
            "case turned away: expected the product {:?} left unpublished, got {} products",
            moved.product_code,
            store.products.len()
        );
        let license = store
            .licenses
            .get(&held.license_arn)
            .expect("case turned away: the licence the store held must stay granted");
        assert_eq!(
            license.product_code, held.product_code,
            "case turned away: expected the licence the store held, got {license:?}"
        );
        let token = store
            .registration_tokens
            .get(&held.registration_token)
            .expect("case turned away: the token the store held must still resolve");
        assert_eq!(
            (token.license_arn.as_deref(), token.redeemed_at),
            (Some(held.license_arn.as_str()), Some(redeemed_at)),
            "case turned away: expected the token the store held, still spent, got {token:?}"
        );
        assert!(
            store
                .products
                .get(&held.product_code)
                .is_some_and(|product| product.entitled_customers.contains(BUYER_ACCOUNT)),
            "case turned away: expected the buyer {BUYER_ACCOUNT:?} still entitled to {:?}",
            held.product_code
        );
    }

    #[test]
    fn a_withdrawal_frees_the_licence_slot_a_fresh_grant_at_the_ceiling_needs() {
        let (engine, filled) = at_ceiling();
        let state = super::super::service_state(&*engine).expect("the shared engine holds a store");
        let withdrawn = filled[0].clone();

        // The publisher names two licences: one it no longer grants, and one it grants now for
        // a product the catalog already holds — so only a licence slot is wanted.
        let granted = grant(
            "arn:aws:license-manager:us-east-1:408211309955:license/l-afterwithdrawal",
            &filled[1].product_code,
            OTHER_ACCOUNT,
        );
        let licenses: BTreeSet<String> =
            [withdrawn.license_arn.clone(), granted.license_arn.clone()]
                .into_iter()
                .collect();
        let taken = publish_license_grants(&*engine, &licenses, vec![granted.clone()]);
        assert_eq!(
            taken,
            Some(1),
            "case withdrawal at the ceiling: expected the grant taking the freed slot stored, got \
             {taken:?}"
        );

        let store = state.lock();
        assert!(
            store.licenses.contains_key(&granted.license_arn)
                && !store.licenses.contains_key(&withdrawn.license_arn),
            "case withdrawal at the ceiling: expected the withdrawn licence gone and the granted \
             one in its slot, got {} licences",
            store.licenses.len()
        );
        assert!(
            !store
                .registration_tokens
                .contains_key(&withdrawn.registration_token),
            "case withdrawal at the ceiling: expected the withdrawn grant's token to stop \
             resolving"
        );
        assert_eq!(
            store.licenses.len(),
            MAX_PUBLISHED_GRANTS,
            "case withdrawal at the ceiling: expected the store still at its ceiling, got {}",
            store.licenses.len()
        );
        assert!(
            store
                .products
                .get(&withdrawn.product_code)
                .is_some_and(|product| !product.entitled_customers.contains(BUYER_ACCOUNT)),
            "case withdrawal at the ceiling: expected the buyer of the withdrawn grant no longer \
             entitled, got {:?}",
            store
                .products
                .get(&withdrawn.product_code)
                .map(|product| product.entitled_customers.clone())
        );
        assert!(
            store
                .products
                .get(&granted.product_code)
                .is_some_and(|product| product.entitled_customers.contains(OTHER_ACCOUNT)),
            "case withdrawal at the ceiling: expected the buyer of the granted licence entitled, \
             got {:?}",
            store
                .products
                .get(&granted.product_code)
                .map(|product| product.entitled_customers.clone())
        );
    }
}
