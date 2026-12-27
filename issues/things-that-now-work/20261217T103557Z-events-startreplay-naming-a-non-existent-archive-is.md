Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events.start-replay-invalid-source-rejected
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events.start-replay-invalid-source-rejected|run#22|AssertionError|assert err.get("Message") == expected_message, (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: c1330dbdefb2461ca3ea78227e4f2ec870ce2734

# events: StartReplay naming a non-existent archive is refused with the wrong ValidationException reason ("Must contain an archive ARN." instead of "Archive <name> does not exist.")

> _Note: this issue was identified against the code base at commit `c1330dbdefb2461ca3ea78227e4f2ec870ce2734`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartReplay

## Description
Cause 1 of 1: StartReplay's EventSourceArn refusal reason does not distinguish a syntactically-malformed ARN from a well-formed archive ARN that names no existing archive.

AWS: Smithy: StartReplay.EventSourceArn targets ArchiveArn, @required, @length min 1 max 1600, @pattern ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$ (StartReplay's modeled errors are InternalException, InvalidEventPatternException, LimitExceededException, ResourceAlreadyExistsException, ResourceNotFoundException — ValidationException is a service-common error, not listed on the op). An EventSourceArn of the form arn:aws:events:<region>:<account>:archive/<archive-name> satisfies that pattern, so it IS a well-formed archive ARN; real EventBridge then resolves it against the account's archives and, when no archive of that name exists, refuses with HTTP 400 / error code ValidationException and the message "Parameter EventSourceArn is not valid. Reason: Archive <archive-name> does not exist." Message template: the fixed text is "Parameter EventSourceArn is not valid. Reason: Archive " ... " does not exist."; the single variable part is the archive name taken from the resource portion of the EventSourceArn in the request. (Recorded behavior confirms the code and this reason clause; the reason "Must contain an archive ARN." belongs to a DIFFERENT class — an ARN whose resource type is not `archive`.) The rejected call must also leave no replay behind: ListReplays with the requested NamePrefix returns [].

Emulator: for the same request the emulator answers error code ValidationException (correct) but with the message "Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN." — i.e. it stops at the ARN-syntax/shape check and never performs the archive existence lookup, so every non-existent-but-well-formed archive ARN is reported as though the caller had not supplied an archive ARN at all.

Why: a client cannot tell "I built the ARN wrong" from "that archive is gone". The first is a client bug to fix, the second is recoverable by creating or re-enabling the archive (or by retrying after an archive finishes creating). Operators matching the Reason clause in logs/alarms to route the two cases get the wrong branch, and automated replay drivers that create a missing archive on "does not exist" never fire.

Fix: the StartReplay handler's EventSourceArn validation. After the ARN pattern/shape check passes and the resource type is `archive`, resolve the archive name against stored archives and emit ValidationException with Reason "Archive <name> does not exist."; keep "Must contain an archive ARN." reserved for an EventSourceArn whose resource type is not an archive. Ensure the refusal still stores no replay.

Traces: see trace_ids.

## Evidence
Check events.start-replay-invalid-source-rejected (verdict: mismatch).

The check creates a bus, creates an archive on it, waits for the archive to reach ENABLED, proves StartReplay works against the real archive (positive control succeeds with State in STARTING/RUNNING/COMPLETED), then calls StartReplay with EventSourceArn = <real archive ARN> + "-does-not-exist".

Expected (AWS): Error.Code == "ValidationException"; Error.Message == "Parameter EventSourceArn is not valid. Reason: Archive <archive-name>-does-not-exist does not exist."

Actual (emulator): Error.Code == "ValidationException" (matches); Error.Message == "Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN."

Replay assertion:
  AssertionError: expected message 'Parameter EventSourceArn is not valid. Reason: Archive sim2real-behav-archive-<id>-does-not-exist does not exist.', got 'Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN.'

(The archive name in the recorded text is a per-run generated name and is the message's variable part, not a requirement; the fixed text around it is.)

## Steps to Reproduce
1. CreateEventBus Name=<bus>.
2. CreateArchive ArchiveName=<archive> EventSourceArn=<bus ARN>; poll DescribeArchive until State == ENABLED.
3. Positive control: StartReplay ReplayName=<r1> EventSourceArn=<archive ARN> EventStartTime=now-1h EventEndTime=now Destination={Arn: <bus ARN>} — succeeds.
4. StartReplay ReplayName=<r2> EventSourceArn="<archive ARN>-does-not-exist" EventStartTime=now-1h EventEndTime=now Destination={Arn: <bus ARN>}.
5. Observe the error: code is ValidationException as AWS, but the Reason clause is "Must contain an archive ARN." where AWS says "Archive <archive>-does-not-exist does not exist."
6. ListReplays NamePrefix=<r2> — must be empty (it is).
