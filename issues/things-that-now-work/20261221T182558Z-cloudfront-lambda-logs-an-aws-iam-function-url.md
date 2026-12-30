Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__lambda__logs.lambda-oac-origin-forbidden-until-resource-policy-grants-cloudfront
Issue-Key: cloudfront__lambda__logs.lambda-oac-origin-forbidden-until-resource-policy-grants-cloudfront|run#47|AssertionError|assert denied.status_code == 403, (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 476276e4cd69eaa705dda842d17a12c7792e2ab1

# cloudfront__lambda__logs: an AWS_IAM function URL behind an OAC-signing distribution is invoked and served 200 even though no resource policy grants cloudfront.amazonaws.com

> _Note: this issue was identified against the code base at commit `476276e4cd69eaa705dda842d17a12c7792e2ab1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeFunctionUrl

## Description
Cause 1 of 1: the function URL's resource-based-policy check is not applied to a request signed by a CloudFront origin access control, so a viewer GET through the distribution reaches the handler and is served 200 while the function has no resource policy at all.
AWS: an AuthType=AWS_IAM function URL authorizes the SIGNING principal against the function's resource-based policy; an OAC-signed origin request is signed by the cloudfront.amazonaws.com service principal, and until AddPermission grants that principal both lambda:InvokeFunctionUrl and lambda:InvokeFunction (scoped by SourceArn to the distribution) the URL refuses the request WITHOUT invoking the function. The refusal is HTTP 403 with the JSON body {"Message": "Forbidden. Invoking a Function URL requires both the lambda:InvokeFunctionUrl and lambda:InvokeFunction permissions. For troubleshooting, see: https://docs.aws.amazon.com/lambda/latest/dg/urls-auth.html"} — that text is fixed, with no variable parts; it is relayed through the distribution, so the response also carries an x-amz-cf-id header, and nothing is written to the function's /aws/lambda/<fn> log group for that request. After the two grants are added the identical viewer GET is served 200 by the function. (Recorded behavior plus AWS's documented restricting-access-to-Lambda guidance: https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/private-content-restricting-access-to-lambda.html; the Lambda model types FunctionUrlAuthType=AWS_IAM but states the policy rule only in prose.)
Emulator: the pre-grant viewer GET is answered 200 with the handler's own body — `without a resource policy the viewer GET must be refused 403, got 200 '{"owner": "owner-<id>", "probe": "deny-<id>", "via_cdn": true}'` — so the function was invoked although GetPolicy on it still answers ResourceNotFoundException ("The resource you requested does not exist."): no statement authorizes cloudfront.amazonaws.com, yet the invocation happened and the body was served to the viewer. The owner/probe values in that body are per-run names; the divergence is the status and that the handler ran at all.
Why: the OAC-to-Lambda trust boundary is not enforced. A client that relies on AWS's contract — a function URL is private until its resource policy grants the distribution — gets a function that is publicly invocable through any distribution that signs for it, so the negative half of every OAC/Lambda access-control scenario is wrong, the grant has no observable effect, and a configuration AWS treats as closed is served open. The pre-grant invocation also bills/logs an execution AWS never performs.
Fix: the function-URL data-plane authorization in the lambda handler — the AWS_IAM path must resolve the signing principal (including the cloudfront.amazonaws.com service principal of an OAC sigv4 signature) against the function's resource-based policy and its SourceArn condition BEFORE dispatching the invocation, and emit Lambda's 403 Forbidden body unchanged; the refusal must be relayed by the distribution (x-amz-cf-id present) and must leave no log line in the function's log group.
Traces: cloudfront__lambda__logs.lambda-oac-origin-forbidden-until-resource-policy-grants-cloudfront.

## Evidence
Expected (AWS): the viewer GET issued before any AddPermission is answered HTTP 403 with body {"Message":"Forbidden. Invoking a Function URL requires both the lambda:InvokeFunctionUrl and lambda:InvokeFunction permissions. For troubleshooting, see: https://docs.aws.amazon.com/lambda/latest/dg/urls-auth.html"}, relayed through the distribution (x-amz-cf-id present), with no invocation and no log line for that probe; after AddPermission for lambda:InvokeFunctionUrl and lambda:InvokeFunction (Principal cloudfront.amazonaws.com, SourceArn the distribution ARN) the same GET is served 200 by the function.

Actual (emulator):
  check_cloudfront__lambda__logs_lambda_oac_origin_forbidden_until_resource_policy_grants_cloudfront.py, line 383:
    assert denied.status_code == 403
    AssertionError: without a resource policy the viewer GET must be refused 403, got 200 '{"owner": "owner-acd46e6a4adb", "probe": "deny-b9f2ccc47a21", "via_cdn": true}'
  and immediately before that assertion GetPolicy on the function still answers ('ResourceNotFoundException', 'The resource you requested does not exist.') — the function carries no resource-based policy, so nothing authorizes cloudfront.amazonaws.com.

The owner-/deny- names are per-run values; the divergence is the 200 (instead of 403 Forbidden) and the fact that the handler was invoked at all.

## Steps to Reproduce
1. Create an execution role and a Lambda function whose handler echoes {"owner":..., "probe": <?probe>, "via_cdn": true} and logs one line per invocation.
2. CreateFunctionUrlConfig(FunctionName=<fn>, AuthType='AWS_IAM'); confirm GetPolicy(FunctionName=<fn>) answers 404 ResourceNotFoundException (no resource policy).
3. CreateOriginAccessControl with OriginAccessControlOriginType='lambda', SigningBehavior='always', SigningProtocol='sigv4'.
4. CreateDistributionWithTags with that function URL's host as the origin DomainName, the OAC attached, the managed CachingDisabled cache policy, the managed AllViewerExceptHostHeader origin request policy and a CustomErrorResponse for 403 with ErrorCachingMinTTL=0; wait for Deployed.
5. GET https://<edge domain>/?probe=<probe> before adding any permission: AWS answers 403 with the Forbidden body and never invokes the function. The emulator answers 200 with the handler's body.
