Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-cluster-inline-s3-import-role-negative rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative rds__s3.cfn-deploy-rds-cluster-s3-export-role-positive rds__s3.cfn-deploy-rds-instance-nonexistent-role-arn-negative rds__s3.cfn-deploy-rds-instance-with-s3-import-role-positive rds__s3.cfn-deploy-rds-missing-s3-export-role-negative rds__s3.cfn-deploy-rds-role-trust-wrong-principal-negative rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative rds__s3.cfn-deploy-rds-s3-export-role-stack-positive rds__s3.cfn-deploy-rds-s3-role-missing-trust-policy-negative rds__s3.cfn-deploy-rds-s3-role-policy-wrong-bucket-arn-negative rds__s3.cfn-rds-associated-roles-field-populated-positive rds__s3.cfn-rds-cluster-parameter-group-s3-role-arn-positive rds__s3.cfn-rds-iam-role-trust-policy-export-rds-positive rds__s3.cfn-rds-instance-iam-role-association-arn-resolution rds__s3.cfn-rds-load-from-s3-role-missing-read-policy-negative rds__s3.cfn-stack-update-rds-add-s3-role-positive rds__s3.cfn-update-stack-add-s3-export-role-positive rds__s3.deploy-cfn-outputs-rds-endpoint-s3-bucket-arn-resolution rds__s3.deploy-cfn-rds-export-task-custom-resource-positive rds__s3.deploy-cfn-rds-instance-with-s3-import-role-positive rds__s3.deploy-cfn-rds-s3-bucket-policy-restricts-export-negative rds__s3.deploy-cfn-rds-s3-export-role-missing-trust-negative rds__s3.deploy-cfn-rds-s3-export-role-stack-positive rds__s3.deploy-cfn-rds-s3-role-wrong-service-principal-negative rds__s3.deploy-rds-aurora-s3-import-extension-positive rds__s3.deploy-rds-cluster-s3-export-cross-resource-reference-positive rds__s3.deploy-rds-export-task-role-stack-positive rds__s3.deploy-rds-instance-s3-import-role-association-positive rds__s3.deploy-rds-parameter-group-s3-integration-positive rds__s3.deploy-rds-role-trust-s3-service-mismatch-negative rds__s3.deploy-rds-s3-export-role-stack-positive rds__s3.deploy-rds-s3-export-stack-missing-role-negative rds__s3.deploy-rds-s3-export-wrong-trust-policy-negative rds__s3.deploy-s3-bucket-policy-grants-rds-export-negative
Issue-Key: rds__s3.cfn-deploy-rds-cluster-inline-s3-import-role-negative|_deploy_cfn#5|AssertionError|raise AssertionError(
Issue-Key: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative|_deploy_cfn#5|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}: {reasons}")
Issue-Key: rds__s3.cfn-deploy-rds-cluster-s3-export-role-positive|_deploy_cfn#7|AssertionError|raise AssertionError(
Issue-Key: rds__s3.cfn-deploy-rds-instance-nonexistent-role-arn-negative|run#10|AssertionError|assert db_failures, (
Issue-Key: rds__s3.cfn-deploy-rds-instance-with-s3-import-role-positive|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.cfn-deploy-rds-missing-s3-export-role-negative|_deploy_cfn#6|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.cfn-deploy-rds-role-trust-wrong-principal-negative|_deploy_cfn#2|AssertionError|raise AssertionError(
Issue-Key: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.cfn-deploy-rds-s3-export-role-stack-positive|_deploy_cfn#6|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.cfn-deploy-rds-s3-role-missing-trust-policy-negative|run#6|AssertionError|assert db_failures, (
Issue-Key: rds__s3.cfn-deploy-rds-s3-role-policy-wrong-bucket-arn-negative|_deploy_cfn#8|AssertionError|raise AssertionError(
Issue-Key: rds__s3.cfn-rds-associated-roles-field-populated-positive|_deploy_cfn#7|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.cfn-rds-cluster-parameter-group-s3-role-arn-positive|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.cfn-rds-iam-role-trust-policy-export-rds-positive|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.cfn-rds-instance-iam-role-association-arn-resolution|_deploy_cfn#5|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.cfn-rds-load-from-s3-role-missing-read-policy-negative|_deploy_cfn#14|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.cfn-stack-update-rds-add-s3-role-positive|_deploy_cfn#8|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.cfn-update-stack-add-s3-export-role-positive|_deploy_cfn#4|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.deploy-cfn-outputs-rds-endpoint-s3-bucket-arn-resolution|_deploy_cfn#6|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.deploy-cfn-rds-export-task-custom-resource-positive|_deploy_cfn#15|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}: {reasons}")
Issue-Key: rds__s3.deploy-cfn-rds-instance-with-s3-import-role-positive|_deploy_cfn#16|AssertionError|raise AssertionError(
Issue-Key: rds__s3.deploy-cfn-rds-s3-bucket-policy-restricts-export-negative|_deploy_cfn#5|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.deploy-cfn-rds-s3-export-role-missing-trust-negative|_deploy_cfn#5|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.deploy-cfn-rds-s3-export-role-stack-positive|_deploy_cfn#9|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.deploy-cfn-rds-s3-role-wrong-service-principal-negative|_deploy_cfn#5|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.deploy-rds-aurora-s3-import-extension-positive|_deploy_cfn#20|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.deploy-rds-cluster-s3-export-cross-resource-reference-positive|_deploy_cfn#8|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.deploy-rds-export-task-role-stack-positive|_deploy_cfn#7|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.deploy-rds-instance-s3-import-role-association-positive|_deploy_cfn#7|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.deploy-rds-parameter-group-s3-integration-positive|_deploy_cfn#11|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.deploy-rds-role-trust-s3-service-mismatch-negative|_deploy_cfn#4|AssertionError|raise AssertionError(
Issue-Key: rds__s3.deploy-rds-s3-export-role-stack-positive|_deploy_cfn#6|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.deploy-rds-s3-export-stack-missing-role-negative|_deploy_cfn#6|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.deploy-rds-s3-export-wrong-trust-policy-negative|_deploy_cfn#6|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: rds__s3.deploy-s3-bucket-policy-grants-rds-export-negative|_deploy_cfn#8|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 6c7f33a9fb1b404dc3607f04b8eb553134125642

# rds__s3: every CloudFormation stack carrying an AWS::S3::Bucket rolls back — the bucket's CREATE_FAILED is the emulator's own S3 answering 400 AuthorizationHeaderMalformed ("the region '<signed>' is wrong; expecting '<other>'"), so no RDS+S3 integration scenario reaches a verdict

> _Note: this issue was identified against the code base at commit `6c7f33a9fb1b404dc3607f04b8eb553134125642`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1 — a CloudFormation-managed AWS::S3::Bucket cannot be created at all in this emulator, so every RDS-to-S3 integration scenario that stages its import/export bucket inside the stack ends in ROLLBACK_COMPLETE before any RDS behavior is exercised. 35 failing checks in this service share it (all listed in trace_ids): the cfn-deploy-rds-*, cfn-rds-*, deploy-cfn-rds-*, deploy-rds-* and deploy-s3-bucket-policy-grants-rds-export-negative families.

AWS: CloudFormation creates an AWS::S3::Bucket resource by calling S3 CreateBucket in the stack's own region, signing SigV4 with a credential scope for that same region; the call succeeds, the resource reaches CREATE_COMPLETE and its logical id resolves to the bucket name, so the stack proceeds to its AWS::IAM::Role / AWS::RDS::DBInstance / AWS::RDS::DBCluster resources. Smithy (services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json): CreateBucket is PUT /{Bucket} with HTTP 200 and declares exactly two errors, BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409). AuthorizationHeaderMalformed is NOT a modeled error of the operation — it is S3's unmodeled 400 signing refusal, raised only when the authorization header's credential-scope region differs from the region the addressed S3 endpoint serves. AWS never raises it for CloudFormation's own CreateBucket/DeleteBucket, because CloudFormation addresses and signs S3 in the stack's region. Message class, as S3 words it: fixed text "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'" — both region tokens are values taken from the request's credential scope and from the endpoint, never literals. For the negative checks in this bundle, AWS fails the resource actually under test (the DBInstance/DBCluster whose AssociatedRoles entry, role trust policy, role ARN or destination bucket is wrong), and the CREATE_FAILED event is recorded on that RDS resource, not on a bucket.

Emulator: the AWS::S3::Bucket resource is answered CREATE_FAILED and the stack event carries the emulator's own S3 refusal wrapped by the resource handler — HTTP status 400, error code AuthorizationHeaderMalformed, message "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'" (Service: S3, Status Code: 400), HandlerErrorCode: InvalidRequest. CloudFormation then rolls the stack back to ROLLBACK_COMPLETE, and the rollback's own DeleteBucket is refused by the identical mismatch ("the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..."), so the resource is also undeletable. The two sides disagree about which region this S3 endpoint serves: the CloudFormation resource provider signs its internal S3 calls for the stack's region while the S3 request-authorization path expects us-east-1. 12 of the 35 checks print the resource reason verbatim (cfn-deploy-rds-cluster-inline-s3-import-role-negative, cfn-deploy-rds-cluster-missing-iam-trust-negative, cfn-deploy-rds-cluster-s3-export-role-positive, cfn-deploy-rds-instance-nonexistent-role-arn-negative, cfn-deploy-rds-role-trust-wrong-principal-negative, cfn-deploy-rds-s3-role-policy-wrong-bucket-arn-negative, deploy-cfn-rds-export-task-custom-resource-positive, deploy-cfn-rds-instance-with-s3-import-role-positive, deploy-rds-role-trust-s3-service-mismatch-negative and the two DBInstance-event assertions below); the rest assert only `Stack <name> ended in ROLLBACK_COMPLETE`, and every one of those templates declares an AWS::S3::Bucket that the RDS/IAM resources DependsOn or Ref. Two checks show the masking directly: cfn-deploy-rds-instance-nonexistent-role-arn-negative fails with "expected a CREATE_FAILED event on the DBInstance resource itself, got none among [{'resource': 'DataBucket', 'status': 'CREATE_FAILED', 'reason': ...AuthorizationHeaderMalformed...}]" and cfn-deploy-rds-s3-role-missing-trust-policy-negative with "expected the DBInstance resource itself to report CREATE_FAILED, got failures on ['DataBucket']".

Why: a client cannot deploy any realistic RDS S3-import/S3-export estate through CloudFormation — no snapshot-export bucket, no Aurora LOAD-FROM-S3 bucket, no export-task role stack — because every such stack rolls back with a signing error no AWS deployment ever produces, and the bucket it half-created cannot be removed. Negative scenarios are doubly wrong: the stack does reach a failed terminal status, but for a mis-signed internal request rather than for the RDS property under test, so an operator reading stack events is told the request was malformed instead of being told that an s3Import AssociatedRoles entry is not valid for Aurora MySQL, that the role ARN does not exist, or that the destination bucket is missing.

Fix: the CloudFormation AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and the S3 handler's authorization-header region check must agree on the region this deployment serves — the provider must address and sign S3 in the stack's own region, and the S3 request-authorization path must accept that region rather than a hard-coded us-east-1. No CloudFormation-issued CreateBucket or DeleteBucket may be answered AuthorizationHeaderMalformed. Once the bucket creates, the RDS resource providers' own rejections (AssociatedRoles/s3Import validation, role-ARN existence, destination-bucket existence) must surface as CREATE_FAILED events on the RDS resource.

Related but NOT covering this: the open rds__s3 issues 20261226T085721Z-rds-s3-cloudformation-stacks-carrying-rds-cluster-instance.md, 20261226T152017Z-rds-s3-a-cloudformation-stack-holding-an-aws-8c70d7.md and 20261227T045622Z-rds-s3-a-cloudformation-stack-carrying-an-aws-a7262e.md describe stacks that never reach a terminal status (timeouts); these 35 stacks DO reach a terminal status — ROLLBACK_COMPLETE — for the bucket's signing refusal. The same emulator defect is filed for other service headings (e.g. 20261227T074216Z-emr-glue-s3-..., 20261227T075343Z-cloudformation-s3-...), none of which carry these rds__s3 replay keys.

Traces: the 35 failing checks in trace_ids; the explicit resource reason is clearest in rds__s3.cfn-deploy-rds-cluster-inline-s3-import-role-negative and rds__s3.deploy-cfn-rds-instance-with-s3-import-role-positive.

## Evidence
Expected (AWS): the stack's AWS::S3::Bucket reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE (positive checks), or the stack fails with a CREATE_FAILED event on the AWS::RDS::DBInstance / AWS::RDS::DBCluster resource naming the rejected property (negative checks).

Actual (emulator), rds__s3.cfn-deploy-rds-cluster-inline-s3-import-role-negative:
  AssertionError: expected stack sim2real-xsvc-stk-<id> CREATE_COMPLETE, got ROLLBACK_COMPLETE: ['sim2real-xsvc-stk-<id>: The following resource(s) failed to create: [ImportBucket]. Rollback requested by user.', 'ImportBucket: Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (...)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)']

In that message the fixed text is "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'"; the two region tokens are values from the request's credential scope and from the addressed endpoint, and the stack name, request ids and request token are per-run values that are not part of the requirement. Status 400 / code AuthorizationHeaderMalformed is the diverging wire answer; AWS answers CreateBucket 200.

Same reason, other resources and checks:
  rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative -> DataBucket(CREATE_FAILED): ...AuthorizationHeaderMalformed...
  rds__s3.cfn-deploy-rds-cluster-s3-export-role-positive -> ExportBucket (CREATE_FAILED): ...
  rds__s3.cfn-deploy-rds-s3-role-policy-wrong-bucket-arn-negative -> AllowedBucket and WrongBucket both CREATE_FAILED: ...
  rds__s3.deploy-cfn-rds-export-task-custom-resource-positive -> ExportBucket: ...
  rds__s3.deploy-cfn-rds-instance-with-s3-import-role-positive -> ImportBucket(AWS::S3::Bucket): ...
  rds__s3.deploy-rds-role-trust-s3-service-mismatch-negative -> {'ImportBucket': ...}

Behavior masked (the RDS rejection under test never happens):
  rds__s3.cfn-deploy-rds-instance-nonexistent-role-arn-negative -> AssertionError: expected a CREATE_FAILED event on the DBInstance resource itself, got none among [{'resource': 'DataBucket', 'status': 'CREATE_FAILED', 'reason': 'Resource handler returned message: "The authorization header is malformed; ..."'}]
  rds__s3.cfn-deploy-rds-s3-role-missing-trust-policy-negative -> AssertionError: expected the DBInstance resource itself to report CREATE_FAILED, got failures on ['DataBucket']

The remaining checks report the same terminal status without reasons, e.g.:
  rds__s3.cfn-rds-associated-roles-field-populated-positive -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
  rds__s3.deploy-rds-s3-export-role-stack-positive -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
  rds__s3.deploy-rds-parameter-group-s3-integration-positive -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
Each of those templates declares an AWS::S3::Bucket as the resource the RDS/IAM resources depend on.

Smithy CreateBucket (s3): http PUT /{Bucket} code 200; errors = [BucketAlreadyExists 409, BucketAlreadyOwnedByYou 409]. AuthorizationHeaderMalformed is not among them.

## Steps to Reproduce
1. In the emulator's default region, create a CloudFormation stack whose template declares an AWS::S3::Bucket (with or without BucketName) plus an AWS::IAM::Role and an AWS::RDS::DBInstance or AWS::RDS::DBCluster that Ref/GetAtt the bucket, with Capabilities CAPABILITY_IAM/CAPABILITY_NAMED_IAM.
2. Poll DescribeStacks until the stack status is terminal.
3. Observe StackStatus = ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
4. Call DescribeStackEvents and read the bucket resource's CREATE_FAILED ResourceStatusReason: it wraps an S3 HTTP 400 AuthorizationHeaderMalformed, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'", and the rollback's DeleteBucket is refused identically, so the bucket is left undeletable.
5. For contrast, call S3 CreateBucket directly from the same client session/region: it succeeds — only the CloudFormation-internal S3 call is signed for a region the S3 authorization path rejects.
6. Observe that no CREATE_FAILED event is ever recorded on the AWS::RDS::DBInstance/DBCluster resource, so negative scenarios (inline s3Import AssociatedRoles on aurora-mysql, nonexistent role ARN, missing role trust policy, missing destination bucket) never produce AWS's RDS-side rejection.
7. Replay the 35 checks in trace_ids.
