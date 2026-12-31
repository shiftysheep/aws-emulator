// SPDX-License-Identifier: CC0-1.0

//! The ONE registry rule the Slack workspace REMOVAL decides by, together with the
//! readers that decide presence.
//!
//! The rule under test: a Slack workspace is registered to this account exactly when the
//! account's workspace registry holds its `teamId`, so the operation that REMOVES one
//! answers from that same fact — a `teamId` the registry holds is taken out of it, with
//! the channel configurations that lived inside the workspace (a Slack channel
//! configuration lives inside a registered workspace), and a `teamId` it does not hold is
//! the modelled `ResourceNotFoundException` for a Slack workspace configuration.
//!
//! So `DeleteSlackWorkspaceConfiguration` and the registry's other readers can never
//! disagree about one `teamId`: wherever the delete removes, the documented workspace
//! precondition the channel-configuration ADD enforces was being served and the listing
//! reported the workspace; wherever the delete answers its miss, that add answers its
//! own documented conflict and the listing reports nothing for it; and a registration of
//! the removed workspace is served again, because the registry is what each of them reads.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts, reusing the harness in [`crate::slack_channel_configurations`], the refusal and
//! request helpers in [`crate::channel_configuration_workspace_precondition`] and
//! [`crate::delete_slack_workspace_configuration`], and the workspace listing helpers in
//! [`crate::slack_workspace_configurations`], so an answer that is not computed from the
//! persisted registry cannot pass. The test is a table whose rows differ along what the
//! rule generalises over: the `teamId` form and length (the shared spread, which covers
//! both published `len 1..256` bounds) and how many channel configurations the removed
//! workspace holds (none, one, several).

use serde_json::json;

use crate::channel_configuration_workspace_precondition::{
    assert_channel_not_found, assert_workspace_conflict, create_body, team_ids,
};
use crate::delete_slack_workspace_configuration::assert_not_found;
use crate::slack_channel_configurations::Emulator;
use crate::slack_workspace_configurations::{list_workspaces, reported, reported_team_ids};

/// A second workspace every row keeps registered, with a channel configuration of its
/// own, so each assertion is about the `teamId` the request named and not about an
/// emptied account.
const NEIGHBOUR_TEAM: &str = "T999ZZZZZZZ";
const NEIGHBOUR_CHANNEL: &str = "C999ZZZZZZZ";

/// The channel ids a row configures inside the workspace it then deletes; a row takes a
/// prefix of them, so the rows differ in how much the removed workspace holds.
const CHANNEL_IDS: [&str; 3] = ["C01234A5BCD", "C-two", "C-three"];

/// The team ids `ListSlackWorkspaceConfigurations` reports — the registry read back over
/// the wire.
async fn listed_team_ids(emulator: &Emulator, case: &str) -> Vec<String> {
    let reply = list_workspaces(emulator, None).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the workspace listing must answer HTTP 200, got {} / {}",
        reply.status, reply.body
    );
    reported_team_ids(&reported(&reply))
}

#[tokio::test]
async fn the_workspace_delete_and_the_registry_readers_answer_one_team_id_the_same_way() {
    for (index, (label, team_id)) in team_ids().into_iter().enumerate() {
        // How much the row's workspace holds when it is deleted: none, one, or several.
        let channel_ids = &CHANNEL_IDS[..index % (CHANNEL_IDS.len() + 1)];
        let case = format!("{label}, {} channels configured", channel_ids.len());
        let emulator = Emulator::new();
        assert_eq!(
            emulator.register_workspace(NEIGHBOUR_TEAM).await.status,
            200,
            "case {case:?}: the neighbour workspace must be registered"
        );
        let neighbours_channel = emulator
            .create(create_body(NEIGHBOUR_TEAM, NEIGHBOUR_CHANNEL))
            .await;
        assert_eq!(
            neighbours_channel.status, 200,
            "case {case:?}: the neighbour's channel must be created, got {} / {}",
            neighbours_channel.status, neighbours_channel.body
        );

        // Before any registration the registry holds nothing for the team, so the delete
        // misses — twice, because a refused delete changes nothing — and the create path
        // answers its documented conflict.
        for attempt in 1..=2 {
            assert_not_found(
                &format!("{case} / never registered, attempt {attempt}"),
                &team_id,
                &emulator.delete_workspace(&team_id).await,
            );
        }
        assert_workspace_conflict(
            &format!("{case} / never registered"),
            &team_id,
            &emulator.create(create_body(&team_id, CHANNEL_IDS[0])).await,
        );

        // Registering it flips that one registry fact: the create path is served, and so
        // are the row's channel configurations.
        assert_eq!(
            emulator.register_workspace(&team_id).await.status,
            200,
            "case {case:?}: the workspace must be registered"
        );
        for channel_id in channel_ids {
            let created = emulator.create(create_body(&team_id, channel_id)).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the fixture channel {channel_id:?} must be created, \
                 got {} / {}",
                created.status, created.body
            );
            assert!(
                emulator.listed(&team_id, channel_id).await.is_some(),
                "case {case:?}: expected channel {channel_id:?} to be stored, got {}",
                emulator.list(None).await.body
            );
        }

        // The delete reads the same fact, so it removes rather than misses.
        let deleted = emulator.delete_workspace(&team_id).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected the delete of a held workspace to answer HTTP 200, \
             got {} / {}",
            deleted.status, deleted.body
        );
        assert_eq!(
            deleted.body,
            json!({}),
            "case {case:?}: the output shape has no members, got {}",
            deleted.body
        );

        // And the readers move with it: a second delete misses, a channel-configuration ADD
        // refuses again, the listing reports only the neighbour, and the workspace's
        // channel configurations went with it — so the channel delete finds no
        // configuration to remove either.
        assert_not_found(
            &format!("{case} / second delete"),
            &team_id,
            &emulator.delete_workspace(&team_id).await,
        );
        assert_workspace_conflict(
            &format!("{case} / deleted"),
            &team_id,
            &emulator
                .create(create_body(&team_id, "C-after-the-delete"))
                .await,
        );
        assert_eq!(
            listed_team_ids(&emulator, &case).await,
            vec![NEIGHBOUR_TEAM.to_string()],
            "case {case:?}: expected only the neighbour to be listed after the delete"
        );
        for channel_id in channel_ids {
            assert!(
                emulator.listed(&team_id, channel_id).await.is_none(),
                "case {case:?}: expected channel {channel_id:?} to go with its workspace, \
                 got {}",
                emulator.list(None).await.body
            );
            assert_channel_not_found(
                &format!("{case} / channel {channel_id} after the cascade"),
                &team_id,
                channel_id,
                &emulator.delete(&team_id, channel_id).await,
            );
        }

        // Nothing else in the account moved: the neighbour still holds its channel
        // configuration, and the register path reads the freed registry too, so the same
        // workspace is registrable again and then held by every reader.
        assert!(
            emulator
                .listed(NEIGHBOUR_TEAM, NEIGHBOUR_CHANNEL)
                .await
                .is_some(),
            "case {case:?}: expected the neighbour's channel to survive, got {}",
            emulator.list(None).await.body
        );
        assert_eq!(
            emulator.register_workspace(&team_id).await.status,
            200,
            "case {case:?}: the workspace must be registrable again"
        );
        let again = emulator
            .create(create_body(&team_id, "C-after-the-delete"))
            .await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: expected the create path to be served in the re-registered \
             workspace, got {} / {}",
            again.status, again.body
        );
        assert_eq!(
            emulator.delete_workspace(&team_id).await.status,
            200,
            "case {case:?}: the re-registered workspace must be deletable again"
        );
    }
}
