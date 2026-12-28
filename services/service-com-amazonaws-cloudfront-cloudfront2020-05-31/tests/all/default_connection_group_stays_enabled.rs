// SPDX-License-Identifier: CC0-1.0

//! The account's DEFAULT connection group cannot be switched off, end to end over HTTP.
//!
//! RULE: "When you first create a distribution tenant and you don't specify a connection group,
//! CloudFront will automatically create a default connection group for you"
//! (`smithy_query(query="shape",shape="ConnectionGroup")`), and every tenant that names no
//! group of its own is answered through it — so `UpdateConnectionGroup` refuses `Enabled`
//! `false` on THAT group with `InvalidArgument` (HTTP 400) under one fixed sentence, and the
//! group is left exactly as it was: still the default one, still enabled, at the version it
//! already stood at. Any OTHER group of the account takes the member as submitted.
//!
//! What the rows span: the refused side — `Enabled` `false` alone, beside the other boolean the
//! update submits at each of its settings — and the admitted side, which is what keeps the rule
//! from being "this group is immutable": `Enabled` `true` on the default group, and `Enabled`
//! `false` on a group the account created itself.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes. The harness (the router, the request helpers and the element scanner) is the
//! [`crate::distribution_lifecycle`] suite's, the connection group calls are
//! [`crate::connection_groups`]'s and [`crate::connection_group_update`]'s, and the multi-tenant
//! distribution a tenant is created under is
//! [`crate::distribution_tenant_lifecycle`]'s — reused rather than copied.

use smithy_server_runtime::MultiServiceRouter;

use crate::connection_group_update::update_connection_group;
use crate::connection_groups::{create_connection_group, get_connection_group};
use crate::distribution_lifecycle::{emulator, Answer, API_VERSION};
use crate::distribution_tenant_lifecycle::{
    create_distribution_tenant, managed_certificate_request, multi_tenant_distribution,
};

/// The sentence the refusal states, written out as the service emits it: fixed text with no
/// variable part, so neither the group's id nor its name reaches it. Written as a LITERAL
/// rather than read off the crate's constant, so a change to that constant fails this suite.
const CANNOT_DISABLE: &str = "You cannot disable the default connection group.";

/// The account's default connection group, created by the first distribution tenant that names
/// no group of its own: its `(Id, ETag)`.
///
/// Created through the API that creates it rather than written into the store, so the group
/// under test is the one the service itself minted.
async fn default_connection_group(router: &MultiServiceRouter) -> (String, String) {
    let distribution_id = multi_tenant_distribution(router, "ref-default-connection-group").await;
    let body = format!(
        "<CreateDistributionTenantRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <DistributionId>{distribution_id}</DistributionId>\
         <Name>default-group-tenant</Name>\
         <Domains><member><Domain>default-group-tenant.example.com</Domain></member></Domains>\
         <Parameters><member><Name>tenantName</Name><Value>acme</Value></member></Parameters>{}\
         </CreateDistributionTenantRequest>",
        managed_certificate_request()
    );
    let created = create_distribution_tenant(router, &body).await;
    assert_eq!(
        created.status, 201,
        "setup: expected the tenant to be created, got {} with {}",
        created.status, created.raw
    );
    let id = created
        .root()
        .text_at("ConnectionGroupId")
        .expect("a created tenant names the connection group it is answered through")
        .to_string();

    let read = read_group(router, "setup", &id).await;
    assert_eq!(
        read.root().text_at("IsDefault"),
        Some("true"),
        "setup: the group a tenant that named none is answered through is the account's \
         default one, got {}",
        read.raw
    );
    (id, read.header("etag").to_string())
}

/// `GetConnectionGroup`, asserted to answer.
async fn read_group(router: &MultiServiceRouter, case: &str, id: &str) -> Answer {
    let read = get_connection_group(router, id).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected the connection group to read back, got {} with {}",
        read.status, read.raw
    );
    read
}

/// RULE: `Enabled` `false` on the account's default connection group is refused, whatever else
/// the update states, and the group goes on answering at the version it stood at.
#[tokio::test]
async fn the_default_connection_group_cannot_be_disabled() {
    let router = emulator();
    let (id, etag) = default_connection_group(&router).await;

    // (case, the Ipv6Enabled the update states beside Enabled false)
    let rows: [(&str, Option<bool>); 3] = [
        ("Enabled false by itself", None),
        ("Enabled false beside Ipv6Enabled true", Some(true)),
        ("Enabled false beside Ipv6Enabled false", Some(false)),
    ];
    for (case, ipv6_enabled) in rows {
        let refused =
            update_connection_group(&router, &id, &etag, None, Some(false), ipv6_enabled).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {}",
            refused.status, refused.raw
        );
        assert_eq!(
            refused.error_code(),
            "InvalidArgument",
            "case {case:?}: expected InvalidArgument, got {:?} with {}",
            refused.error_code(),
            refused.raw
        );
        let message = refused.root().find_text("Message").unwrap_or_default();
        assert_eq!(
            message, CANNOT_DISABLE,
            "case {case:?}: expected {CANNOT_DISABLE:?}, got {message:?}"
        );
        assert!(
            !message.contains(id.as_str()),
            "case {case:?}: the sentence names no part of the request, but it carries {id:?}: \
             {message:?}"
        );

        // The refusal wrote nothing: the group is still the default one, still enabled, and
        // still at the version the caller matched on.
        let read = read_group(&router, case, &id).await;
        assert_eq!(
            read.root().text_at("Enabled"),
            Some("true"),
            "case {case:?}: the default group goes on answering, got {}",
            read.raw
        );
        assert_eq!(
            read.root().text_at("IsDefault"),
            Some("true"),
            "case {case:?}: the group is still the account's default one, got {}",
            read.raw
        );
        assert_eq!(
            read.header("etag"),
            etag,
            "case {case:?}: a refused update mints no new version, got {:?}",
            read.header("etag")
        );
    }
}

/// RULE, the other way round: the refusal is about the DEFAULT group and about `Enabled`
/// `false` — a group the account created itself takes the member as submitted, and the default
/// group takes every other update it is given.
#[tokio::test]
async fn every_other_connection_group_update_lands() {
    let router = emulator();
    let (default_id, default_etag) = default_connection_group(&router).await;

    // A group of the account's own: the same member on it is the ordinary update.
    let created = create_connection_group(
        &router,
        &format!(
            "<CreateConnectionGroupRequest \
             xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
             <Name>a-group-of-its-own</Name></CreateConnectionGroupRequest>"
        ),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case \"a group of the account's own\": expected HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let own_id = created
        .root()
        .text_at("Id")
        .expect("the created group carries an Id")
        .to_string();
    let own_etag = created.header("etag").to_string();

    let disabled =
        update_connection_group(&router, &own_id, &own_etag, None, Some(false), None).await;
    assert_eq!(
        disabled.status, 200,
        "case \"a group of the account's own\": expected the update to land, got {} with {}",
        disabled.status, disabled.raw
    );
    let read = read_group(&router, "a group of the account's own", &own_id).await;
    assert_eq!(
        read.root().text_at("Enabled"),
        Some("false"),
        "case \"a group of the account's own\": expected the group to read back disabled, got {}",
        read.raw
    );
    assert_eq!(
        read.root().text_at("IsDefault"),
        Some("false"),
        "case \"a group of the account's own\": a group a create made is not the default one, \
         got {}",
        read.raw
    );

    // And on the DEFAULT group: the member stated as the value it already carries, and the
    // other boolean the update submits, both land.
    for (case, enabled, ipv6_enabled) in [
        ("Enabled true on the default group", Some(true), None),
        ("Ipv6Enabled on the default group", None, Some(false)),
    ] {
        let etag = read_group(&router, case, &default_id)
            .await
            .header("etag")
            .to_string();
        let answer =
            update_connection_group(&router, &default_id, &etag, None, enabled, ipv6_enabled).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the update to land, got {} with {}",
            answer.status, answer.raw
        );
        let read = read_group(&router, case, &default_id).await;
        assert_eq!(
            read.root().text_at("Enabled"),
            Some("true"),
            "case {case:?}: the default group goes on answering, got {}",
            read.raw
        );
        assert_ne!(
            read.header("etag"),
            default_etag,
            "case {case:?}: an update that lands mints a new version"
        );
    }
}
