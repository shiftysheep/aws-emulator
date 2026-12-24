Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-remote-source-action-paging
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-remote-source-action-paging
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListRemoteSourceActions|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-2d8cd99b5999f2b40"].timeoutSeconds
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 95131890a0c14e637471b0b2584202ff32e8689a

# mgn ListRemoteSourceActions omits the persisted timeoutSeconds of a listed remote source action

> _Note: this issue was identified against the code base at commit `95131890a0c14e637471b0b2584202ff32e8689a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRemoteSourceActions

## Description
One cause. Cause 1 of 1: ListRemoteSourceActions serves a remote source action that was created with an explicit timeout, but the listed item has no timeoutSeconds member at all (fixture mgn-remote-source-action-paging, step task#5).

AWS: Smithy: ListRemoteSourceActions (POST /ListRemoteSourceActions, code 200) returns output member `items` -> RemoteSourceActionsList -> com.amazonaws.mgn#RemoteSourceAction. That structure models `timeoutSeconds` as RemoteSourceActionTimeoutSeconds (integer, @range min 60 max 5400), documented '<p>The maximum time, in seconds, that the script can run on each source server.</p>'. CreateRemoteSourceAction accepts the same member with the same range and echoes it back in CreateRemoteSourceActionResponse.timeoutSeconds. The recorded service returns, for every listed action, the timeoutSeconds value that was supplied at CreateRemoteSourceAction for that action; the recording's 1800 is simply the value that one request passed, not a constant or a default.

Emulator: answers 200 with the correct item set and the correct arn, but the item for the created action carries no timeoutSeconds key at all — the configured timeout is not observable after creation. Replay output for the step: `$.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-2d8cd99b5999f2b40"].timeoutSeconds: missing (expected 1800, got None)` (the rsa- id and the value 1800 are this run's generated id and the fixture's requested timeout, not requirements).

Why: timeoutSeconds is the only way a client can read back how long a source-action script may run. A client that creates an action with a non-default timeout and then lists actions to verify or to re-apply its configuration sees no timeout and must assume the service default; round-tripping a listed action through an update silently drops the setting, shortening or lengthening script execution on source servers without the caller noticing.

Fix: the remote-source-action state must persist timeoutSeconds from CreateRemoteSourceAction, and the ListRemoteSourceActions serializer must emit the member for every action that has one set (omitting it only when the create request genuinely omitted it).

Related open issues describe the same loss of this field but none of them carries this cluster's replay key — the replay report lists owned_by as empty for it, so it is filed here to keep the binding: 20261220T120818Z-mgn-remote-source-action-responses-lose-timeoutseconds-and.md (its Cause 2 is this defect, but its Issue-Key pins a per-run rsa- arn that no longer matches), 20261218T024951Z-mgn-listremotesourceactions-omits-timeoutseconds-for-a-remote-source.md, 20261218T232606Z-mgn-listremotesourceactions-omits-timeoutseconds-from-listed-remote-source.md, 20261220T134241Z-mgn-listremotesourceactions-omits-timeoutseconds-from-the-listed-remote.md and 20261217T044818Z-mgn-createremotesourceaction-skips-ssm-parameter-validation-then-refuses.md.

Traces: mgn-remote-source-action-paging#task#5.

## Evidence
Cause 1 (ListRemoteSourceActions, HTTP 200 expected and 200 actual, fixture mgn-remote-source-action-paging step task#5):
  divergence_key: service=mgn|ListRemoteSourceActions|status=200->200|keys=$.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-2d8cd99b5999f2b40"].timeoutSeconds
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-2d8cd99b5999f2b40"].timeoutSeconds: missing (expected 1800, got None)

The expected 1800 is the timeoutSeconds the same fixture passed to CreateRemoteSourceAction at step task#3 (within the modeled @range 60-5400); the rsa- identifier and its ARN are generated per run. Status, error-free envelope and all other members of the item match — only the modeled timeoutSeconds member is absent.

The cluster is reported with empty stub_path and empty owned_by (affected_count 1).

## Steps to Reproduce
1. Replay fixture mgn-remote-source-action-paging.
2. At step task#3, CreateRemoteSourceAction is called with an explicit timeoutSeconds inside the modeled range 60-5400 (the fixture uses 1800) and returns 201.
3. At step task#5, call ListRemoteSourceActions and locate the item whose arn is the created action's arn.
4. Observe that the item has no timeoutSeconds member; AWS returns the value supplied at create time.
