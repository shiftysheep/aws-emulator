// SPDX-License-Identifier: CC0-1.0

//! What the CATALOG's own rows must hold for a read of them to answer anything.
//!
//! The row a connector records is read over the entry of the same connection type
//! ([`ConnectionTypeEntry`]), so a row recording something about a mechanism that entry does
//! not publish is a row no read answers. This holds the two tables to one another over EVERY
//! row the catalog records, which is what keeps a row added later from being silently
//! unanswerable.

use super::*;

/// Every account of an authentication mechanism a connector's row records names a mechanism the
/// entry of that same connection type admits.
///
/// The account of a mechanism is published beside the value that names it
/// ([`authentication_type_description`](super::authentication_type_description)), so a row
/// recording an account for a mechanism the entry does not admit changes neither: it is a row
/// the catalog keeps and no read answers.
#[test]
fn every_recorded_account_of_a_mechanism_names_one_its_entry_admits() {
    for profile in CONNECTOR_PROFILES
        .iter()
        .chain(super::provider_api_connectors::PROVIDER_API_CONNECTORS)
    {
        let case = profile.connection_type;
        let entry = connection_type_entry(case)
            .unwrap_or_else(|| panic!("case {case}: the catalog records a row for no such type"));
        for (mechanism, account) in profile.authentication_type_descriptions {
            assert!(
                entry.authentication_types.contains(mechanism),
                "case {case}: this row publishes {mechanism} as {account:?}, which no read \
                 answers because the entry admits {:?}",
                entry.authentication_types
            );
        }
    }
}
