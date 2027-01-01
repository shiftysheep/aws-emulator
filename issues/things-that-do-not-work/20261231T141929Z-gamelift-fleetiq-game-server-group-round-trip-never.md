Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: gamelift.create-game-server-group-settings-read-back-by-describe-and-list
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift.create-game-server-group-settings-read-back-by-describe-and-list|_listed#32|AssertionError|raise AssertionError("ListGameServerGroups still paging when the check ran out of time")
Issue-Finder-Service: com.amazonaws.gamelift#GameLift
Issue-Trace-Services: com.amazonaws.gamelift#GameLift
Issue-Commit: f753cdd385812d919309601a3df8950f06f0d451

# gamelift FleetIQ game-server-group round trip never reaches its ListGameServerGroups read: the check's whole wall-clock budget is consumed before the listing, which then reports as a non-terminating page chain

> _Note: this issue was identified against the code base at commit `f753cdd385812d919309601a3df8950f06f0d451`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGameServerGroups

## Description
Cause 1 of 1 — the CreateGameServerGroup -> ACTIVE -> ListGameServerGroups round trip cannot be completed against the emulator: by the time the check reaches its ListGameServerGroups read, it has less than 60 s of its wall-clock budget left, and the listing loop aborts with `AssertionError: ListGameServerGroups still paging when the check ran out of time`. Failing check id: gamelift.create-game-server-group-settings-read-back-by-describe-and-list.

AWS: `CreateGameServerGroup` answers the group in `NEW` with no `AutoScalingGroupArn` (Smithy: CreateGameServerGroupOutput$GameServerGroup — "The Amazon EC2 Auto Scaling group ARN is initially null, since the group has not yet been created. This value is added once the game server group status reaches ACTIVE"), the activation then settles the group to `ACTIVE` (Smithy: GameServerGroupStatus = NEW | ACTIVATING | ACTIVE | DELETE_SCHEDULED | DELETING | DELETED | ERROR), and `ListGameServerGroups` (Smithy: input Limit (PositiveInteger, range 1..), NextToken (NonZeroAndMaxString, len 1..1024); output GameServerGroups + NextToken) reports every group of the account. A request that supplies no `Limit` and no `NextToken` is answered with the whole collection and **no** `NextToken`, so a client's page walk terminates on the first call. AWS takes minutes over the activation, which is why the recorded behaviour is a poll; the recording itself asserts only that the group reads back `ACTIVE` and then lists once, within one check budget.

Emulator: the check's terminal failure is raised inside its ListGameServerGroups page walk, whose loop guard is `ctx.time_left() > 60 s`. That guard can only fail for two reasons, and the replay output does not separate them: (a) the emulator keeps handing out a `NextToken` for a request that carries neither `Limit` nor a token, so the walk never terminates; or (b) everything the check did BEFORE the listing — CreateGameServerGroup, the poll for `Status == ACTIVE`, and the describe by ARN — consumed all but <60 s of the check's budget, so the walk was refused before its first page. Hypothesis: (b) is the likelier mechanism, because the paging arithmetic in services/service-com-amazonaws-gamelift-gamelift/src/state.rs (`paginate`, `encode_page_token`/`decode_page_token`) returns `None` for the next token whenever the page reaches the end of the collection, and with no `Limit` the page size is the whole collection — so a single-group store should answer one page with no token. That leaves the create/activation path as the time sink: CreateGameServerGroup awaits the peer call that creates the linked Auto Scaling group in-line (services/service-com-amazonaws-gamelift-gamelift/src/state/game_server_groups.rs, `provision_auto_scaling_group`, bounded by `PEER_CALL_TIMEOUT` = 10 s), and the group only leaves `NEW` once `settle_due_activations` sees `active_at` (create instant + `WORKFLOW_DELAY`) come due on a `tick`. The preceding checks in this service pass, so the emulator is serving; what this check shows is that this one path does not complete inside the budget every other gamelift check fits in.

Why: a client that creates a FleetIQ game server group, waits for it to become `ACTIVE` and then enumerates its groups — the documented happy path for the whole FleetIQ surface — either never finishes enumerating or finishes so late that any caller with a deadline gives up. Either way the group it just created is never observed in a listing, so nothing built on `ListGameServerGroups` (inventory, reconciliation, a CloudFormation-style read-back) can confirm the group exists.

Fix: the ListGameServerGroups handler's page-token emission (services/service-com-amazonaws-gamelift-gamelift/src/ops/list_game_server_groups.rs, the `crate::state::paginate` call) must be confirmed to emit no `NextToken` for an unpaged request, and the CreateGameServerGroup activation path (services/service-com-amazonaws-gamelift-gamelift/src/ops/create_game_server_group.rs and the `provision_auto_scaling_group` peer call it awaits) must settle a group to `ACTIVE` promptly rather than holding a caller for the span this check observed. Whichever of the two is the real sink, the requirement is that create -> ACTIVE -> list completes well inside one client deadline.

Already-filed neighbours that do NOT cover this: 20261221T191525Z-gamelift-game-server-group-reads-diverge-notfound-message.md carries the DescribeGameServerGroup NotFound message, AutoScalingGroupArn shape and the unreflected suspend/update/delete writes — none of them is a listing or a completion-time defect, and this check never reaches its own NotFoundException assertion, so that issue's replay keys do not cover this check. 20261226T165912Z-gamelift-deletegameservergroup-response-misreports-the-group-omitted-suspendedactions.md covers the DeleteGameServerGroup response body only.

Traces: gamelift.create-game-server-group-settings-read-back-by-describe-and-list.

## Evidence
Behavioral suite replay against the emulator built from this checkout: 63/77 passed; under `### gamelift` (48/51), `[mismatch] gamelift.create-game-server-group-settings-read-back-by-describe-and-list`.

Reported detail (tail):
```
File "check_gamelift_create_game_server_group_settings_read_back_by_describe_and_list.py", line 233, in <lambda>
  listed = _wait_for(lambda: _listed(ctx, gl, name), lambda rows: len(rows) > 0, 60.0, "group listed")
File "check_gamelift_create_game_server_group_settings_read_back_by_describe_and_list.py", line 141, in _listed
  raise AssertionError("ListGameServerGroups still paging when the check ran out of time")
AssertionError: ListGameServerGroups still paging when the check ran out of time
```

What the failure point proves: the check got PAST `CreateGameServerGroup` (the create's own read-back of GameServerGroupName/Arn, RoleArn, InstanceDefinitions, BalancingStrategy=ON_DEMAND_ONLY, GameServerProtectionPolicy=FULL_PROTECTION all matched), past the poll for `Status == ACTIVE` (so the group did reach ACTIVE and reported an AutoScalingGroupArn of the expected shape), and past DescribeGameServerGroup by ARN — then failed on the FIRST listing. The raising guard is `while (ctx.time_left() or 900.0) > 60.0:` wrapped in a 60 s `_wait_for`, i.e. the check reached the listing with <=60 s of budget remaining, or the page chain never ended. Expected: `ListGameServerGroups` (no Limit, no NextToken) answers one page containing the created group with `Status` ACTIVE and no `NextToken`, within the same budget every other gamelift check fits in. Actual: the listing step never produced a terminating page chain inside the remaining budget.

Source state consulted for the fix location: ops/list_game_server_groups.rs calls `crate::state::paginate(PageKind::GameServerGroups, &groups, input.limit, input.next_token)`; state.rs `paginate` emits `Some(encode_page_token(kind, end))` only when `end < items.len()` and treats an absent `Limit` as the whole tail; ops/create_game_server_group.rs sets `active_at = now + WORKFLOW_DELAY` and then awaits `provision_auto_scaling_group` (PEER_CALL_TIMEOUT 10 s) before answering.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Observe `gamelift.create-game-server-group-settings-read-back-by-describe-and-list` fail with `AssertionError: ListGameServerGroups still paging when the check ran out of time`.
3. By hand: create an IAM role, a VPC + subnet and an EC2 launch template, then call `CreateGameServerGroup` with two distinct InstanceDefinitions, BalancingStrategy=ON_DEMAND_ONLY and GameServerProtectionPolicy=FULL_PROTECTION, timing the call.
4. Poll `DescribeGameServerGroup` until `Status` is `ACTIVE`, timing how long the transition takes.
5. Call `ListGameServerGroups` with NO `Limit` and NO `NextToken` and walk the chain: assert the first response contains the created group and carries NO `NextToken`.
6. Confirm steps 3-5 together finish well inside one client deadline, then re-replay gamelift.create-game-server-group-settings-read-back-by-describe-and-list.
