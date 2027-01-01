// SPDX-License-Identifier: CC0-1.0

//! The Route 53 HOSTED ZONES the account holds, as the service that merely REFERENCES one reads
//! them.
//!
//! A hosted zone is not a Route 53 Global Resolver resource: it belongs to Route 53 — the
//! service whose control plane mints it, holds its record sets and answers every read of it —
//! while this service takes a zone's id as an input and has to decide, before it records an
//! association to it, whether the account holds that zone at all. That decision is the OWNING
//! service's and nobody else's: the zone is its record, so a second copy of "which zones exist"
//! kept beside it would go stale the moment one is created or deleted.
//!
//! So the question is put to that store through the shared engine, exactly as the core network a
//! core network endpoint attaches to is put to the service that owns core networks
//! ([`super::core_network_absent`]) and as Route 53 itself resolves the VPC a request names
//! against the Amazon EC2 inventory. The zone's own NAME comes back with it, because the
//! association reports the zone's domain name
//! (`AssociateHostedZoneOutput$hostedZoneName`) and only the service holding the zone knows it.
//!
//! A pure read: nothing is written to either store. Route 53's lock is taken for this one pass
//! and released before returning, and a handler calls this with no lock of its own held, so the
//! two stores are never locked at once.

use ::service_com_amazonaws_route53_awsdnsv20130401 as route53;

/// One hosted zone of the account, as this service reads one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountHostedZone {
    /// The zone's own id, as Route 53 holds it: the bare `Z…` form, which is what
    /// `hostedZoneId` carries.
    pub id: String,
    /// The zone's domain name, in the canonical form Route 53 stores and reports every name in.
    pub name: String,
}

/// The hosted zone `hosted_zone_id` names, or `None` when the account holds no such zone.
///
/// `hosted_zone_id` is the value the REQUEST supplied: Route 53 names a zone both bare and in
/// its `/hostedzone/<id>` resource form and takes either back, so the id is read down to the
/// bare form the zone is held under before it is looked up.
pub fn account_hosted_zone<Eng: Send + Sync + 'static>(
    engine: &Eng,
    hosted_zone_id: &str,
) -> Option<AccountHostedZone> {
    let state = route53::state::service_state(engine)?;
    let bare = bare_hosted_zone_id(hosted_zone_id);
    let store = state.lock();
    let zone = store.zones.get(bare)?;
    Some(AccountHostedZone {
        id: zone.id.clone(),
        name: zone.name.clone(),
    })
}

/// The bare id in `value`: the last segment of a `/hostedzone/<id>` resource form, and the whole
/// value for an id that carries none.
///
/// The one reading of a caller-supplied hosted-zone id this service has, so the operations that
/// take one — the association's create and its delete — resolve the same zone from the same
/// value, whichever of the two forms Route 53 names a zone in it arrived as.
pub fn bare_hosted_zone_id(value: &str) -> &str {
    value.rsplit('/').next().unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an id is read down to the bare form the owning service holds a zone under, whichever
    /// of the two forms Route 53 names a zone in it arrived as.
    ///
    /// The rows span those forms and the values around them: the bare id, the resource form, a
    /// resource form of another depth, and no id at all.
    #[test]
    fn an_id_is_read_down_to_the_bare_form_the_zone_is_held_under() {
        let rows = [
            ("the bare id", "Z00000000A1627F7161AB", "Z00000000A1627F7161AB"),
            (
                "the resource form",
                "/hostedzone/Z00000000A1627F7161AB",
                "Z00000000A1627F7161AB",
            ),
            ("a deeper path", "a/b/Z1", "Z1"),
            ("no id at all", "", ""),
        ];
        for (case, asked, expected) in rows {
            let read = bare_hosted_zone_id(asked);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: an engine whose Route 53 holds no zone resolves no id at all — the position every
    /// engine is in before a zone is created, and the one a request naming an unheld zone is in.
    ///
    /// A zone the owning service DOES hold is asserted end to end, through Route 53's own
    /// `CreateHostedZone`, in this crate's hosted-zone association suite: nothing writes another
    /// service's store to stand in for it.
    #[test]
    fn an_engine_holding_no_zone_resolves_no_id() {
        let engine = ::engine::InMemoryEngine::new();
        for asked in [
            "Z00000000A1627F7161AB",
            "/hostedzone/Z00000000A1627F7161AB",
            "",
        ] {
            let answered = account_hosted_zone(&engine, asked);
            assert!(
                answered.is_none(),
                "case {asked:?}: expected no zone, got {answered:?}"
            );
        }
    }
}
