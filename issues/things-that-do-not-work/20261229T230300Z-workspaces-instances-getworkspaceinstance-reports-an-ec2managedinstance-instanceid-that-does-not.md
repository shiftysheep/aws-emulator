Issue-Source: trace-sweep-divergence
Issue-Trace: workspaces-instances-managed-instance-allocated-and-running
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: workspaces-instances-managed-instance-allocated-and-running
Issue-Shape-Id: com.amazonaws.workspacesinstances#EUCMIFrontendAPIService
Issue-Key: workspaces-instances|GetWorkspaceInstance|2xx->2xx|$.EC2ManagedInstance.InstanceId
Issue-Finder-Service: com.amazonaws.workspacesinstances#EUCMIFrontendAPIService
Issue-Trace-Services: com.amazonaws.workspacesinstances#EUCMIFrontendAPIService
Issue-Commit: afb6fc6196a0d180503dc764511c2b496015219c

# GetWorkspaceInstance reports an EC2ManagedInstance.InstanceId that does not match the managed instance established earlier for the same WorkSpace Instance

> _Note: this issue was identified against the code base at commit `afb6fc6196a0d180503dc764511c2b496015219c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkspaceInstance

## Description
One cause (Cause 1 of 1).

AWS: GetWorkspaceInstance returns `EC2ManagedInstance` — Smithy: `EC2ManagedInstance$InstanceId` (target String), documented as "Unique identifier of the managed EC2 instance" on a shape documented as "Represents an EC2 instance managed by WorkSpaces"; GetWorkspaceInstance itself is `@readonly` and "Retrieves detailed information about a specific WorkSpace Instance". A WorkSpace Instance IS one managed EC2 instance, so the id reported for it is the SAME id throughout the instance's lifecycle: the id Amazon EC2 minted for that launch, the id every later read of the same `wsinst-…` reports, and the id `ec2:DescribeInstances` resolves. That is the identity the fixture pins by binding the managed-instance id once and re-asserting it on each later read of the same WorkSpace Instance (the `{{ec2_id}}` binding). The model states nothing further about the value's FORM (free String), so the form itself is recorded behavior only — the requirement here is the correlation, not the literal text of any one run's id.

Emulator: replaying the fixture `workspaces-instances-managed-instance-allocated-and-running`, step `task#9` (GetWorkspaceInstance, HTTP 200 expected and HTTP 200 answered, so status and envelope are right) answers an `$.EC2ManagedInstance.InstanceId` that is NOT the managed-instance id the transcript established earlier for that WorkSpace Instance: the replayer reports `$.EC2ManagedInstance.InstanceId: value_mismatch (expected '{{ec2_id}}', got 'i-0388d468c76b43c18')` — i.e. the fixture's managed-instance binding is still unresolved at the point of comparison and the id served here stands outside it. Nothing else in the step diverges: `ProvisionState`, `WorkspaceInstanceId` and `BillingConfiguration` all agree, so this is a single-member identity defect, not a shape or lifecycle defect. ('i-0388d468c76b43c18' is one run's generated id and is quoted only as the observed value; it is not a requirement — the requirement is that whatever id is minted for the launch is the id reported here and the id EC2 holds.)

Hypothesis (mechanism, not stated by the model or the recording): the WorkSpace Instance record stores the id EC2's RunInstances minted (services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/src/ops/create_workspace_instance.rs PHASE 2/PHASE 3, `launch(...)` then `record.launched(ec2_instance_id, …)`) and GetWorkspaceInstance maps it straight out (src/ops/get_workspace_instance.rs, the `ec2_managed_instance` member), so the id is stable WITHIN this service. The divergence therefore points at the step that is supposed to ESTABLISH the managed-instance id for the rest of the transcript — the earlier read or cross-service lookup the fixture binds `{{ec2_id}}` from — not serving that id the way the recording does, leaving the later read correlated with nothing. A fixer should re-replay the whole fixture and look at the earlier managed-instance-reporting step(s) first (ListWorkspaceInstances' instance summary and the first GetWorkspaceInstance while the instance is still ALLOCATING, where this crate deliberately reports `EC2ManagedInstance` as ABSENT rather than present — get_workspace_instance.rs's "Absent while the launch is still in flight" comment), then at whether the id this service reports is the one Amazon EC2 holds for the same launch.

Why: a client reads `EC2ManagedInstance.InstanceId` precisely to act on the instance behind the WorkSpace Instance — `ec2:DescribeInstances`, `ec2:CreateTags`, monitoring, cost attribution. If the id a later read reports is not the one the WorkSpace Instance's own earlier responses established, the client either addresses an instance that is not the WorkSpace's or finds no instance at all, and any correlation it built between the `wsinst-…` and the `i-…` breaks silently — the call still returns 200, so nothing signals the mismatch.

Fix: the managed-instance identity path of this service — the `EC2ManagedInstance` projection in the GetWorkspaceInstance handler and the same projection wherever else the managed instance is reported (the instance summary), plus the create path's recording of the launched id into the record's `ec2_instance_id`. The reported id must be the id the launch minted, present for every read from the moment the launch is accepted, and identical across GetWorkspaceInstance, the list projection and Amazon EC2.

Traces: fixture `workspaces-instances-managed-instance-allocated-and-running`, step `task#9` (GetWorkspaceInstance) — the only member diverging is `$.EC2ManagedInstance.InstanceId`. No open issue covers this: the open workspaces-instances issue (`workspaces-instances ListInstanceTypes answers 200 with no instance types at all`) is about the instance-type catalogue, not the managed-instance id.

## Evidence
Replay of trace set simparity-wire-aws-v1 (58 steps, 55 passed) reports exactly one unowned divergence:
  service=workspaces-instances | operation=GetWorkspaceInstance | verdict=mismatch
  fixture_id=workspaces-instances-managed-instance-allocated-and-running  step_key=task#9
  expected_status=200, actual_status=200
  detail: $.EC2ManagedInstance.InstanceId: value_mismatch (expected '{{ec2_id}}', got 'i-0388d468c76b43c18')
  divergence_key: service=workspaces-instances|GetWorkspaceInstance|status=200->200|keys=$.EC2ManagedInstance.InstanceId
  affected (1): workspaces-instances-managed-instance-allocated-and-running#task#9
  stub_path: (none)  owned_by: (none)

Expected: the managed-instance id the transcript already established for this WorkSpace Instance (the fixture's `{{ec2_id}}` binding) — the same `i-…` reported by every read of the same `wsinst-…` and resolvable through ec2:DescribeInstances.
Actual: a managed-instance id outside that binding ('i-0388d468c76b43c18' in this run; the literal value is per-run and not itself a requirement).
Status, error code and all other response members are correct (200, no error, ProvisionState/WorkspaceInstanceId/BillingConfiguration agree).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire fixture `workspaces-instances-managed-instance-allocated-and-running` from trace set `simparity-wire-aws-v1` end to end, keeping the fixture's variable bindings (it binds the WorkSpace Instance's managed EC2 instance id as `ec2_id` from the earlier managed-instance-reporting step and re-asserts it later).
3. Observe step `task#9`: GetWorkspaceInstance for the fixture's `wsinst-…` answers HTTP 200, but `$.EC2ManagedInstance.InstanceId` is not the id bound as `ec2_id` — the replayer reports `value_mismatch (expected '{{ec2_id}}', got 'i-0388d468c76b43c18')`.
4. Equivalent check without the harness: CreateWorkspaceInstance, then read the same instance repeatedly (and list it) and compare every reported `EC2ManagedInstance.InstanceId` with each other and with the instance id ec2:DescribeInstances resolves for that launch — all of them must be the one id.
