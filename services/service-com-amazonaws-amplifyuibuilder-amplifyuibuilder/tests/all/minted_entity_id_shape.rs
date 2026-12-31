// SPDX-License-Identifier: CC0-1.0

//! The SHAPE of the entity id every Amplify UI Builder create hands back, over every kind
//! this service mints one for.
//!
//! The RULE: an id this service mints for an entity addressed by the identifier triple
//! (`appId`, `environmentName`, `id`) is that kind's two-character prefix followed by
//! exactly eighteen characters of the digits and both cases of the Latin letters — a short
//! opaque service identifier, never a hyphenated UUID — and the id stays that same text
//! for the life of the entity, so it reads the entity back through the `{id}` label.
//!
//! The model leaves the spelling to the service: `Component$id`, `Form$id`, `Theme$id` and
//! `CodegenJob$id` all target `Uuid`, a bare string with no `@pattern` and no `@length`
//! (`smithy_query(query="shape",shape="Component,Form,Theme,CodegenJob,Uuid")`), and the
//! read, update and delete paths take that id as an `@httpLabel` with no constraint of
//! their own, so the shape asserted here is the service's recorded behaviour.
//!
//! The rows span what the rule generalises over: the entity KIND minted (component, form,
//! theme and codegen job — every kind whose create mints an id), the app environment minted
//! into (both halves of the key differ between the scopes), and the COUNT of entities minted
//! into one scope, since the shape holds of every draw and not just the first. The shape is
//! checked character by character here rather than through the crate's own minter, so an id
//! of another shape cannot make this suite pass, and every id is read back through its
//! kind's Get so a correctly shaped id that names nothing cannot either.
//!
//! The service is registered on one engine the way `core/router/src/lib.rs` registers it,
//! and the suite needs this service alone, so it lives with the crate that owns it.

use std::collections::BTreeSet;

use crate::codegen_job_scope::{create, emulator, read, Kind};

/// How many characters of the alphabet below follow an entity id's prefix.
const BODY_WIDTH: usize = 18;

/// How many entities of one kind each scope mints: more than one, so the shape is checked
/// over several draws rather than one, and small, so the suite stays quick.
const MINTS_PER_SCOPE: usize = 3;

/// Whether `value` is an entity id of the kind `prefix` names: the prefix exactly, then
/// [`BODY_WIDTH`] characters that are each a digit or a Latin letter of either case.
///
/// Spelled out here, not taken from the crate, so a minter that emits another shape — a
/// hyphenated UUID among them — fails these cases instead of redefining them.
pub(crate) fn is_entity_id(prefix: &str, value: &str) -> bool {
    let Some(body) = value.strip_prefix(prefix) else {
        return false;
    };
    body.len() == BODY_WIDTH && body.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// The prefix each kind's id is minted under: a component and the codegen job that renders
/// an app environment share one, a form and a theme have their own.
pub(crate) fn id_prefix(kind: Kind) -> &'static str {
    match kind {
        Kind::Component | Kind::CodegenJob => "c-",
        Kind::Form => "f-",
        Kind::Theme => "t-",
    }
}

/// The app environments the rows mint into: both halves of the (appId, environmentName) key
/// differ between them, so neither half alone separates the scopes.
fn scopes() -> [(&'static str, &'static str); 2] {
    [("d1234abcd", "staging"), ("d0mf86cg35xrtv", "production")]
}

/// Every create of this service hands back an id of its kind's shape, and that id reads the
/// entity back under the app environment it was minted into.
#[tokio::test]
async fn every_create_mints_an_id_of_its_kinds_shape() {
    let router = emulator();
    let mut everything: BTreeSet<String> = BTreeSet::new();

    for kind in Kind::ALL {
        let prefix = id_prefix(kind);
        for (app_id, environment) in scopes() {
            for index in 0..MINTS_PER_SCOPE {
                let case = format!("{kind:?} {index} in {app_id}/{environment}");
                let id = create(
                    &router,
                    kind,
                    app_id,
                    environment,
                    &format!("Shaped{kind:?}{index}"),
                )
                .await;

                assert!(
                    is_entity_id(prefix, &id),
                    "case {case:?}: expected an id of {prefix:?} and {BODY_WIDTH} letters or \
                     digits, got {id:?}"
                );
                assert!(
                    everything.insert(id.clone()),
                    "case {case:?}: the store reissued the id {id:?}"
                );

                // The shape is only worth anything if the id is the entity's handle: the
                // same text has to read it back through the kind's `{id}` label.
                let found = read(&router, kind, app_id, environment, &id).await;
                assert_eq!(
                    found.status, 200,
                    "case {case:?}: reading {id:?} back must answer 200, got {} with {:?}",
                    found.status, found.body
                );
                assert_eq!(
                    found.id(),
                    id,
                    "case {case:?}: the entity read back must carry the id it was minted \
                     with, got {:?}",
                    found.body
                );
            }
        }
    }
}

/// A minted id is NOT a hyphenated UUID: the shape the rule states excludes it, so the one
/// value space this service's ids used to be drawn from is pinned out explicitly, for every
/// kind.
#[tokio::test]
async fn no_minted_id_is_a_hyphenated_uuid() {
    let router = emulator();

    for kind in Kind::ALL {
        let id = create(&router, kind, "d1234abcd", "staging", "NotAUuid").await;
        let case = format!("{kind:?}");
        assert!(
            !id.contains('-') || id.starts_with(id_prefix(kind)),
            "case {case:?}: an entity id carries no hyphen beyond its prefix, got {id:?}"
        );
        assert_eq!(
            id.len(),
            id_prefix(kind).len() + BODY_WIDTH,
            "case {case:?}: an entity id is {} characters, not the 36 of a hyphenated UUID, \
             got {id:?}",
            id_prefix(kind).len() + BODY_WIDTH
        );
    }
}
