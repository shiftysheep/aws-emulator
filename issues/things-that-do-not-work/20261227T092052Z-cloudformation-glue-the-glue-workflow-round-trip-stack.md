Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__glue.deploy-glue-workflow-round-trip-start-refused-without-trigger-and-stack-delete
Issue-Key: cloudformation__glue.deploy-glue-workflow-round-trip-start-refused-without-trigger-and-stack-delete|run#14|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.glue#AWSGlue
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# cloudformation__glue: the Glue-workflow round-trip stack rolls back on its landing AWS::S3::Bucket (CREATE_FAILED), so StartWorkflowRun's no-trigger refusal is never graded

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1 — the stack that carries an AWS::Glue::Workflow (`Flow`), a Glue database (`Catalog`) and a landing AWS::S3::Bucket (`Landing`) ends ROLLBACK_COMPLETE because the bucket resource is answered CREATE_FAILED, even though both Glue resources reach CREATE_COMPLETE. The check therefore never gets to the behavior it exists to grade: that a workflow with no trigger refuses StartWorkflowRun, and that stack delete releases it. This check is NOT the one covered by open issue 20261109T223435Z-cloudformation-glue-4-net-new-causes-eight-aws.md (which owns the other 22 failures under this heading); its failure is the S3 resource, not an unrecognized Glue resource type. Failing check: cloudformation__glue.deploy-glue-workflow-round-trip-start-refused-without-trigger-and-stack-delete.

AWS: CloudFormation creates an AWS::S3::Bucket by calling S3 CreateBucket in the stack's own region, signed for that region; it succeeds and the resource reaches CREATE_COMPLETE alongside the Glue resources. Smithy (services/service-com-amazonaws-s3-amazons3): CreateBucket `PUT /{Bucket}` declares exactly two errors, BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409); AuthorizationHeaderMalformed is not a modeled error of the operation — it is S3's unmodeled 400 signing refusal, raised only when the Authorization header's credential-scope region is not the region the addressed endpoint serves. Message class as S3 words it: fixed text `The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'`, both regions being values from the request and the endpoint.

Emulator: the event sequence recorded by the check is [('Flow','CREATE_COMPLETE'), ('Landing','CREATE_FAILED'), ('Catalog','CREATE_COMPLETE'), ('Landing','DELETE_COMPLETE'), ('Flow','DELETE_COMPLETE'), ('Catalog','DELETE_COMPLETE'), (<stack>,'ROLLBACK_COMPLETE')] — only the S3 resource fails. This check does not print the resource reason, but the identical AWS::S3::Bucket refusal IS printed verbatim elsewhere in the same replay (glue__sqs.deploy-glue-crawler-with-sqs-event-queue-positive, athena__glue__s3.deploy-cfn-glue-crawler-missing-s3-bucket-policy-negative): HTTP 400 AuthorizationHeaderMalformed, "the region 'us-west-2' is wrong; expecting 'us-east-1'", with the rollback's DeleteBucket refused the same way. Hypothesis for this check specifically: `Landing` fails for that same signing mismatch, since it is the only S3 resource in the template and direct S3 CreateBucket from the check's own session succeeds in this run.

Why: a client cannot deploy a Glue workflow alongside its landing bucket in one stack — the deploy rolls back with a signing error no AWS deployment produces, and the workflow/trigger contract (StartWorkflowRun refused while the workflow has no trigger, release on stack delete) cannot be exercised.

Fix: CloudFormation's AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and S3's request-authorization region check must agree on the region this deployment serves — sign and address S3 in the stack's own region, and stop demanding us-east-1 in the authorization path.

Traces: cloudformation__glue.deploy-glue-workflow-round-trip-start-refused-without-trigger-and-stack-delete.

## Evidence
Expected (AWS): all three resources reach CREATE_COMPLETE and the stack reaches CREATE_COMPLETE; the check then asserts StartWorkflowRun is refused for a workflow with no trigger, and that stack delete removes workflow, database and bucket.

Actual (emulator):
  AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Flow', 'CREATE_COMPLETE'), ('Landing', 'CREATE_FAILED'), ('Catalog', 'CREATE_COMPLETE'), ('Landing', 'DELETE_COMPLETE'), ('Flow', 'DELETE_COMPLETE'), ('Catalog', 'DELETE_COMPLETE'), ('sim2real-cfnwf-rt-<id>', 'ROLLBACK_COMPLETE')]
The Glue resources both create; only the S3 bucket fails.

The same AWS::S3::Bucket refusal, printed verbatim by sibling checks in this run:
  'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)'
Fixed text: "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'"; the region tokens, ids and the stack name are per-run values.

Smithy CreateBucket (s3): errors = [BucketAlreadyExists 409, BucketAlreadyOwnedByYou 409].

## Steps to Reproduce
1. Boot the emulator in a non-us-east-1 region.
2. CreateStack with a template declaring AWS::Glue::Workflow, AWS::Glue::Database and a plain AWS::S3::Bucket.
3. Poll DescribeStacks to terminal: ROLLBACK_COMPLETE; DescribeStackEvents shows only the bucket CREATE_FAILED while both Glue resources are CREATE_COMPLETE.
4. Read that event's ResourceStatusReason: an S3 400 AuthorizationHeaderMalformed naming a region mismatch.
5. Replay cloudformation__glue.deploy-glue-workflow-round-trip-start-refused-without-trigger-and-stack-delete.
