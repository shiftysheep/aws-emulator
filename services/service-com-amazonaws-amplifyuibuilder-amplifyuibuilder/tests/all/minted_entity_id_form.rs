// SPDX-License-Identifier: CC0-1.0

//! The minted entity id is the handle in the OTHER form an entity of this service is
//! addressed in: the `resourceArn` the tagging surface resolves.
//!
//! THE RULE: the id a create mints — the entity kind's two-character prefix followed by
//! eighteen characters of the digits and both cases of the Latin letters, never a hyphenated
//! UUID — is the identifier every later call carries for that entity, in the `{id}` label of
//! its member URI and as the last element of the ARN that names it. A caller that round-trips
//! the id a create answered therefore reaches the same entity through either form, and an id
//! of that shape that no create minted reaches none.
//!
//! `crate::minted_entity_id_shape` pins the shape itself and the `{id}`-label read it is the
//! handle for, over every kind and app environment; what is left to this suite is the ARN
//! form, which is where a client that persists, logs and re-presents an id sends it back. The
//! two helpers it needs — the shape and each kind's prefix — are that suite's, so the shape
//! is stated in exactly one place, and the ARN harness is
//! `crate::resource_tagging`'s, so no second spelling of the ARN can drift from it.
//!
//! The rows span what the rule generalises over: the entity KIND addressed (component, form,
//! theme and codegen job — every kind whose create mints an id, across the three different
//! prefixes), and whether the id the ARN carries was minted at all, so neither answer of the
//! ARN lookup can be the same answer for everything. Every call goes through the router, so a
//! row drives the same deserialize -> handle -> serialize path a client does.
//!
//! The suite needs this service alone, so it lives with the crate that owns it.

use crate::codegen_job_scope::{create, emulator, Kind, APP_ID, ENVIRONMENT};
use crate::minted_entity_id_shape::{id_prefix, is_entity_id};
use crate::resource_tagging::{arn, list_tags, NOT_FOUND_MESSAGE};

/// An entity id of the right shape that no create ever minted: the prefix is each kind's
/// own, and the eighteen characters after it are written out here rather than drawn, so the
/// row differs from a minted id only in having been minted.
fn unminted_id(kind: Kind) -> String {
    format!("{}Zz0000000000000000", id_prefix(kind))
}

/// The id a create minted addresses its entity through the ARN form as well as through the
/// `{id}` label: the tag set of every kind is reported for the ARN built from the minted id,
/// and an ARN carrying an id of the same shape that nothing minted names no entity at all.
#[tokio::test]
async fn a_minted_entity_id_addresses_its_entity_through_the_arn_form() {
    let router = emulator();

    for kind in Kind::ALL {
        let case = format!("{kind:?}");
        let id = create(
            &router,
            kind,
            APP_ID,
            ENVIRONMENT,
            &format!("Addressed{kind:?}"),
        )
        .await;
        assert!(
            is_entity_id(id_prefix(kind), &id),
            "case {case:?}: expected an id of {:?} and eighteen letters or digits, got {id:?}",
            id_prefix(kind)
        );

        let found = list_tags(&router, &arn(kind.collection(), APP_ID, ENVIRONMENT, &id)).await;
        assert_eq!(
            found.status, 200,
            "case {case:?}: the ARN carrying the minted id {id:?} must name the entity, got {} \
             with {:?}",
            found.status, found.body
        );

        // The same lookup through an id of the same shape that nothing minted reaches no
        // entity, so the answer above belongs to the minted id rather than to the shape.
        let unminted = unminted_id(kind);
        let missing = list_tags(
            &router,
            &arn(kind.collection(), APP_ID, ENVIRONMENT, &unminted),
        )
        .await;
        assert_eq!(
            missing.status, 404,
            "case {case:?}: the ARN carrying the unminted id {unminted:?} must name no entity, \
             got {} with {:?}",
            missing.status, missing.body
        );
        assert_eq!(
            missing.message(),
            NOT_FOUND_MESSAGE,
            "case {case:?}: the refusal must carry the tagging layer's own sentence, got {:?}",
            missing.message()
        );
    }
}
