// SPDX-License-Identifier: CC0-1.0

//! The PRICE LIST the reserved DB instance offering catalogue is published from.
//!
//! Split out of [`super::reserved_instances`], which builds the catalogue's rows and keeps the
//! reservation a purchase persists; every name here is re-exported from [`super`], so a
//! handler reads them as `crate::state::<name>`.
//!
//! A reserved offering is PRICED reference data: `DescribeReservedDBInstancesOfferings` "lists
//! available reserved DB instance offerings", so one (DB instance class, product description,
//! term, payment option, deployment shape) tuple has exactly one published price and the
//! report answers that price. The price list is therefore a TABLE this module carries
//! ([`RESERVED_OFFERING_TERM_PRICE_USD`]) and the report reads, rather than a figure computed
//! from the request: the hardware of a class, the engine it runs and the term it is reserved
//! for do not predict a published price, so a price derived from them is a price that exists
//! in no price list.
//!
//! The API publishes no price list of its own — the Smithy model carries the money MEMBERS
//! (`ReservedDBInstancesOffering$FixedPrice` is "the fixed price charged for this offering")
//! and not their values — so the figures below are carried here as reference data, in the
//! shape Amazon RDS publishes them in: one price per class and engine for a one-year,
//! Single-AZ reservation, with the term, the payment option and the deployment shape each
//! moving that price by the published relation they are offered under
//! ([`THREE_YEAR_TERM_PRICE_MULTIPLE`], [`published_offering_charges`],
//! [`super::MULTI_AZ_FACTOR`]). They are fixed data: the same price on every call and in every
//! run.

use super::*;

/// How many DB instance classes the catalogue publishes, which is how wide one row of the
/// price list is.
pub const RESERVED_DB_INSTANCE_CLASS_COUNT: usize = RESERVED_DB_INSTANCE_CLASSES.len();

/// The published price of a ONE-YEAR, Single-AZ reservation, in whole US dollars for the whole
/// term, for every (product description, DB instance class) pair the catalogue publishes.
///
/// One row is one product description — the engine an offering buys capacity for, spelled as
/// [`super::reserved_product_descriptions`] spells it — carrying one price per published DB
/// instance class, in the order [`RESERVED_DB_INSTANCE_CLASSES`] publishes the classes. So the
/// price of one offering is a LOOKUP of its class and its engine, which is what a price list
/// is, and two engines are priced apart only because the list prices them apart.
///
/// The figures are the reserved prices published for these classes and engines; the whole term
/// is quoted, because that is what a reservation commits to, and every payment option of the
/// term is a way of paying it ([`published_offering_charges`]). A price list prices a
/// commercially licensed engine above a community-licensed one, an edition above the edition
/// below it, an engine whose licence the price covers above the same engine under a licence
/// the account brings, and an engine managed on a customer-owned host above the same edition
/// managed wholly by Amazon RDS — the relations a buyer compares rows along, which hold
/// throughout the list below.
pub const RESERVED_OFFERING_TERM_PRICE_USD: &[(&str, [u32; RESERVED_DB_INSTANCE_CLASS_COUNT])] = &[
    ("aurora-mysql", [100, 401, 95, 1008, 2016, 954, 1414, 1343]),
    ("aurora-postgresql", [103, 410, 98, 1030, 2060, 975, 1445, 1373]),
    ("custom-oracle-ee(li)", [144, 574, 137, 1442, 2884, 1365, 2023, 1922]),
    ("custom-oracle-ee-cdb(li)", [144, 574, 137, 1442, 2884, 1365, 2023, 1922]),
    ("custom-oracle-se2(li)", [128, 513, 122, 1288, 2575, 1219, 1806, 1716]),
    ("custom-oracle-se2-cdb(li)", [128, 513, 122, 1288, 2575, 1219, 1806, 1716]),
    ("custom-sqlserver-dev(li)", [118, 472, 112, 1185, 2369, 1121, 1662, 1578]),
    ("custom-sqlserver-ee(li)", [210, 841, 200, 2112, 4223, 1999, 2962, 2814]),
    ("custom-sqlserver-se(li)", [169, 677, 161, 1700, 3399, 1609, 2384, 2265]),
    ("custom-sqlserver-web(li)", [133, 533, 127, 1339, 2678, 1268, 1879, 1784]),
    ("db2-ae", [90, 361, 86, 906, 1813, 858, 1272, 1208]),
    ("db2-ce", [90, 361, 86, 906, 1813, 858, 1272, 1208]),
    ("db2-se", [90, 361, 86, 906, 1813, 858, 1272, 1208]),
    ("mariadb", [82, 328, 78, 824, 1648, 780, 1156, 1098]),
    ("mysql", [82, 328, 78, 824, 1648, 780, 1156, 1098]),
    ("oracle-ee", [107, 426, 101, 1071, 2142, 1014, 1503, 1427]),
    ("oracle-ee-cdb", [107, 426, 101, 1071, 2142, 1014, 1503, 1427]),
    ("oracle-se2", [94, 377, 90, 948, 1895, 897, 1329, 1263]),
    ("oracle-se2(li)", [118, 472, 112, 1185, 2369, 1121, 1662, 1578]),
    ("oracle-se2-cdb", [94, 377, 90, 948, 1895, 897, 1329, 1263]),
    ("oracle-se2-cdb(li)", [118, 472, 112, 1185, 2369, 1121, 1662, 1578]),
    ("postgresql", [85, 341, 81, 857, 1714, 811, 1202, 1142]),
    ("sqlserver-dev-ee(li)", [119, 476, 113, 1195, 2390, 1131, 1676, 1592]),
    ("sqlserver-dev-se(li)", [113, 451, 107, 1133, 2266, 1073, 1590, 1510]),
    ("sqlserver-ee(li)", [200, 800, 190, 2009, 4017, 1901, 2818, 2676]),
    ("sqlserver-ex(li)", [108, 431, 102, 1082, 2163, 1024, 1517, 1441]),
    ("sqlserver-se(li)", [159, 636, 151, 1597, 3193, 1511, 2240, 2127]),
    ("sqlserver-web(li)", [123, 492, 117, 1236, 2472, 1170, 1734, 1647]),
];

/// What the THREE-year term of one offering is published at against its one-year term: a
/// longer commitment is priced at a little over twice the shorter one, so an hour of the
/// three-year term costs about a third less than an hour of the one-year term while the whole
/// commitment costs more.
pub const THREE_YEAR_TERM_PRICE_MULTIPLE: f64 = 2.02;

/// The share of the term's price that is charged upfront under `Partial Upfront`: the payment
/// option pays part of the term as one charge and the rest per hour, and the published list
/// splits the term evenly between the two.
pub const PARTIAL_UPFRONT_SHARE: f64 = 0.5;

/// What `All Upfront` is published at against the partly prepaid term: prepaying the whole
/// term earns a further reduction, so this payment option is the cheapest of a term.
pub const ALL_UPFRONT_TERM_PRICE_SHARE: f64 = 0.9795;

/// What `No Upfront` is published at against the partly prepaid term: nothing is paid upfront,
/// so this payment option is the dearest of a term.
pub const NO_UPFRONT_TERM_PRICE_SHARE: f64 = 1.115;

/// How many seconds make an hour, for spreading a term's published price over the hours it is
/// billed for.
const SECONDS_PER_HOUR: f64 = 3600.0;

/// `value` as a published upfront charge: whole US dollars, the precision the price list
/// quotes a reservation's upfront charge at.
fn whole_dollars(value: f64) -> f64 {
    value.round()
}

/// `value` as a published hourly rate: thousandths of a dollar, the precision the price list
/// quotes an hourly charge at.
fn published_hourly_rate(value: f64) -> f64 {
    (value * 1_000.0).round() / 1_000.0
}

/// The published price of the WHOLE TERM of one offering, in US dollars, or `None` for a
/// (class, description) pair the price list does not publish — such a pair carries no offering
/// rather than one priced as something it is not.
///
/// The one-year, Single-AZ price is the row's own figure; the three-year term is published at
/// [`THREE_YEAR_TERM_PRICE_MULTIPLE`] of it, and a Multi-AZ deployment runs a standby in a
/// second Availability Zone, so its offering covers two DB instances of the class and is
/// priced as two ([`super::MULTI_AZ_FACTOR`]).
pub fn published_term_price(
    db_instance_class: &str,
    product_description: &str,
    duration: i32,
    multi_az: bool,
) -> Option<f64> {
    let class = RESERVED_DB_INSTANCE_CLASSES
        .iter()
        .position(|published| *published == db_instance_class)?;
    let (_, prices) = RESERVED_OFFERING_TERM_PRICE_USD
        .iter()
        .find(|(description, _)| *description == product_description)?;
    let one_year = f64::from(*prices.get(class)?);
    let term = if duration >= RESERVED_TERM_THREE_YEARS {
        whole_dollars(one_year * THREE_YEAR_TERM_PRICE_MULTIPLE)
    } else {
        one_year
    };
    let deployment = if multi_az { MULTI_AZ_FACTOR } else { 1.0 };
    Some(term * deployment)
}

/// How the published price of a term is CHARGED under one payment option: the upfront charge
/// (`FixedPrice`) and the hourly one (`RecurringCharge$RecurringChargeAmount`).
///
/// `OfferingType` says how the term is paid for, so each option splits the same term between
/// the two charges its own way: the whole term as one charge and nothing hourly, nothing
/// upfront and the whole term hourly, or part each way ([`PARTIAL_UPFRONT_SHARE`]), with the
/// published reduction for prepaying ([`ALL_UPFRONT_TERM_PRICE_SHARE`]) and loading for not
/// ([`NO_UPFRONT_TERM_PRICE_SHARE`]).
///
/// `None` for an offering type outside [`super::RESERVED_OFFERING_TYPES`], so a value added to
/// that list is left out of the catalogue rather than silently charged as one of the three.
pub fn published_offering_charges(
    term_price: f64,
    duration: i32,
    offering_type: &str,
) -> Option<(f64, f64)> {
    let term_hours = f64::from(duration) / SECONDS_PER_HOUR;
    Some(match offering_type {
        OFFERING_TYPE_ALL_UPFRONT => (
            whole_dollars(term_price * ALL_UPFRONT_TERM_PRICE_SHARE),
            0.0,
        ),
        OFFERING_TYPE_PARTIAL_UPFRONT => {
            let upfront = term_price * PARTIAL_UPFRONT_SHARE;
            (
                whole_dollars(upfront),
                published_hourly_rate(upfront / term_hours),
            )
        }
        OFFERING_TYPE_NO_UPFRONT => (
            0.0,
            published_hourly_rate(term_price * NO_UPFRONT_TERM_PRICE_SHARE / term_hours),
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every (class, description) pair the catalogue is published over carries a price, and
    /// every row of the price list is a description the catalogue publishes — so no published
    /// offering is left unpriced and no price is published for an offering that does not
    /// exist.
    #[test]
    fn the_price_list_covers_the_published_catalogue_exactly() {
        let descriptions = reserved_product_descriptions();
        for description in descriptions {
            for class in RESERVED_DB_INSTANCE_CLASSES {
                let price = published_term_price(class, description, RESERVED_TERM_ONE_YEAR, false);
                assert!(
                    price.is_some_and(|price| price > 0.0),
                    "case ({class:?}, {description:?}): expected a published price, got {price:?}"
                );
            }
        }
        for (description, _) in RESERVED_OFFERING_TERM_PRICE_USD {
            assert!(
                descriptions.iter().any(|published| published == description),
                "case {description:?}: the price list prices only published descriptions, \
                 whose list is {descriptions:?}"
            );
        }
        assert_eq!(
            RESERVED_OFFERING_TERM_PRICE_USD.len(),
            descriptions.len(),
            "expected one priced row per published description, got {} rows for {} \
             descriptions",
            RESERVED_OFFERING_TERM_PRICE_USD.len(),
            descriptions.len()
        );
    }

    /// An offering type outside the published list is charged no way at all, and each of the
    /// three published ones splits the term as its own name says.
    #[test]
    fn each_published_payment_option_splits_the_term_its_own_way() {
        let term = 1_000.0;
        assert_eq!(
            published_offering_charges(term, RESERVED_TERM_ONE_YEAR, "Half Upfront"),
            None,
            "an offering type the catalogue does not publish is charged no way at all"
        );
        for (offering_type, upfront, hourly) in [
            (OFFERING_TYPE_PARTIAL_UPFRONT, true, true),
            (OFFERING_TYPE_ALL_UPFRONT, true, false),
            (OFFERING_TYPE_NO_UPFRONT, false, true),
        ] {
            let charged = published_offering_charges(term, RESERVED_TERM_ONE_YEAR, offering_type)
                .unwrap_or_else(|| panic!("case {offering_type:?}: expected published charges"));
            assert_eq!(
                (charged.0 > 0.0, charged.1 > 0.0),
                (upfront, hourly),
                "case {offering_type:?}: expected (upfront, hourly) = ({upfront}, {hourly}), \
                 got {charged:?}"
            );
        }
    }
}
