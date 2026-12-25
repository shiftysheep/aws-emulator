Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-remote-source-action-paging
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-remote-source-action-paging
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListRemoteSourceActions|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-4dd2e054ba47109e0"].timeoutSeconds
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: ae1018a785e73946426f2b5e67cf1054379ab0a8

# mgn ListRemoteSourceActions omits timeoutSeconds from listed remote source actions

> _Note: this issue was identified against the code base at commit `ae1018a785e73946426f2b5e67cf1054379ab0a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRemoteSourceActions

## Description
One net-new cause in mgn's remote-source-action read path, on the ListRemoteSourceActions response.

Cause 1 of 1: ListRemoteSourceActions drops the timeoutSeconds member from every listed remote source action (fixture mgn-remote-source-action-paging, step task#5).

AWS: Smithy (com.amazonaws.mgn#ApplicationMigrationService): ListRemoteSourceActions is POST /ListRemoteSourceActions, http code 200, output member `items` targets RemoteSourceActionsList whose element shape com.amazonaws.mgn#RemoteSourceAction carries member `timeoutSeconds` -> com.amazonaws.mgn#RemoteSourceActionTimeoutSeconds, an integer with @range min 60 max 5400, documented as "The maximum time, in seconds, that the script can run on each source server." Recorded behavior: for a remote source action that was created with a timeoutSeconds value, the listed item for that action reports exactly that value alongside remoteSourceActionID, arn, name, description, ssmParameterName and operatingSystem. The member's value is whatever the request that created (or last updated) the action supplied; it is not a constant.

Emulator: the 200 body is otherwise shaped correctly, but the item matched by its arn carries no `timeoutSeconds` member at all. Replay reports `$.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-4dd2e054ba47109e0"].timeoutSeconds: missing (expected 1800, got None)` (the arn and the number 1800 are this run's generated id and the timeout the fixture's create supplied; the requirement is that the listed item echo whatever timeout that action was created with).

Why: a client cannot read remote-source-action configuration back out of the listing. Every action paged out of ListRemoteSourceActions appears to have no execution timeout, so a console or tooling that renders the list shows a blank/absent timeout, and a client that lists actions and round-trips an entry into a subsequent update silently drops the configured timeout, changing how long the script is allowed to run on each source server.

Fix: the remote-source-action read path — either the ListRemoteSourceActions serializer (if the field is persisted but not emitted) or the remote-source-action state record the create writes (if it is never persisted). Both read paths must carry it; the create-response variant of this same loss is tracked separately (see below).

Related open issue, which does NOT cover this step: 20261217T044818Z-mgn-createremotesourceaction-skips-ssm-parameter-validation-then-refuses.md describes the same class of loss and names a ListRemoteSourceActions item, but its replay key binds a different item arn (rsa-1dac7e35dc1368c50), so this cluster's replay key is not carried by it and the replay report lists this divergence as unowned. It is filed here so the step is actually re-replayed when that work lands.

Traces: mgn-remote-source-action-paging#task#5.

## Evidence
Fixture mgn-remote-source-action-paging, step task#5, operation ListRemoteSourceActions, verdict mismatch.
Status: expected 200, got 200 (status matches).
Body divergence: $.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-4dd2e054ba47109e0"].timeoutSeconds: missing (expected 1800, got None).
Divergence key: service=mgn|ListRemoteSourceActions|status=200->200|keys=$.items[arn="..."].timeoutSeconds. Cluster affected_count 1; owned_by empty (no open issue carries this replay key); stub_path empty (operation is implemented).
Model citation: com.amazonaws.mgn#RemoteSourceAction member timeoutSeconds -> RemoteSourceActionTimeoutSeconds (integer, @range 60..5400); ListRemoteSourceActions output member items -> RemoteSourceActionsList.
The arn and the value 1800 above are this recording's generated id and the timeout supplied by the fixture's create; the requirement is that the listed item carry the action's configured timeoutSeconds, not those literals.

## Steps to Reproduce
1. Replay fixture mgn-remote-source-action-paging against the emulator.
2. At step task#3 the fixture POSTs /CreateRemoteSourceAction with a timeoutSeconds value (1800 in the recording) for a properly prefixed ssmParameterName.
3. At step task#5 POST /ListRemoteSourceActions and locate the item whose arn is the created action's arn.
4. Observe the item has no timeoutSeconds member; AWS returns the timeout the action was created with.
