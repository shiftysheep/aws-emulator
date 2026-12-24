Issue-Source: trace-sweep-divergence
Issue-Trace: rds-maintenance-and-account-attributes
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-maintenance-and-account-attributes
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|ApplyPendingMaintenanceAction|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: rds|ApplyPendingMaintenanceAction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|ApplyPendingMaintenanceAction|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: b3ed96a20562afeaec7459f828c0de78c56c8c8f

# RDS ApplyPendingMaintenanceAction unknown-resource ARN answers 404 ResourceNotFoundFault instead of 400 InvalidParameterValue

> _Note: this issue was identified against the code base at commit `b3ed96a20562afeaec7459f828c0de78c56c8c8f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ApplyPendingMaintenanceAction

## Description
Cause 1 of 1: ApplyPendingMaintenanceAction called with a well-formed RDS DB-instance ARN that names a resource which does not exist is refused with the wrong HTTP status, the wrong error code and the wrong message.

AWS: recorded behavior only for the error classification — the Smithy model (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) binds ApplyPendingMaintenanceAction to exactly four errors (InvalidDBClusterGroupStateFault 400, InvalidDBClusterStateFault 400, InvalidDBInstanceStateFault 400, ResourceNotFoundFault httpError 404 / awsQueryError {code: ResourceNotFoundFault, httpResponseCode: 404}) and says nothing about which of them covers an unresolvable ResourceIdentifier. The recorded AWS response for this request class is HTTP 400 with Error.Code `InvalidParameterValue` (a service-common Query-protocol error, not one of the four operation-bound faults) and Error.Message `Unknown resource: <ResourceIdentifier>`. In that message the fixed text is `Unknown resource: ` and the variable part is the ResourceIdentifier value exactly as supplied in the request — the FULL ARN, not the trailing identifier segment and not any literal from one run. Hypothesis: AWS treats an ARN it cannot resolve to an owned resource as a parameter-validation failure on ResourceIdentifier rather than a lookup miss, and reserves ResourceNotFoundFault for identifiers resolved by name.

Emulator: the same request is refused with HTTP 404, Error.Code `ResourceNotFoundFault` and Error.Message `Resource not found: <identifier>`, where the message carries only the final ARN segment instead of the ARN as given. Replay reports `status: expected 400, got 404`, `$.ErrorResponse.Error.Code: value_mismatch (expected 'InvalidParameterValue', got 'ResourceNotFoundFault')` and `$.ErrorResponse.Error.Message: value_mismatch (expected 'Unknown resource: <ResourceIdentifier ARN>', got 'Resource not found: <identifier>')`.

Why: a client branching on the HTTP status or on Error.Code gets the opposite classification from AWS. Code that treats 404/ResourceNotFoundFault as "the resource is gone, skip it" (the common idempotent maintenance-sweep pattern) will silently swallow what AWS reports as a caller/parameter error, while code that validates its ResourceIdentifier construction by catching InvalidParameterValue never fires. Retry and error-taxonomy layers that split 400-validation from 404-not-found route this response down the wrong branch, and the message text differs both in its fixed prefix and in which part of the request it echoes, so any assertion or log-parse on it fails.

Note: open issue 20261222T141603Z-rds-applypendingmaintenanceaction-on-a-nonexistent-resource-arn-returns.md (behavioral corpus, check rds.apply-pending-maintenance-action) asserts the OPPOSITE requirement — that this path must answer 404/ResourceNotFoundFault — and does not carry this fixture's replay key. The recorded wire fixture is the ground truth here: the emulator currently matches that behavioral issue and diverges from the recording. The two must be reconciled, not fixed independently.

Fix: the ApplyPendingMaintenanceAction handler's ResourceIdentifier resolution in services/service-com-amazonaws-rds-amazonrdsv19 — the unresolvable-ARN branch must raise the service-common InvalidParameterValue error (HTTP 400, Error.Code `InvalidParameterValue`, Error.Message `Unknown resource: ` + the ResourceIdentifier string from the request) instead of the operation's ResourceNotFoundFault; ResourceNotFoundFault must stop being this path's outcome.

Traces: rds-maintenance-and-account-attributes#task#3.

## Evidence
Divergence cluster (verdict: mismatch), service `rds`, operation ApplyPendingMaintenanceAction, fixture `rds-maintenance-and-account-attributes`, step `task#3`; affected_count 1 (affected: rds-maintenance-and-account-attributes#task#3). stub_path empty, owned_by empty (net-new).

Expected (recorded AWS):
  HTTP 400
  $.ErrorResponse.Error.Code   = "InvalidParameterValue"
  $.ErrorResponse.Error.Message = "Unknown resource: <ResourceIdentifier>"
    fixed text: "Unknown resource: "
    variable:   the ResourceIdentifier ARN exactly as sent in the request
    (recorded instance of that template: "Unknown resource: arn:aws:rds:us-east-1:000000000000:db:nonexistent-db-probe" — the region, account and identifier are per-run values, not requirements)

Actual (emulator):
  HTTP 404
  $.ErrorResponse.Error.Code   = "ResourceNotFoundFault"
  $.ErrorResponse.Error.Message = "Resource not found: <identifier>"
    (recorded instance: "Resource not found: nonexistent-db-probe" — only the ARN's trailing segment is echoed)

Replay detail verbatim:
  status: expected 400, got 404
  $.ErrorResponse.Error.Code: value_mismatch (expected 'InvalidParameterValue', got 'ResourceNotFoundFault')
  $.ErrorResponse.Error.Message: value_mismatch (expected 'Unknown resource: arn:aws:rds:us-east-1:000000000000:db:nonexistent-db-probe', got 'Resource not found: nonexistent-db-probe')

Smithy citation: ApplyPendingMaintenanceAction input = {ResourceIdentifier, ApplyAction, OptInType} (all required, target String); errors = [InvalidDBClusterGroupStateFault 400, InvalidDBClusterStateFault 400, InvalidDBInstanceStateFault 400, ResourceNotFoundFault httpError 404 / awsQueryError {code: ResourceNotFoundFault, httpResponseCode: 404}]. InvalidParameterValue is a service-common Query error, not bound to this operation; the model does not state which error covers an unresolvable ResourceIdentifier, so the recording governs.

## Steps to Reproduce
1. Boot the emulator and replay wire fixture `rds-maintenance-and-account-attributes`, step `task#3` (trace set simparity-wire-aws-v1).
2. Equivalently, by hand: POST the RDS Query API with Action=ApplyPendingMaintenanceAction, ResourceIdentifier=arn:aws:rds:<region>:<account>:db:<identifier-that-was-never-created>, ApplyAction=system-update, OptInType=immediate.
3. Observe the response status and envelope. AWS answers HTTP 400 with ErrorResponse/Error/Code = InvalidParameterValue and Message = "Unknown resource: " followed by the ResourceIdentifier ARN exactly as sent.
4. The emulator answers HTTP 404 with Code = ResourceNotFoundFault and Message = "Resource not found: " followed by only the ARN's final segment.
