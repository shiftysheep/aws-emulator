Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__iam__ssm__sts.run-instances-subnet-scoped-policy-refuses-other-subnet
Issue-Key: ec2__iam__ssm__sts.run-instances-subnet-scoped-policy-refuses-other-subnet|_legs#6|AssertionError|assert (denied.get("Code"), message) == (_ERR_UNAUTHORIZED, (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.ssm#AmazonSSM com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: d216f9cac7da42e9671bf4746e2767b1e3dfd05f

# ec2__iam__ssm__sts: the RunInstances UnauthorizedOperation denial for a subnet-scoped policy carries an authorization-details trailer AWS does not emit, pushing the encoded failure message out of place

> _Note: this issue was identified against the code base at commit `d216f9cac7da42e9671bf4746e2767b1e3dfd05f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
One net-new root cause, grounded in a failing behavioral check and not covered by an open issue. The nearest open issue, 20261225T073115Z-ec2-iam-sts-ec2-the-unauthorizedoperation-authorization-details-trailer-is-appended.md, reports the same over-appended trailer for CreateNetworkInterface; it does not carry this check's replay key and says nothing about RunInstances, so this is a separate work item (and the same renderer defect surfaced on another operation).

Cause 1 of 1: RunInstances refused by a subnet-scoped identity policy answers the right code but a message with an extra console-pointer clause.
AWS: recorded behavior only — Smithy (ec2) declares no operation-specific errors for RunInstances, so UnauthorizedOperation is the service-common refusal and its text comes from the recording. When an assumed-role session whose inline policy scopes ec2:RunInstances to subnet A's ARN calls RunInstances(DryRun=True) into subnet B, AWS answers HTTP 403, error code 'UnauthorizedOperation', with exactly: 'You are not authorized to perform this operation. User: <session-arn> is not authorized to perform: ec2:RunInstances on resource: <subnet-b-arn> because no identity-based policy allows the ec2:RunInstances action. Encoded authorization failure message: <blob>'. Fixed text: 'You are not authorized to perform this operation. User: ', ' is not authorized to perform: ec2:RunInstances on resource: ', ' because no identity-based policy allows the ec2:RunInstances action. Encoded authorization failure message: '; the session ARN, the subnet ARN and the encoded blob are per-request values taken from the request and the emulator's state. No ' Go to <console-url> ... authorization id: <id>.' clause appears. The blob must decode through sts:DecodeAuthorizationMessage to allowed=false, explicitDeny=false, context.action='RunInstances', context.resource = subnet B's ARN and context.principal.arn = the session ARN. The same request into subnet A must answer DryRunOperation with 'Request would have succeeded, but DryRun flag is set.', and neither dry run may create anything.
Emulator: emits the refusal sentence, then inserts ' Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>.' before the encoded suffix, so the message is not AWS's text for this denial.
Why: a client that compares the RunInstances denial against the documented wording, or that extracts the encoded blob by splitting immediately after the refusal sentence, reads a clause AWS never produces for this operation, and subnet-scoping diagnostics built on that text break.
Fix: the shared EC2 authorization-denial message renderer invoked from the RunInstances handler's authorization step — the authorization-details trailer must be emitted only for the denials whose recordings carry it, not unconditionally.
Traces: ec2__iam__ssm__sts.run-instances-subnet-scoped-policy-refuses-other-subnet.

## Evidence
ec2__iam__ssm__sts.run-instances-subnet-scoped-policy-refuses-other-subnet: AssertionError: subnet B: unexpected refusal {'Code': 'UnauthorizedOperation', 'Message': 'You are not authorized to perform this operation. User: <session-arn> is not authorized to perform: ec2:RunInstances on resource: <subnet-b-arn> because no identity-based policy allows the ec2:RunInstances action. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>. Encoded authorization failure message: <blob>'}. The check builds its expected message from the run's own session ARN, subnet ARN and encoded blob, so the only difference is the inserted ' Go to ... authorization id: <id>.' clause. Account id, role/session names, subnet id, authorization id and blob are per-run values.

## Steps to Reproduce
Create a VPC with subnets A and B; create a role whose inline policy allows ec2:RunInstances only on subnet A's ARN (plus the other resources a launch needs); AssumeRole it; poll RunInstances(DryRun=True) into subnet A until it answers DryRunOperation (policy propagation), then call RunInstances(DryRun=True) into subnet B. Read Error.Message: a ' Go to https://.../authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>.' clause sits between '... allows the ec2:RunInstances action.' and 'Encoded authorization failure message: <blob>', where AWS emits the encoded suffix directly. Confirm no instance was created by either dry run.
