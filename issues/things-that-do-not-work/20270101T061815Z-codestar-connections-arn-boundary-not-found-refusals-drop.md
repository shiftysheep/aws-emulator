Issue-Source: trace-sweep-divergence
Issue-Trace: codestar-connections-delete-connection-arn-account-field-pattern
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codestar-connections-delete-connection-arn-account-field-pattern codestar-connections-delete-connection-arn-length
Issue-Shape-Id: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Key: codestar-connections|DeleteConnection|4xx->4xx|$.Message
Issue-Key: codestar-connections|GetConnection|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Trace-Services: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Commit: 7bcd88af765b9212c0b015fbd79b241e9de0e878

# codestar-connections ARN-boundary not-found refusals drop the ARN from GetConnection/DeleteConnection messages

> _Note: this issue was identified against the code base at commit `7bcd88af765b9212c0b015fbd79b241e9de0e878`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteConnection

## Description
On the ARN-boundary fixtures of this corpus, both connection readers refuse a ConnectionArn that resolves to no connection with the right HTTP status and the right error code but with a message whose template is not the recorded one: the recording's sentence NAMES the ARN the request supplied, and the emulator answers a fixed sentence that interpolates nothing. Only $.Message diverges. This bundle has TWO causes; both must be fixed.

Cause 1 of 2 - DeleteConnection on an ARN naming no connection (fixture codestar-connections-delete-connection-arn-account-field-pattern, step task#3; same cluster also covers codestar-connections-delete-connection-arn-length#task#4).
AWS: Smithy DeleteConnection.ConnectionArn is required, target ConnectionArn with @length 0..256 and pattern ^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$; the operation's only modeled error is ResourceNotFoundException (errorKind client, httpError 404), carrying a single Message member. The model states no message text, so: recorded behavior only - the recorded response for this refusal is HTTP 400 (the awsJson1_0 client-error status the crate already encodes as RESOURCE_NOT_FOUND_STATUS) with __type ResourceNotFoundException and Message 'Connection with ARN <connectionArn> was not found'. FIXED text: 'Connection with ARN ' then ' was not found'. VARIABLE part: <connectionArn> only - the ConnectionArn copied verbatim from the request. The message names no account, no region and no member name.
Emulator: HTTP 400 and the error code match; Message is the fixed constant 'No connection exists with the ARN', which carries no ARN at all.
Why: a client, CLI user or test that reads the refusal to learn WHICH ARN was rejected - the one actionable value in the message - gets a sentence with the identifier stripped out, so a caller that deleted several ARNs in one batch cannot tell from the message which one was absent, and any matcher written against AWS's template never matches.
Fix: the DeleteConnection handler's not-found path and the shared formatter it calls in the codestar-connections crate (crate::state, the CONNECTION_NOT_FOUND_MESSAGE constant that both connection readers and absent_resource_message's default arm use). The status and the error code are already correct; only the message template changes. Note that other fixtures of this same corpus are recorded with the ARN-LESS sentence for the connection-error-path and lifecycle refusals and currently pass, so the fix must key the ARN-bearing wording to the case these fixtures exercise rather than replacing the constant outright. Hypothesis: the discriminator is the ARN-boundary case these two fixtures probe (an ARN whose account field / overall length sits at the modeled boundary, hence the fixture names), not the operation - the recording itself states only the two templates, not the rule selecting them, so a fixer must replay both fixture families.
Traces: codestar-connections-delete-connection-arn-account-field-pattern#task#3, codestar-connections-delete-connection-arn-length#task#4.

Cause 2 of 2 - GetConnection on an ARN naming no connection (fixture codestar-connections-delete-connection-arn-account-field-pattern, step task#5; same cluster also covers codestar-connections-delete-connection-arn-length#task#3).
AWS: Smithy GetConnection.ConnectionArn is required with the same constraints (@length 0..256, pattern ^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$); errors are ResourceNotFoundException (client, httpError 404) and ResourceUnavailableException (client, httpError 400). Message text is not modeled - recorded behavior only: HTTP 400 with __type ResourceNotFoundException and Message 'Connection with ARN <connectionArn> was not found', the same template as Cause 1, with <connectionArn> the only variable part.
Emulator: HTTP 400 and code match; Message is again the ARN-less constant 'No connection exists with the ARN'.
Why: the read path that a client uses to confirm a connection is gone reports the absence without naming what is absent, so a client cannot distinguish which of several polled ARNs the refusal belongs to and cannot match AWS's message.
Fix: the GetConnection handler's not-found path in the codestar-connections crate, via the same shared constant as Cause 1; fixing the formatter for the boundary case fixes both readers.
Traces: codestar-connections-delete-connection-arn-account-field-pattern#task#5, codestar-connections-delete-connection-arn-length#task#3.

Related open issues that do NOT cover these two clusters (the replay reports no owner for either): 20261029T175651Z-codestar-connections-error-messages-diverge-from-aws-wording.md covers DeleteHost, GetRepositoryLink and CreateRepositoryLink wording; 20261231T195937Z-codestar-connections-absent-connection-resourcenotfoundexception-message-is-the.md is a BEHAVIORAL issue asserting the ARN-LESS sentence for the connection-lifecycle refusals and explicitly flags the two corpora's disagreement - a fixer must reconcile the two recordings (which case takes which template) rather than flipping the constant back and forth. The earlier wire issue 20261230T224249Z-codestar-connections-getconnection-and-deleteconnection-return-generic-not.md is RESOLVED and therefore covers nothing here; these steps diverge again on the current checkout.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true, 137/144 steps passed, score 95.1%). Both clusters are verdict=mismatch with expected_status 400 and actual_status 400 - only $.Message diverges.

Cause 1 - codestar-connections-delete-connection-arn-account-field-pattern#task#3, DeleteConnection (affected: codestar-connections-delete-connection-arn-account-field-pattern#task#3, codestar-connections-delete-connection-arn-length#task#4):
  $.Message value_mismatch
  expected: 'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/00000000-0000-0000-0000-000000000000 was not found'
  actual:   'No connection exists with the ARN'

Cause 2 - codestar-connections-delete-connection-arn-account-field-pattern#task#5, GetConnection (affected: codestar-connections-delete-connection-arn-account-field-pattern#task#5, codestar-connections-delete-connection-arn-length#task#3):
  $.Message value_mismatch
  expected: 'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/ff8cfac4-492b-4316-8157-000000000000 was not found'
  actual:   'No connection exists with the ARN'

The region, account and uuid in the expected strings above are the values those recorded runs happened to send; they are NOT part of the requirement. The requirement is the template 'Connection with ARN <connectionArn> was not found', with <connectionArn> filled from the request's ConnectionArn.

Code: services/service-com-amazonaws-codestarconnections-codestar-connections-20191201/src/state.rs line 972 (pub const CONNECTION_NOT_FOUND_MESSAGE = "No connection exists with the ARN"), lines 958-971 (its doc comment, which cites only the connection-error-paths/lifecycle fixtures and not these ARN-boundary ones), lines 1023-1029 (absent_resource_message default arm) and line 1040 (RESOURCE_NOT_FOUND_STATUS = 400, which matches the recording).

Model references used: smithy_query(query="operation", operation="DeleteConnection,GetConnection") on services/service-com-amazonaws-codestarconnections-codestar-connections-20191201/smithy-model/com-amazonaws-codestarconnections-codestar-connections-20191201.json - input constraints and error bindings as quoted; the model states no message text.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture codestar-connections-delete-connection-arn-account-field-pattern to step task#3 (or codestar-connections-delete-connection-arn-length to step task#4) - call DeleteConnection with a ConnectionArn that satisfies the modeled pattern/length but names no connection the emulator holds. The response is HTTP 400 with __type ResourceNotFoundException (both correct); compare Error.Message against 'Connection with ARN <the ConnectionArn just sent> was not found'. The emulator answers 'No connection exists with the ARN'.
3. Cause 2: replay fixture codestar-connections-delete-connection-arn-account-field-pattern to step task#5 (or codestar-connections-delete-connection-arn-length to step task#3) - call GetConnection with such an ARN and compare Error.Message against the same template.
4. Re-replay the codestar-connections-connection-error-paths and codestar-connections-connection-lifecycle-and-tags fixtures after the change: they are recorded with the ARN-less sentence and currently pass, so confirm the fix discriminates between the two recorded cases instead of swapping one template for the other.
5. In both causes the status (400) and the error code are already right; only $.Message must change, and it must interpolate the request's ConnectionArn.
