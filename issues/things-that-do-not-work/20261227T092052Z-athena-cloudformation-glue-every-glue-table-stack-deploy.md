Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__cloudformation__glue.athena-ddl-view-physical-id-rejected-by-cloudformation athena__cloudformation__glue.cfn-glue-table-defaults-applied athena__cloudformation__glue.cfn-glue-table-drift-detected-after-out-of-band-column-add athena__cloudformation__glue.cfn-glue-table-explicit-external-table-type-round-trips athena__cloudformation__glue.cfn-glue-table-omits-table-type-and-view-fields athena__cloudformation__glue.cfn-glue-table-physical-id-resolves-its-owning-stack athena__cloudformation__glue.cfn-glue-table-qualified-physical-id-rejected athena__cloudformation__glue.cfn-stack-delete-releases-glue-table-and-its-provenance athena__cloudformation__glue.cfn-stack-outputs-ref-glue-names-and-physical-mapping athena__cloudformation__glue.e2e-investigate-athena-table-creation-origin-lifecycle
Issue-Key: athena__cloudformation__glue.athena-ddl-view-physical-id-rejected-by-cloudformation|_deploy_estate#1|AssertionError|assert est["status"] == "CREATE_COMPLETE", (
Issue-Key: athena__cloudformation__glue.cfn-glue-table-defaults-applied|_deploy_estate#1|AssertionError|assert est["status"] == "CREATE_COMPLETE", (
Issue-Key: athena__cloudformation__glue.cfn-glue-table-drift-detected-after-out-of-band-column-add|_deploy_estate#1|AssertionError|assert est["status"] == "CREATE_COMPLETE", (
Issue-Key: athena__cloudformation__glue.cfn-glue-table-explicit-external-table-type-round-trips|_deploy_estate#1|AssertionError|assert est["status"] == "CREATE_COMPLETE", (
Issue-Key: athena__cloudformation__glue.cfn-glue-table-omits-table-type-and-view-fields|_deploy_estate#1|AssertionError|assert est["status"] == "CREATE_COMPLETE", (
Issue-Key: athena__cloudformation__glue.cfn-glue-table-physical-id-resolves-its-owning-stack|_deploy_estate#1|AssertionError|assert est["status"] == "CREATE_COMPLETE", (
Issue-Key: athena__cloudformation__glue.cfn-glue-table-qualified-physical-id-rejected|_deploy_estate#1|AssertionError|assert est["status"] == "CREATE_COMPLETE", (
Issue-Key: athena__cloudformation__glue.cfn-stack-delete-releases-glue-table-and-its-provenance|_deploy_estate#1|AssertionError|assert est["status"] == "CREATE_COMPLETE", (
Issue-Key: athena__cloudformation__glue.cfn-stack-outputs-ref-glue-names-and-physical-mapping|_deploy_estate#1|AssertionError|assert est["status"] == "CREATE_COMPLETE", (
Issue-Key: athena__cloudformation__glue.e2e-investigate-athena-table-creation-origin-lifecycle|phase#4|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.cloudformation#CloudFormation com.amazonaws.glue#AWSGlue
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# athena__cloudformation__glue: every glue-table-stack deploy ends ROLLBACK_COMPLETE — the stack's AWS::S3::Bucket is refused by the emulator's own S3 with AuthorizationHeaderMalformed ("expecting 'us-east-1'")

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1 — a CloudFormation-managed AWS::S3::Bucket cannot be created, so every check in this service heading dies in its very first step (`_deploy_estate`), before a single Athena/Glue provenance assertion is reached. All ten failing checks share one template, deployments/glue-table-stack/template.json, whose three resources are `AthenaDataBucket` (AWS::S3::Bucket, generated name, versioning + AES256 + public-access-block), `GlueDatabase` and `AthenaTable` (whose StorageDescriptor.Location is `Fn::Sub s3://${AthenaDataBucket}/data/`). Failing checks: athena__cloudformation__glue.athena-ddl-view-physical-id-rejected-by-cloudformation, .cfn-glue-table-defaults-applied, .cfn-glue-table-drift-detected-after-out-of-band-column-add, .cfn-glue-table-explicit-external-table-type-round-trips, .cfn-glue-table-omits-table-type-and-view-fields, .cfn-glue-table-physical-id-resolves-its-owning-stack, .cfn-glue-table-qualified-physical-id-rejected, .cfn-stack-delete-releases-glue-table-and-its-provenance, .cfn-stack-outputs-ref-glue-names-and-physical-mapping, .e2e-investigate-athena-table-creation-origin-lifecycle.

AWS: CloudFormation creates an AWS::S3::Bucket by calling S3 CreateBucket in the stack's own region, signed for that same region; the call succeeds and the resource reaches CREATE_COMPLETE with the logical id resolving to the generated bucket name. Smithy (services/service-com-amazonaws-s3-amazons3): CreateBucket `PUT /{Bucket}` declares exactly two errors, BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409). AuthorizationHeaderMalformed is not a modeled error of the operation at all — it is S3's unmodeled 400 signing refusal, raised only when the credential-scope region in the Authorization header is not the region the addressed endpoint serves, and AWS never raises it for CloudFormation's own CreateBucket. Message class as S3 words it: fixed text `The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'`, both region tokens being values taken from the request and the endpoint, never literals.

Emulator: the bucket resource is answered CREATE_FAILED and the stack is rolled back to ROLLBACK_COMPLETE, so `_deploy_estate`'s `assert est["status"] == "CREATE_COMPLETE"` fires for all ten. These ten checks do not print stack events, but the identical refusal IS printed verbatim for sibling groups replayed in the same run (athena__glue__s3.deploy-cfn-glue-crawler-missing-s3-bucket-policy-negative, glue__sqs.deploy-glue-crawler-with-sqs-event-queue-positive): `DataBucket: Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)`. Hypothesis (the resource attribution for these ten specifically, since no reason is printed): the AthenaDataBucket resource is the one that fails, because it is the only S3 resource in the template, everything else in the template resolves against it, and the same emulator refuses the same resource shape in every other group where events are printed. Direct S3 CreateBucket from the checks' own session succeeds in this run, so the two sides disagree about which region this endpoint serves: the CFN resource provider signs its internal CreateBucket/DeleteBucket for one region while the S3 authorization check demands us-east-1.

Why: a client cannot deploy a Glue database/table estate backed by a stack-owned bucket at all. Everything these checks exist to grade — the CFN-created table's physical id resolving to its owning stack, drift detection after an out-of-band column add, Athena DDL views having no owning stack, stack outputs Ref'ing Glue names, stack delete releasing the table and its provenance — is unobservable, and an operator reading stack events is told the request was mis-signed rather than which property AWS rejected.

Fix: CloudFormation's AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and S3's request-authorization region check must agree on the region this deployment serves — the provider must address and sign S3 in the stack's own region, and the S3 authorization path must accept that region instead of a hard-coded us-east-1. No CloudFormation-issued CreateBucket may be answered AuthorizationHeaderMalformed.

Traces: the ten check ids in trace_ids; the verbatim resource reason is quoted under Evidence from the sibling groups that print it.

## Evidence
Expected (AWS): stack reaches CREATE_COMPLETE, Outputs carry StackName/TableName/DatabaseName/BucketName, and each check then grades the Athena/Glue provenance behavior it was written for.

Actual (emulator), e.g. athena__cloudformation__glue.cfn-glue-table-defaults-applied:
  AssertionError: stack sim2real-athorigin-<id> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE - read its stack events for the resource that failed
and athena__cloudformation__glue.e2e-investigate-athena-table-creation-origin-lifecycle:
  AssertionError: [phase 1/4 deploy] stack sim2real-athorigin-<id> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE - read its stack events for the resource that failed
All ten fail on that same assertion in `_deploy_estate`, before any Athena query or Glue read.

The underlying refusal, printed by sibling checks replayed in this same run against the same emulator:
  'DataBucket: Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (...)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)'
In that message the fixed text is "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'"; the region tokens, request ids, request token and stack/bucket names are per-run values, not requirements.

Smithy CreateBucket (s3): errors = [BucketAlreadyExists 409, BucketAlreadyOwnedByYou 409]; AuthorizationHeaderMalformed is not among them.

## Steps to Reproduce
1. Boot the emulator in a non-us-east-1 region (the suite replays us-west-2).
2. CreateStack with deployments/glue-table-stack/template.json (an AWS::S3::Bucket with no BucketName, plus AWS::Glue::Database and AWS::Glue::Table whose Location is Fn::Sub s3://${AthenaDataBucket}/data/), Parameters DatabaseName/TableName.
3. Poll DescribeStacks until terminal: StackStatus is ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
4. DescribeStackEvents and read the bucket resource's CREATE_FAILED ResourceStatusReason: it wraps an S3 400 AuthorizationHeaderMalformed, "the region '<signed>' is wrong; expecting '<expected>'", and the rollback's DeleteBucket is refused the same way.
5. For contrast call S3 CreateBucket directly with the same session and region: it succeeds — only the CloudFormation-internal S3 call is signed for a region the S3 handler rejects.
6. Replay the ten checks in trace_ids.
