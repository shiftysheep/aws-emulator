// SPDX-License-Identifier: CC0-1.0

//! The Data Catalog's BUSINESS CONTEXT AND SEARCH setting — the catalog discovery mode
//! `PutCatalogDiscovery` writes and `GetCatalogDiscovery` reports.
//!
//! An ACCOUNT SINGLETON, like the Glue Identity Center configuration
//! ([`ComAmazonawsGlueAwsglueState::identity_center_configuration`]): the write carries its
//! `Mode` and nothing else and the read carries nothing at all, so the account is the whole
//! address of the setting and there is at most one of it. It sits beside the catalog tree
//! rather than inside it because no operation that addresses it names a `CatalogId`.
//!
//! The mode is held as the write sent it, so the read answers whichever of the modelled
//! values was last written, and an account no write has reached reports the mode the feature
//! is OFF in ([`CATALOG_DISCOVERY_OPTED_OUT`]) — "Set `Mode` to `OPTED_IN` to turn it on, or
//! to `OPTED_OUT` to turn it off" (`PutCatalogDiscovery`), so being turned on is what a call
//! does and not where an account starts.

use super::*;

/// `CatalogDiscoveryMode`'s value for a Data Catalog business context and search is turned
/// ON for: one of the two the enumerated type declares (`OPTED_IN | OPTED_OUT`).
pub const CATALOG_DISCOVERY_OPTED_IN: &str = "OPTED_IN";

/// `CatalogDiscoveryMode`'s other value, for a Data Catalog it is turned OFF for — and the
/// mode an account reports while no write has set one, for the reason this module's header
/// states.
pub const CATALOG_DISCOVERY_OPTED_OUT: &str = "OPTED_OUT";

impl ComAmazonawsGlueAwsglueState {
    /// The catalog discovery mode this account's Data Catalog is in: the one the last write
    /// set, or [`CATALOG_DISCOVERY_OPTED_OUT`] while no write has set one.
    ///
    /// Both surfaces of the setting answer through this, so the mode a write reports is the
    /// mode every later read reports.
    #[must_use]
    pub fn reported_catalog_discovery_mode(&self) -> String {
        self.catalog_discovery_mode
            .clone()
            .unwrap_or_else(|| CATALOG_DISCOVERY_OPTED_OUT.to_string())
    }

    /// Set this account's catalog discovery mode to `mode`, the value the write carried.
    ///
    /// The value is stored as the request spelled it — the enumerated type's own values are
    /// the only ones that reach a handler, because a value outside the set is refused ahead
    /// of it — so a write that sets the mode already set leaves the setting exactly as it
    /// was, which is what "a call with the mode that is already set has no effect"
    /// (`PutCatalogDiscovery`) describes.
    pub fn set_catalog_discovery_mode(&mut self, mode: &str) {
        self.catalog_discovery_mode = Some(mode.to_string());
    }
}
