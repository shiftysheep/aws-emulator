Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iam__s3.cfn-changeset-template-url-caller-lacks-s3-getobject-rejected
Issue-Key: cloudformation__iam__s3|CreateChangeSet|ValidationError
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# cloudformation__iam__s3: CreateChangeSet with a TemplateURL in the caller's own Region is refused with ValidationError "S3 error: The authorization header is malformed; ... expecting 'us-east-1'" instead of resolving the template or serving S3's Access Denied

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
One net-new root cause under the suite heading `### cloudformation__iam__s3`, grounded in the failing check in trace_ids, which the replay did not mark ALREADY FILED or OWNED.

=== Cause 1 of 1: CreateChangeSet reads its TemplateURL through an S3 client scoped to us-east-1, so every change set from a template in the caller's own Region is refused ===
AWS: CloudFormation reads a TemplateURL with the caller's own credentials; when the object is readable the call returns a change-set Id and StackId (Smithy: CreateChangeSet.TemplateURL @length 1..5120; output CreateChangeSetOutput$Id pattern ^arn:[-a-zA-Z0-9:/]*$ and $StackId; the modeled errors are AlreadyExistsException, InsufficientCapabilitiesException and LimitExceededException only, so an S3-resolution refusal is the query-protocol common error ValidationError, HTTP 400, <Type>Sender</Type><Code>ValidationError</Code>). When the caller's s3:GetObject grant does not cover the key, AWS relays S3's own refusal as ValidationError "S3 error: Access Denied\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html" — all fixed text — and it does so whether the object exists or not. S3's AuthorizationHeaderMalformed (HTTP 400, "The authorization header is malformed; the region '<signed region>' is wrong; expecting '<bucket region>'", the two Region names being the only values) is served ONLY when the SigV4 credential-scope Region differs from the Region the addressed bucket lives in.
Emulator: CreateChangeSet answers HTTP 400 ValidationError with message "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html" for a bucket the same caller had just created with CreateBucketConfiguration.LocationConstraint = that same Region and written both objects into successfully. 'us-west-2' is the request's Region and 'us-east-1' is the Region the emulator believes the bucket is in; both are values, the sentence around them is the fixed text. The refusal is served for the allowed prefix as well as the denied one, so it displaces both the success and the Access-Denied refusal this operation must word. Hypothesis: CloudFormation's internal S3 client, or the S3 credential-scope check answering it, resolves the bucket's Region as us-east-1 regardless of the LocationConstraint it was created with.
Why: no change set can be created from a template in S3, which is the path `aws cloudformation deploy`, `aws cloudformation package` and CDK all take; and a client probing its own s3:GetObject scope gets a signing-error sentence instead of AWS's Access Denied, so it cannot distinguish a permission problem from anything else.
Fix: the CloudFormation crate's TemplateURL retrieval path used by the CreateChangeSet handler and the Region it resolves and signs for; equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a bucket created with LocationConstraint = the request Region.
Traces (check ids): cloudformation__iam__s3.cfn-changeset-template-url-caller-lacks-s3-getobject-rejected.

No open issue carries this replay key. 20261227T075830Z-cloudformation-dynamodb-s3-every-s3-call-cloudformation-makes.md describes the same region gate but under the `cloudformation__dynamodb__s3` heading with a disjoint set of check ids, and 20261227T071252Z-servicecatalog-3-causes-every-template-backed-provision-plan.md reports the same sentence on the Service Catalog plane.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 1398/1614 passed (86.6%). The `### cloudformation__iam__s3` heading scored 1/3 with 2 failures; the second is OWNED by 20261030T001949Z-cloudformation-iam-s3-2-net-new-root-causes.md and excluded.

- cfn-changeset-template-url-caller-lacks-s3-getobject-rejected [error]: botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateChangeSet operation: S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html
- The failure is on the FULLY permissioned positive control, which runs before the restricted-identity arm. Immediately beforehand, in the same check and against the same emulator, s3:CreateBucket and two PutObject calls (allowed/stack.json and denied/stack.json) all succeeded under the same credential scope, so the object exists and the signing Region is correct. Expected: a change set is created (Id/StackId returned) for allowed/stack.json, and ValidationError 'S3 error: Access Denied...' for denied/stack.json whether or not it exists. Bucket and stack names are per-run values; the requirement is the status/code/message class.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. With Region = us-west-2: s3:CreateBucket with CreateBucketConfiguration.LocationConstraint='us-west-2'; PutObject a valid one-resource template at allowed/stack.json and another at denied/stack.json.
3. CreateChangeSet(StackName=<new name>, ChangeSetName=<n>, ChangeSetType='CREATE', TemplateURL=https://<bucket>.s3.us-west-2.amazonaws.com/allowed/stack.json) as a fully permissioned caller. AWS returns Id and StackId; the emulator answers HTTP 400 ValidationError "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'...".
4. Repeat step 3 as an identity whose s3:GetObject is scoped to allowed/* only, for denied/stack.json: the answer must be ValidationError 'S3 error: Access Denied\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html', and the same for a key under denied/ that does not exist.
