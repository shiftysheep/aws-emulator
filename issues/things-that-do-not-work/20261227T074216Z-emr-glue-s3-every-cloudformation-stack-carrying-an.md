Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr__glue__s3.cfn-deploy-emr-cluster-glue-catalog-config-positive emr__glue__s3.cfn-deploy-emr-cluster-glue-catalog-permission-missing-negative emr__glue__s3.cfn-deploy-emr-cluster-missing-instance-profile-negative emr__glue__s3.cfn-deploy-emr-cluster-s3-logging-stack-positive emr__glue__s3.cfn-deploy-emr-step-s3-bootstrap-positive emr__glue__s3.cfn-deploy-glue-crawler-invalid-s3-path-negative emr__glue__s3.cfn-deploy-glue-crawler-s3-target-stack-positive emr__glue__s3.cfn-deploy-glue-database-table-s3-stack-positive emr__glue__s3.cfn-deploy-glue-job-role-missing-s3-access-negative emr__glue__s3.cfn-deploy-glue-job-s3-script-location-positive
Issue-Key: emr__glue__s3.cfn-deploy-emr-cluster-glue-catalog-config-positive|_deploy_cfn#4|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: emr__glue__s3.cfn-deploy-emr-cluster-glue-catalog-permission-missing-negative|_deploy_cfn#11|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: emr__glue__s3.cfn-deploy-emr-cluster-missing-instance-profile-negative|run#14|AssertionError|assert emr_failures, "no CREATE_FAILED event recorded for the EMRCluster resource"
Issue-Key: emr__glue__s3.cfn-deploy-emr-cluster-s3-logging-stack-positive|_deploy_cfn#3|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: emr__glue__s3.cfn-deploy-emr-step-s3-bootstrap-positive|_deploy_cfn#12|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: emr__glue__s3.cfn-deploy-glue-crawler-invalid-s3-path-negative|_deploy_cfn#10|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}: {_stack_failure_events(cfn, name)}")
Issue-Key: emr__glue__s3.cfn-deploy-glue-crawler-s3-target-stack-positive|_deploy_cfn#7|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: emr__glue__s3.cfn-deploy-glue-database-table-s3-stack-positive|_deploy_cfn#6|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: emr__glue__s3.cfn-deploy-glue-job-role-missing-s3-access-negative|_deploy_cfn#9|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: emr__glue__s3.cfn-deploy-glue-job-s3-script-location-positive|_deploy_cfn#6|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3
Issue-Commit: 2bd5833a4ee66a507aea42d100d7c28c2e5a80cc

# emr__glue__s3: every CloudFormation stack carrying an AWS::S3::Bucket rolls back — the bucket's CREATE_FAILED is the emulator's own S3 answering AuthorizationHeaderMalformed ("the region 'us-west-2' is wrong; expecting 'us-east-1'")

> _Note: this issue was identified against the code base at commit `2bd5833a4ee66a507aea42d100d7c28c2e5a80cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1 — a CloudFormation-managed AWS::S3::Bucket cannot be created at all, so every cross-service deploy scenario that stages its EMR logs, Glue script, crawler target or table location in a stack-owned bucket ends in ROLLBACK_COMPLETE. Failing checks: emr__glue__s3.cfn-deploy-emr-cluster-glue-catalog-config-positive, emr__glue__s3.cfn-deploy-emr-cluster-glue-catalog-permission-missing-negative, emr__glue__s3.cfn-deploy-emr-cluster-missing-instance-profile-negative, emr__glue__s3.cfn-deploy-emr-cluster-s3-logging-stack-positive, emr__glue__s3.cfn-deploy-emr-step-s3-bootstrap-positive, emr__glue__s3.cfn-deploy-glue-crawler-invalid-s3-path-negative, emr__glue__s3.cfn-deploy-glue-crawler-s3-target-stack-positive, emr__glue__s3.cfn-deploy-glue-database-table-s3-stack-positive, emr__glue__s3.cfn-deploy-glue-job-role-missing-s3-access-negative, emr__glue__s3.cfn-deploy-glue-job-s3-script-location-positive.

AWS: CloudFormation creates an AWS::S3::Bucket resource by calling S3 CreateBucket in the stack's own region, with credentials and a SigV4 signature for that same region; the call succeeds and the resource reaches CREATE_COMPLETE, the logical id resolving to the generated bucket name. Smithy (services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json): CreateBucket PUT /{Bucket} declares exactly two errors, BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409); AuthorizationHeaderMalformed is not a modeled error of the operation — it is S3's unmodeled 400 signing-mismatch refusal, raised only when the authorization header's credential-scope region is not the region the addressed S3 endpoint serves. AWS never raises it for CloudFormation's own CreateBucket, because CloudFormation signs for the region the stack is in. Message class, as S3 words it: fixed text "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'", where both regions are values taken from the request and the endpoint, not literals.

Emulator: the AWS::S3::Bucket resource is answered CREATE_FAILED, and the reason the stack event carries is the emulator's own S3 refusal wrapped by the resource handler: `Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1" (Service: S3, Status Code: 400) ... (HandlerErrorCode: InvalidRequest)` — i.e. HTTP 400, error code AuthorizationHeaderMalformed. CloudFormation then rolls the stack back to ROLLBACK_COMPLETE, and the rollback's own bucket delete is refused by the same mismatch ("the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..."). Direct S3 calls made by the same client session in the same run succeed, so the two sides disagree about which region this S3 endpoint serves: the CloudFormation resource handler signs its internal CreateBucket/DeleteBucket for one region while the S3 handler's authorization check expects the other. Only the invalid-s3-path check prints resource reasons; the other nine report just `Stack <name> ended in ROLLBACK_COMPLETE`, and all ten templates declare an AWS::S3::Bucket as the resource everything else DependsOn. In emr__glue__s3.cfn-deploy-emr-cluster-missing-instance-profile-negative this additionally masks the behavior under test: the stack does reach ROLLBACK_COMPLETE, but for the bucket's reason, so the EMRCluster resource is never attempted and the check fails with "no CREATE_FAILED event recorded for the EMRCluster resource" — the nonexistent-instance-profile rejection is unobservable.

Why: a client that deploys any realistic EMR/Glue estate through CloudFormation — log bucket, script bucket, crawler target, table location — cannot deploy it at all; every such stack rolls back with a signing error no AWS deployment ever produces, and the rolled-back bucket is also undeletable. Negative scenarios are doubly wrong: they see the stack fail for the right status with the wrong cause, so an operator reading stack events is told the request was mis-signed instead of being told which resource property AWS rejected.

Fix: CloudFormation's AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and the S3 handler's authorization-header region check must agree on the region this deployment serves: the provider must address and sign S3 in the stack's own region, and the S3 request-authorization path must accept that region instead of a hard-coded us-east-1. No CloudFormation-issued CreateBucket may be answered AuthorizationHeaderMalformed.

Traces: the ten failing checks listed above; the explicit resource reason is in emr__glue__s3.cfn-deploy-glue-crawler-invalid-s3-path-negative (ValidBucket CREATE_FAILED).

## Evidence
Expected (AWS): the stack's AWS::S3::Bucket reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE (for the positive checks) or fails for the resource property actually under test (for the negative checks).

Actual (emulator), from emr__glue__s3.cfn-deploy-glue-crawler-invalid-s3-path-negative:
  AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE: ['ValidBucket: Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (...)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)']
In that message the fixed text is "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'"; the two region tokens, the request ids and the stack name are per-run values.

The other nine checks report the same terminal status without reasons, e.g.:
  emr__glue__s3.cfn-deploy-emr-cluster-s3-logging-stack-positive -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
  emr__glue__s3.cfn-deploy-glue-database-table-s3-stack-positive -> AssertionError: Stack sim2real-xsvc-stk-<id> ended in ROLLBACK_COMPLETE
  emr__glue__s3.cfn-deploy-emr-cluster-missing-instance-profile-negative -> AssertionError: no CREATE_FAILED event recorded for the EMRCluster resource (the stack rolled back on its LogBucket, which EMRCluster DependsOn)

Smithy CreateBucket (s3): errors = [BucketAlreadyExists 409, BucketAlreadyOwnedByYou 409]; AuthorizationHeaderMalformed is not among them.

## Steps to Reproduce
1. Create a CloudFormation stack whose template declares a single resource `{"Bucket": {"Type": "AWS::S3::Bucket"}}` (no properties), with Capabilities CAPABILITY_IAM/CAPABILITY_NAMED_IAM.
2. Poll DescribeStacks until the status is terminal.
3. Observe StackStatus = ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
4. Call DescribeStackEvents and read the Bucket resource's CREATE_FAILED ResourceStatusReason: it wraps an S3 400 AuthorizationHeaderMalformed, "the region '<one region>' is wrong; expecting '<another region>'", and the rollback's DeleteBucket is refused the same way.
5. For contrast, call S3 CreateBucket directly with the same client session: it succeeds, showing only the CloudFormation-internal S3 call is signed for a region the S3 handler rejects.
6. Replay the ten checks in trace_ids; each is a stack whose first resource is an AWS::S3::Bucket that everything else DependsOn.
