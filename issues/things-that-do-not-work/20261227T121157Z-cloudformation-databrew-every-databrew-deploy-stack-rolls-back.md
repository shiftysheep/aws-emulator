Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__databrew.deploy-databrew-dataset-and-ruleset-round-trip-and-delete cloudformation__databrew.deploy-databrew-profile-job-runs-into-stack-output-location-update-and-delete cloudformation__databrew.deploy-databrew-profile-job-without-output-location-rejected-then-created cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete cloudformation__databrew.deploy-databrew-project-name-change-replaces-the-project cloudformation__databrew.deploy-databrew-project-over-missing-dataset-object-rejected-then-created cloudformation__databrew.deploy-databrew-project-sample-size-over-5000-rejected-then-created
Issue-Key: cloudformation__databrew.deploy-databrew-dataset-and-ruleset-round-trip-and-delete|run#9|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__databrew.deploy-databrew-profile-job-runs-into-stack-output-location-update-and-delete|run#9|AssertionError|assert status == "CREATE_COMPLETE", f"stack ended {status!r}: {_failures(cf, stack_id)!r}"
Issue-Key: cloudformation__databrew.deploy-databrew-profile-job-without-output-location-rejected-then-created|run#9|AssertionError|assert status == "CREATE_COMPLETE", f"stack ended {status!r}: {_failures(cf, stack_id)!r}"
Issue-Key: cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete|run#8|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__databrew.deploy-databrew-project-name-change-replaces-the-project|run#11|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__databrew.deploy-databrew-project-over-missing-dataset-object-rejected-then-created|run#9|AssertionError|assert status == "CREATE_COMPLETE", f"stack ended {status!r}: {_failures(cf, stack_id)!r}"
Issue-Key: cloudformation__databrew.deploy-databrew-project-sample-size-over-5000-rejected-then-created|run#11|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__databrew: every DataBrew deploy stack rolls back because its AWS::S3::Bucket is refused by the emulator's own S3 with 400 AuthorizationHeaderMalformed

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service, grounded in 7 failing checks.

Cause 1 of 1: the AWS::S3::Bucket that backs every DataBrew dataset/output location ends CREATE_FAILED, so each stack rolls back before any DataBrew resource is graded.
AWS: CreateBucket against a Regional endpoint places the bucket in that Region; every later request signed with that Region's credential scope is authorized, so the bucket reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE, after which the Dataset/Ruleset/Project/Job resources round-trip and the negative arms are refused by DataBrew on their own merits. `AuthorizationHeaderMalformed` (HTTP 400, `<Code>AuthorizationHeaderMalformed</Code>`, message "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'" — fixed text with both Regions taken from the request and the bucket's stored location) is AWS's answer only when the two differ.
Emulator: the Bucket row is CREATE_FAILED with "Resource handler returned message: \"The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ...\" (HandlerErrorCode: InvalidRequest)" and the stack ends ROLLBACK_COMPLETE in all seven checks.
Why: no DataBrew estate — dataset, ruleset, recipe, project or profile job — can be deployed against the emulator outside us-east-1, and the negative checks can no longer attribute their failure to the property they probe (missing output location, missing dataset object, sample size over 5000).
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, reached through the AWS::S3::Bucket resource handler.
Traces: cloudformation__databrew.deploy-databrew-dataset-and-ruleset-round-trip-and-delete, cloudformation__databrew.deploy-databrew-profile-job-runs-into-stack-output-location-update-and-delete, cloudformation__databrew.deploy-databrew-profile-job-without-output-location-rejected-then-created, cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete, cloudformation__databrew.deploy-databrew-project-name-change-replaces-the-project, cloudformation__databrew.deploy-databrew-project-over-missing-dataset-object-rejected-then-created, cloudformation__databrew.deploy-databrew-project-sample-size-over-5000-rejected-then-created

## Evidence
deploy-databrew-profile-job-runs-into-stack-output-location-update-and-delete:
  expected: stack CREATE_COMPLETE
  actual:   AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Bucket', 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)')]

deploy-databrew-dataset-and-ruleset-round-trip-and-delete:
  actual: AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Bucket','CREATE_FAILED'),('Bucket','DELETE_COMPLETE'),('sim2real-dbdsrs-6fd2ffcfa9cd','ROLLBACK_COMPLETE')]

deploy-databrew-project-sample-size-over-5000-rejected-then-created:
  expected: base stack CREATE_COMPLETE, then the over-5000 project refused by DataBrew
  actual:   AssertionError: base stack ended 'ROLLBACK_COMPLETE': [('Bucket','CREATE_FAILED'),('OverMaxRecipe','CREATE_COMPLETE'),('AtMaxRecipe','CREATE_COMPLETE'),...]

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateStack on a template holding a plain AWS::S3::Bucket plus AWS::DataBrew::Dataset / Recipe / Project / Job resources.
3. Wait: the stack ends ROLLBACK_COMPLETE; DescribeStackEvents shows the Bucket CREATE_FAILED with the S3 400 'authorization header is malformed ... expecting us-east-1' message.
