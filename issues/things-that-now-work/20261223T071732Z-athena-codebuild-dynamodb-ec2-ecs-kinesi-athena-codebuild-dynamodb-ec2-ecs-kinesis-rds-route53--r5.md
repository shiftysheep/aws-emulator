Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys
Issue-Key: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys|_assert_workgroup_queries#17|AssertionError|assert result["StatusCode"] == 200 and "FunctionError" not in result, (
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.rds#AmazonRDSv19 com.amazonaws.route53#AWSDnsV20130401 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: 759ac7dd411d44e21f9cec67135970a413746e69

# athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm: the CDK storage estate's Athena QueryExecutor Lambda faults — Invoke answers 200 with FunctionError='Unhandled' instead of the handler's two started query executions, so the whole estate scenario stops at its first serving assertion

> _Note: this issue was identified against the code base at commit `759ac7dd411d44e21f9cec67135970a413746e69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
One net-new root cause.

Cause 1 of 1: the two-Region CDK storage estate now deploys (every stack reaches CREATE_COMPLETE, so the earlier SSM public-parameter blocker 20261211T223358Z-athena-codebuild-dynamodb-ec2-ecs-kinesi-the-cdk-storage-estate-cannot-deploy-ssm-serves.md no longer fires), but the estate's first serving assertion fails: the AthenaWorkgroup stack's query-executor Lambda, invoked with an empty payload `{}`, faults. lambda.Invoke answers HTTP 200 with the X-Amz-Function-Error header set to 'Unhandled', i.e. the handler raised an exception the runtime did not catch, instead of returning its own result document. The handler's job is to start the workgroup's two canned Athena queries and report their ids; because it faults, no query is ever started and none of the estate's later assertions (CodeBuild, the REST API, the DynamoDB tables, the buckets, ECS, SNS fan-out, SSM nodes, WAF) is reached. Failing check: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys (verdict: mismatch).

AWS: recorded behavior only for the handler's own contract — the recording shows lambda.Invoke of this function returning HTTP 200 with NO FunctionError and a JSON payload `{"statusCode": 200, "body": "[{\"query\": 1, \"query_id\": <id>}, {\"query\": 2, \"query_id\": <id>}]"}`; the two query ids are per-run values, the two entries and their `query` ordinals 1 and 2 are the requirement. On AWS, Invoke sets the x-amz-function-error header (FunctionError) ONLY when the handler itself raises; a RequestResponse Invoke of a healthy handler returns 200 with the handler's payload and no such header. The queries the handler starts are plain Athena submissions under the stack's workgroup: Smithy (com.amazonaws.athena#AmazonAthena) StartQueryExecution takes a required QueryString (@length 1..262144), an optional WorkGroup (@pattern ^[a-zA-Z0-9._-]{1,128}$) and an OPTIONAL ResultConfiguration — a workgroup that enforces its own output location supplies it, so omitting ResultConfiguration is valid and must not be refused; its only modeled client errors are InvalidRequestException (400) and TooManyRequestsException (400), and it answers HTTP 200 with QueryExecutionId. Hypothesis: the unhandled exception is raised by the in-Lambda AWS SDK call the handler makes (an athena client construction or a StartQueryExecution refused where AWS accepts it, e.g. because the request carries no ResultConfiguration and relies on the workgroup's enforced output location); the replay output records only the fault, not the exception type, so the proximate cause must be read from the function's own log stream.

Emulator: `lambda.invoke(FunctionName=<the AthenaWorkgroup stack's LambdaFunctionName>, Payload=b"{}")` returns StatusCode 200 with FunctionError='Unhandled'. The check's assertion `result["StatusCode"] == 200 and "FunctionError" not in result` fails with "Invoke of '<function name>' returned 200 FunctionError='Unhandled'" (the function name is a per-run CloudFormation-generated physical id, not part of the requirement). Because the handler never returns a body, the two query executions are never created and the subsequent GetQueryExecution/GetQueryResults assertions — including the workgroup's enforced output location `s3://<QueryResultsBucket>/results/<query id>.csv` and the COUNT(*) and LIMIT 10 result sets over the empty analytics table — are never exercised.

Why: a client that deploys this estate on AWS gets a function that answers its own 200 payload and two running queries; against the emulator it gets a faulting function with no usable result. Any consumer that keys off the absence of FunctionError (retry wrappers, Step Functions lambda:invoke tasks, API Gateway proxy integrations) sees a hard, non-retryable handler failure for code AWS runs successfully, and no Athena work is ever submitted, so the whole workgroup-enforcement contract is unobservable.

Fix: belongs in the lambda crate's Invoke/runtime execution path for this function's runtime (the handler must execute to completion and its payload be returned with no x-amz-function-error header, and when a handler genuinely raises, the fault payload must carry errorType/errorMessage/stackTrace so the cause is diagnosable) and, if the fault originates in the handler's SDK call, in the athena crate's StartQueryExecution handler/validation, which must accept a submission that names only QueryString plus WorkGroup and take the output location from the workgroup's enforced ResultConfiguration rather than refusing it. Related but not covering this check: the fixed issue 20261211T223358Z-athena-codebuild-dynamodb-ec2-ecs-kinesi-the-cdk-storage-estate-cannot-deploy-ssm-serves.md covered the deploy-time SSM GetParameters blocker on the same check; that call now succeeds and this failure is a different, later point in the same scenario.

Traces: behavioral check athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys.

## Evidence
Failing check: [mismatch] athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys

Replay output (tail):
  File "check_athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm_cdk_storage_estate_two_regions_serves_and_destroys.py", line 131, in run
    _assert_workgroup_queries(ctx, outputs["AthenaWorkgroup"], outputs["AthenaTable"])
  File "...", line 204, in _assert_workgroup_queries
    assert result["StatusCode"] == 200 and "FunctionError" not in result, (
  AssertionError: Invoke of 'sim2real-ds-<id>-QueryExecutorFunction<id>' returned 200 FunctionError='Unhandled'

Expected (AWS):
  lambda.invoke(FunctionName=<AthenaWorkgroup stack output LambdaFunctionName>, Payload=b"{}")
  -> HTTP 200, NO x-amz-function-error header, Payload {"statusCode": 200, "body": "[{\"query\": 1, \"query_id\": <id>}, {\"query\": 2, \"query_id\": <id>}]"};
     the two ids then resolve through athena.GetQueryExecution to State SUCCEEDED with WorkGroup = <WorkgroupName> and
     ResultConfiguration.OutputLocation = s3://<QueryResultsBucket>/results/<query id>.csv.

Actual (emulator):
  HTTP 200 with FunctionError='Unhandled' — the handler raised and returned no payload of its own; no query execution exists, so none of the workgroup/result-location assertions is reachable.

The stack-generated function name, query ids and bucket name in the output are per-run values and are not part of the requirement; the requirement is 200 with no FunctionError and the two-entry body.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Run check athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys. `cdk deploy --all` now exits 0 and every stack is CREATE_COMPLETE; the run stops at _assert_workgroup_queries.
3. Take the AthenaWorkgroup stack's LambdaFunctionName output and call lambda.invoke(FunctionName=<it>, Payload=b"{}") -> observe StatusCode 200 with FunctionError='Unhandled' instead of 200 with no FunctionError and a {"statusCode": 200, "body": "[{\"query\": 1, ...}, {\"query\": 2, ...}]"} payload.
4. Read the returned Payload and the function's CloudWatch log stream to see the errorType/errorMessage of the unhandled exception (the replay output records only the fault).
5. Reproduce the handler's SDK call directly: athena.start_query_execution(QueryString='SELECT COUNT(*) FROM "<db>"."<table>"', WorkGroup=<WorkgroupName>) with NO ResultConfiguration -> must answer 200 with a QueryExecutionId and take the output location from the workgroup's enforced ResultConfiguration, not be refused.
