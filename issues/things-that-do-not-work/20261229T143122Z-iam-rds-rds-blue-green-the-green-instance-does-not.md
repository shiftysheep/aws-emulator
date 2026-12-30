Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__rds.blue-green-green-instance-copies-blue-tags-and-tag-scoped-role-reads-it iam__rds.blue-green-switchover-blue-tags-replace-green-tags-for-tag-scoped-role iam__rds.blue-green-switchover-by-role-without-approval-tag-rejected
Issue-Key: iam__rds.blue-green-green-instance-copies-blue-tags-and-tag-scoped-role-reads-it|_poll#37|AssertionError|raise AssertionError(f"{what} not observed within {budget:.0f}s; last {got!r}")
Issue-Key: iam__rds.blue-green-switchover-blue-tags-replace-green-tags-for-tag-scoped-role|_poll#38|AssertionError|raise AssertionError(f"{what} not observed within {budget:.0f}s; last {got!r}")
Issue-Key: iam__rds.blue-green-switchover-by-role-without-approval-tag-rejected|_refusal#40|AssertionError|raise AssertionError("the call was expected to be refused, but it was accepted")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# RDS blue/green: the green instance does not carry the deployment's tags, and switchover ignores a tag-conditioned Deny

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBlueGreenDeployment, SwitchoverBlueGreenDeployment

## Description
Cause 1 of 2: the green instance's tags do not follow the blue instance's as a blue/green deployment is created and switched over.
AWS: recorded behavior only. Creating a blue/green deployment copies the blue instance's tags onto the green instance, and a switchover moves the blue tag set onto the instance that becomes green — a tag-scoped role reading the green instance sees exactly the tags AWS placed there (https://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/blue-green-deployments.html). The tag keys and values come from the blue instance and the request, not from any fixed set.
Emulator: the expected tag state on the green instance is never observed inside the trace's window — the read keeps returning the pre-copy tag map (only the run's own marker tag, and the staged green-only tag where the switchover should have replaced it).
Why: tag-scoped roles and tag-driven automation lose access to, or mis-target, the green instance; cost allocation and policy conditions keyed on tags are wrong after a blue/green operation.
Fix: the blue/green deployment create and switchover paths' tag propagation over RDS instance state.
Traces: iam__rds.blue-green-green-instance-copies-blue-tags-and-tag-scoped-role-reads-it, iam__rds.blue-green-switchover-blue-tags-replace-green-tags-for-tag-scoped-role.

Cause 2 of 2: SwitchoverBlueGreenDeployment is accepted for a role whose grant requires an approval tag.
AWS: recorded behavior only. rds:SwitchoverBlueGreenDeployment is authorized against the deployment's ARN with aws:ResourceTag/* from its tags; a role whose Allow is conditioned on an approval tag the deployment does not carry is refused with AccessDeniedException naming the caller, the action and the deployment ARN, and no switchover happens.
Emulator: the switchover is accepted.
Why: a tag-gated change-control guard over a production switchover does not hold — the most destructive operation in the flow runs unapproved.
Fix: the SwitchoverBlueGreenDeployment handler's authorization step (resource tags in the request context).
Traces: iam__rds.blue-green-switchover-by-role-without-approval-tag-rejected.

## Evidence
Cause 1: "the blue tags on the green instance not observed within 5s; last {'sim2real': '<check>'}" and "the green-only tag on the green instance not observed within 5s; last {'sim2real': '<check>', 'sim2real-green-note': 'staged'}".
Cause 2: 'the call was expected to be refused, but it was accepted'.

## Steps to Reproduce
Cause 1: tag a blue instance, CreateBlueGreenDeployment, then read the green instance's tags; switch over and read them again.
Cause 2: grant rds:SwitchoverBlueGreenDeployment conditioned on aws:ResourceTag/<approval> and call it on a deployment without that tag.
