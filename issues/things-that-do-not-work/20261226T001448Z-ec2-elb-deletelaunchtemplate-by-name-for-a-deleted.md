Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elb.launch-template-redelete-rejected-while-its-instance-stays-in-service
Issue-Key: ec2__elb.launch-template-redelete-rejected-while-its-instance-stays-in-service|run#31|AssertionError|assert gone == (
Issue-Finder-Service: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Commit: 3383c250df07b76a841ed504553789546f7ba33f

# ec2__elb: DeleteLaunchTemplate by name for a deleted template answers an emulator-authored not-found message instead of AWS's "The specified launch template, with template name <name>, does not exist."

> _Note: this issue was identified against the code base at commit `3383c250df07b76a841ed504553789546f7ba33f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteLaunchTemplate

## Description
One net-new root cause in the ec2__elb cross-service flow.

Cause 1 of 1: DeleteLaunchTemplate(LaunchTemplateName=<name>) for a launch template that has already been deleted is refused with the right error code but the wrong message text.

AWS: recorded behavior only — Smithy: DeleteLaunchTemplate declares no operation errors (input members LaunchTemplateId, LaunchTemplateName @length 3..128 @pattern ^[a-zA-Z0-9\(\)\.\-/_]+$; output LaunchTemplate). The recording shows the refusal is error code `InvalidLaunchTemplateName.NotFoundException` with the message `The specified launch template, with template name <name>, does not exist.` The fixed text of that message is "The specified launch template, with template name " + <name> + ", does not exist."; the only variable part is <name>, taken verbatim from the request's LaunchTemplateName member. (AWS selects the name-flavoured message because the request identified the template by name; the id-flavoured code InvalidLaunchTemplateId.NotFound is for LaunchTemplateId requests.)

Emulator: returns error code `InvalidLaunchTemplateName.NotFoundException` — the code matches — but with the message `At least one of the launch templates specified in the request does not exist.` That is a fixed, request-independent sentence: it never names the launch template the caller asked about, so no part of it is derived from the request or from state.

Why: an error message is part of the API contract. Clients surface it to operators, assert on it in tests, and parse the template name out of it to report which template is missing. A caller deleting several templates (or retrying a delete during a teardown) cannot tell from the emulator's text *which* name was not found, and any client matching the AWS sentence sees no match at all. The check also stops at this assertion, so the rest of the flow it guards — that deleting the template leaves the instance launched from it InService behind the classic load balancer, that the instance stays `running`, and that its `aws:ec2launchtemplate:id` tag still names the deleted template — is never exercised and its fidelity is unverified.

Fix: the not-found message construction in the DeleteLaunchTemplate handler's lookup/validation path (the name-resolution branch), which must build the message from the requested LaunchTemplateName instead of emitting a constant sentence. The id branch keeps its own code/message.

Related (does NOT cover this check): open issue 20261217T212524Z-ec2-tagging-key-pair-launch-template-and-gateway.md, Cause 10 of 10, describes the same emulator sentence reached from the single-service check ec2.delete-launch-template-removes-all-versions-and-refuses-a-repeat-delete. That issue's replay key does not carry this cross-service check, so the ec2__elb check below is filed here and should be re-replayed alongside it.

Traces: ec2__elb.launch-template-redelete-rejected-while-its-instance-stays-in-service.

## Evidence
Replayed assertion (behavioral suite, service heading `### ec2__elb`):

  check ec2__elb.launch-template-redelete-rejected-while-its-instance-stays-in-service
  File "check_ec2__elb_launch_template_redelete_rejected_while_its_instance_stays_in_service.py", line 215, in run
      assert gone == (
  AssertionError: a second delete of the deleted template by name answered ('InvalidLaunchTemplateName.NotFoundException', 'At least one of the launch templates specified in the request does not exist.')

Expected (AWS, per the recording the check encodes):
  code    = 'InvalidLaunchTemplateName.NotFoundException'
  message = 'The specified launch template, with template name <name>, does not exist.'
            fixed text: "The specified launch template, with template name " ... ", does not exist."
            variable part: <name> = the request's LaunchTemplateName

Actual (emulator):
  code    = 'InvalidLaunchTemplateName.NotFoundException'   (matches)
  message = 'At least one of the launch templates specified in the request does not exist.'
            entirely fixed; contains no value from the request or state

The code is right, so the divergence is solely the message text. Everything after line 215 of the check (three consecutive DescribeInstanceHealth reads of InService, DescribeInstances State.Name == 'running', and the instance's aws:ec2launchtemplate:id tag) was never reached.

## Steps to Reproduce
1. CreateLaunchTemplate(LaunchTemplateName=<name>, LaunchTemplateData={ImageId, InstanceType, SecurityGroupIds}) and note the returned LaunchTemplateId.
2. RunInstances(LaunchTemplate={LaunchTemplateId, Version='$Latest'}, SubnetId=..., MinCount=1, MaxCount=1).
3. ELB CreateLoadBalancer over the same subnet, ConfigureHealthCheck(Target='TCP:22'), RegisterInstancesWithLoadBalancer, and wait for the instance to read InService.
4. DeleteLaunchTemplate(LaunchTemplateId=<the id>) — succeeds and echoes id/name.
5. DeleteLaunchTemplate(LaunchTemplateName=<name>) — the template is gone, so this is refused. Read Error.Code and Error.Message.
   Expected: ('InvalidLaunchTemplateName.NotFoundException', 'The specified launch template, with template name <name>, does not exist.').
   Actual:   ('InvalidLaunchTemplateName.NotFoundException', 'At least one of the launch templates specified in the request does not exist.').
