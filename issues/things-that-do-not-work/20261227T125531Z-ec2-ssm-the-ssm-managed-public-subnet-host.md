Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.e2e-trace-ec2-ssh-access-path-lifecycle
Issue-Key: ec2__ssm.e2e-trace-ec2-ssh-access-path-lifecycle|phase#5|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 197bd17188aa05c32f66cde91859fb986581c53f

# ec2__ssm: the SSM-managed public-subnet host stack still ends ROLLBACK_COMPLETE, so the SSH access-path lifecycle stops in phase 1

> _Note: this issue was identified against the code base at commit `197bd17188aa05c32f66cde91859fb986581c53f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack for the EC2+SSM reference estate rolls back instead of reaching CREATE_COMPLETE, so phase 1 of 4 fails and nothing downstream is exercised. This is the cause filed as 20261108T120914Z-ec2-ssm-a-cloudformation-stack-for-an-ssm.md (status fixed, and it carried this check's replay key) re-observed with the identical symptom; the fix did not land, so it is not a new defect.

AWS: recorded behaviour only - the CloudFormation model states shapes, not which resource types resolve. CreateStack on a template containing AWS::EC2::VPC, InternetGateway + VPCGatewayAttachment, a public Subnet, RouteTable + Route (0.0.0.0/0 -> IGW) + SubnetRouteTableAssociation, two AWS::EC2::SecurityGroup, an AWS::S3::Bucket, an AWS::IAM::Role carrying the AmazonSSMManagedInstanceCore managed policy plus inline policies, an AWS::IAM::InstanceProfile, and an AWS::EC2::Instance whose ImageId comes from a parameter of type AWS::SSM::Parameter::Value<AWS::EC2::Image::Id> (default /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64) reaches CREATE_COMPLETE and publishes its Outputs (instance id, subnet, route table, IGW, group ids, role and profile names, bucket name).
Emulator: the stack settles in ROLLBACK_COMPLETE - "[phase 1/4 deploy] stack <name> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE - read its stack events for the resource that failed" - so the estate never exists and the SSM-session / SSH access-path derivation phases are unreached. The failing resource is not named in the replay output. Hypothesis: the SSM-parameter-typed template parameter (AWS::SSM::Parameter::Value<AWS::EC2::Image::Id>) or one of the IAM/S3 resource providers in the stack fails and takes the stack into rollback.
Why: a client cannot deploy the single most common EC2+SSM reference stack. Every resource it declares is rolled back, the estate is unusable, and the failure surfaces only as a rollback with no actionable refusal on any one API call.
Fix: the stack-execution path for this resource set - in particular the resolution of AWS::SSM::Parameter::Value<AWS::EC2::Image::Id> parameters against the public SSM parameter namespace and the IAM role / instance-profile and S3 bucket providers - must succeed so the stack reaches CREATE_COMPLETE; where a resource genuinely cannot be created, its stack event must name it.
Traces: ec2__ssm.e2e-trace-ec2-ssh-access-path-lifecycle.

## Evidence
Check ec2__ssm.e2e-trace-ec2-ssh-access-path-lifecycle, verdict [mismatch].

Expected: CreateStack of the ec2-ssh-access template (VPC / IGW / public subnet / route + association / two security groups / S3 bucket / IAM role + instance profile / EC2 instance with an AWS::SSM::Parameter::Value<AWS::EC2::Image::Id> AMI parameter) reaches CREATE_COMPLETE and DescribeStacks returns its Outputs, after which the remaining three phases run.

Actual: AssertionError: [phase 1/4 deploy] stack sim2real-scn-ec2stack-<suffix> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE - read its stack events for the resource that failed. The stack name suffix is a per-run value; the divergence is the terminal ROLLBACK_COMPLETE and the absence of a named failing resource.

## Steps to Reproduce
1. CreateStack with the ec2-ssh-access template above, passing an assets bucket name and an AZ that offers t3.micro, and leaving the InstanceAmi parameter at its /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 SSM-parameter default.
2. Poll DescribeStacks: the emulator settles the stack at ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
3. DescribeStackEvents to see which resource failed - the replay output names none.
4. Re-replay ec2__ssm.e2e-trace-ec2-ssh-access-path-lifecycle to confirm the fix.
