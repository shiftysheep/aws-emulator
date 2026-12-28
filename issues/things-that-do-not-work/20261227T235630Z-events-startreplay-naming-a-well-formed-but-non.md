Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events.start-replay-invalid-source-rejected
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events.start-replay-invalid-source-rejected|run#22|AssertionError|assert err.get("Message") == expected_message, (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 2913ee797aaf6616de498cc5a937470cd758ca45

# events: StartReplay naming a well-formed but non-existent archive ARN is still refused with 'Must contain an archive ARN.' instead of 'Archive <name> does not exist.'

> _Note: this issue was identified against the code base at commit `2913ee797aaf6616de498cc5a937470cd758ca45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartReplay

## Description
REOPENS 20261217T103557Z-events-startreplay-naming-a-non-existent-archive-is.md: its fix left the call refused.

Cause 1 of 1: StartReplay's EventSourceArn refusal does not distinguish a syntactically malformed ARN from a well-formed archive ARN that names no archive. Failing check: events.start-replay-invalid-source-rejected.

AWS: Smithy (com.amazonaws.eventbridge#AWSEvents): StartReplay.EventSourceArn targets ArchiveArn, @required, @length min 1 max 1600, @pattern ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$; the operation's modeled errors are InternalException, InvalidEventPatternException, LimitExceededException, ResourceAlreadyExistsException and ResourceNotFoundException, so ValidationException is the service-common error. An EventSourceArn of the shape arn:aws:events:<region>:<account>:archive/<archive-name> satisfies that pattern — it IS a well-formed archive ARN — so real EventBridge proceeds to resolve the named archive in the account and, finding none, refuses with HTTP 400 / code ValidationException and message "Parameter EventSourceArn is not valid. Reason: Archive <archive-name> does not exist." Message template: the fixed text is "Parameter EventSourceArn is not valid. Reason: Archive " + " does not exist."; the single variable part is the archive name taken from the resource portion of the request's EventSourceArn (the recorded run's name is per-run and is not part of the requirement). The reason clause "Must contain an archive ARN." belongs to a different class — an EventSourceArn whose resource type is not `archive`. The refused call must also leave no replay behind (ListReplays with that NamePrefix returns []).

Emulator: for the same request the emulator answers code ValidationException (correct) with message "Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN." — it stops at the ARN syntax/shape check and never performs the archive-existence lookup, so every well-formed-but-missing archive ARN is reported as though the caller had supplied no archive ARN at all. The positive control in the same check (StartReplay against a real ENABLED archive) succeeds, so the refusal is specific to the bogus source and not a blanket refusal, and the emulator still stores no replay for the rejected call.

Why: a client cannot tell "I built the ARN wrong" (a client bug) from "that archive does not exist" (recoverable by creating/re-enabling the archive or retrying after it finishes creating). Operators routing on the Reason clause take the wrong branch, and replay drivers that create a missing archive on "does not exist" never fire.

Fix: the StartReplay handler's EventSourceArn validation — once the ARN pattern passes and the resource type is `archive`, resolve the archive name against stored archives and emit ValidationException with the Reason "Archive <name> does not exist.", keeping "Must contain an archive ARN." for an EventSourceArn whose resource type is not an archive; the refusal must continue to store no replay.

Traces: events.start-replay-invalid-source-rejected (see trace_ids).

## Evidence
Check events.start-replay-invalid-source-rejected [mismatch].

The check creates a bus, creates an archive on it, polls DescribeArchive until State == ENABLED, proves StartReplay succeeds against that archive (control State in STARTING/RUNNING/COMPLETED), then calls StartReplay with EventSourceArn = <archive ARN> + "-does-not-exist".

Expected (AWS): Error.Code == "ValidationException"; Error.Message == "Parameter EventSourceArn is not valid. Reason: Archive <archive-name>-does-not-exist does not exist."
Actual (emulator): Error.Code == "ValidationException" (matches); Error.Message == "Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN."

Replay output:
  File "check_events_start_replay_invalid_source_rejected.py", line 93, in run
    assert err.get("Message") == expected_message
  AssertionError: expected message 'Parameter EventSourceArn is not valid. Reason: Archive sim2real-behav-archive-107129eaf243-does-not-exist does not exist.', got 'Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN.'

The archive name in that text is this run's generated name — the message's variable part; the surrounding fixed text and the error code are the requirement. The ListReplays assertion after the refusal was never reached because the message assertion fired first.

## Steps to Reproduce
1. CreateEventBus Name=<bus>.
2. CreateArchive ArchiveName=<archive> EventSourceArn=<bus ARN>; poll DescribeArchive until State == ENABLED.
3. Positive control: StartReplay ReplayName=<r1> EventSourceArn=<archive ARN> EventStartTime=now-1h EventEndTime=now Destination={Arn: <bus ARN>} — succeeds.
4. StartReplay ReplayName=<r2> EventSourceArn="<archive ARN>-does-not-exist" EventStartTime=now-1h EventEndTime=now Destination={Arn: <bus ARN>}.
5. Observe the error: code ValidationException (as AWS) but Reason "Must contain an archive ARN." where AWS says "Archive <archive>-does-not-exist does not exist."
6. ListReplays NamePrefix=<r2> must stay empty.
