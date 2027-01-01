Issue-Source: trace-sweep-divergence
Issue-Trace: cloudformation-list-summaries-key-set-and-count
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudformation-list-summaries-key-set-and-count
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|ListStackResources|2xx->2xx|$.ListStackResourcesResponse.ListStackResourcesResult.StackResourceSummaries.member[*].PhysicalResourceId
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 4563e59fa42c9fb9c18668ba9c2d00dc1c4c16e7

# cloudformation: ListStackResources renders an AWS::SQS::Queue PhysicalResourceId with a non-servable sqs host

> _Note: this issue was identified against the code base at commit `4563e59fa42c9fb9c18668ba9c2d00dc1c4c16e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListStackResources

## Description
Cause 1 of 1: ListStackResources reports an AWS::SQS::Queue child resource's PhysicalResourceId as a queue URL whose host is a fabricated per-service name that the emulator does not serve, instead of the endpoint the request was actually received on.

AWS: Smithy: ListStackResources -> ListStackResourcesOutput.StackResourceSummaries, member StackResourceSummary.PhysicalResourceId (com.amazonaws.cloudformation#PhysicalResourceId, string) — "The name or unique identifier that corresponds to a physical instance ID of the resource." For AWS::SQS::Queue the physical instance ID is the queue URL, i.e. the value SQS itself returns from CreateQueue/GetQueueUrl, and that URL's host is the SQS endpoint the caller can actually reach in that region (recorded behavior only for the exact host string: the fixture asserts the member is present and shaped, not a literal value). The requirement is relational, not a literal: the PhysicalResourceId CloudFormation reports for a queue must be the same URL SQS serves for that queue, on the host/port the emulator is reached on, so a client can turn around and use it.

Emulator: for the queue child of the stack, the emulator returns $.ListStackResourcesResponse.ListStackResourcesResult.StackResourceSummaries.member[1].PhysicalResourceId = 'https://sqs.<region>.localhost:<port>/<account>/<stack-name>-Queue-<suffix>' (recorded instance: 'https://sqs.us-west-2.localhost:32899/000000000000/sim2real-probe-cfn-keys-stack-ba80ebfa-Queue-6230CDE237A1'). Replay classified this as host_not_own: the announced host (an invented 'sqs.<region>.localhost' name on a port) is not an address this emulator answers on. HTTP status is 200 and the rest of the summary set matches; only the announced host is wrong. The account id, stack name, generated suffix, region, port and queue-name suffix in the recorded value are per-run values, not part of the requirement — the fixed part of the requirement is that the host authority equals the authority the emulator serves.

Why: a client that walks a stack's resources and then operates on the queue it finds — the standard CloudFormation->SQS flow (ListStackResources, take the queue's PhysicalResourceId, then SendMessage/GetQueueAttributes/DeleteQueue against that URL) — sends those requests to a host that does not resolve or does not answer, so every follow-up call fails with a connection/DNS error rather than an AWS response. The same value also fails any cross-check against GetQueueUrl, which returns the servable URL, so the stack's view of its own resource disagrees with SQS's.

Fix: the CloudFormation stack-resource serializer / the provisioning code that records a created child resource's physical id — the place where an AWS::SQS::Queue's physical id is minted and stored in stack state. It must reuse the same endpoint-rendering path SQS itself uses for queue URLs (the request-derived authority the emulator is reached on) rather than synthesizing an 'sqs.<region>.<suffix>' hostname of its own.

Related but NOT covering this: open issue 20261216T215252Z-cloudformation-sqs-ssm-describestackevents-rows-omit-the-physicalresourceid.md concerns DescribeStackEvents rows OMITTING PhysicalResourceId, and 20261211T124625Z-cloudformation-codebuild-an-aws-codebuild-reportgroup-s-physicalresourceid.md concerns a CodeBuild report group's physical id being a name instead of an ARN. Neither covers a queue URL announced on a host the emulator does not serve.

Traces: cloudformation-list-summaries-key-set-and-count#task#5 (ListStackResources, 200/200, key $.ListStackResourcesResponse.ListStackResourcesResult.StackResourceSummaries.member[1].PhysicalResourceId, verdict host_not_own).

## Evidence
Fixture cloudformation-list-summaries-key-set-and-count, step task#5, operation ListStackResources, expected_status 200, actual_status 200.

Divergence key: service=cloudformation|ListStackResources|status=200->200|keys=$.ListStackResourcesResponse.ListStackResourcesResult.StackResourceSummaries.member[1].PhysicalResourceId

Expected: PhysicalResourceId present and shaped as the queue's servable URL ('<shaped-not-asserted>' in the fixture — the fixture asserts presence/shape, and the behavioral requirement is that the authority is the one the emulator serves).
Actual:   'https://sqs.us-west-2.localhost:32899/000000000000/sim2real-probe-cfn-keys-stack-ba80ebfa-Queue-6230CDE237A1'
Verdict:  host_not_own — the emulator announced an address other than the one it is reached on.

Affected steps in this cluster (1): cloudformation-list-summaries-key-set-and-count#task#5.

## Steps to Reproduce
1. Against the emulator, CreateStack with a template containing an AWS::SQS::Queue resource (as fixture cloudformation-list-summaries-key-set-and-count does) and wait for CREATE_COMPLETE.
2. Call ListStackResources for that stack.
3. Read the StackResourceSummaries member whose ResourceType is AWS::SQS::Queue and take its PhysicalResourceId.
4. Observe the URL's host is 'sqs.<region>.localhost:<port>' — a name/port the emulator does not serve — instead of the authority the ListStackResources request itself was sent to.
5. Issue any SQS call (e.g. GetQueueAttributes) against that URL: it does not reach the emulator. Compare with GetQueueUrl for the same queue, which returns the servable URL.
6. Equivalent: replay fixture cloudformation-list-summaries-key-set-and-count, step task#5.
