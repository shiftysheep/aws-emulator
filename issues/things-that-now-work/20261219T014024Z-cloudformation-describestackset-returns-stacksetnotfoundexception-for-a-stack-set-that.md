Issue-Source: trace-sweep-divergence
Issue-Trace: create-stack-set-administration-role-arn-length-edges
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-stack-set-administration-role-arn-length-edges
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DescribeStackSet|2xx->4xx|$.DescribeStackSetResponse
Issue-Key: cloudformation|DescribeStackSet|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 788ed120e5574d7a53fa1d8ea5b49a131478576c

# DescribeStackSet returns StackSetNotFoundException for a stack set that exists

> _Note: this issue was identified against the code base at commit `788ed120e5574d7a53fa1d8ea5b49a131478576c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackSet

## Description
One net-new root cause in CloudFormation's stack-set read path.

Cause 1 of 1: DescribeStackSet reports a stack set that was created earlier in the same session as not found.

AWS: Smithy (com.amazonaws.cloudformation#CloudFormation): DescribeStackSet takes a required StackSetName and returns a StackSet in DescribeStackSetResult; its only modeled error is StackSetNotFoundException (errorKind client, httpError 404, awsQueryError code StackSetNotFoundException / 404), which is reserved for a name that names no stack set. For a stack set that exists, AWS answers HTTP 200 with the whole modeled StackSet: StackSetId, StackSetName, StackSetARN, Status ACTIVE, PermissionModel, AdministrationRoleARN, ExecutionRoleName, TemplateBody, ManagedExecution and StackSetDriftDetectionDetails. In the recording the stack set is created once with a legal AdministrationRoleARN (CreateStackSet.AdministrationRoleARN targets RoleARN, @length min 20 max 2048) and is then probed with further CreateStackSet calls whose members sit outside their modeled bounds; each of those is refused with ValidationError (HTTP 400) and — this is the requirement — the refusal does not disturb the stack set that already exists, so the following DescribeStackSet still returns it with HTTP 200.

Emulator: the same DescribeStackSet answers HTTP 404 and no DescribeStackSetResponse body at all — i.e. the modeled StackSetNotFoundException path — for the stack set the fixture created and never deleted. The expected 200 payload is absent in full: DescribeStackSetResult.StackSet with Status 'ACTIVE', PermissionModel 'SELF_MANAGED', ExecutionRoleName 'AWSCloudFormationStackSetExecutionRole', ManagedExecution.Active 'false', the empty Regions/Capabilities/Tags/Parameters/OrganizationalUnitIds collections, the zeroed StackSetDriftDetectionDetails (DriftStatus 'NOT_CHECKED', all four counts '0'), the TemplateBody echoed back verbatim, and the AdministrationRoleARN exactly as supplied on CreateStackSet. In the recorded message/identifier template the fixed parts are the member names and the literal statuses above; the stack-set name, StackSetId, StackSetARN and the IAM role ARN are values taken from the request and the emulator's own state and are never part of the requirement.

Hypothesis: the create succeeded (that step does not diverge on status) and only the read fails, so the stack set is either never committed to state or is committed under a key the read path cannot resolve. The likeliest trigger is a CreateStackSet that is refused for a constraint violation after the handler has already touched the entry for that name — i.e. the entry is written (or removed) before validation runs, so a later refused create evicts the stack set an earlier accepted create stored.

Why: a client that creates a stack set and then reads it back — the normal CreateStackSet/DescribeStackSet handshake every SDK waiter and every IaC tool performs — is told the stack set does not exist. StackSetNotFoundException is a terminal, non-retryable answer, so the client either aborts or tries to create the stack set again; every downstream call keyed on that name (CreateStackInstances, UpdateStackSet, DetectStackSetDrift, DeleteStackSet) fails the same way, and the resource is leaked because nothing can address it.

Fix: the stack-set store and the DescribeStackSet read path in the CloudFormation service crate — commit the stack set once CreateStackSet returns success, resolve it by StackSetName on read, and make CreateStackSet validate its input BEFORE mutating any state so a refused create cannot evict or overwrite an existing entry. Only when no entry resolves may DescribeStackSet raise StackSetNotFoundException (404).

Traces: create-stack-set-administration-role-arn-length-edges#task#7.

Related but NOT covering this: the open issues 20261211T220131Z-cloudformation-stackset-constraint-violation-messages-truncate-the-offending.md (which owns the truncated ValidationError message of task#3 in this same fixture) and 20261209T114523Z-cloudformation-stackset-and-stack-read-paths-omit-modeled-output.md (which owns stack-set reads that answer 200 with members missing). Neither covers a stack-set read that answers 404 for a stack set that exists.

## Evidence
Replay of fixture create-stack-set-administration-role-arn-length-edges, step task#7 (operation DescribeStackSet, service cloudformation, verdict mismatch):

  status: expected 200, got 404
  $.DescribeStackSetResponse: missing

Expected (recorded AWS response, HTTP 200):
  DescribeStackSetResponse.DescribeStackSetResult.StackSet = {
    StackSetName: <the name created earlier in the fixture>,
    StackSetId: <generated>, StackSetARN: arn:aws:cloudformation:<region>:<account>:stackset/<stack-set-id>,
    Status: 'ACTIVE', PermissionModel: 'SELF_MANAGED',
    AdministrationRoleARN: <the ARN supplied on CreateStackSet>,
    ExecutionRoleName: 'AWSCloudFormationStackSetExecutionRole',
    ManagedExecution: {Active: 'false'},
    Regions: '', Capabilities: '', Tags: '', Parameters: '', OrganizationalUnitIds: '',
    StackSetDriftDetectionDetails: {DriftStatus: 'NOT_CHECKED', TotalStackInstancesCount: '0',
      DriftedStackInstancesCount: '0', InSyncStackInstancesCount: '0',
      FailedStackInstancesCount: '0', InProgressStackInstancesCount: '0'},
    TemplateBody: <the body supplied on CreateStackSet, echoed verbatim>
  }
  ResponseMetadata.RequestId: <per-run value, not asserted>

Actual (emulator): HTTP 404 with no DescribeStackSetResponse element — the modeled StackSetNotFoundException (httpError 404) path.

The stack-set name, stack-set id, ARNs, account id, region and request id above are per-run values; the HTTP status, the presence of every listed member and the literal values 'ACTIVE', 'SELF_MANAGED', 'AWSCloudFormationStackSetExecutionRole', 'false' and 'NOT_CHECKED' are the requirement. No divergence was reported for any CreateStackSet step of this fixture on status, so the create was accepted and only the read fails.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture create-stack-set-administration-role-arn-length-edges and watch step task#7.

Equivalently, by hand against the emulator's CloudFormation endpoint:
1. CreateStackSet with StackSetName=<name>, a minimal TemplateBody, PermissionModel=SELF_MANAGED and a legal AdministrationRoleARN (arn:aws:iam::<account>:role/<role>, 20..2048 characters) -> succeeds, returns a StackSetId.
2. Issue further CreateStackSet calls that probe the AdministrationRoleARN length bounds (shorter than 20 / longer than 2048 characters) and other member constraints -> each is refused with ValidationError (HTTP 400).
3. DescribeStackSet with StackSetName=<name> from step 1.
   Expected: HTTP 200 with DescribeStackSetResult.StackSet, Status ACTIVE and the AdministrationRoleARN from step 1.
   Actual: HTTP 404, StackSetNotFoundException, no DescribeStackSetResponse body.
