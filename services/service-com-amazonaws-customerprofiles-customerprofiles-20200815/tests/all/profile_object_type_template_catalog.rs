// SPDX-License-Identifier: CC0-1.0

//! The published profile-object-type template catalogue as SERVICE-MANAGED reference data.
//!
//! The rule under test: `ListProfileObjectTypeTemplates` is bound to `GET /templates` and
//! takes no domain (`smithy_query(query="operation",
//! operation="ListProfileObjectTypeTemplates")`), so the catalogue it reports is the
//! service's own — the same set, in the same order, whether the caller holds no domain or
//! several, and whatever object types the caller has defined. No client request can change
//! it, and reading it changes nothing either.
//!
//! WHICH templates it holds and how each identity is spelled is pinned by the table in
//! `tests/all/published_template_catalog.rs`; what is asserted here is that the answer does
//! not depend on the caller's own state.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing is this crate's one test harness, in
//! `tests/all/domain_profile_lifecycle.rs`.

use serde_json::json;

use crate::domain_profile_lifecycle::Emulator;
use crate::profile_object_type_template_surface::listed_templates;

/// RULE: the catalogue is not scoped to a domain, so the listing answers the same thing on a
/// fresh account as it does for a caller holding domains and object types of its own.
///
/// The rows the comparison spans are the whole catalogue, read before any domain exists and
/// again after the caller has created two domains and an object type built from a published
/// template.
#[tokio::test]
async fn the_catalogue_does_not_depend_on_the_callers_own_domains() {
    let emulator = Emulator::new();

    let (fresh, fresh_token) =
        listed_templates(&emulator, "a fresh account", "?max-results=100").await;
    assert!(
        !fresh.is_empty(),
        "expected a fresh account to be served the published catalogue, got {fresh:?}"
    );

    emulator.create_domain("catalogdom", 30).await;
    emulator.create_domain("othercatalogdom", 30).await;
    let (status, created) = emulator
        .send(
            "PUT",
            "/domains/catalogdom/object-types/CallersOwnType",
            Some(json!({
                "Description": "an object type of this caller's own",
                "TemplateId": "Servicenow-task",
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected a definition built from a published template to be stored, \
         got {status} {created:?}"
    );

    let (again, again_token) =
        listed_templates(&emulator, "two domains later", "?max-results=100").await;
    assert_eq!(
        (again, again_token),
        (fresh, fresh_token),
        "expected the published catalogue to be the same for a caller holding domains and \
         object types as for a fresh account"
    );
}
