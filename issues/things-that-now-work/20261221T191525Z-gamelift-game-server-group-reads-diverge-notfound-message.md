Issue-Source: trace-sweep-divergence
Issue-Trace: gamelift-container-and-game-server-reads-refused
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gamelift-container-and-game-server-reads-refused gamelift-game-server-group-unknown-name-refusals gamelift-game-server-group-zero-capacity-lifecycle gamelift-game-server-group-suspend-resume gamelift-game-server-group-update-and-empty-reads
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift|DescribeGameServerGroup|4xx->4xx|$.Message
Issue-Key: gamelift|DescribeGameServerGroup|2xx->2xx|$.GameServerGroup.AutoScalingGroupArn
Issue-Key: gamelift|DescribeGameServerGroup|2xx->2xx|$.GameServerGroup.SuspendedActions
Issue-Key: gamelift|DescribeGameServerGroup|4xx->2xx|$
Issue-Key: gamelift|DescribeGameServerGroup|4xx->2xx|$.Message
Issue-Key: gamelift|DescribeGameServerGroup|4xx->2xx|$.__type
Issue-Key: gamelift|DescribeGameServerGroup|4xx->2xx|status
Issue-Key: gamelift|DescribeGameServerGroup|2xx->2xx|$.GameServerGroup.BalancingStrategy
Issue-Key: gamelift|DescribeGameServerGroup|2xx->2xx|$.GameServerGroup.GameServerProtectionPolicy
Issue-Key: gamelift|DescribeGameServerGroup|2xx->2xx|$.GameServerGroup.InstanceDefinitions[*].WeightedCapacity
Issue-Finder-Service: com.amazonaws.gamelift#GameLift
Issue-Trace-Services: com.amazonaws.gamelift#GameLift
Issue-Commit: a8e4a921ec60bebdb894cf8e502dd208dd78ed3e

# gamelift game server group reads diverge: NotFound message, Auto Scaling ARN, and unreflected suspend/update/delete

> _Note: this issue was identified against the code base at commit `a8e4a921ec60bebdb894cf8e502dd208dd78ed3e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeGameServerGroup

## Description
FIVE independent causes, one shared fault: every read of a FleetIQ game server group (DescribeGameServerGroup) answers something other than what AWS answers — the wrong refusal message for a group that is not there, a linked Auto Scaling group identifier that fails the recorded shape, and a group whose stored properties never move when the group is suspended, updated or deleted. A fixer must close ALL FIVE before submitting.

Cause 1 of 5 - the NotFoundException message for an unknown game server group is not AWS's message.
AWS: an operation addressed at a game server group this account does not hold answers HTTP 400 with __type NotFoundException (Smithy: DescribeGameServerGroup errors include NotFoundException, httpError 400, "The requested resource was not found. The resource was either not created yet or deleted"; member Message: NonEmptyString). AWS words that message "Game server group <group-arn> does not exists on account" — the fixed text is "Game server group " ... " does not exists on account" (including AWS's own "does not exists" wording), and the one variable part is the group's FULL ARN in the GameLift game-server-group form (arn:<partition>:gamelift:<request region>:<account id>:gameservergroup/<group name>), which AWS renders even when the request supplied only the bare GameServerGroupName (the member is GameServerGroupNameOrArn, "Use either the name or ARN value").
Emulator: the status (400) and error code (NotFoundException) are right, but the message is "Game server group <selector> is not found" — different fixed text, and it echoes the caller's selector verbatim instead of expanding it to the group ARN. Built in services/service-com-amazonaws-gamelift-gamelift/src/state/game_server_groups.rs (game_server_group_not_found_message), used by DescribeGameServerGroup and its siblings.
Why: clients and test suites that match on the service's error text (or that parse the ARN out of it to report which group is missing) do not recognise the refusal; the wording is part of the error contract, not decoration.
Fix: the shared not-found message builder for game server groups in this service's state, so every game-server-group operation refuses with AWS's text and renders the selector as the group's ARN.
Traces: gamelift-container-and-game-server-reads-refused#task#4 (also gamelift-game-server-group-unknown-name-refusals#task#1, gamelift-game-server-group-zero-capacity-lifecycle#task#10).

Cause 2 of 5 - GameServerGroup.AutoScalingGroupArn does not match the shape the recording asserts.
AWS: once a group reaches ACTIVE, GameServerGroup.AutoScalingGroupArn carries the ARN of the Amazon EC2 Auto Scaling group FleetIQ created for it — Smithy: GameServerGroup.AutoScalingGroupArn, "A generated unique ID for the Amazon EC2 Auto Scaling group that is associated with this game server group" (length 0..256). The recording asserts this member by SHAPE only (expected '<shaped-not-asserted>'), and the emulator's value is reported as not matching it.
Emulator: DescribeGameServerGroup returns an Auto Scaling group ARN whose group-id segment is a fixed, non-generated placeholder — the SAME id segment appears for every game server group the corpus creates, so the "generated unique ID" is not unique per group. The value is read back from the Auto Scaling service over the in-process callback (services/service-com-amazonaws-gamelift-gamelift/src/state/game_server_groups.rs, provision_auto_scaling_group -> DescribeAutoScalingGroups) and stored on the group record. Hypothesis: the linked Auto Scaling group's id is minted from a per-store counter rather than as a per-group generated identifier, so the ARN's id segment is constant.
Why: a client that keys on the Auto Scaling group ARN to reach the group FleetIQ created for it (to adjust min/max size or scaling policies, which AWS documents must be changed on the Auto Scaling group directly) cannot distinguish two game server groups' Auto Scaling groups, and any ARN-shape validation on the member fails. The region and the account id in the ARN are per-environment values and are NOT the requirement; the id segment being a per-group generated identifier is.
Fix: the minting of the linked Auto Scaling group's identifier that this service reads back and reports on GameServerGroup.AutoScalingGroupArn.
Traces: gamelift-game-server-group-suspend-resume#task#8 (also gamelift-game-server-group-update-and-empty-reads#task#8, gamelift-game-server-group-zero-capacity-lifecycle#task#8, and the same member on gamelift-game-server-group-update-and-empty-reads#task#11).

Cause 3 of 5 - a suspended game server group reports no SuspendedActions.
AWS: after SuspendGameServerGroup with SuspendActions naming an activity, every later read of the group carries GameServerGroup.SuspendedActions listing exactly that activity until ResumeGameServerGroup clears it. Smithy: GameServerGroup.SuspendedActions (GameServerGroupActions, @length 1..1) — "A list of activities that are currently suspended for this game server group. If this property is empty, all activities are occurring"; GameServerGroupAction has the single value REPLACE_INSTANCE_TYPES, and SuspendGameServerGroup/ResumeGameServerGroup both return the updated GameServerGroup.
Emulator: the member is absent from the describe response after a suspend — the stored group's suspended_actions is never written, because SuspendGameServerGroup is still an unimplemented scaffold (services/service-com-amazonaws-gamelift-gamelift/src/ops/suspend_game_server_group.rs answers 501), so the read that follows it reports a group with nothing suspended.
Why: a client that suspends instance-type replacement and then confirms the suspension (or decides whether to resume) sees a group that claims all activities are occurring, so the suspension is invisible and un-revertible.
Fix: the SuspendGameServerGroup/ResumeGameServerGroup handlers' state write (GameServerGroupRecord.suspended_actions plus LastUpdatedTime); the describe projection in state/game_server_groups.rs already serialises a non-empty list.
Traces: gamelift-game-server-group-suspend-resume#task#10 (also #task#13).

Cause 4 of 5 - a deleted game server group is still readable, forever.
AWS: DeleteGameServerGroup takes the group through DELETE_SCHEDULED/DELETING to DELETED and the group stops existing, so a DescribeGameServerGroup that polls for the deletion eventually answers HTTP 400 NotFoundException with the message of cause 1. Smithy: GameServerGroupStatus values NEW | ACTIVATING | ACTIVE | DELETE_SCHEDULED | DELETING | DELETED | ERROR; NotFoundException is "The resource was either not created yet or deleted".
Emulator: the group stays at Status ACTIVE and DescribeGameServerGroup keeps answering HTTP 200 with the whole group; the fixture's wait for the NotFoundException never terminates (37 poll attempts, capped at the 180s poll limit, expected status 400 / got 200, with $.__type and $.Message both absent). DeleteGameServerGroup is an unimplemented scaffold (services/service-com-amazonaws-gamelift-gamelift/src/ops/delete_game_server_group.rs answers 501), so nothing ever removes the record.
Why: any client that deletes a group and waits for it to disappear hangs instead of completing, and a recreate of the same name then hits the emulator's ConflictException for a group the client believes it deleted.
Fix: the DeleteGameServerGroup handler — the status transition it must stamp and the removal of the group (and its linked Auto Scaling group) from this service's state, so the describe that follows refuses with NotFoundException.
Traces: gamelift-game-server-group-suspend-resume#task#15 (also gamelift-game-server-group-zero-capacity-lifecycle#task#12).

Cause 5 of 5 - UpdateGameServerGroup's changes are not reflected in any later read.
AWS: UpdateGameServerGroup applies the members the request supplies — RoleArn, InstanceDefinitions (including each definition's WeightedCapacity), GameServerProtectionPolicy and BalancingStrategy — and returns the updated GameServerGroup; every later DescribeGameServerGroup reports the updated values and a bumped LastUpdatedTime (Smithy: UpdateGameServerGroup input members RoleArn, InstanceDefinitions (@length 2..20), GameServerProtectionPolicy (NO_PROTECTION | FULL_PROTECTION), BalancingStrategy (SPOT_ONLY | SPOT_PREFERRED | ON_DEMAND_ONLY); output GameServerGroup).
Emulator: the describe after the update reports the values the group was CREATED with, not the ones the update supplied — the balancing strategy stays at the create-time default instead of the requested strategy, the protection policy stays NO_PROTECTION instead of the requested FULL_PROTECTION, and the second instance definition's WeightedCapacity stays at the default "1" instead of the requested weight. UpdateGameServerGroup is an unimplemented scaffold (services/service-com-amazonaws-gamelift-gamelift/src/ops/update_game_server_group.rs answers 501), so the stored record is never mutated.
Why: a client that reconfigures a group's balancing strategy, protection policy or instance weighting and reads it back to confirm sees its change silently lost, and subsequent capacity decisions are made on stale properties.
Fix: the UpdateGameServerGroup handler's state write (apply the supplied members to GameServerGroupRecord, bump LastUpdatedTime, and propagate the instance definitions/balancing strategy to the linked Auto Scaling group), so DescribeGameServerGroup reports them.
Traces: gamelift-game-server-group-update-and-empty-reads#task#11.

Related open issue, which does NOT cover any of the above: 20261217T020416Z-gamelift-describegameservergroup-stub.md asks for DescribeGameServerGroup to be implemented; it IS implemented in this checkout (it serves groups from state), so that issue does not carry these replay keys. 20261029T183132Z-gamelift-responses-omit-modeled-fields-matchmaking-defaults-terminationtime.md covers omitted members on OTHER GameLift resources (matchmaking, fleets, locations), not the game server group surface.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (68 fixtures, 617 steps, 72.3% pass).

Cause 1: gamelift-container-and-game-server-reads-refused#task#4 DescribeGameServerGroup 400/400 - $.Message value_mismatch: expected 'Game server group arn:aws:gamelift:us-west-2:000000000000:gameservergroup/sim2real-probe-gamelift-gsg-eb5adfbb does not exists on account' (fixed text "Game server group "/" does not exists on account", variable part = the group's ARN), got 'Game server group sim2real-probe-gamelift-gsg-eb5adfbb is not found' (the caller's bare selector, different fixed text). Same cluster: gamelift-game-server-group-unknown-name-refusals#task#1, gamelift-game-server-group-zero-capacity-lifecycle#task#10.

Cause 2: gamelift-game-server-group-suspend-resume#task#8 DescribeGameServerGroup 200/200 - $.GameServerGroup.AutoScalingGroupArn shape-asserted ('<shaped-not-asserted>') and not matched; the emulator returned an Auto Scaling group ARN whose id segment is the constant placeholder '00000001-0000-4000-8000-000000000001', the same segment it returns for every other game server group in the corpus (e.g. the group in gamelift-game-server-group-update-and-empty-reads#task#11). Same cluster: gamelift-game-server-group-update-and-empty-reads#task#8, gamelift-game-server-group-zero-capacity-lifecycle#task#8.

Cause 3: gamelift-game-server-group-suspend-resume#task#10 DescribeGameServerGroup 200/200 - $.GameServerGroup.SuspendedActions missing: expected ['REPLACE_INSTANCE_TYPES'], got None. Same cluster: #task#13.

Cause 4: gamelift-game-server-group-suspend-resume#task#15 DescribeGameServerGroup - status expected 400, got 200; $.__type expected 'NotFoundException', got None; $.Message expected the group-not-found message, got None; the poll gave up after 37 attempts at the 180s cap with the group still reported Status 'ACTIVE'. Same cluster: gamelift-game-server-group-zero-capacity-lifecycle#task#12.

Cause 5: gamelift-game-server-group-update-and-empty-reads#task#11 DescribeGameServerGroup 200/200 - $.GameServerGroup.BalancingStrategy expected 'ON_DEMAND_ONLY', got 'SPOT_PREFERRED' (the create-time default); $.GameServerGroup.GameServerProtectionPolicy expected 'FULL_PROTECTION', got 'NO_PROTECTION'; $.GameServerGroup.InstanceDefinitions[1].WeightedCapacity expected '2', got '1'; plus the cause-2 AutoScalingGroupArn mismatch on the same step.

Supporting source state: ops/suspend_game_server_group.rs, ops/update_game_server_group.rs and ops/delete_game_server_group.rs all still carry '//! SCAFFOLDED, NOT IMPLEMENTED' and return Scaffolded::not_implemented, which is why causes 3-5 read back unchanged state; state/game_server_groups.rs line ~161 builds the cause-1 message as "Game server group {name_or_arn} is not found".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Cause 1: call DescribeGameServerGroup with a group name this account does not hold; check the 400 response's $.Message against AWS's 'Game server group <group-arn> does not exists on account'.
3. Cause 2: CreateGameServerGroup twice (two different names), wait for both to reach ACTIVE, and compare the id segment of each group's GameServerGroup.AutoScalingGroupArn.
4. Cause 3: SuspendGameServerGroup with SuspendActions=['REPLACE_INSTANCE_TYPES'], then DescribeGameServerGroup and check GameServerGroup.SuspendedActions.
5. Cause 4: DeleteGameServerGroup, then poll DescribeGameServerGroup until it refuses; observe it keeps answering 200 with Status ACTIVE.
6. Cause 5: UpdateGameServerGroup changing BalancingStrategy, GameServerProtectionPolicy and an InstanceDefinitions weight, then DescribeGameServerGroup and compare every changed member.
7. Re-replay gamelift-container-and-game-server-reads-refused#task#4 and every fixture#step listed in trace_ids to confirm all five causes are closed.
