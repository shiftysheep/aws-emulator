Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda__s3.cdk-bucket-deployment-copies-sources-and-removes-them-on-delete cloudformation__lambda__s3.cdk-bucket-deployment-into-a-missing-bucket-fails-and-rolls-back
Issue-Key: cloudformation__lambda__s3.cdk-bucket-deployment-copies-sources-and-removes-them-on-delete|run#16|AssertionError|assert (hello["Body"].read().decode(), hello["ContentType"]) == (marker, "text/plain"), (
Issue-Key: cloudformation__lambda__s3.cdk-bucket-deployment-into-a-missing-bucket-fails-and-rolls-back|run#17|AssertionError|assert len(failed) == 1, f"the deployment into {missing!r} must fail once, got {by_type!r}"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 8337eca6af8a50042d40570b3efbc019dd48602c

# cloudformation__lambda__s3: a CDK BucketDeployment uploads objects without their extension-derived content type, and a deployment into a missing bucket completes instead of failing and rolling the stack back (2 causes)

> _Note: this issue was identified against the code base at commit `8337eca6af8a50042d40570b3efbc019dd48602c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two distinct root causes in the CDK `Custom::CDKBucketDeployment` path. Both were clustered from the two net-new failing checks under the `cloudformation__lambda__s3` heading; neither is marked ALREADY FILED or OWNED in the replay report, and no open issue carries either replay key (a keyword search for "bucket-deployment" returns nothing; the closest records are the resolved 20261104T232822Z-cloudformation-s3-ref-on-aws-lambda-layerversion-resolves.md and 20261217T073802Z-...-reopens-...-a-custom-cdkbucketdep..., and a resolved issue never covers a failure).

Cause 1 of 2: objects copied by a BucketDeployment carry no content type derived from the key's extension.
AWS:      recorded behavior only (no Smithy constraint governs this). A CDK BucketDeployment's handler copies its sources with the AWS CLI, which sets `Content-Type` per file extension, so a deployed `*.txt` object reads back with `ContentType` `text/plain`; S3 GetObject echoes the content type the object was stored with (Smithy: s3 GetObjectOutput.ContentType, wire header `Content-Type`).
Emulator: the same object reads back 200 with `ContentType`/`content-type` `binary/octet-stream` — the generic default — for every key the deployment copied, regardless of extension. Body and length are correct, only the content type is not the one the upload set.
Why:      a client (a browser fetching a static site, or any consumer switching on content type) receives `binary/octet-stream` for text, JSON, HTML and CSS assets and downloads or mis-parses them instead of rendering them; a deployment that AWS makes browsable is not.
Fix:      the BucketDeployment custom-resource handler's upload path — it must send the `Content-Type` the CLI derives from the key — and/or s3 PutObject state, which must retain and echo the supplied `Content-Type` instead of defaulting every object to `binary/octet-stream`.
Traces:   cloudformation__lambda__s3.cdk-bucket-deployment-copies-sources-and-removes-them-on-delete

Cause 2 of 2: a BucketDeployment whose destination bucket does not exist succeeds instead of failing the resource and rolling the stack back.
AWS:      recorded behavior only. A BucketDeployment targeting a bucket name that does not exist fails its custom resource: the handler's copy raises `NoSuchBucket`, the resource reaches CREATE_FAILED exactly once, and CloudFormation rolls the stack back. The stack events therefore contain exactly one failed resource for that deployment, beside a sibling deployment into a real bucket of the same stack that completed.
Emulator: no resource fails at all. Both the real-bucket deployment and the missing-bucket deployment report the status pair ('CREATE_COMPLETE', None) then ('DELETE_COMPLETE', None); the stack is reported created and then deleted with zero CREATE_FAILED events and no rollback.
Why:      a stack that AWS refuses to create is reported successful, so a deployment pipeline proceeds on a bucket whose contents were never written; the failure that should have stopped the release is invisible.
Fix:      the BucketDeployment custom-resource handler must return a FAILED response to CloudFormation when its destination bucket does not exist, and the CloudFormation custom-resource handler must turn that FAILED response into a CREATE_FAILED resource status and a stack rollback.
Traces:   cloudformation__lambda__s3.cdk-bucket-deployment-into-a-missing-bucket-fails-and-rolls-back

## Evidence
Cause 1 — check cdk-bucket-deployment-copies-sources-and-removes-them-on-delete:
  Expected: GetObject on the deployed `hello.txt` returns (body == marker, ContentType == 'text/plain').
  Actual:   HTTP 200, body and ContentLength correct, but 'ContentType': 'binary/octet-stream' and response header 'content-type': 'binary/octet-stream'.
  Assertion: "hello.txt reads back as {... 'ContentType': 'binary/octet-stream' ...}".

Cause 2 — check cdk-bucket-deployment-into-a-missing-bucket-fails-and-rolls-back:
  Expected: exactly one failed resource event for the deployment into the absent bucket (CREATE_FAILED, then stack rollback).
  Actual:   "the deployment into '<missing-bucket>' must fail once, got {False: [('CREATE_COMPLETE', None), ('DELETE_COMPLETE', None)], True: [('CREATE_COMPLETE', None), ('DELETE_COMPLETE', None)]}" — zero failures, both deployments CREATE_COMPLETE.
  (The bucket name in the message is a per-run generated value; the requirement is that the deployment into any absent bucket fails once.)

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Cause 1: deploy a CDK stack containing an s3_deployment.BucketDeployment whose sources include a `.txt` file, into a bucket of the same stack; after CREATE_COMPLETE call s3 GetObject on the deployed key and read ContentType. AWS returns `text/plain`; the emulator returns `binary/octet-stream`.
3. Cause 2: deploy a CDK stack with two BucketDeployments — one into a bucket the stack creates, one into a bucket name that does not exist — and list the stack's resource events. AWS produces exactly one CREATE_FAILED for the second deployment and rolls the stack back; the emulator reports CREATE_COMPLETE for both.
