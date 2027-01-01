Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs.deregistered-container-instance-leaves-its-ec2-instance-running
Issue-Key: ec2__ecs.deregistered-container-instance-leaves-its-ec2-instance-running|run#36|AssertionError|assert states == ["running", "running", "running"], (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 806c094990d1f283e6b86a26d7b0d5dec326a86c

# ec2__ecs: a container instance registers ACTIVE in its cluster while its backing EC2 instance is still in state pending

> _Note: this issue was identified against the code base at commit `806c094990d1f283e6b86a26d7b0d5dec326a86c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterContainerInstance

## Description
Cause 1 of 1: an ECS container instance reaches status ACTIVE before the EC2 instance behind it leaves state 'pending'.
AWS: the ECS agent runs inside the booted guest, so a container instance only appears in the cluster and reports status ACTIVE after its EC2 instance is in state 'running'. Once registered, DeregisterContainerInstance is an ECS-side operation only: it answers the container instance with status INACTIVE, drops it from ListContainerInstances, and leaves the EC2 instance running — three DescribeInstances reads a few seconds apart all report 'running'. (Recorded behavior only; the ECS model binds no ordering trait.)
Emulator: with an ECS-optimized AMI launched into the cluster, DescribeContainerInstances already reports the container instance ACTIVE while DescribeInstances still reports the backing EC2 instance as 'pending' — the first of the three post-deregistration reads comes back 'pending' and only the later reads report 'running'.
Why: a client that uses container-instance registration as its signal that the host is up (to place tasks, to run bootstrap commands, or to assert the host is reachable) acts on an instance that has not finished launching; any read of the EC2 instance taken right after registration sees a state AWS never shows at that point.
Fix: the ECS container-instance registration path — gate registration (and the ACTIVE status) on the backing EC2 instance's state reaching 'running' in the EC2 instance state machine.
Traces: ec2__ecs.deregistered-container-instance-leaves-its-ec2-instance-running.

## Evidence
Replayed behavioral check ec2__ecs.deregistered-container-instance-leaves-its-ec2-instance-running. After the check waited for the container instance to report status ACTIVE for the launched EC2 instance, deregistered it (status INACTIVE, dropped from ListContainerInstances) and then took three DescribeInstances reads two seconds apart, it expected ['running', 'running', 'running'] and got ['pending', 'running', 'running'] — i.e. the instance was still pending at the moment ECS had already reported it ACTIVE and deregistered it. The ECS-side assertions (INACTIVE status, removal from the cluster listing) all passed, so the divergence is the launch-state ordering, not the deregistration itself.

## Steps to Reproduce
1. Create a VPC, subnet and security group, and an ECS cluster.
2. Resolve /aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/image_id and RunInstances a t3.micro into the subnet with the cluster's user data.
3. Poll ListContainerInstances/DescribeContainerInstances until the container instance for that EC2 instance reports status ACTIVE.
4. At that moment call DescribeInstances on the EC2 instance id: AWS reports State.Name 'running'; the emulator reports 'pending'.
5. DeregisterContainerInstance, then read DescribeInstances three times a few seconds apart — AWS returns running/running/running.
