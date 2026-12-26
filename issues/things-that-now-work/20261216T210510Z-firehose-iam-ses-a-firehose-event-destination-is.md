Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__iam__ses.firehose-event-destination-role-without-stream-access-rejected firehose__iam__ses.firehose-event-destination-role-trusted-only-for-another-configuration-set-rejected
Issue-Key: firehose__iam__ses.firehose-event-destination-role-without-stream-access-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected a refusal, but the call was accepted: {result!r}")
Issue-Key: firehose__iam__ses.firehose-event-destination-role-trusted-only-for-another-configuration-set-rejected|_refusal#21|AssertionError|raise AssertionError(f"expected a refusal, but the call was accepted: {result!r}")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.ses#SimpleEmailService
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# firehose__iam__ses: a Firehose event destination is attached although the role cannot reach the stream or is not trusted for that configuration set (2 causes)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfigurationSetEventDestination

## Description
Two further pre-flight checks SES performs on a KinesisFirehoseDestination that the emulator does not. Each must be closed before submitting.

Cause 1 of 2: a role SES can assume but which has no Firehose permission is accepted.
AWS: after assuming the role, SES probes its access to the named stream; a role with no firehose:PutRecord* grant for it is refused with code InvalidFirehoseDestination and message "Could not access Kinesis Firehose Stream <delivery-stream-arn> using IAM role <role-arn>" — fixed text around two variable parts taken from the request (the DeliveryStreamARN and the IAMRoleARN in angle brackets, and note this message carries no terminal period) — and the destination is not stored. Once the role is granted access the identical call succeeds.
Emulator: the call answers HTTP 200 (text/xml) and the destination is attached, so a destination that can never write is reported as configured.
Why: the client's events are silently dropped and the only pre-delivery signal AWS gives is absent.
Fix: the SES CreateConfigurationSetEventDestination handler's Firehose access probe, after the role-assumption step.
Traces: firehose__iam__ses.firehose-event-destination-role-without-stream-access-rejected.

Cause 2 of 2: a role whose trust is scoped by aws:SourceArn to another configuration set is accepted.
AWS: SES assumes the role in the context of the configuration set being written, so a trust policy whose aws:SourceArn condition names a DIFFERENT configuration set fails the assume: the call is refused InvalidFirehoseDestination with message "Could not assume IAM role <role-arn>." — fixed text around the request's IAMRoleARN — and the destination is not stored on the untrusted set. Widening the trust to name that set makes the identical call succeed.
Emulator: the call answers HTTP 200 and attaches the destination to the set the role's condition does not name, so the aws:SourceArn condition has no effect at all.
Why: a customer scoping a role to one configuration set finds it usable from every set — a confused-deputy guard that silently does not hold.
Fix: the same handler's role-assumption step — pass the configuration-set ARN as the assume-role source ARN and honour the trust policy's condition.
Traces: firehose__iam__ses.firehose-event-destination-role-trusted-only-for-another-configuration-set-rejected.

## Evidence
Both replays fail identically — AssertionError: expected a refusal, but the call was accepted: {'ResponseMetadata': {'RequestId': '...', 'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', 'content-length': '335', ...}}} :
- firehose-event-destination-role-without-stream-access-rejected expected ('InvalidFirehoseDestination', 'Could not access Kinesis Firehose Stream <stream-arn> using IAM role <role-arn>') and the destination absent from the configuration set.
- firehose-event-destination-role-trusted-only-for-another-configuration-set-rejected expected ('InvalidFirehoseDestination', 'Could not assume IAM role <role-arn>.') for the set the role's aws:SourceArn does not name, and 'to-firehose' absent from that set's destinations.

## Steps to Reproduce
1. Create two SES configuration sets, a Firehose delivery stream and a role that trusts ses.amazonaws.com.
2. With the role holding no firehose permission for the stream, CreateConfigurationSetEventDestination naming it -> emulator 200; AWS InvalidFirehoseDestination 'Could not access Kinesis Firehose Stream <arn> using IAM role <arn>'.
3. Scope the role's trust with Condition StringEquals aws:SourceArn = <configuration-set-1 ARN>, attach successfully to set 1, then attach the same destination to set 2 -> emulator 200; AWS InvalidFirehoseDestination 'Could not assume IAM role <arn>.'.
4. After each refusal, DescribeConfigurationSet for the affected set must not list the destination.
