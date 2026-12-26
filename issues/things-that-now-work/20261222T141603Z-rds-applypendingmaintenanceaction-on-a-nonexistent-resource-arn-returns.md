Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.apply-pending-maintenance-action
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.apply-pending-maintenance-action|run#14|AssertionError|assert bogus_code == ERR_RESOURCE_NOT_FOUND, f"unexpected error code: {bogus_code!r}"
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 41f66b184b3e95aa5bb279de84932f47c261dcaa

# RDS ApplyPendingMaintenanceAction on a nonexistent resource ARN returns InvalidParameterValue instead of ResourceNotFoundFault (404)

> _Note: this issue was identified against the code base at commit `41f66b184b3e95aa5bb279de84932f47c261dcaa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ApplyPendingMaintenanceAction

## Description
Cause 1 of 1: ApplyPendingMaintenanceAction, called with a well-formed DB-instance ARN that names a resource which does not exist, is refused with the wrong error code — one that is not even modeled on the operation — so a not-found resource is indistinguishable from a malformed request.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19) models ApplyPendingMaintenanceAction with input members ResourceIdentifier, ApplyAction and OptInType (all required, target String) and exactly four errors: InvalidDBClusterGroupStateFault, InvalidDBClusterStateFault, InvalidDBInstanceStateFault and ResourceNotFoundFault. ResourceNotFoundFault is errorKind=client with httpError 404 and awsQueryError code `ResourceNotFoundFault` / httpResponseCode 404. `InvalidParameterValue` is NOT among the operation's modeled errors. When ResourceIdentifier is a syntactically valid RDS ARN (arn:aws:rds:<region>:<account>:db:<identifier>) whose named resource does not exist, AWS refuses the call with HTTP 404 and error code `ResourceNotFoundFault`. The recorded message is `Resource not found: <identifier>` — the fixed text is `Resource not found: ` and the variable part is the resource identifier taken from the final segment of the ResourceIdentifier ARN in the request (not a literal from any one run).

Emulator: the same call is refused with error code `InvalidParameterValue`. The check asserted on the error code and got `InvalidParameterValue` where `ResourceNotFoundFault` is required (AssertionError: unexpected error code: 'InvalidParameterValue'). Because the code is wrong, the check never reached its second assertion on the message, so the `Resource not found: <identifier>` message text is unverified and likely wrong too. Note that the check's positive control passed: the identical call against a real, just-created, available DB instance did NOT come back not-found, so the emulator is not blanket-rejecting every call — it specifically misclassifies the nonexistent-resource case as a parameter-validation failure rather than a lookup miss.

Why: a client that distinguishes a missing resource from a bad request — the normal botocore/SDK pattern of catching rds.exceptions.ResourceNotFoundFault, or branching on Error.Code == 'ResourceNotFoundFault', or retrying only on 4xx-validation — cannot do so. The missing resource surfaces as a parameter error (and, since InvalidParameterValue is unmodeled for this operation, as an error the generated SDK client has no typed exception for at all), so idempotent "apply the action if the resource still exists" logic and maintenance-sweep tooling that tolerates already-deleted resources will instead treat the response as a caller bug and abort. The HTTP status is also wrong: AWS answers 404 for this error, the emulator answers the 400 that InvalidParameterValue carries.

Fix: the ApplyPendingMaintenanceAction handler's resource resolution in services/service-com-amazonaws-rds-amazonrdsv19 — resolving ResourceIdentifier must separate "ARN does not parse / is not an RDS ARN" from "ARN parses but names no existing resource", and the latter must raise ResourceNotFoundFault (404, code `ResourceNotFoundFault`, message `Resource not found: <identifier from the ARN>`) rather than InvalidParameterValue.

Traces: rds.apply-pending-maintenance-action.

## Evidence
Check: rds.apply-pending-maintenance-action (verdict: mismatch), service heading `### rds`.

Request: ApplyPendingMaintenanceAction(ResourceIdentifier="arn:aws:rds:<region>:<account>:db:<identifier-of-a-nonexistent-instance>", ApplyAction="system-update", OptInType="immediate").

Expected (AWS, and per the Smithy model): HTTP 404, Error.Code == "ResourceNotFoundFault", Error.Message == "Resource not found: <identifier>" where <identifier> is the DB identifier taken from the ARN in the request.

Actual (emulator): Error.Code == "InvalidParameterValue" (with that code's 400 status). Assertion that failed:
  check_rds_apply_pending_maintenance_action.py line 62:
  assert bogus_code == ERR_RESOURCE_NOT_FOUND, f"unexpected error code: {bogus_code!r}"
  AssertionError: unexpected error code: 'InvalidParameterValue'
(ERR_RESOURCE_NOT_FOUND = "ResourceNotFoundFault")

Positive control in the same check passed: ApplyPendingMaintenanceAction against the real, available instance's DBInstanceArn did not return ResourceNotFoundFault, confirming the divergence is specific to the nonexistent-resource path and not a blanket refusal.

Message assertion not reached (gated behind the code assertion): expected message `Resource not found: <identifier>`.

Smithy citation: ApplyPendingMaintenanceAction errors = [InvalidDBClusterGroupStateFault, InvalidDBClusterStateFault, InvalidDBInstanceStateFault, ResourceNotFoundFault]; ResourceNotFoundFault httpError 404, awsQueryError {code: ResourceNotFoundFault, httpResponseCode: 404}. InvalidParameterValue is not a modeled error of this operation.

## Steps to Reproduce
1. CreateDBSubnetGroup over the run's subnets, then CreateDBInstance (Engine=mysql, DBInstanceClass=db.t3.micro, AllocatedStorage=20, PubliclyAccessible=false) and poll DescribeDBInstances until DBInstanceStatus == "available".
2. Positive control: call ApplyPendingMaintenanceAction(ResourceIdentifier=<that instance's DBInstanceArn>, ApplyAction="system-update", OptInType="immediate"). It may succeed or be refused for an unrelated reason, but must not return ResourceNotFoundFault. (This currently behaves correctly.)
3. Build a well-formed ARN for an identifier that was never created: arn:aws:rds:<region>:<account>:db:<unused-identifier> (account from STS GetCallerIdentity).
4. Call ApplyPendingMaintenanceAction with that ARN and the same ApplyAction="system-update", OptInType="immediate".
5. Observe the error: the emulator returns code `InvalidParameterValue`; AWS returns HTTP 404 with code `ResourceNotFoundFault` and message `Resource not found: <unused-identifier>`.
