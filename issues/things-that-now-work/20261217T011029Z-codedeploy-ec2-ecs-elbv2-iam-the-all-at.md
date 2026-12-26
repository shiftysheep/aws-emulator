Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy__ec2__ecs__elbv2__iam.ecs-all-at-once-blue-green-pins-primary-task-set-to-new-revision
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# codedeploy__ec2__ecs__elbv2__iam: the all-at-once ECS blue/green cutover never completes — the check exhausts its budget

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
Cause 1 of 1: a CodeDeploy ECS all-at-once blue/green deployment never reaches a terminal state.
  AWS:      recorded behavior only. A CodeDeploy ECS blue/green deployment with an all-at-once traffic-shift configuration reaches a terminal status (Succeeded) and pins the service's PRIMARY task set to the new task-definition revision, with the production listener forwarding to the new colour's target group.
  Emulator: the check's process outlives its 60 s budget and is killed — the deployment never reaches one of the terminal statuses (Succeeded / Failed / Stopped) the check waits for.
  Why:      an ECS blue/green cutover driven by CodeDeploy cannot be completed or even failed; a caller polling GetDeployment hangs forever and the task set is never pinned to the new revision.
  Fix:      the CodeDeploy ECS deployment state machine and its ELBv2 listener/target-group cutover, plus the ECS task-set PRIMARY transition it drives.
  Traces:   codedeploy__ec2__ecs__elbv2__iam.ecs-all-at-once-blue-green-pins-primary-task-set-to-new-revision

## Evidence
Error: the check timed out: its process outlived its 60s budget and was killed. The check polls GetDeployment for one of {'Succeeded','Failed','Stopped'}; none is reached. Expected: Succeeded, with the PRIMARY task set on the new revision.

## Steps to Reproduce
Create an ECS service with the CODE_DEPLOY deployment controller, a blue and a green target group and a production listener; register a CodeDeploy application/deployment group with an all-at-once traffic-shift configuration; CreateDeployment with a new task-definition revision and poll GetDeployment for a terminal status and DescribeServices for the PRIMARY task set.
