Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__cloudformation__s3.deploy-function-cfn-code-s3-location-missing-object-rejected appsync__cloudformation__s3.deploy-function-and-resolver-cfn-code-s3-location-matches-uploaded-code appsync__cloudformation__s3.deploy-channel-namespace-cfn-code-s3-location-handler-rejects-low-tier-events
Issue-Key: appsync__cloudformation__s3.deploy-function-cfn-code-s3-location-missing-object-rejected|run#22|AssertionError|assert got == want, f"expected handler reason {want!r}, got {got!r}"
Issue-Key: appsync__cloudformation__s3.deploy-function-and-resolver-cfn-code-s3-location-matches-uploaded-code|run#18|AssertionError|assert status == "CREATE_COMPLETE", f"stack {stack_id} ended {status!r}"
Issue-Key: appsync__cloudformation__s3.deploy-channel-namespace-cfn-code-s3-location-handler-rejects-low-tier-events|run#16|AssertionError|assert status == "CREATE_COMPLETE", f"stack create reached {status!r}, expected CREATE_COMPLETE"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# appsync__cloudformation__s3: AppSync CodeS3Location reads are refused by the emulator's own S3 with 400 AuthorizationHeaderMalformed instead of being served (or answering 404 NoSuchKey)

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service.

Cause 1 of 1: every S3 read the AppSync resource handlers make for CodeS3Location is refused by the emulator's own S3 on a Region check.
AWS: S3 authorizes a SigV4 request when the Credential scope Region matches the Region of the addressed bucket; a bucket created in us-west-2 is read with us-west-2-scoped signatures and answers 200. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'" — fixed text, both Regions taken from the request and from the bucket's stored location) is AWS's answer only when the two differ. When the key is genuinely absent AWS answers 404 and AppSync wraps it as handler reason "Error occurred during operation 'Error reading Code from S3.Error occurred during operation 'Error reading CodeS3Location from S3. Error message: The specified key does not exist. (Service: S3, Status Code: 404, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>)'.'." with HandlerErrorCode GeneralServiceException.
Emulator: the read is refused 400 and the handler reason becomes "... Error message: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, ...)", so the missing-object negative check reports the wrong status and message, and the two positive stacks (function/resolver code from S3, channel-namespace code from S3) end ROLLBACK_COMPLETE.
Why: no AppSync function, resolver or channel namespace can take its code from S3 outside us-east-1, and a client cannot tell a missing key from a signing failure because both yield the same reason.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, and the S3 client the AWS::AppSync::FunctionConfiguration / Resolver / ChannelNamespace handlers use for CodeS3Location.
Traces: appsync__cloudformation__s3.deploy-function-cfn-code-s3-location-missing-object-rejected, appsync__cloudformation__s3.deploy-function-and-resolver-cfn-code-s3-location-matches-uploaded-code, appsync__cloudformation__s3.deploy-channel-namespace-cfn-code-s3-location-handler-rejects-low-tier-events

The open issue 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md describes the same Region gate for plain buckets but does not carry these checks' replay keys.

## Evidence
deploy-function-cfn-code-s3-location-missing-object-rejected:
  expected handler reason: ("Error occurred during operation 'Error reading Code from S3.Error occurred during operation 'Error reading CodeS3Location from S3. Error message: The specified key does not exist. (Service: S3, Status Code: 404, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>)'.'.", 'GeneralServiceException')
  actual handler reason:   ("... Error message: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>)'.'.", 'GeneralServiceException')

deploy-function-and-resolver-cfn-code-s3-location-matches-uploaded-code:
  expected: stack CREATE_COMPLETE
  actual:   AssertionError: stack arn:aws:cloudformation:us-west-2:000000000000:stack/sim2real-appsync-s3code-<id> ended 'ROLLBACK_COMPLETE'

deploy-channel-namespace-cfn-code-s3-location-handler-rejects-low-tier-events:
  expected: stack create reaches CREATE_COMPLETE
  actual:   AssertionError: stack create reached 'ROLLBACK_COMPLETE', expected CREATE_COMPLETE

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateBucket (no LocationConstraint) and PutObject the resolver code at <key>.
3. CreateStack on a template with an AWS::AppSync::GraphQLApi + AWS::AppSync::FunctionConfiguration whose CodeS3Location is s3://<bucket>/<key>.
4. Wait: the stack reaches ROLLBACK_COMPLETE; DescribeStackEvents shows the handler reason carrying S3 Status Code 400 "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'".
5. Repeat with a key that does not exist: the same 400 reason is returned instead of a 404 NoSuchKey reason.
