Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__lambda__s3.e2e-neptune-bridge-carve-lifecycle
Issue-Key: ec2__lambda__s3.e2e-neptune-bridge-carve-lifecycle|_poll_until#4|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 197bd17188aa05c32f66cde91859fb986581c53f

# ec2__lambda__s3: the Neptune-bridge carve lifecycle still never converges - the whole seven-phase scenario is cut off at the run budget with no step attribution

> _Note: this issue was identified against the code base at commit `197bd17188aa05c32f66cde91859fb986581c53f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack / GetFunctionConfiguration (Neptune-bridge carve lifecycle)

## Description
Cause 1 of 1: the Neptune-bridge carve lifecycle reaches no graded phase - it is killed at the run budget, exactly as before the fix recorded in 20261105T074335Z-ec2-lambda-s3-3-net-new-root-causes.md (status fixed, which carried this check's replay key for its Cause 3). That fix did not make the lifecycle converge, so the scenario is still ungradable; this is the same cause re-observed, not a new one.

AWS: recorded behaviour only - no model statement covers an end-to-end lifecycle. The scenario runs seven phases in a fixed order (deploy, setup, pre_invoke, solve, post_invoke, cleanup, destroy): it deploys a CloudFormation stack, seeds the graph assets into S3, brings up a VPC-attached Lambda bridge and polls GetFunctionConfiguration until State=Active (its Hyperplane ENI provisioned), polls DescribeNetworkInterfaces for that function's 'lambda' interface-type ENI in the subnet, invokes the bridge, then polls for the gateway endpoint's managed-prefix-list route to be withdrawn with the endpoint and for the function and its role to become not-found. Each of those is an observable AWS convergence and each phase depends on the one before, so a target that fakes any phase fails.
Emulator: the check reports "Error: Check timed out after 60.0s" with no assertion reached and no step attribution. The check is not missing a tool (it raises RequiredToolMissing when CloudFormation is unavailable and did not), so the estate was being driven and simply never progressed past one of the polled conditions.
Why: a client cannot deploy, exercise or tear down this estate at all. None of the live reads it depends on ever settle, so an emulator that implements none of the lifecycle is indistinguishable from one that implements most of it, and every fact the scenario grades (function State=Active, the VPC-attached ENI, the withdrawn prefix-list route, the not-found function/role) is unobservable.
Fix: whichever convergence the lifecycle stalls on - the Lambda function-state/ENI provisioning path for a VPC-attached function and the VPC-endpoint prefix-list route withdrawal in the EC2 state model, plus the stack create/delete path that must reach a terminal status promptly rather than never. Attribution should be re-established by replaying this check once each polled condition settles.
Traces: ec2__lambda__s3.e2e-neptune-bridge-carve-lifecycle.

## Evidence
Check ec2__lambda__s3.e2e-neptune-bridge-carve-lifecycle, verdict [mismatch].

Expected: each of the seven phases (deploy, setup, pre_invoke, solve, post_invoke, cleanup, destroy) completes in order - the stack reaches CREATE_COMPLETE, the bridge function reaches State=Active with a 'lambda' interface-type ENI in its subnet, the invoke answers, the gateway endpoint's prefix-list route is withdrawn when the endpoint goes away, and the function and role end not-found, with the stack reaching DELETE_COMPLETE.

Actual: Error: Check timed out after 60.0s - no phase completed, no assertion was reached and no step attribution was produced. Stack names, bucket names, function names and subnet/VPC ids are per-run values; the divergence is that nothing converges.

## Steps to Reproduce
1. Deploy the Neptune-bridge carve stack (VPC/subnet, S3 assets bucket, IAM role, VPC-attached Lambda bridge, S3 gateway VPC endpoint) and wait for CREATE_COMPLETE.
2. Poll GetFunctionConfiguration until State=Active, then DescribeNetworkInterfaces for the function's 'lambda' interface-type ENI in the subnet.
3. Invoke the bridge, then delete the gateway endpoint and poll DescribeRouteTables for the managed-prefix-list route to be withdrawn.
4. Delete the function and role and poll until GetFunction answers ResourceNotFoundException and GetRole answers NoSuchEntity; then destroy the stack to DELETE_COMPLETE.
5. Against the emulator none of these converge inside the run budget. Re-replay ec2__lambda__s3.e2e-neptune-bridge-carve-lifecycle to confirm the fix.
