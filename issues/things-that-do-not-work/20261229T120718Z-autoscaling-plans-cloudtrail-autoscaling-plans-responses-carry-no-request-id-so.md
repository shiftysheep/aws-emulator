Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling-plans__cloudtrail.asp-plan-create-describe-delete-are-recorded-in-cloudtrail autoscaling-plans__cloudtrail.asp-rejected-delete-is-recorded-with-caller-identity
Issue-Key: autoscaling-plans__cloudtrail.asp-plan-create-describe-delete-are-recorded-in-cloudtrail|run#12|KeyError|create_id = created["ResponseMetadata"]["RequestId"]
Issue-Key: auto-scaling-plans|DeleteScalingPlan|ObjectNotFoundException
Issue-Finder-Service: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Trace-Services: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# autoscaling-plans responses carry no request id, so no CloudTrail audit check can correlate a call with its event

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateScalingPlan

## Description
This bundle has 1 cause.

Cause 1 of 1: neither a successful nor a refused autoscaling-plans response carries a request id, so botocore's ResponseMetadata has no 'RequestId' key at all.
AWS: every AWS API response carries the request id in a response header (x-amzn-RequestId for this service's awsJson1_1 protocol; botocore surfaces it as response['ResponseMetadata']['RequestId'] on success and as exc.response['ResponseMetadata']['RequestId'] on a modeled error). Recorded behavior: CreateScalingPlan 200 and the DeleteScalingPlan ObjectNotFoundException refusal both carry one, and it is the value CloudTrail reports as the event's requestID — which is how a caller joins its own call to the management event CloudTrail delivers for it. The VALUE is per-run and is never a requirement; its PRESENCE on every response, success and error alike, is.
Emulator: the header is absent. A DescribeScalingPlans 200 observed in another check reports HTTPHeaders of exactly {content-type: application/x-amz-json-1.1, content-length, date} — no request-id header — and both CloudTrail checks die with KeyError: 'RequestId' the moment they read it, one off a CreateScalingPlan success and one off a ClientError's ResponseMetadata.
Why: a client has nothing to quote to support, nothing to log for correlation, and no key to join an API call to its CloudTrail record; every audit-trail flow over this service is unreachable rather than merely wrong. The failure is also the FIRST thing those flows touch, so nothing downstream of it (the eventName/requestID/userIdentity content of the delivered events) is exercised at all.
Fix: the response path of this service's operations — the shared serializer/middleware that writes response headers for the crate (services/service-com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice, service.rs and the error channel in scaffolded.rs) — must mint a request id per request and emit it as x-amzn-RequestId on both the success and the error envelope, and the CloudTrail event this emulator records for the call must report that same id as its requestID.
Traces: autoscaling-plans__cloudtrail.asp-plan-create-describe-delete-are-recorded-in-cloudtrail, autoscaling-plans__cloudtrail.asp-rejected-delete-is-recorded-with-caller-identity.

## Evidence
Suite simparity-behavioral-aws-v1, service autoscaling-plans__cloudtrail: 0/2 passed, 2 failed (both [error]).

check autoscaling-plans__cloudtrail.asp-plan-create-describe-delete-are-recorded-in-cloudtrail:
  File check_...py line 132, in run: create_id = created["ResponseMetadata"]["RequestId"]
  KeyError: 'RequestId'
  Expected: the CreateScalingPlan 200 carries ResponseMetadata.RequestId (from x-amzn-RequestId), which the check then looks for as the requestID of the delivered CloudTrail event.
  Actual: the key is absent, so the correlation key does not exist.

check autoscaling-plans__cloudtrail.asp-rejected-delete-is-recorded-with-caller-identity:
  File check_...py line 139, in run: refused_id = exc.response["ResponseMetadata"]["RequestId"]
  KeyError: 'RequestId'
  Expected: the refused DeleteScalingPlan (ObjectNotFoundException, "No scaling plan found for scaling plan name: <plan>, version: 3") carries a request id on the ERROR response too, so the refused call and the accepted one can be told apart among the delivered events.
  Actual: absent.

Corroborating header dump from autoscaling-plans__iam.arn-scoped-scaling-plan-grant-denied, a DescribeScalingPlans 200 from the same service:
  {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '19', 'date': '...'}, 'RetryAttempts': 0} — no x-amzn-RequestId.

## Steps to Reproduce
1. Point the behavioral harness at the emulator and run the autoscaling-plans__cloudtrail checks.
2. Call any autoscaling-plans operation, e.g. asp.create_scaling_plan(...) or asp.describe_scaling_plans(ScalingPlanNames=['anything']), and inspect response['ResponseMetadata'] -> it has HTTPStatusCode/HTTPHeaders/RetryAttempts but no 'RequestId', and HTTPHeaders carries no x-amzn-RequestId.
3. Call asp.delete_scaling_plan(ScalingPlanName='<existing plan>', ScalingPlanVersion=3) to force the ObjectNotFoundException refusal and inspect exc.response['ResponseMetadata'] -> again no 'RequestId'.
4. Both CloudTrail audit checks abort at that read before any event lookup is attempted.
