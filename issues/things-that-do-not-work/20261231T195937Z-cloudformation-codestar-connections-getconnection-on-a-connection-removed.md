Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codestar-connections.deploy-cfn-codestarconnections-connection-resource-lifecycle cloudformation__codestar-connections.deploy-cfn-codestarconnections-connection-invalid-provider-type-rejected
Issue-Key: cloudformation__codestar-connections|GetConnection|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Commit: 694f5b24bc5446b0195cc53f6d1cd45058c7ec27

# cloudformation__codestar-connections: GetConnection on a connection removed by a CloudFormation stack delete reports the emulator's ARN-bearing not-found sentence, not AWS's "No connection exists with the ARN"

> _Note: this issue was identified against the code base at commit `694f5b24bc5446b0195cc53f6d1cd45058c7ec27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConnection

## Description
Cause 1 of 1 — after CloudFormation deletes a stack that owned an AWS::CodeStarConnections::Connection, the cross-service checks confirm the connection is gone by calling GetConnection on its ARN. The refusal arrives with the right error code but the wrong Message, so both checks fail at their last assertion even though the whole CFN create/delete lifecycle behaved correctly. Failing checks: cloudformation__codestar-connections.deploy-cfn-codestarconnections-connection-resource-lifecycle, cloudformation__codestar-connections.deploy-cfn-codestarconnections-connection-invalid-provider-type-rejected.

AWS: GetConnection models ConnectionArn as required (@length 0..256, pattern ^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$) and errors ResourceNotFoundException (httpError 404) / ResourceUnavailableException (httpError 400); ResourceNotFoundException carries a single Message member whose text the model does not state — recorded behavior only: the recording expects the pair (code, message) = ('ResourceNotFoundException', 'No connection exists with the ARN'). The entire sentence is FIXED text with NO variable part: it names neither the ARN, nor the stack, nor the account.

Emulator: the refusal carries code ResourceNotFoundException (correct) with Message 'Connection with ARN <connectionArn> was not found' — the shared formatter crate::state::connection_not_found_message interpolating the request's ARN.

Why: a CloudFormation user or test that verifies a stack delete really removed the connection by matching AWS's not-found text cannot match it, and the message varies per ARN where AWS's is constant. The divergence hides behind an otherwise correct lifecycle, so the only visible symptom is message-level.

Fix: the shared absent-connection message formatter in the codestar-connections service crate (crate::state::connection_not_found_message, reached from the GetConnection handler's not-found path) — no CloudFormation-side change is implicated; the stack create, the invalid-ProviderType rejection and the stack delete all behaved as recorded.

Same underlying formatter as the separately filed codestar-connections issue in this sweep (the suite lists these two checks under their own cross-service heading, so they are filed here rather than bundled); the open wire issue 20261230T224249Z-codestar-connections-getconnection-and-deleteconnection-return-generic-not.md asserts the opposite, ARN-bearing wording for the same refusal and must be reconciled with these checks rather than treated as covering them.

## Evidence
Behavioral suite replay (32/48 passed); both checks are verdict=mismatch and both fail on the same expect_error() pair comparison after the CloudFormation stack reached DELETE_COMPLETE.

1) cloudformation__codestar-connections.deploy-cfn-codestarconnections-connection-resource-lifecycle, line 216: expect_error(lambda: codestar.get_connection(ConnectionArn=connection_arn), *_CONNECTION_GONE)
   AssertionError: expected ('ResourceNotFoundException', 'No connection exists with the ARN'), got ('ResourceNotFoundException', 'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/dd6a4452-d790-4268-a4e6-000000000000 was not found')

2) cloudformation__codestar-connections.deploy-cfn-codestarconnections-connection-invalid-provider-type-rejected, line 248: expect_error(lambda: codestar.get_connection(ConnectionArn=good_arn), *_CONNECTION_GONE)
   AssertionError: expected ('ResourceNotFoundException', 'No connection exists with the ARN'), got ('ResourceNotFoundException', 'Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/52a427a8-79cd-4d4b-a4b6-000000000000 was not found')

The ARNs, region, account and uuids above are per-run values and are not part of the requirement; the requirement is the fixed sentence with no interpolation. Code: services/service-com-amazonaws-codestarconnections-codestar-connections-20191201/src/state.rs lines 973-975; src/ops/get_connection.rs lines 157-173.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. CreateStack with a template containing an AWS::CodeStarConnections::Connection (ProviderType GitHub), wait for CREATE_COMPLETE and read the connection ARN from the resource's physical id.
3. DeleteStack and wait for DELETE_COMPLETE.
4. Call codestar-connections GetConnection(ConnectionArn=<that ARN>) and read the (Error.Code, Error.Message) pair. It must be ('ResourceNotFoundException', 'No connection exists with the ARN'); the emulator returns the right code with Message 'Connection with ARN <arn> was not found'.
5. The invalid-ProviderType variant reproduces the same way: deploy the stack whose second connection resource carries an unmodelled ProviderType, let the stack roll back/delete, then GetConnection on the ARN of the connection that was created and removed.
