Issue-Source: trace-sweep-divergence
Issue-Trace: gamelift-game-server-group-suspend-resume
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gamelift-game-server-group-suspend-resume gamelift-game-server-group-update-and-empty-reads
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift|DeleteGameServerGroup|2xx->2xx|$.GameServerGroup.SuspendedActions
Issue-Key: gamelift|DeleteGameServerGroup|2xx->2xx|$.GameServerGroup.AutoScalingGroupArn
Issue-Key: gamelift|DeleteGameServerGroup|2xx->2xx|$.GameServerGroup.BalancingStrategy
Issue-Key: gamelift|DeleteGameServerGroup|2xx->2xx|$.GameServerGroup.GameServerProtectionPolicy
Issue-Key: gamelift|DeleteGameServerGroup|2xx->2xx|$.GameServerGroup.InstanceDefinitions[*].WeightedCapacity
Issue-Finder-Service: com.amazonaws.gamelift#GameLift
Issue-Trace-Services: com.amazonaws.gamelift#GameLift
Issue-Commit: 41d1f6ef2e855f293e35386e1bfe9bc18aa291a4

# gamelift DeleteGameServerGroup response misreports the group: omitted SuspendedActions and unapplied update state

> _Note: this issue was identified against the code base at commit `41d1f6ef2e855f293e35386e1bfe9bc18aa291a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteGameServerGroup

## Description
TWO independent causes, one shared fault: the GameServerGroup object DeleteGameServerGroup answers does not describe the group as AWS describes it — one modelled member is dropped from the body altogether, and the properties it does report are the ones the group was CREATED with rather than the ones it currently holds. A fixer must close BOTH before submitting. Note that these are the DELETE response's keys: the open issue 20261221T191525Z-gamelift-game-server-group-reads-diverge-notfound-message.md carries the same members only for DescribeGameServerGroup (every one of its Issue-Key lines reads gamelift|DescribeGameServerGroup|...), so it does NOT carry the replay keys below and does not cover them.

Cause 1 of 2 — the deleted group's SuspendedActions member is omitted instead of serialized as an empty list.
AWS: DeleteGameServerGroup answers HTTP 200 with "[a]n object that describes the deleted game server group resource, with status updated to DELETE_SCHEDULED" (Smithy: DeleteGameServerGroup output member GameServerGroup -> GameServerGroup; GameServerGroup.SuspendedActions -> GameServerGroupActions, @length 1..1, "A list of activities that are currently suspended for this game server group. If this property is empty, all activities are occurring"). Recorded behavior only for the EMPTY case, which the model does not describe: the recording shows AWS serialising SuspendedActions as a PRESENT but EMPTY JSON array for a group that currently suspends no activity, rather than leaving the member out of the body.
Emulator: the member is absent from the delete response (expected [], got None). The GameServerGroup projection maps an empty stored list to no member at all — services/service-com-amazonaws-gamelift-gamelift/src/state/game_server_groups.rs, GameServerGroupRecord::to_modelled, `suspended_actions: (!self.suspended_actions.is_empty()).then(|| self.suspended_actions.clone())` (lines ~169-173) — so every group with nothing suspended reports no list.
Why: a client that reads the delete response to learn which activities were suspended at deletion time finds the key missing instead of an empty array; code indexing the member directly raises a key error, and a typed SDK that distinguishes "absent" from "empty" reports unknown rather than "nothing suspended". The distinction is part of the response contract, not formatting.
Fix: the GameServerGroup projection in this service's state (the member's serialization decision), so SuspendedActions is always present in the group object and carries an empty list when no activity is suspended.
Traces: gamelift-game-server-group-suspend-resume#task#14.

Cause 2 of 2 — the deleted group reports create-time configuration, not the configuration a prior UpdateGameServerGroup set, and a non-unique Auto Scaling group ARN.
AWS: DeleteGameServerGroup reports the group's CURRENT properties with Status moved to DELETE_SCHEDULED, so every member UpdateGameServerGroup applied is reflected there: BalancingStrategy, GameServerProtectionPolicy and each InstanceDefinitions entry's WeightedCapacity as last updated (Smithy: UpdateGameServerGroup input members BalancingStrategy (SPOT_ONLY | SPOT_PREFERRED | ON_DEMAND_ONLY), GameServerProtectionPolicy (NO_PROTECTION | FULL_PROTECTION), InstanceDefinitions (@length 2..20), output GameServerGroup). GameServerGroup.AutoScalingGroupArn is "A generated unique ID for the Amazon EC2 Auto Scaling group that is associated with this game server group" — the recording asserts it by SHAPE only ('<shaped-not-asserted>').
Emulator: the delete response carries the create-time defaults for every member the preceding update changed — the balancing strategy the group was created with instead of the strategy the update requested, NO_PROTECTION instead of the requested protection policy, and the default weight "1" on the instance definition the update re-weighted — and an Auto Scaling group ARN whose id segment is the same fixed placeholder for every group the corpus creates, so the "generated unique ID" is not per-group. UpdateGameServerGroup is still an unimplemented scaffold (services/service-com-amazonaws-gamelift-gamelift/src/ops/update_game_server_group.rs returns Scaffolded::not_implemented, line 203), so the stored record is never mutated and the delete handler faithfully reports the stale record it reads (ops/delete_game_server_group.rs returns group.to_modelled()).
Why: a client that reconfigures a group and then deletes it reads back a terminal record describing a configuration the group has not had since before the update — any audit, export or teardown confirmation keyed on the delete response records the wrong balancing strategy, protection policy and instance weighting; and the Auto Scaling group ARN cannot be used to tell two groups' linked Auto Scaling groups apart. The region and account id in that ARN are per-environment values and are NOT the requirement; the id segment being generated per group is.
Fix: the UpdateGameServerGroup handler's state write (apply the supplied members to the group record and bump LastUpdatedTime) so any later read — including the DeleteGameServerGroup response — reports them, plus the minting of the linked Auto Scaling group's identifier this service reads back onto AutoScalingGroupArn.
Traces: gamelift-game-server-group-update-and-empty-reads#task#16.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (68 fixtures, 617 steps, 453 passed, score 73.4%).

Cause 1: gamelift-game-server-group-suspend-resume#task#14 DeleteGameServerGroup, status 200 expected / 200 actual — $.GameServerGroup.SuspendedActions: missing (expected [], got None). Source: state/game_server_groups.rs to_modelled() lines ~169-173 collapse an empty list to None with the comment "the modelled list is @length(1..1), so a group suspending nothing reports no list"; the recording shows AWS sending the empty array.

Cause 2: gamelift-game-server-group-update-and-empty-reads#task#16 DeleteGameServerGroup, status 200 expected / 200 actual — four members diverged on one step: $.GameServerGroup.AutoScalingGroupArn value_mismatch (expected '<shaped-not-asserted>', got an ARN whose id segment is the constant '00000001-0000-4000-8000-000000000001' that the emulator also returns for every other game server group in the corpus); $.GameServerGroup.BalancingStrategy expected 'ON_DEMAND_ONLY' (the value this fixture's UpdateGameServerGroup requested), got 'SPOT_PREFERRED' (the create-time default); $.GameServerGroup.GameServerProtectionPolicy expected 'FULL_PROTECTION' (requested), got 'NO_PROTECTION' (the create-time default); $.GameServerGroup.InstanceDefinitions[1].WeightedCapacity expected '2' (requested), got '1' (the default weight). The specific enum values and the weight are this fixture's request values; the requirement is that whatever the update supplied is what the delete response reports.

Supporting source state: ops/update_game_server_group.rs still carries the SCAFFOLDED marker and answers 501, so nothing applies the update; ops/delete_game_server_group.rs IS implemented and reports group.to_modelled() from the stored record.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Cause 1: CreateGameServerGroup, wait for ACTIVE, then DeleteGameServerGroup and inspect the response's GameServerGroup — AWS carries SuspendedActions as an empty array for a group suspending nothing; the emulator omits the member.
3. Cause 2: CreateGameServerGroup, wait for ACTIVE, UpdateGameServerGroup changing BalancingStrategy, GameServerProtectionPolicy and one InstanceDefinitions weight, then DeleteGameServerGroup and compare every changed member in the returned GameServerGroup; also create two groups and compare the id segment of each one's AutoScalingGroupArn.
4. Re-replay gamelift-game-server-group-suspend-resume#task#14 and gamelift-game-server-group-update-and-empty-reads#task#16 to confirm both causes are closed.
