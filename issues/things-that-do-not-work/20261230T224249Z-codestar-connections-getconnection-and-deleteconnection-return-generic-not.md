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
Issue-Commit: 43fd97e5eef5432a5864f42033636c8a29c1ca6a

# codestar-connections GetConnection and DeleteConnection return generic not-found message omitting the connection ARN

> _Note: this issue was identified against the code base at commit `43fd97e5eef5432a5864f42033636c8a29c1ca6a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteConnection

## Description
Both single-connection lookup operations in codestar-connections answer a ResourceNotFoundException whose Message the emulator authored itself: a fixed, ARN-less sentence instead of AWS's template, which names the connection ARN that was not found. The HTTP status and the error code are correct in both cases, so only the Message member diverges. This bundle has TWO causes; both must be fixed.

Cause 1 of 2 - DeleteConnection on a ConnectionArn that names no connection (fixture codestar-connections-delete-connection-arn-account-field-pattern, step task#3; the same cluster also covers codestar-connections-delete-connection-arn-account-field-pattern#task#3 and codestar-connections-delete-connection-arn-length#task#4).
AWS: DeleteConnection takes a required ConnectionArn (Smithy: DeleteConnection.ConnectionArn required, @length 0..256, pattern ^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$) and its only modeled error is ResourceNotFoundException (httpError 404), carrying a single Message member. The recorded response for a well-formed ARN that resolves to nothing is HTTP 400 with Message 'Connection with ARN <connectionArn> was not found'. Fixed text: 'Connection with ARN ' and ' was not found'. Variable part: <connectionArn> only - the ConnectionArn copied verbatim from the request (its account field and uuid are whatever the caller sent; the recording's all-zero account/uuid are just that run's values).
Emulator: HTTP 400 (status and code match) with Message 'No connection exists with the ARN' - emulator-authored prose that also DROPS the ARN entirely, so the message carries no variable part at all.
Why: a client, CLI user or test that reads which connection was missing from the error text gets nothing to identify it, and anything matching AWS's documented wording never matches. Because the message is identical for every missing ARN, a caller deleting several connections cannot tell which one was absent.
Fix: the DeleteConnection handler's connection-lookup / not-found path in the codestar-connections service crate - build the ResourceNotFoundException Message from AWS's template with the request's ConnectionArn interpolated. Status and code are already correct.
Traces: codestar-connections-delete-connection-arn-account-field-pattern#task#3, codestar-connections-delete-connection-arn-length#task#4.

Cause 2 of 2 - GetConnection on a ConnectionArn that names no connection (fixture codestar-connections-delete-connection-arn-account-field-pattern, step task#5; the same cluster also covers codestar-connections-delete-connection-arn-length#task#3).
AWS: GetConnection takes a required ConnectionArn (Smithy: GetConnection.ConnectionArn required, @length 0..256, same ARN pattern) with modeled errors ResourceNotFoundException (httpError 404) and ResourceUnavailableException (httpError 400). The recorded response for an absent connection is HTTP 400 with Message 'Connection with ARN <connectionArn> was not found' - the same template as DeleteConnection. Fixed text: 'Connection with ARN ' and ' was not found'; variable part: the request's ConnectionArn.
Emulator: HTTP 400 (status and code match) with Message 'No connection exists with the ARN' - the same ARN-less emulator sentence, i.e. one shared formatter is wrong for both operations.
Why: after a connection is deleted (or when an ARN is mistyped in the account or uuid field), a client polling GetConnection cannot recover the offending ARN from the error, and message-based assertions fail even though the resource genuinely is absent.
Fix: the GetConnection handler's not-found path, or the shared connection-lookup error formatter the two handlers use, in the codestar-connections service crate - emit AWS's template with the ConnectionArn interpolated.
Traces: codestar-connections-delete-connection-arn-account-field-pattern#task#5, codestar-connections-delete-connection-arn-length#task#3.

Related open issue that does NOT cover these: '20261029T175651Z-codestar-connections-error-messages-diverge-from-aws-wording.md' bundles DeleteHost, GetRepositoryLink and CreateRepositoryLink message wording; neither GetConnection nor DeleteConnection appears in it or in its replay key.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 144 steps, 137 passed, score 95.1%). Both clusters are verdict=mismatch with the status matching and only $.Message diverging.

Cause 1 - codestar-connections-delete-connection-arn-account-field-pattern#task#3, DeleteConnection, expected 400 / actual 400, $.Message value_mismatch:
  expected: 'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/00000000-0000-0000-0000-000000000000 was not found'
  actual:   'No connection exists with the ARN'
  Cluster key: service=codestar-connections|DeleteConnection|status=400->400|keys=$.Message; affected also: codestar-connections-delete-connection-arn-length#task#4.

Cause 2 - codestar-connections-delete-connection-arn-account-field-pattern#task#5, GetConnection, expected 400 / actual 400, $.Message value_mismatch:
  expected: 'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/6f924ed7-2380-4bdb-807a-000000000000 was not found'
  actual:   'No connection exists with the ARN'
  Cluster key: service=codestar-connections|GetConnection|status=400->400|keys=$.Message; affected also: codestar-connections-delete-connection-arn-length#task#3.

The ARNs quoted above are the values those runs happened to send; the requirement is the template 'Connection with ARN <ConnectionArn from the request> was not found'.

Model references used: Smithy DeleteConnection (ConnectionArn required, @length 0..256, pattern ^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$; errors ResourceNotFoundException httpError 404) and GetConnection (same input constraints; errors ResourceNotFoundException httpError 404, ResourceUnavailableException httpError 400). The model does not state the message text, so the template above is taken from the recorded responses (recorded behavior only).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture codestar-connections-delete-connection-arn-account-field-pattern to step task#3 - call DeleteConnection with a ConnectionArn that satisfies the ARN pattern but names no existing connection (e.g. a zeroed account field / zeroed uuid). Compare the 400 response's Message against 'Connection with ARN <the ConnectionArn you sent> was not found'. Same check via codestar-connections-delete-connection-arn-length#task#4.
3. Cause 2: replay the same fixture to step task#5 - call GetConnection with a well-formed ConnectionArn naming no connection and compare its Message against the identical template. Same check via codestar-connections-delete-connection-arn-length#task#3.
4. In both cases the Message must contain the request's ConnectionArn verbatim between the fixed text 'Connection with ARN ' and ' was not found'; the current ARN-less 'No connection exists with the ARN' is the defect.
