Issue-Source: trace-sweep-divergence
Issue-Trace: redshiftdata-list-sessions-workgroup-name-pattern-edges
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshiftdata-list-sessions-workgroup-name-pattern-edges
Issue-Shape-Id: com.amazonaws.redshiftdata#RedshiftData
Issue-Key: redshift-data|ListSessions|4xx->2xx|$.Message
Issue-Key: redshift-data|ListSessions|4xx->2xx|$.__type
Issue-Key: redshift-data|ListSessions|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.redshiftdata#RedshiftData
Issue-Trace-Services: com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: b8bb5f1cf1af18eeb2603e9a8905a20384acf419

# redshift-data ListSessions accepts a workgroup that does not exist and answers 200 instead of refusing it

> _Note: this issue was identified against the code base at commit `b8bb5f1cf1af18eeb2603e9a8905a20384acf419`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSessions

## Description
Cause 1 of 1 — ListSessions with a WorkgroupName that satisfies the member's pattern but names no Redshift endpoint in the region.
  AWS: Smithy: ListSessions.WorkgroupName targets WorkgroupNameString (@length 3..128, pattern ^([a-z0-9-]{3,63}|arn:(aws(-[a-z]+)*):redshift-serverless:...:workgroup/...)$); the operation models ValidationException (client, httpError 400, member Message) and ResourceNotFoundException (404). Pattern conformance is only the syntactic gate — AWS additionally resolves the named endpoint, and when no such Redshift endpoint exists in the region it refuses the call. The message text is not in the model, so it is recorded behavior only: HTTP 400 with `__type` = "ValidationException" and `Message` = "Redshift endpoint doesn't exist in this region." That message is entirely fixed text — it interpolates no name, id or value from the request — and the body uses the capitalized `Message` member of the modeled ValidationException shape (unlike the framework's lowercase `message` used for input-constraint failures).
  Emulator: HTTP 200 with a normal ListSessions response body; no `__type` and no `Message` member at all. The request is treated as a successful empty/standard listing.
  Why: a client that lists sessions for a mistyped or deleted workgroup is told the call succeeded and that the workgroup simply has no sessions. Existence checks and error handling built on the AWS ValidationException never fire, so misconfiguration (wrong workgroup name, wrong region, workgroup not yet created) is silently indistinguishable from an idle workgroup, and retry/alerting logic keyed on the refusal never runs.
  Fix: ListSessions' handler in the redshift-data service — after pattern validation it must resolve WorkgroupName against the emulator's redshift-serverless/cluster state and, when nothing resolves, return the modeled ValidationException (400, __type ValidationException, Message "Redshift endpoint doesn't exist in this region.") instead of falling through to the listing path.
  Traces: redshiftdata-list-sessions-workgroup-name-pattern-edges#task#5.

The replay reports owned_by empty for this cluster and no stub_path, so it is net-new; no open redshift-data issue covers endpoint resolution on ListSessions (the nearest, 20261216T232658Z-redshift-data-4-net-new-causes-liststatements-omits, concerns ListStatements content and UNLOAD).

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 96.1%).

Divergence key service=redshift-data|ListSessions|status=400->200|keys=$.Message,$.__type,status, 1 step affected (redshiftdata-list-sessions-workgroup-name-pattern-edges#task#5), verdict mismatch:
  status: expected 400, got 200
  $.__type: missing (expected 'ValidationException', got None)
  $.Message: missing (expected "Redshift endpoint doesn't exist in this region.", got None)

So the emulator neither refuses the call nor emits the error shape: the whole ValidationException body is absent and the status is a success.

Model checked with smithy_query on services/service-com-amazonaws-redshiftdata-redshiftdata/smithy-model/com-amazonaws-redshiftdata-redshiftdata.json: ListSessions errors = InternalServerException (500), ResourceNotFoundException (404), ValidationException (400); ValidationException is a client error with httpError 400 and a single `Message` member. The expected status/code therefore match a modeled error; the message wording is taken from the recorded response.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus against the built emulator.
2. Replay fixture redshiftdata-list-sessions-workgroup-name-pattern-edges, step task#5: ListSessions with a WorkgroupName that satisfies WorkgroupNameString's length/pattern constraints but names no existing Redshift endpoint in the region.
3. Observe the emulator answers HTTP 200 with a listing body and no error members.
4. Expected (recorded AWS response): HTTP 400, body `__type` = "ValidationException", `Message` = "Redshift endpoint doesn't exist in this region."
