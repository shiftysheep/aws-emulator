// SPDX-License-Identifier: CC0-1.0

//! The Slack workspace a channel-configuration ADD needs the account to have added, with
//! the operation itself as a row of the table.
//!
//! The rule under test: a Slack channel configuration lives inside a Slack workspace the
//! account has added, so `CreateSlackChannelConfiguration` resolves the `teamId` its request
//! names in the account's workspace registry and a `teamId` the registry does not hold is
//! the modelled `ConflictException` (HTTP 409) — the condition that error's own
//! documentation names first: "Add, update, or delete a Slack channel configuration before
//! you add a Slack workspace to your Amazon Web Services account"
//! (`smithy_query(query="doc", shape="ConflictException")`). Each of the three writes binds
//! that error (`smithy_query(query="operation",
//! operation="CreateSlackChannelConfiguration,UpdateSlackChannelConfiguration,DeleteSlackChannelConfiguration",
//! model_path="services/service-com-amazonaws-supportapp-supportapp/smithy-model/com-amazonaws-supportapp-supportapp.json")`).
//!
//! `UpdateSlackChannelConfiguration` and `DeleteSlackChannelConfiguration` act on a
//! configuration which must already exist, so each resolves the `(teamId, channelId)` pair
//! it names and reports the modelled `ResourceNotFoundException` (HTTP 404) for a pair the
//! account holds no configuration for — whether or not the workspace that pair names was
//! ever added, since an account holding no such configuration has nothing to change or
//! remove either way. So the one table here carries the OPERATION as a row value and drives
//! each of the three through both sides of that branch, and the same operation on the same
//! ids is served once the workspace holds the configuration — which is what makes every
//! answer here one read off the account's persisted registry.
//!
//! The sibling suites run the same rule over what the account holds besides the named
//! workspace and over the workspace delete that takes the precondition back
//! ([`crate::channel_configuration_write_before_the_workspace`],
//! [`crate::channel_configuration_workspace_precondition`]), and over a pair that only partly
//! matches a stored one ([`crate::channel_configuration_pair_lookup`]).
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts, reusing the harness in [`crate::slack_channel_configurations`].

use crate::channel_configuration_workspace_precondition::{
    assert_channel_not_found, assert_workspace_conflict, create_body, update_body,
};
use crate::slack_channel_configurations::{Emulator, Reply};

/// `teamId` and `channelId` are `len 1..256, pattern ^\S+$`
/// (`smithy_query(query="operation", operation="DeleteSlackChannelConfiguration")`), so the
/// rows below sit at both published bounds.
const SLACK_ID_MAX_LEN: usize = 256;

/// One channel-configuration write, as a value a row can carry.
#[derive(Debug, Clone, Copy)]
enum Write {
    Create,
    Update,
    Delete,
}

impl Write {
    /// Every operation of this service that writes a Slack channel configuration.
    const ALL: [Write; 3] = [Write::Create, Write::Update, Write::Delete];

    /// The modelled operation name, as the case labels report it.
    fn operation(self) -> &'static str {
        match self {
            Write::Create => "CreateSlackChannelConfiguration",
            Write::Update => "UpdateSlackChannelConfiguration",
            Write::Delete => "DeleteSlackChannelConfiguration",
        }
    }

    /// Whether this write acts on a configuration that must already exist — the two whose
    /// answer inside an added workspace is the configuration miss.
    fn needs_a_stored_configuration(self) -> bool {
        !matches!(self, Write::Create)
    }

    /// Drive this write over the wire for `(team_id, channel_id)`, with a request every
    /// modelled constraint and the documented severity rule admit, so the only thing left
    /// that can refuse it is the account's state.
    async fn call(self, emulator: &Emulator, team_id: &str, channel_id: &str) -> Reply {
        match self {
            Write::Create => emulator.create(create_body(team_id, channel_id)).await,
            Write::Update => emulator.update(update_body(team_id, channel_id)).await,
            Write::Delete => emulator.delete(team_id, channel_id).await,
        }
    }
}

/// How the account came to be without the workspace a row names.
#[derive(Debug, Clone, Copy)]
enum Registry {
    /// It was never added.
    Never,
    /// It was added, held a configuration for the very pair the row names, and the account
    /// then deleted the workspace — which took that configuration with it.
    Removed,
}

/// One row: the pair a write names, and how the account came to hold no workspace for it.
struct Case {
    label: &'static str,
    team_id: String,
    channel_id: String,
    registry: Registry,
}

/// The rows: the published `teamId`/`channelId` length bounds, a punctuated pair, an
/// all-digit team, and both ways the account can be without the workspace.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "Slack-shaped ids, never added",
            team_id: "T99999ZZZZZ".to_string(),
            channel_id: "C01234A5BCD".to_string(),
            registry: Registry::Never,
        },
        Case {
            label: "the shortest legal ids, never added",
            team_id: "T".to_string(),
            channel_id: "C".to_string(),
            registry: Registry::Never,
        },
        Case {
            label: "the longest legal ids, never added",
            team_id: "T".repeat(SLACK_ID_MAX_LEN),
            channel_id: "C".repeat(SLACK_ID_MAX_LEN),
            registry: Registry::Never,
        },
        Case {
            label: "a punctuated pair, the workspace removed",
            team_id: "T-mixed.Case_9".to_string(),
            channel_id: "C#9/x".to_string(),
            registry: Registry::Removed,
        },
        Case {
            label: "all-digit ids, the workspace removed",
            team_id: "0123456789".to_string(),
            channel_id: "9876543210".to_string(),
            registry: Registry::Removed,
        },
    ]
}

/// A workspace every row keeps added, holding a configuration of its own, so no answer
/// below can come from an account that holds nothing at all.
const NEIGHBOUR_TEAM: &str = "TNEIGHBOUR";
const NEIGHBOUR_CHANNEL: &str = "CNEIGHBOUR";

/// Bring the account to the state `case` describes: the neighbour added and configured, and
/// the row's own workspace absent — either never added, or added, configured and removed.
async fn arrange(case: &Case) -> Emulator {
    let label = case.label;
    let emulator = Emulator::new();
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

    if let Registry::Removed = case.registry {
        assert_eq!(
            emulator.register_workspace(&case.team_id).await.status,
            200,
            "case {label:?}: the row's workspace must be addable"
        );
        assert_eq!(
            emulator
                .create(create_body(&case.team_id, &case.channel_id))
                .await
                .status,
            200,
            "case {label:?}: the row's configuration must be creatable before its workspace goes"
        );
        assert_eq!(
            emulator.delete_workspace(&case.team_id).await.status,
            200,
            "case {label:?}: the row's workspace must be removable"
        );
    }

    emulator
}

#[tokio::test]
async fn each_write_is_refused_until_the_workspace_and_the_configuration_are_there() {
    for case in cases() {
        for write in Write::ALL {
            let label = format!("{} / {}", case.label, write.operation());
            let emulator = arrange(&case).await;

            // Without the workspace, the ADD is the documented conflict while the two
            // writes that need a configuration are the miss for the pair they named — twice,
            // because a refused write changes nothing.
            for attempt in 1..=2 {
                let reply = write.call(&emulator, &case.team_id, &case.channel_id).await;
                let attempted = format!("{label} / attempt {attempt}");
                if write.needs_a_stored_configuration() {
                    assert_channel_not_found(
                        &attempted,
                        &case.team_id,
                        &case.channel_id,
                        &reply,
                    );
                } else {
                    assert_workspace_conflict(&attempted, &case.team_id, &reply);
                }
            }
            assert!(
                emulator
                    .listed(&case.team_id, &case.channel_id)
                    .await
                    .is_none(),
                "case {label:?}: a refused write must store nothing for the pair, got {}",
                emulator.list(None).await.body
            );

            // Adding the workspace is what moves the ADD's answer on: the two writes that
            // need a configuration still report the miss for the channel the pair names,
            // which the workspace holds none for.
            assert_eq!(
                emulator.register_workspace(&case.team_id).await.status,
                200,
                "case {label:?}: the row's workspace must be addable"
            );
            if write.needs_a_stored_configuration() {
                let reply = write.call(&emulator, &case.team_id, &case.channel_id).await;
                assert_channel_not_found(
                    &format!("{label} / workspace added"),
                    &case.team_id,
                    &case.channel_id,
                    &reply,
                );
            }

            // And once the configuration is there too, the very same call is served — so
            // both refusals above are read off the account's state, not off the request.
            if write.needs_a_stored_configuration() {
                assert_eq!(
                    emulator
                        .create(create_body(&case.team_id, &case.channel_id))
                        .await
                        .status,
                    200,
                    "case {label:?}: the configuration must be creatable in the added workspace"
                );
            }
            let served = write.call(&emulator, &case.team_id, &case.channel_id).await;
            assert_eq!(
                served.status, 200,
                "case {label:?}: expected the write to be served in the added workspace, \
                 got {} / {}",
                served.status, served.body
            );

            // The neighbour's configuration never moved.
            assert!(
                emulator
                    .listed(NEIGHBOUR_TEAM, NEIGHBOUR_CHANNEL)
                    .await
                    .is_some(),
                "case {label:?}: the neighbour's configuration must survive, got {}",
                emulator.list(None).await.body
            );
        }
    }
}
