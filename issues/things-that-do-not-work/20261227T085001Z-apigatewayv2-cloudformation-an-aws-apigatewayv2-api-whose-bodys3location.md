Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__cloudformation.deploy-apigatewayv2-cfn-bodys3location-missing-object-fails-stack
Issue-Key: apigatewayv2__cloudformation.deploy-apigatewayv2-cfn-bodys3location-missing-object-fails-stack|_deploy_cfn#24|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 3b7ea2e5028638ea19feec0da3237025b0bcb929

# apigatewayv2__cloudformation: an AWS::ApiGatewayV2::Api whose BodyS3Location names an object that DOES exist fails to create, so the stack rolls back (ROLLBACK_COMPLETE) and no route is imported

> _Note: this issue was identified against the code base at commit `3b7ea2e5028638ea19feec0da3237025b0bcb929`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause on the CloudFormation + API Gateway V2 deploy surface, under the suite's `### apigatewayv2__cloudformation` heading, grounded in the single failing check in trace_ids. The replay marked this check neither ALREADY FILED nor OWNED (every other failure under this heading and the neighbouring apigatewayv2 headings is OWNED and was skipped).

=== Cause 1 of 1: BodyS3Location pointing at a readable S3 object is treated as unreadable — the Api resource fails and the stack rolls back ===
AWS: `AWS::ApiGatewayV2::Api` with `Properties.BodyS3Location: {Bucket, Key}` makes the resource handler read that S3 object with the stack's credentials and import it exactly as the ImportApi operation does. Smithy (apigatewayv2): ImportApi — PUT /v2/apis, 201, input Body (jsonName `body`, required) / Basepath / FailOnWarnings, output ApiId/ApiEndpoint/ProtocolType/Warnings, modelled errors BadRequestException (400), ConflictException (409), NotFoundException (404), TooManyRequestsException (429). When the object EXISTS and holds a valid OpenAPI document, the import succeeds: the Api resource reaches CREATE_COMPLETE, `Ref` resolves to the new ApiId, the stack reaches DescribeStacks StackStatus CREATE_COMPLETE, and GetRoutes (GET /v2/apis/{ApiId}/routes, 200) reports exactly the routes the document declares — for a document with a single `GET` on `/ok`, Items is one Route with RouteKey `GET /ok`, and the `$default` stage serves that route through its `x-amazon-apigateway-integration` (HTTP_PROXY) upstream. Only when the object cannot be read does API Gateway V2 refuse with BadRequestException, which CloudFormation wraps as the resource's ResourceStatusReason `Resource handler returned message: "Unable to parse BodyS3Location (Service: null; Status Code: 0; Error Code: null; Request ID: null; Proxy: null) (Service: null; Status Code: 404; Error Code: BadRequestException; Request ID: null; Proxy: null)" (RequestToken: <token>, HandlerErrorCode: GeneralServiceException)` — in that sentence every field is fixed text and only the RequestToken is a per-run value.
Emulator: the refusal arm is served correctly (a BodyS3Location naming a never-uploaded key yields CREATE_FAILED with exactly that reason), but the SUCCESS arm is not. With the identical template against the SAME bucket and a key that was just written by a PutObject the emulator itself accepted (`s3:CreateBucket` with `CreateBucketConfiguration.LocationConstraint=<request region>` and `s3:PutObject good.json` both succeeded), the stack settles at DescribeStacks StackStatus `ROLLBACK_COMPLETE` (no StackStatusReason at all) instead of CREATE_COMPLETE; the Api resource never creates, so the ApiId output, GetRoutes `GET /ok` and the $default-stage invoke are all unreachable. Hypothesis: the resource handler's own read of the S3 object fails for every key and the handler maps any failure to the "Unable to parse BodyS3Location" refusal — it happens to match the negative expectation while making the positive impossible. This is the same shape of defect already reported for CloudFormation's other internal S3 reads, which are refused by a SigV4 credential-scope region gate (`AuthorizationHeaderMalformed; the region '<request region>' is wrong; expecting 'us-east-1'`); re-read DescribeStackEvents for logical id `S3Api` to confirm which. Those issues do NOT cover this one: 20261227T075830Z-cloudformation-dynamodb-s3-every-s3-call-cloudformation-makes.md is about TemplateURL fetches and the AWS::S3::Bucket handler and carries none of this check's replay keys, and 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md is about a Properties-less AWS::S3::Bucket; this template declares no bucket resource at all, only AWS::ApiGatewayV2::Api + AWS::ApiGatewayV2::Stage.
Why: a client cannot deploy any HTTP API from an OpenAPI document stored in S3 — the standard `BodyS3Location` path used by SAM/CDK/CLI pipelines that package their API definition. Every downstream resource (the $default stage, routes, integrations, outputs) is rolled back with it, and the stack is left in ROLLBACK_COMPLETE, which also cannot be updated, so the whole deploy must be deleted and re-created. Worse, the emulator looks correct on the negative class while silently failing the positive, so a fidelity check that only exercises the refusal passes.
Fix: the `AWS::ApiGatewayV2::Api` resource handler in the CloudFormation crate — specifically its BodyS3Location fetch (the internal S3 GetObject it performs, and the region/credential scope it signs that read with) and its hand-off into the apigatewayv2 ImportApi path, which must import the document and let the resource reach CREATE_COMPLETE when the object is readable, reserving the `Unable to parse BodyS3Location` BadRequestException for objects that genuinely cannot be read or parsed. The stack-level rollback should also surface the resource's reason rather than an empty StackStatusReason.
Traces (check ids): apigatewayv2__cloudformation.deploy-apigatewayv2-cfn-bodys3location-missing-object-fails-stack.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 465/496 passed (93.8%); the `### apigatewayv2__cloudformation` heading scored 34/37 with 3 failures, two of which are OWNED by open issues and were skipped.

[mismatch] apigatewayv2__cloudformation.deploy-apigatewayv2-cfn-bodys3location-missing-object-fails-stack:
  File "check_apigatewayv2__cloudformation_deploy_apigatewayv2_cfn_bodys3location_missing_object_fails_stack.py", line 142, in run
    stack = _deploy_cfn(ctx, _template(bucket, "good.json"), stack_name=good_stack)
  File "...", line 215, in _deploy_cfn
    raise AssertionError(
  AssertionError: stack sim2real-xsvc-bodys3loc-good-<id> ended in ROLLBACK_COMPLETE: (no reason given)

Expected vs actual:
- Expected (AWS): DescribeStacks StackStatus == CREATE_COMPLETE for the stack {S3Api: AWS::ApiGatewayV2::Api with BodyS3Location {Bucket: <bucket>, Key: good.json}, S3ApiStage: AWS::ApiGatewayV2::Stage StageName '$default' AutoDeploy true}, Outputs.ApiId = Ref S3Api, GetRoutes(ApiId) Items RouteKeys == ['GET /ok'], and GET <invoke-url>/ok returning 200 with the HTTP_PROXY upstream's body.
- Actual (emulator): DescribeStacks StackStatus == ROLLBACK_COMPLETE with no StackStatusReason; the Api resource never creates, so no ApiId output, no imported route and no servable $default stage.
- The negative arm in the same check PASSED: the same template with Key 'never-uploaded.json' gave stack status CREATE_FAILED with the S3Api resource CREATE_FAILED and ResourceStatusReason matching `Resource handler returned message: "Unable to parse BodyS3Location (Service: null; Status Code: 0; Error Code: null; Request ID: null; Proxy: null) (Service: null; Status Code: 404; Error Code: BadRequestException; Request ID: null; Proxy: null)" (RequestToken: <uuid>, HandlerErrorCode: GeneralServiceException)` — so the readable and unreadable objects are indistinguishable to the handler.
- The S3 side is sound from the client's view: CreateBucket (LocationConstraint = request region), PutBucketTagging and PutObject(Key='good.json', Body=<OpenAPI 3.0.1 doc with one GET /ok HTTP_PROXY operation>) all succeeded against the emulator under the same credential scope.
Stack names, bucket names, API ids and RequestTokens above are per-run values; the requirement is the terminal stack status, the imported route set and the refusal's status/code/message class, not those values.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. Minimal repro (region = the client's region, e.g. us-west-2):
   a. s3:CreateBucket(Bucket=<b>, CreateBucketConfiguration={'LocationConstraint': <region>}).
   b. s3:PutObject(Bucket=<b>, Key='good.json', Body=<an OpenAPI 3.0.1 document with one path '/ok' -> 'get' carrying x-amazon-apigateway-integration {type: HTTP_PROXY, httpMethod: GET, uri: <any reachable upstream>, payloadFormatVersion: '1.0'}>).
   c. cloudformation:CreateStack(StackName=<s>, TemplateBody={"AWSTemplateFormatVersion":"2010-09-09","Resources":{"S3Api":{"Type":"AWS::ApiGatewayV2::Api","Properties":{"BodyS3Location":{"Bucket":"<b>","Key":"good.json"}}},"S3ApiStage":{"Type":"AWS::ApiGatewayV2::Stage","Properties":{"ApiId":{"Ref":"S3Api"},"StageName":"$default","AutoDeploy":true}}},"Outputs":{"ApiId":{"Value":{"Ref":"S3Api"}}}}).
   d. Poll DescribeStacks(StackName=<s>) until terminal. AWS reaches CREATE_COMPLETE; the emulator settles at ROLLBACK_COMPLETE.
3. Call DescribeStackEvents(StackName=<s>) and read the CREATE_FAILED row for logical id 'S3Api' — its ResourceStatusReason is the refusal the handler relayed for an object that is readable, which identifies whether the internal GetObject was refused (e.g. AuthorizationHeaderMalformed 'expecting us-east-1') or whether the import itself failed.
4. On a stack that reached CREATE_COMPLETE, confirm GetRoutes(ApiId=<Ref S3Api>) Items RouteKeys == ['GET /ok'] and that GET <invoke-url for $default>/ok answers 200 with the upstream's body.
5. Re-run step 2 with Key='never-uploaded.json' and confirm the refusal arm still gives CREATE_FAILED with the 'Unable to parse BodyS3Location' ResourceStatusReason — the fix must keep that arm while making step 2 succeed.
