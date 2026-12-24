Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-remote-source-action-paging
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-remote-source-action-paging
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListRemoteSourceActions|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-65b14a366cde66200"].timeoutSeconds
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: e245b88b7561d26de77ad1f169c57eac2e9624ef

# mgn ListRemoteSourceActions omits timeoutSeconds for a remote source action created with an explicit timeout

> _Note: this issue was identified against the code base at commit `e245b88b7561d26de77ad1f169c57eac2e9624ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRemoteSourceActions

## Description
Cause 1 of 1: ListRemoteSourceActions drops the `timeoutSeconds` member of a RemoteSourceAction whose timeout was set explicitly at create time (fixture mgn-remote-source-action-paging, step task#5).

AWS: Smithy model com.amazonaws.mgn#RemoteSourceAction member `timeoutSeconds` -> RemoteSourceActionTimeoutSeconds (integer, @range min 60 max 5400), documented as "The maximum time, in seconds, that the script can run on each source server." It is an accepted input of CreateRemoteSourceAction / UpdateRemoteSourceAction and a member of the RemoteSourceAction shape returned in ListRemoteSourceActions.items (ListRemoteSourceActions: POST /ListRemoteSourceActions, 200, output items -> RemoteSourceActionsList of RemoteSourceAction). AWS echoes back the timeout that was stored for the action: when a caller creates an action with an in-range timeoutSeconds, every subsequent read of that action -- including each ListRemoteSourceActions item -- carries that same integer. The recording confirms this: the action created in this fixture with a timeout of 1800 seconds is listed with timeoutSeconds set to that value.

Emulator: for the listed action identified by its ARN (arn:aws:mgn:<region>:<account>:remote-source-action/<remoteSourceActionID>), the `timeoutSeconds` member is absent from the item altogether. Replay verdict mismatch, status 200 as expected: `$.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-65b14a366cde66200"].timeoutSeconds: missing (expected 1800, got None)`. Every other asserted member of the item matched, so the action exists and is listed -- only the timeout is lost. The same member is also missing from that action's CreateRemoteSourceAction response in step task#3 of the same fixture, which indicates the explicit value is never persisted into state at create time rather than being dropped only by the list serializer; that create-side symptom is carried by the already-open issue 20261217T044818Z-mgn-createremotesourceaction-skips-ssm-parameter-validation-then-refuses.md, which does NOT cover the read path exercised here.

Why: a client that reads back an action to display or re-apply its configuration sees no timeout at all. SDK models the member as optional, so no deserialization error is raised -- the field simply comes back as None/absent, and a client that round-trips a listed action into UpdateRemoteSourceAction or that renders the configured per-server script timeout silently loses the caller's configured value (here 1800s) and falls back to a default or to nothing. Any assertion that a created action keeps its timeout fails.

Fix: the RemoteSourceAction state record for the mgn service -- the create/update handler must store the caller-supplied `timeoutSeconds` on the action, and the ListRemoteSourceActions (and Get/Update) serializer must emit the stored integer in each RemoteSourceAction item whenever one is stored. The value is a plain integer with @range 60..5400; it must be round-tripped unchanged, not defaulted or omitted.

Traces: mgn-remote-source-action-paging#task#5 (ListRemoteSourceActions, representative); related create-side evidence in mgn-remote-source-action-paging#task#3 (owned by an existing issue, listed here only as context).

## Evidence
Replay cluster: service=mgn|ListRemoteSourceActions|status=200->200, verdict mismatch, expected_status 200, actual_status 200, affected_count 1.

Detail, verbatim:
$.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-65b14a366cde66200"].timeoutSeconds: missing (expected 1800, got None)

Expected (AWS recording): the listed RemoteSourceAction item carries timeoutSeconds equal to the value supplied to CreateRemoteSourceAction for that action (1800 in this recording; the requirement is the request's value, not the literal 1800).
Actual (emulator): the item is returned with no timeoutSeconds member.

Smithy citations: CreateRemoteSourceAction.timeoutSeconds -> RemoteSourceActionTimeoutSeconds @range(min=60, max=5400); ListRemoteSourceActions output items -> RemoteSourceActionsList<RemoteSourceAction>; RemoteSourceAction.timeoutSeconds doc "The maximum time, in seconds, that the script can run on each source server."

## Steps to Reproduce
1. Replay fixture mgn-remote-source-action-paging against the emulator (replay_wire_corpus).
2. Step task#3 calls POST /CreateRemoteSourceAction with a valid name, an ssmParameterName beginning with 'ManagedByAWSApplicationMigrationService-', operatingSystem 'linux' and timeoutSeconds 1800 (within the modeled @range 60..5400).
3. Step task#5 calls POST /ListRemoteSourceActions and selects the item whose arn is the ARN of the action created in step 2.
4. Observe the item: status is 200 and the other members match, but timeoutSeconds is absent where the recording has the value supplied in step 2 (1800).
