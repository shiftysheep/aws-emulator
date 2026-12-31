Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codestar-connections.get-connection-after-delete-not-found codestar-connections.delete-connection-removes-from-list codestar-connections.delete-connection-removes-resource-and-rejects-repeat codestar-connections.tag-resource-nonexistent-arn-rejected cloudformation__codestar-connections.deploy-cfn-codestarconnections-connection-resource-lifecycle
Issue-Key: codestar-connections.get-connection-after-delete-not-found|run#9|AssertionError|assert err["Message"] == "No connection exists with the ARN", err["Message"]
Issue-Key: codestar-connections.delete-connection-removes-from-list|run#13|AssertionError|assert err["Message"] == "No connection exists with the ARN", err["Message"]
Issue-Key: codestar-connections.delete-connection-removes-resource-and-rejects-repeat|run#9|AssertionError|assert err["Message"] == "No connection exists with the ARN", err["Message"]
Issue-Key: codestar-connections.tag-resource-nonexistent-arn-rejected|run#6|AssertionError|assert err["Message"] == "No connection exists with the ARN", err["Message"]
Issue-Key: cloudformation__codestar-connections|GetConnection|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Commit: 1f05377f5f2db1979655f3bdc4ba3efff299d481

# codestar-connections ResourceNotFoundException message for an absent connection is emulator-authored ("Connection with ARN <arn> was not found") instead of AWS's "No connection exists with the ARN"

> _Note: this issue was identified against the code base at commit `1f05377f5f2db1979655f3bdc4ba3efff299d481`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConnection

## Description
Cause 1 of 1: every codestar-connections path that refuses a call because the ConnectionArn/ResourceArn names no existing connection returns the right HTTP status and the right error code (404 / ResourceNotFoundException) but an error MESSAGE the emulator authored itself. The same wrong template is served by GetConnection, DeleteConnection (repeat delete) and TagResource, which is why all of them fail on the same assertion — one shared not-found message formatter.

AWS: GetConnection, DeleteConnection and TagResource all model ResourceNotFoundException (Smithy: GetConnection errors = ResourceNotFoundException httpError 404, ResourceUnavailableException httpError 400; DeleteConnection errors = ResourceNotFoundException httpError 404; TagResource errors = LimitExceededException httpError 429, ResourceNotFoundException httpError 404; ResourceNotFoundException.Message target ErrorMessage @length max 600, doc 'Resource not found. Verify the connection resource ARN and try again.'). Recorded behavior: HTTP 404, Error.Code 'ResourceNotFoundException', Error.Message exactly 'No connection exists with the ARN'. That message is ALL fixed text — it has NO variable part: AWS does not interpolate the ARN, the account or the connection id into it. The recordings show this for GetConnection on an ARN whose connection was deleted, for a repeat DeleteConnection on the same ARN, and for TagResource on a well-formed connection ARN that names nothing in the account.

Emulator: returns ResourceNotFoundException (code and status are correct) with Message 'Connection with ARN <connectionArn> was not found' — e.g. 'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/77e6c5f3-9da1-4573-9a3c-000000000000 was not found'. The whole sentence is emulator prose and it additionally interpolates the request's ARN, which AWS's message never contains. (The ARN value shown is one run's value, not part of the template.)

Why: a client, CLI user or test that branches on, logs or asserts the documented not-found text sees a sentence real CodeConnections never emits; worse, the emulator's text varies with the request where AWS's is constant, so message-equality checks and log fingerprints built against AWS cannot match, even though the resource really is absent.

Fix: the shared not-found message construction for connection lookups in the codestar-connections service crate — the place the GetConnection, DeleteConnection and TagResource handlers use to build the ResourceNotFoundException. Status and code already match; only the message template changes, to the fixed string with no interpolation.

Related open issue that does NOT cover this: 20261029T175651Z-codestar-connections-error-messages-diverge-from-aws-wording.md bundles the DeleteHost dependency, GetRepositoryLink and CreateRepositoryLink message templates — different operations and different templates; the connection not-found template is not among its three causes.

Traces: codestar-connections.get-connection-after-delete-not-found, codestar-connections.delete-connection-removes-from-list, codestar-connections.delete-connection-removes-resource-and-rejects-repeat (GetConnection and the repeat DeleteConnection), codestar-connections.tag-resource-nonexistent-arn-rejected (TagResource), and cloudformation__codestar-connections.deploy-cfn-codestarconnections-connection-resource-lifecycle, which fails on the same GetConnection message after the CloudFormation stack deletes the connection.

## Evidence
Behavioral suite replay (emulator up, 32/48 passed).

[mismatch] codestar-connections.get-connection-after-delete-not-found — assert err["Message"] == "No connection exists with the ARN"
  expected: 'No connection exists with the ARN'
  actual:   'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/7f3b00ad-e69d-438d-a2a7-000000000000 was not found'

[mismatch] codestar-connections.delete-connection-removes-from-list — same assertion after DeleteConnection+ListConnections
  actual:   'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/77e6c5f3-9da1-4573-9a3c-000000000000 was not found'

[mismatch] codestar-connections.delete-connection-removes-resource-and-rejects-repeat — same assertion on GetConnection after delete (line 32); the repeat DeleteConnection asserts the identical message
  actual:   'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/dbd8627d-228d-4ac4-ac6d-000000000000 was not found'

[mismatch] codestar-connections.tag-resource-nonexistent-arn-rejected — TagResource on connection/00000000-0000-0000-0000-000000000000; Code is ResourceNotFoundException (correct), Message assertion fails
  actual:   'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/00000000-0000-0000-0000-000000000000 was not found'

[mismatch] cloudformation__codestar-connections.deploy-cfn-codestarconnections-connection-resource-lifecycle
  expected: ('ResourceNotFoundException', 'No connection exists with the ARN')
  got:      ('ResourceNotFoundException', 'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/7cfc89e7-c98a-4364-be2b-000000000000 was not found')

Fixed text required: 'No connection exists with the ARN' (entire message, no variable part). Error code 'ResourceNotFoundException' and HTTP 404 already match. The differing ARNs above are per-run values and are not themselves the defect — the defect is that the template interpolates anything at all and uses non-AWS prose.

Model references used: Smithy GetConnection / DeleteConnection / TagResource error lists; ResourceNotFoundException (httpError 404, single Message member of ErrorMessage, @length max 600).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. GetConnection: CreateConnection(ConnectionName=<name>, ProviderType='GitHub'), DeleteConnection on the returned ConnectionArn, then GetConnection on that same ARN. Assert the ClientError has Code 'ResourceNotFoundException' and Message exactly 'No connection exists with the ARN'.
3. DeleteConnection: call DeleteConnection a second time on the same ARN and assert the same code and the same exact message.
4. TagResource: call TagResource with a well-formed connection ARN that names nothing in the account (arn:aws:codestar-connections:<region>:<account>:connection/00000000-0000-0000-0000-000000000000) and one tag; assert Code 'ResourceNotFoundException' and the same exact message.
5. CloudFormation path: deploy a stack with an AWS::CodeStarConnections::Connection, delete the stack, then GetConnection on the connection ARN the stack produced and assert the same code/message pair.
6. In every case the message must be the fixed string with no ARN, account or id interpolated.
