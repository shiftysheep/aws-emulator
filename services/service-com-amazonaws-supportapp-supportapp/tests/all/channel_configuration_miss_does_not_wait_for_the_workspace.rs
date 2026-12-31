// SPDX-License-Identifier: CC0-1.0

//! The FIRST call a client makes about a Slack channel configuration it never created.
//!
//! RULE: an operation that acts on an EXISTING Slack channel configuration resolves the
//! configuration the request IDENTIFIES — its whole `(teamId, channelId)` pair — and a pair
//! this account holds no configuration for is the modelled `ResourceNotFoundException`
//! (HTTP 404), "The specified resource is missing or doesn't exist, such as an account
//! alias, Slack channel configuration, or Slack workspace configuration"
//! (`smithy_query(query="operation",
//! operation="UpdateSlackChannelConfiguration,DeleteSlackChannelConfiguration",
//! model_path="services/service-com-amazonaws-supportapp-supportapp/smithy-model/com-amazonaws-supportapp-supportapp.json")`).
//! That answer does not turn on the account's Slack workspace registry: an account holding
//! no configuration for the pair has nothing to change and nothing to remove whether or not
//! it ever added the workspace that pair names, so the miss is what the FIRST such call
//! gets, on an account that has added nothing at all. The documented
//! `ConflictException` (HTTP 409) — "Add, update, or delete a Slack channel configuration
//! before you add a Slack workspace to your Amazon Web Services account"
//! (`smithy_query(query="doc", shape="ConflictException")`) — belongs to the write that ADDS
//! one, which has no configuration to resolve: a `teamId` the registry does not hold names
//! no workspace to add a configuration to.
//!
//! The rows span what the rule generalises over: which of the two operations acting on an
//! existing configuration is called, the form and length of the ids (both published
//! `len 1..256` bounds, a punctuated pair, an all-digit pair), and what the account holds —
//! nothing at all, another workspace with its own configuration, and the same workspace the
//! request names. The last test walks one pair from "nothing added" to "configured" and back,
//! so every answer is read off the account's persisted state rather than from the request.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts, reusing the harness in [`crate::slack_channel_configurations`].

use crate::channel_configuration_workspace_precondition::{
    assert_channel_not_found, assert_workspace_conflict, create_body, update_body,
};
use crate::slack_channel_configurations::{Emulator, Reply};

/// `teamId` and `channelId` are `len 1..256, pattern ^\S+$`
/// (`smithy_query(query="operation", operation="DeleteSlackChannelConfiguration")`), so the
/// rows sit at both published bounds.
const SLACK_ID_MAX_LEN: usize = 256;

/// The workspace a row can keep registered beside the one it names, with a configuration of
/// its own, so no answer below comes from an account that holds nothing at all.
const NEIGHBOUR_TEAM: &str = "TNEIGHBOURX";
/// See [`NEIGHBOUR_TEAM`].
const NEIGHBOUR_CHANNEL: &str = "CNEIGHBOURX";

/// Which operation acting on an existing configuration a row drives.
#[derive(Debug, Clone, Copy)]
enum Existing {
    Update,
    Delete,
}

impl Existing {
    /// Both operations of this service that act on a configuration which must already
    /// exist.
    const BOTH: [Existing; 2] = [Existing::Update, Existing::Delete];

    /// The modelled operation name, as the case labels report it.
    fn operation(self) -> &'static str {
        match self {
            Existing::Update => "UpdateSlackChannelConfiguration",
            Existing::Delete => "DeleteSlackChannelConfiguration",
        }
    }

    /// Drive it over the wire for `(team_id, channel_id)`, with a request every modelled
    /// constraint and the documented severity rule admit, so the only thing left that can
    /// refuse it is the account's state.
    async fn call(self, emulator: &Emulator, team_id: &str, channel_id: &str) -> Reply {
        match self {
            Existing::Update => emulator.update(update_body(team_id, channel_id)).await,
            Existing::Delete => emulator.delete(team_id, channel_id).await,
        }
    }
}

/// What the account holds when the call arrives — none of it a configuration for the pair
/// the row names.
#[derive(Debug, Clone, Copy)]
enum Holds {
    /// Nothing: no workspace was ever added.
    Nothing,
    /// Another workspace, with a configuration of its own.
    AnotherWorkspace,
    /// The very workspace the request names, with no configuration in it.
    TheNamedWorkspace,
}

/// One row: the pair the call names, and what the account holds besides.
struct Case {
    label: &'static str,
    team_id: String,
    channel_id: String,
    holds: Holds,
}

/// The rows: the published id bounds and several id forms, against each thing the account
/// can hold short of the configuration itself.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "Slack-shaped ids on an account that has added nothing",
            team_id: "T99999ZZZZZ".to_string(),
            channel_id: "C01234A5BCD".to_string(),
            holds: Holds::Nothing,
        },
        Case {
            label: "the shortest legal ids on an account that has added nothing",
            team_id: "T".to_string(),
            channel_id: "C".to_string(),
            holds: Holds::Nothing,
        },
        Case {
            label: "the longest legal ids, another workspace configured",
            team_id: "T".repeat(SLACK_ID_MAX_LEN),
            channel_id: "C".repeat(SLACK_ID_MAX_LEN),
            holds: Holds::AnotherWorkspace,
        },
        Case {
            label: "a punctuated pair, another workspace configured",
            team_id: "T-mixed.Case_9".to_string(),
            channel_id: "C#9/x".to_string(),
            holds: Holds::AnotherWorkspace,
        },
        Case {
            label: "all-digit ids, the named workspace added and empty",
            team_id: "0123456789".to_string(),
            channel_id: "9876543210".to_string(),
            holds: Holds::TheNamedWorkspace,
        },
        Case {
            label: "Slack-shaped ids, the named workspace added and empty",
            team_id: "T012ABCDEFG".to_string(),
            channel_id: "C012ABCDEFG".to_string(),
            holds: Holds::TheNamedWorkspace,
        },
    ]
}

/// Bring the account to the state `case` describes, holding no configuration for the pair
/// the row names.
async fn arrange(case: &Case) -> Emulator {
    let label = case.label;
    let emulator = Emulator::new();
    match case.holds {
        Holds::Nothing => {}
        Holds::AnotherWorkspace => {
            assert_eq!(
                emulator.register_workspace(NEIGHBOUR_TEAM).await.status,
                200,
                "case {label:?}: the neighbouring workspace must be addable"
            );
            assert_eq!(
                emulator
                    .create(create_body(NEIGHBOUR_TEAM, NEIGHBOUR_CHANNEL))
                    .await
                    .status,
                200,
                "case {label:?}: the neighbour's configuration must be creatable"
            );
        }
        Holds::TheNamedWorkspace => {
            assert_eq!(
                emulator.register_workspace(&case.team_id).await.status,
                200,
                "case {label:?}: the named workspace must be addable"
            );
        }
    }
    emulator
}

/// RULE: both operations that act on an existing configuration answer the modelled miss for
/// a pair the account holds no configuration for, whatever its workspace registry holds.
#[tokio::test]
async fn a_configuration_the_account_does_not_hold_is_the_miss() {
    for case in cases() {
        for operation in Existing::BOTH {
            let label = format!("{} / {}", case.label, operation.operation());
            let emulator = arrange(&case).await;

            // Twice: a refused call wrote nothing, so the second answers the same.
            for attempt in 1..=2 {
                let reply = operation
                    .call(&emulator, &case.team_id, &case.channel_id)
                    .await;
                assert_channel_not_found(
                    &format!("{label} / attempt {attempt}"),
                    &case.team_id,
                    &case.channel_id,
                    &reply,
                );
            }

            // And it created nothing for the pair it could not find.
            assert!(
                emulator
                    .listed(&case.team_id, &case.channel_id)
                    .await
                    .is_none(),
                "case {label:?}: a refused call must store nothing for the pair, got {}",
                emulator.list(None).await.body
            );
        }
    }
}

/// RULE: the ADD is the write the account's workspace registry gates, so on the same
/// account, for the same pair, it answers the documented conflict where the two writes above
/// answer the miss — and is served once the workspace is there.
#[tokio::test]
async fn adding_one_is_the_write_the_registry_gates() {
    for case in cases() {
        let label = case.label;
        let emulator = arrange(&case).await;
        let added = emulator
            .create(create_body(&case.team_id, &case.channel_id))
            .await;
        match case.holds {
            Holds::Nothing | Holds::AnotherWorkspace => {
                assert_workspace_conflict(label, &case.team_id, &added);
            }
            Holds::TheNamedWorkspace => assert_eq!(
                added.status, 200,
                "case {label:?}: expected the add in the added workspace to be served, \
                 got {} / {}",
                added.status, added.body
            ),
        }
    }
}

/// RULE: the miss is read off the account's state — the same pair answers 404 before the
/// workspace is added, 404 once it is added but not configured, 200 once the configuration
/// exists, and 404 again once it is deleted.
#[tokio::test]
async fn the_answer_follows_the_configuration_and_not_the_registry() {
    for case in cases() {
        let label = case.label;
        let emulator = Emulator::new();
        let (team_id, channel_id) = (case.team_id.as_str(), case.channel_id.as_str());

        assert_channel_not_found(
            &format!("{label} / before the workspace"),
            team_id,
            channel_id,
            &emulator.update(update_body(team_id, channel_id)).await,
        );
        assert_eq!(
            emulator.register_workspace(team_id).await.status,
            200,
            "case {label:?}: the workspace must be addable"
        );
        assert_channel_not_found(
            &format!("{label} / workspace added, channel not configured"),
            team_id,
            channel_id,
            &emulator.update(update_body(team_id, channel_id)).await,
        );

        assert_eq!(
            emulator.create(create_body(team_id, channel_id)).await.status,
            200,
            "case {label:?}: the configuration must be creatable in the added workspace"
        );
        let updated = emulator.update(update_body(team_id, channel_id)).await;
        assert_eq!(
            updated.status, 200,
            "case {label:?}: expected the update of the stored configuration to be served, \
             got {} / {}",
            updated.status, updated.body
        );
        let deleted = emulator.delete(team_id, channel_id).await;
        assert_eq!(
            deleted.status, 200,
            "case {label:?}: expected the delete of the stored configuration to be served, \
             got {} / {}",
            deleted.status, deleted.body
        );

        // The configuration is gone while the workspace is still added, so both writes are
        // the miss again.
        for operation in Existing::BOTH {
            assert_channel_not_found(
                &format!("{label} / {} after the delete", operation.operation()),
                team_id,
                channel_id,
                &operation.call(&emulator, team_id, channel_id).await,
            );
        }
    }
}
