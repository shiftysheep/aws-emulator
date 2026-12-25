Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__scheduler.interface-endpoint-policy-serves-get-schedule-while-list-schedules-rejected
Issue-Key: ec2__scheduler.interface-endpoint-policy-serves-get-schedule-while-list-schedules-rejected|run#47|AssertionError|assert refused.get("refused") == expected, f"ListSchedules through the endpoint returned {refused!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.scheduler#AWSChronosService
Issue-Commit: e64faf43ad29f361fe52acbaefedcf3d5c3b4045

# ec2__scheduler: a VPC interface-endpoint PolicyDocument is not enforced — ListSchedules through an endpoint whose policy allows only scheduler:GetSchedule is served instead of refused with AccessDeniedException

> _Note: this issue was identified against the code base at commit `e64faf43ad29f361fe52acbaefedcf3d5c3b4045`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSchedules

## Description
Cause 1 of 1: the PolicyDocument attached to an EC2 interface VPC endpoint is stored and read back, but it does not gate the calls that travel through the endpoint. A caller inside a VPC with no other route reaches the EventBridge Scheduler endpoint and gets ListSchedules served, even though the endpoint policy allows only scheduler:GetSchedule on one schedule ARN.
AWS: recorded behavior only — CreateVpcEndpoint/ModifyVpcEndpoint declare no error for this and the effect is an authorization decision, not a modeled shape (AWS documents it at https://docs.aws.amazon.com/scheduler/latest/UserGuide/vpc-endpoints.html). The recording shows a call whose action is not allowed by the endpoint policy refused with HTTP 400 and code AccessDeniedException, message "User: <caller-session-arn> is not authorized to perform: scheduler:ListSchedules on resource: arn:<partition>:scheduler:<region>:<account>:schedule/*/* because no VPC endpoint policy allows the scheduler:ListSchedules action". The fixed text is "User: " / " is not authorized to perform: " / " on resource: " / " because no VPC endpoint policy allows the " / " action"; the variable parts come from the request and state — the caller's assumed-role session ARN, the action name, and the resource ARN. The same principal's IAM policy allows both actions, so only the endpoint policy decides; the identical GetSchedule call through the same endpoint IS served, and after ModifyVpcEndpoint widens the policy to include scheduler:ListSchedules the same ListSchedules call succeeds, which is what proves the policy — not IAM, not routing — is the gate.
Emulator: the refusal never happens. ListSchedules through the endpoint returned a successful result ({'ok': {'names': [<schedule-name>]}}) while the endpoint policy named only scheduler:GetSchedule.
Why: the endpoint policy is a security boundary. A client that relies on an interface endpoint policy to confine a private subnet to a read-only subset of a service API gets no confinement at all: every action the caller's IAM policy allows is served through the endpoint, and nothing in the response distinguishes an allowed action from one the policy was supposed to deny. Tests that assert the deny also pass wrongly.
Fix: the VPC endpoint request path — the PolicyDocument stored by CreateVpcEndpoint/ModifyVpcEndpoint must be evaluated for every request routed through that endpoint, and a request whose action/resource no statement allows must be refused with AccessDeniedException and AWS's "...because no VPC endpoint policy allows the <action> action" message; this is enforcement, not storage, so DescribeVpcEndpoints reading the policy back correctly is not enough. (The open issue 20261217T025809Z-ec2-scheduler-describevpcendpoints-publishes-dnsentries-0-dnsname-as.md covers DnsEntries[0].DnsName on the same operation family and does not cover policy enforcement.)
Traces: ec2__scheduler.interface-endpoint-policy-serves-get-schedule-while-list-schedules-rejected.

## Evidence
Check ec2__scheduler.interface-endpoint-policy-serves-get-schedule-while-list-schedules-rejected, [mismatch]:
  AssertionError: ListSchedules through the endpoint returned {'ok': {'names': ['sim2real-xsvc-vpce-d080427fa7b8']}}

Expected (the check's `expected`, built from the request and state):
  ['AccessDeniedException',
   "User: arn:<partition>:sts::<account>:assumed-role/<caller-role>/<function> is not authorized to perform: scheduler:ListSchedules on resource: arn:<partition>:scheduler:<region>:<account>:schedule/*/* because no VPC endpoint policy allows the scheduler:ListSchedules action"]

Actual: no error at all — the in-VPC caller received the schedule list.

Surrounding facts from the same run: the endpoint was created with PolicyDocument = {Effect: Allow, Principal: {AWS: <caller-role-arn>}, Action: ['scheduler:GetSchedule'], Resource: <schedule-arn>}; the caller's IAM role allows both scheduler:GetSchedule and scheduler:ListSchedules; the GetSchedule call through the endpoint was served (that assertion passed), so the request did reach the service through the endpoint.

## Steps to Reproduce
1. Create a VPC with a private subnet that has no route to the internet, plus a security group.
2. CreateSchedule in EventBridge Scheduler (default group) with an SQS target; note its ARN.
3. Create an IAM role for Lambda whose inline policy allows scheduler:GetSchedule AND scheduler:ListSchedules on '*' (plus the ENI permissions a VPC function needs).
4. CreateVpcEndpoint(VpcEndpointType='Interface', ServiceName='com.amazonaws.<region>.scheduler', SubnetIds=[...], SecurityGroupIds=[...], PrivateDnsEnabled=False, PolicyDocument={Allow, Principal {AWS: <role-arn>}, Action ['scheduler:GetSchedule'], Resource <schedule-arn>}).
5. Run a Lambda in that subnet using the endpoint host as the scheduler endpoint URL; call GetSchedule — it is served (correct).
6. From the same function call ListSchedules through the same endpoint.
7. Expected: AccessDeniedException with "...because no VPC endpoint policy allows the scheduler:ListSchedules action". Observed: the schedule list is returned.
8. ModifyVpcEndpoint to add scheduler:ListSchedules to the policy and repeat step 6 — it must now succeed, confirming the policy is the only gate.
