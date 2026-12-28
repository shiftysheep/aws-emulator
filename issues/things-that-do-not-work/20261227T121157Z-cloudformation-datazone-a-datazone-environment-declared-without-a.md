Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__datazone.deploy-datazone-glue-data-source-round-trip-then-stack-delete cloudformation__datazone.deploy-datazone-glue-data-source-run-imports-only-filtered-tables cloudformation__datazone.deploy-datazone-glue-data-source-without-manage-access-role-rejected cloudformation__datazone.deploy-datazone-subscription-target-round-trip-update-then-stack-delete cloudformation__datazone.deploy-datazone-subscription-target-unknown-environment-rejected cloudformation__datazone.deploy-datazone-environment-profile-round-trip-and-delete
Issue-Key: cloudformation__datazone.deploy-datazone-glue-data-source-round-trip-then-stack-delete|_environment#11|AssertionError|assert status == "DISABLED", f"role-less environment settled on {status!r}"
Issue-Key: cloudformation__datazone.deploy-datazone-glue-data-source-run-imports-only-filtered-tables|_environment#13|AssertionError|assert status == "DISABLED", f"role-less environment settled on {status!r}"
Issue-Key: cloudformation__datazone.deploy-datazone-glue-data-source-without-manage-access-role-rejected|_environment#11|AssertionError|assert status == "DISABLED", f"role-less environment settled on {status!r}"
Issue-Key: cloudformation__datazone.deploy-datazone-subscription-target-round-trip-update-then-stack-delete|_environment#14|AssertionError|assert status == "DISABLED", f"an environment without a role settled on {status!r}"
Issue-Key: cloudformation__datazone.deploy-datazone-subscription-target-unknown-environment-rejected|_environment#13|AssertionError|assert status == "DISABLED", f"an environment without a role settled on {status!r}"
Issue-Key: cloudformation__datazone.deploy-datazone-environment-profile-round-trip-and-delete|_create_retrying_propagation#6|AssertionError|assert retryable and attempt < attempts, (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.datazone#DataZone
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__datazone: a DataZone Environment declared without a manage-access role settles ACTIVE instead of being refused, and the environment-profile stack rolls back with no failure reason (2 causes)

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
2 net-new root causes in this service, grounded in 6 failing checks.

Cause 1 of 2: DataZone accepts an Environment with no manage-access role and settles it ACTIVE.
AWS: an AWS::DataZone::Environment (or a Glue data source whose environment has no manage-access role) cannot reach ACTIVE — DataZone refuses it and the environment settles in a failed state, so a Glue data source built on it cannot be created and the role-less negative arm is rejected. (recorded behavior only: the replay records only the terminal environment status, so the exact refusal code/message AWS returns is not in the recording.)
Emulator: the role-less environment settles on 'ACTIVE', so the negative arms all pass their setup and then fail the assertion, and the positive data-source round trip is graded against an environment that should never have been usable.
Why: a client gets an ACTIVE DataZone environment with no manage-access role — the environment appears usable and a Glue data source attached to it will fail later with no explanation, where AWS refuses the environment up front.
Fix: the DataZone CreateEnvironment handler's manage-access-role validation and the environment state machine that drives the ACTIVE transition.
Traces: cloudformation__datazone.deploy-datazone-glue-data-source-round-trip-then-stack-delete, cloudformation__datazone.deploy-datazone-glue-data-source-run-imports-only-filtered-tables, cloudformation__datazone.deploy-datazone-glue-data-source-without-manage-access-role-rejected, cloudformation__datazone.deploy-datazone-subscription-target-round-trip-update-then-stack-delete, cloudformation__datazone.deploy-datazone-subscription-target-unknown-environment-rejected

Cause 2 of 2: the environment-profile stack ends ROLLBACK_COMPLETE and CloudFormation reports no failure reason at all.
AWS: a valid AWS::DataZone::Domain + EnvironmentBlueprintConfiguration + EnvironmentProfile stack reaches CREATE_COMPLETE; when a resource does fail, DescribeStackEvents carries a ResourceStatusReason for the CREATE_FAILED row.
Emulator: the stack ends ROLLBACK_COMPLETE on attempt 1 and the failed-events list is empty (`[]`), so a client has no reason string to act on.
Why: a client cannot deploy a DataZone environment profile, and cannot diagnose the rollback because the events carry no reason.
Fix: the AWS::DataZone::EnvironmentProfile resource handler, and CloudFormation's event recording so a CREATE_FAILED row always carries its ResourceStatusReason.
Traces: cloudformation__datazone.deploy-datazone-environment-profile-round-trip-and-delete

## Evidence
deploy-datazone-glue-data-source-without-manage-access-role-rejected (and 4 siblings):
  expected: an environment declared without a manage-access role does not reach ACTIVE
  actual:   AssertionError: role-less environment settled on 'ACTIVE'  /  AssertionError: an environment without a role settled on 'ACTIVE'

deploy-datazone-environment-profile-round-trip-and-delete:
  expected: stack CREATE_COMPLETE
  actual:   AssertionError: stack 'sim2real-dzenvprof-33f570efc799' ended 'ROLLBACK_COMPLETE' on attempt 1: []   (no failure reason recorded)

## Steps to Reproduce
Cause 1: with region us-west-2, CreateStack a template with AWS::DataZone::Domain, EnvironmentBlueprintConfiguration and an AWS::DataZone::Environment that omits the manage-access role; poll GetEnvironment — it reaches ACTIVE instead of a failed state.
Cause 2: CreateStack a template with AWS::DataZone::Domain + EnvironmentBlueprintConfiguration + EnvironmentProfile; the stack ends ROLLBACK_COMPLETE and DescribeStackEvents shows no CREATE_FAILED row carrying a ResourceStatusReason.
