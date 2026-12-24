// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a cache parameter read publishes a row AT ALL for,
//! and for what a write to one of those rows does.
//!
//! The rule under test: a family publishes exactly the rows its engine's
//! published table carries for its line — so a setting the catalog carries no
//! row for is published by no family and moves no row after it out of the
//! published order — and a row published as the SERVICE's own
//! (`Parameter$IsModifiable` `false`) is refused to a write while keeping the
//! engine's value under `Source` `system`. The per-row metadata those rows
//! report is read back by [`crate::published_parameter_catalog_rows`].
//!
//! Every assertion goes over the wire through the same router the production
//! emulator mounts, reusing the harness in [`crate::harness`], the parameter
//! scanners in [`crate::describe_cache_parameters`] and the writer drivers in
//! [`crate::modify_cache_parameter_group`]; only the HTTP status and the XML
//! body are inspected, so an answer that was not projected from the persisted
//! catalog cannot pass.
//!
//! The tables range over what the rule generalises over — the SETTING (the list
//! encoding's size under both of its spellings, the script-busy threshold and
//! the client limit), the FAMILY that publishes it (published lines of the Redis
//! OSS-compatible catalog above and below the Redis OSS 7.0 rename, under both
//! the Redis OSS and the Valkey naming), the ENGINE whose catalog a name belongs
//! to, and, for the row whose value set states discrete values in front of a
//! range, each of those published values — so the one row and the one family a
//! recorded call happens to name are each one row of many.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::describe_cache_parameters::{create_group, describe_ok, paged_names, reported};
use crate::harness::{Emulator, Reply};
use crate::modify_cache_parameter_group::{effective, modify, refused};

/// One write a client attempts on a row the catalog publishes as the SERVICE's
/// own: the family, the parameter and the value asked for.
///
/// The values are the ones the row's own published set covers — each of the five
/// discrete size values of the list encoding's published set
/// (`-5,-4,-3,-2,-1,1-`), an entry count out of its range, the one value the
/// script-busy threshold's set states and a count inside the client limit's
/// range — so what refuses the write is the row's modifiability rather than the
/// value being outside the published set. Those sets themselves are read back by
/// [`crate::published_parameter_catalog_rows`].
const REFUSED_WRITES: [(&str, &str, &str); 10] = [
    ("redis7", "list-max-listpack-size", "-5"),
    ("redis7", "list-max-listpack-size", "-4"),
    ("redis7", "list-max-listpack-size", "-3"),
    ("redis7", "list-max-listpack-size", "-2"),
    ("redis7", "list-max-listpack-size", "-1"),
    ("redis7", "list-max-listpack-size", "128"),
    ("redis6.x", "list-max-ziplist-size", "-5"),
    ("valkey9", "list-max-listpack-size", "1"),
    ("redis7", "lua-time-limit", "5000"),
    ("redis7", "maxclients", "65000"),
];

/// Settings no published family of this service carries a row for, with the
/// family a request names them on.
///
/// Three kinds: an engine setting the published catalog states no row for at all
/// (the eviction tenacity the engine gained in its 6.2 release, which the
/// published tables do not carry — a row published here would sit between the
/// client limit and the eviction policy and move every row after it), a setting
/// of the OTHER engine's catalog, named on a family of this one, and the
/// engine's handling of a command a replica cannot apply, which the published
/// tables carry no row for either — a row published for it would sit between the
/// keyspace notifications and the protocol element bound (see
/// [`crate::published_row_columns_and_order`]).
const UNPUBLISHED_ROWS: [(&str, &str); 7] = [
    ("redis7", "maxmemory-eviction-tenacity"),
    ("redis6.x", "maxmemory-eviction-tenacity"),
    ("valkey9", "maxmemory-eviction-tenacity"),
    ("redis7", "max_item_size"),
    ("redis7", "propagation-error-behavior"),
    ("valkey7", "propagation-error-behavior"),
    ("valkey9", "propagation-error-behavior"),
];

/// The default group of `family`.
fn default_group(family: &str) -> String {
    format!("default.{family}")
}

/// Read the whole catalog of `group` in one page: the documented maximum
/// `MaxRecords` is 100, which is above every published family's parameter count.
async fn describe_whole(emulator: &Emulator, group: &str) -> Reply {
    describe_ok(emulator, group, &[("MaxRecords", "100")]).await
}

/// A group of `family`'s own, named for `index`.
async fn own_group(emulator: &Emulator, index: usize, family: &str) -> String {
    let group = format!("row-facts-{index}");
    create_group(emulator, &group, family).await;
    group
}

#[tokio::test]
async fn a_row_the_catalog_publishes_as_the_services_own_is_refused_to_a_write() {
    let emulator = Emulator::new();

    for (index, (family, parameter, value)) in REFUSED_WRITES.into_iter().enumerate() {
        let group = own_group(&emulator, 100 + index, family).await;
        let case = format!("{family}/{parameter}={value:?}");
        let (before, source_before) = effective(&emulator, &case, &group, parameter).await;

        let reply = modify(&emulator, &group, &[(parameter, value)]).await;
        let message = refused(&case, &reply, 400, "InvalidParameterValue").to_string();
        assert_eq!(
            message,
            format!("The parameter {parameter} cannot be modified."),
            "case {case}: expected the refusal of a parameter the catalog publishes as the \
             service's own, got {message}"
        );

        // The refused write changes nothing: the row still reports the engine's
        // own value under the service's source.
        let (after, source_after) = effective(&emulator, &case, &group, parameter).await;
        assert_eq!(
            (after.as_str(), source_after.as_str()),
            (before.as_str(), state::PARAMETER_SOURCE_SYSTEM),
            "case {case}: expected the engine's own value {before:?} under source {}, got \
             {after:?}/{source_after:?}",
            state::PARAMETER_SOURCE_SYSTEM
        );
        assert_eq!(
            source_before,
            state::PARAMETER_SOURCE_SYSTEM,
            "case {case}: the row is the service's own before the write too, got {source_before:?}"
        );
    }
}

#[tokio::test]
async fn a_setting_the_catalog_carries_no_row_for_is_published_by_no_family() {
    let emulator = Emulator::new();

    for (index, (family, parameter)) in UNPUBLISHED_ROWS.into_iter().enumerate() {
        let group = own_group(&emulator, 200 + index, family).await;
        let case = format!("{family}/{parameter}");
        let reply = describe_whole(&emulator, &group).await;
        let published: Vec<String> = reported(&reply)
            .into_iter()
            .map(|row| row.name)
            .filter(|name| name == parameter)
            .collect();
        assert!(
            published.is_empty(),
            "case {case}: a setting the published catalog carries no row for is reported by no \
             read, got {published:?}"
        );

        // And a write naming it is refused as a parameter the family publishes
        // none of, rather than creating a row the catalog does not have.
        let reply = modify(&emulator, &group, &[(parameter, "1")]).await;
        let message = refused(&case, &reply, 400, "InvalidParameterValue").to_string();
        assert_eq!(
            message,
            state::unknown_parameter_message(parameter),
            "case {case}: expected the refusal for a parameter the family publishes none of, got \
             {message}"
        );
    }
}

#[tokio::test]
async fn the_published_order_carries_no_row_between_the_client_limit_and_the_eviction_policy() {
    let emulator = Emulator::new();

    // Every Redis OSS-compatible family publishes both rows — the client limit
    // and the eviction policy arrived with the oldest line this service
    // publishes — and the published order puts them side by side, so a client
    // that indexes the paged list finds the policy right behind the limit. A row
    // the catalog should not carry would show up exactly here.
    for family in state::PARAMETER_GROUP_FAMILIES {
        let engine = state::family_engine(family);
        if engine != state::DEFAULT_ENGINE && engine != state::ENGINE_VALKEY {
            continue;
        }
        let reply = describe_whole(&emulator, &default_group(family)).await;
        let names = paged_names(&reply);
        let limit = names
            .iter()
            .position(|name| name == "maxclients")
            .unwrap_or_else(|| panic!("case {family}: the client limit is published, got {names:?}"));
        assert_eq!(
            names.get(limit + 1).map(String::as_str),
            Some("maxmemory-policy"),
            "case {family}: expected the eviction policy right behind the client limit at \
             position {limit}, got {names:?}"
        );
    }
}
