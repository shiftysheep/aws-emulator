Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2.deploy-ec2-instance-connect-endpoint-invalid-subnet-rejected-and-rolled-back
Issue-Key: cloudformation__ec2.deploy-ec2-instance-connect-endpoint-invalid-subnet-rejected-and-rolled-back|run#8|AssertionError|assert got_error == _REJECTED, (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2
Issue-Commit: d6b79342021b0963a6f8431c5124b35c616838c3

# cloudformation__ec2: the CREATE_FAILED reason for an EC2-refused AWS::EC2::InstanceConnectEndpoint uses the legacy SDK v1 error wrapper instead of AWS's CloudFormation reason format

> _Note: this issue was identified against the code base at commit `d6b79342021b0963a6f8431c5124b35c616838c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackEvents

## Description
Cause 1 of 1: when a stack resource is refused by EC2, CloudFormation records the wrapped service error in the reason it reports for the CREATE_FAILED resource. AWS renders that wrapper in the AWS SDK v2 form; the emulator renders a legacy SDK v1 form with different separators, an extra Error Code field and a Proxy field, and omits the SDK attempt count.

AWS: recorded behavior only — neither the CloudFormation model nor the EC2 model states the reason's text. For an AWS::EC2::InstanceConnectEndpoint whose SubnetId names no subnet, the stack rolls back and DescribeStackEvents/DescribeStackResources report the resource's status reason as the EC2 message followed by AWS's wrapper: "The subnet ID '<subnet-id>' does not exist (Service: Ec2, Status Code: 400, Request ID: <request-id>) (SDK Attempt Count: <n>)". Fixed text: the EC2 sentence "The subnet ID '…' does not exist", the comma-separated "(Service: <service>, Status Code: <status>, Request ID: <id>)" wrapper and the trailing "(SDK Attempt Count: <n>)" group; variable parts: the subnet id echoed from the template, the service name, the HTTP status, the request id and the attempt count. The failure is classified InvalidRequest… in this check the recorded handler classification is NotFound, which the emulator does match.

Emulator: the same EC2 sentence, but the wrapper is "(Service: Ec2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: <id>; Proxy: null)" — semicolons instead of commas, an "Error Code" field AWS's v2 wrapper does not carry, a "Proxy: null" field, and no "(SDK Attempt Count: <n>)" group at all.

Why: the CREATE_FAILED reason is the only place a client learns why a stack rolled back. Tooling and CI that parse the wrapper (to lift out Service/Status Code/Request ID, or to correlate the request id with a trail) read neither field layout nor the attempt count, and an operator comparing emulator output with real stack events sees a format AWS retired.

Fix: the CloudFormation resource-failure path that wraps a downstream service error into the resource status reason — emit the SDK v2 wrapper (comma-separated Service/Status Code/Request ID, no Error Code, no Proxy) followed by the SDK Attempt Count group, for every service-refused resource, not only this resource type.

Traces: cloudformation__ec2.deploy-ec2-instance-connect-endpoint-invalid-subnet-rejected-and-rolled-back.

Not covered by an open issue: open 20261220T150404Z-acm-cloudformation-ec2-iam-s3-cloudformation-an-ec2-refused-resource-s-create-failed.md describes the same wrapper divergence under the acm__cloudformation__ec2__iam__s3 heading (where the replay report marks that check OWNED), but it does not carry this check's replay key, so this failing check is unowned and is filed here; a fixer closing both should re-replay both check lists.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; the emulator is serving (bootstrap_signal false). Per-service line: cloudformation__ec2 49/135 (36%) 86 failed — 85 are marked OWNED by or ALREADY FILED against existing issues; this one is not.

cloudformation__ec2.deploy-ec2-instance-connect-endpoint-invalid-subnet-rejected-and-rolled-back:
  AssertionError: CREATE_FAILED reason: expected ("The subnet ID 'subnet-00000000000000000' does not exist (Service: Ec2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)", 'NotFound'), got ("The subnet ID 'subnet-<account>00000' does not exist (Service: Ec2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: <id>; Proxy: null)", 'NotFound')

The subnet id differs only in the harness's account-digit redaction of the same all-zero id, and the request id and attempt count are per-run values — neither is the finding. The divergence is the wrapper's shape: ';' separators vs ',', an added 'Error Code: …' field, an added 'Proxy: null' field, and the missing '(SDK Attempt Count: <n>)' group. The handler classification ('NotFound') matches.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral suite simparity-behavioral-aws-v1 and read the cloudformation__ec2 section.
3. CreateStack with a template containing one AWS::EC2::InstanceConnectEndpoint whose SubnetId is a syntactically valid subnet id that names no subnet.
4. Wait for the stack to reach ROLLBACK_COMPLETE and read the CREATE_FAILED event's ResourceStatusReason for that resource.
5. Expect the EC2 sentence followed by AWS's SDK v2 wrapper "(Service: Ec2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)"; observe "(Service: Ec2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: <id>; Proxy: null)" with no attempt-count group.
