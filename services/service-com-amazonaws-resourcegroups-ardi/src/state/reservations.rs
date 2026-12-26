// SPDX-License-Identifier: CC0-1.0

//! The account's Amazon EC2 Capacity Reservations, which a static-membership call
//! resolves a requested Capacity Reservation ARN against.
//!
//! A Capacity Reservation is NOT a resource of this service: `ec2:CreateCapacityReservation`
//! creates one, `ec2:CancelCapacityReservation` ends it and Amazon EC2 holds it meanwhile.
//! So a call of this service that has to decide whether an ARN names a reservation keeps no
//! copy of the account's reservations and no second list of which exist — it reads them out
//! of the service that OWNS them, and an ARN that service holds nothing under names no
//! reservation this service can report as grouped.
//!
//! Reading the view locks the Amazon EC2 store, so a caller reads it BEFORE taking this
//! service's own store lock: the two are then never locked in two orders.
//!
//! What one request costs is bounded by the request itself rather than by the account: the
//! view answers only about the ARNs that request carries
//! ([`super::MAX_RESOURCE_ARNS`] of them), each resolved by ONE lookup of the reservation
//! its ARN names — the account's reservations are keyed by that id.
//!
//! READ ONLY: nothing here writes to Amazon EC2, and nothing here keeps its answer, so two
//! reads ask that service twice and a reservation created between them is seen.

use std::collections::BTreeSet;

// The Amazon EC2 service, aliased to the role it plays here: the account's Capacity
// Reservations, which is what a requested reservation ARN is resolved against.
use service_com_amazonaws_ec2_amazonec2 as ec2;

/// The resource portion of the ARN a Capacity Reservation is addressed by, before the
/// reservation's own id ("Resource types defined by Amazon EC2", IAM Service Authorization
/// Reference). It is the resource-type segment [`super::RESOURCE_TYPES`] reads a
/// reservation's ARN through, spelled with the separator the ARN carries.
const ARN_RESOURCE: &str = "capacity-reservation/";

/// The id prefix Amazon EC2 issues a Capacity Reservation id under: an Amazon EC2 resource
/// id is `<prefix>-<hexadecimal>`, and the prefix fixes the resource type ("Resource IDs",
/// Amazon EC2 User Guide).
const ID_PREFIX: &str = "cr-";

/// The hexadecimal lengths an Amazon EC2 resource id carries: the earlier 8-character form
/// and the 17-character one every resource type now gets ("Resource IDs", Amazon EC2 User
/// Guide).
const ID_HEX_DIGITS: [usize; 2] = [8, 17];

/// The id of the Capacity Reservation `resource_arn` addresses in `region`, or `None` when
/// the ARN addresses no reservation OF THIS ACCOUNT in that Region.
///
/// The ARN a reservation is addressed by is the one Amazon EC2 mints for it — this
/// partition, this account, that Region and the reservation resource portion — so it is
/// read by stripping exactly that, built through the emulator's one ARN builder, which is
/// the same builder the service that owns a reservation mints its ARN with. What is left is
/// the reservation's id, which must be of the form Amazon EC2 issues ([`is_resource_id`]).
pub fn addressed_id<'arn>(resource_arn: &'arn str, region: &str) -> Option<&'arn str> {
    let addressed = emulator_server::emulator_arn("ec2", region, ARN_RESOURCE);
    resource_arn
        .strip_prefix(addressed.as_str())
        .filter(|id| is_resource_id(id, ID_PREFIX))
}

/// Whether `id` is an Amazon EC2 resource id of `prefix`: that prefix, and one of the
/// [`ID_HEX_DIGITS`] runs of lowercase hexadecimal digits.
fn is_resource_id(id: &str, prefix: &str) -> bool {
    let Some(hexadecimal) = id.strip_prefix(prefix) else {
        return false;
    };
    ID_HEX_DIGITS.contains(&hexadecimal.len())
        && hexadecimal
            .bytes()
            .all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'))
}

/// The ARNs among `resource_arns` that address a Capacity Reservation the account HOLDS in
/// `region`, as Amazon EC2 reports it.
///
/// An ARN is held when that service carries a reservation under the id the ARN names AND
/// reports that same ARN for it, so a reservation of another account, another Region or
/// another partition is not matched by an ARN that only looks like it.
///
/// Empty for an engine that carries no Amazon EC2 store at all, which is the same answer an
/// account with no reservation gives: no ARN then names a reservation, and none is invented
/// in its place.
pub fn held_among<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    resource_arns: &[String],
) -> BTreeSet<String> {
    let mut held: BTreeSet<String> = BTreeSet::new();
    let Some(state) = ec2::state::service_state(engine) else {
        return held;
    };
    let store = state.lock();
    for resource_arn in resource_arns {
        let Some(id) = addressed_id(resource_arn, region) else {
            continue;
        };
        let reports_this_arn = store.capacity_reservations.get(id).is_some_and(|record| {
            record.view.capacity_reservation_arn.as_deref() == Some(resource_arn.as_str())
        });
        if reports_this_arn {
            held.insert(resource_arn.clone());
        }
    }
    held
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a Capacity Reservation ARN is the one Amazon EC2 mints for a reservation of this
    /// account in the Region addressed — this partition, that Region, the reservation resource
    /// portion and an id of the issued form — and the id read out of it is the reservation's
    /// own.
    ///
    /// One row per part of that reading the rule turns on: the Region, the account, the
    /// partition, the service, the resource portion, the id's prefix and the id's own digits,
    /// both issued lengths among them.
    #[test]
    fn a_reservation_arn_is_read_only_where_every_part_is_the_minted_one() {
        let region = "us-west-2";
        let minted = |id: &str| {
            emulator_server::emulator_arn("ec2", region, &format!("{ARN_RESOURCE}{id}"))
        };
        // (the case, the ARN, the id it reads as)
        let rows: Vec<(&str, String, Option<&str>)> = vec![
            (
                "the long id form",
                minted("cr-0123456789abcdef0"),
                Some("cr-0123456789abcdef0"),
            ),
            ("the short id form", minted("cr-01234567"), Some("cr-01234567")),
            ("an id of no issued length", minted("cr-0123456789"), None),
            ("an id that is not hexadecimal", minted("cr-notahexidatall"), None),
            ("an id in upper case", minted("cr-0123456789ABCDEF0"), None),
            ("an id of another resource type", minted("i-0123456789abcdef0"), None),
            (
                "another Region",
                emulator_server::emulator_arn(
                    "ec2",
                    "us-east-1",
                    &format!("{ARN_RESOURCE}cr-0123456789abcdef0"),
                ),
                None,
            ),
            (
                "another account",
                format!("arn:aws:ec2:{region}:111111111111:{ARN_RESOURCE}cr-0123456789abcdef0"),
                None,
            ),
            (
                "another partition",
                format!(
                    "arn:aws-cn:ec2:{region}:{}:{ARN_RESOURCE}cr-0123456789abcdef0",
                    emulator_server::emulator_account_id(),
                ),
                None,
            ),
            (
                "another service",
                emulator_server::emulator_arn(
                    "athena",
                    region,
                    &format!("{ARN_RESOURCE}cr-0123456789abcdef0"),
                ),
                None,
            ),
            (
                "another resource portion",
                emulator_server::emulator_arn(
                    "ec2",
                    region,
                    "capacity-reservation-fleet/crf-0123456789abcdef0",
                ),
                None,
            ),
            ("no ARN at all", "cr-0123456789abcdef0".to_string(), None),
        ];
        for (case, resource_arn, expected) in rows {
            let read = addressed_id(&resource_arn, region);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {resource_arn} to read as {expected:?}, got {read:?}",
            );
        }
    }
}
