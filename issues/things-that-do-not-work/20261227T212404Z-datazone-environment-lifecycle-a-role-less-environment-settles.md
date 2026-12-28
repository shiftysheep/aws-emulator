Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-subscription-grant-custom-target-lifecycle
Issue-Step: setup#15
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-subscription-grant-custom-target-lifecycle
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|GetEnvironment|2xx->2xx|$.status
Issue-Key: datazone|GetEnvironment|4xx->2xx|$
Issue-Key: datazone|GetEnvironment|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 33738e0e6aeb698700383e1bf4499f9055f249ae

# datazone environment lifecycle: a role-less environment settles ACTIVE and a deleted environment stays readable

> _Note: this issue was identified against the code base at commit `33738e0e6aeb698700383e1bf4499f9055f249ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEnvironment

## Description
2 net-new datazone wire causes that share ONE fault: the environment record's lifecycle is never driven after creation — GetEnvironment reports an environment as ACTIVE from the moment it is created and keeps reporting it after it has been deleted. Both show up on GetEnvironment polls that never reach their terminal condition. 2 causes.

Cause 1 of 2: an environment with NO environment role associated settles on ACTIVE instead of DISABLED.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models the lifecycle in com.amazonaws.datazone#EnvironmentStatus (ACTIVE, CREATING, UPDATING, DELETING, CREATE_FAILED, UPDATE_FAILED, DELETE_FAILED, VALIDATION_FAILED, SUSPENDED, DISABLED, EXPIRED, DELETED, INACCESSIBLE) and reports it on GetEnvironment (GET /v2/domains/{domainIdentifier}/environments/{identifier}, 200). The model does not state WHICH state a role-less environment settles in, so this is recorded behavior only: the recording shows an environment created from the managed CustomAwsService blueprint with no environment role moving CREATING -> DISABLED and staying DISABLED until AssociateEnvironmentRole supplies the role, which then drives it to ACTIVE.
  Emulator: the fixture's poll of GetEnvironment for status DISABLED never succeeds — after 40 attempts the emulator still reports status 'ACTIVE' (HTTP 200 throughout). The environment is reported usable before it has a role.
  Why: a client that follows the documented sequence — wait for DISABLED, call AssociateEnvironmentRole, then wait for ACTIVE — waits forever, and a client that trusts ACTIVE believes a role-less environment can already host data sources and subscription targets. The DISABLED -> ACTIVE transition AssociateEnvironmentRole exists to drive is unobservable.
  Fix: the post-creation status transition in the CreateEnvironment handler and the environment state machine it writes (an environment with no associated environment role must settle DISABLED; AssociateEnvironmentRole/DisassociateEnvironmentRole must move it to/from ACTIVE as reported by GetEnvironment and ListEnvironments). The open issue 20261227T125547Z-datazone-createenvironment-settles-a-role-less-customawsservice-environment.md records the SAME root cause from the behavioral corpus, but its keys are behavioral check ids and this cluster reports an empty owned_by, so no open issue carries this wire replay key; closing that one should be confirmed against this binding too. The open issue 20261227T121157Z-cloudformation-datazone-a-datazone-environment-declared-without-a.md is the cloudformation__datazone variant and does not cover a direct DataZone API call.
  Traces: datazone-subscription-grant-custom-target-lifecycle#setup#15 (representative, cluster of 1).

Cause 2 of 2: after the environment is deleted, GetEnvironment still answers 200 with the whole ACTIVE record instead of 404 ResourceNotFoundException.
  AWS: Smithy models DeleteEnvironment as DELETE /v2/domains/{domainIdentifier}/environments/{identifier}, success 204, @idempotent, and GetEnvironment carries ResourceNotFoundException (httpError 404) among its errors. The recording shows the teardown polling GetEnvironment after the delete until it answers 404 ResourceNotFoundException — i.e. a deleted environment stops being readable (via DELETING, then gone); the error code is the requirement, the per-run ids in the message are not.
  Emulator: the poll never terminates — after 60 attempts GetEnvironment still answers HTTP 200 with the full environment record, status 'ACTIVE', its lastDeployment reporting deploymentType CREATE / DELETE-less SUCCESSFUL state, and no error code at all. Nothing about the record changes after the delete. The underlying reason is that DeleteEnvironment is still an unimplemented scaffold stub answering HTTP 501 NotImplemented (services/service-com-amazonaws-datazone-datazone/src/ops/delete_environment.rs lines 3-12 still carry the 'SCAFFOLDED, NOT IMPLEMENTED' marker), so no deletion is ever recorded in state; this replay cluster is reported against GetEnvironment with an EMPTY stub_path and an EMPTY owned_by, so it is filed here rather than skipped.
  Why: a client cannot tell a deleted environment from a live one — every read after the delete reports an ACTIVE environment, so cleanup loops that wait for the resource to disappear never finish, and anything that keys on ResourceNotFoundException to confirm deletion concludes the environment still exists. Downstream deletes that depend on the environment being gone (blueprint configuration, project, domain) are either blocked or performed against a record the service believes is live.
  Fix: implement the DeleteEnvironment handler (removing/retiring the environment in state, answering 204) and make the GetEnvironment read answer 404 ResourceNotFoundException once the environment is gone — i.e. the environment state machine's delete path, shared with ListEnvironments.
  Traces: datazone-subscription-grant-custom-target-lifecycle#teardown#36 (cluster of 1).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, 50 fixtures replayed, 818 steps, 708 passed, 89 mismatched, 1 errored, 20 blocked, score 86.6%, 10 divergence clusters; both clusters below report stub_path '' and owned_by [].

Cause 1 — GetEnvironment, fixture datazone-subscription-grant-custom-target-lifecycle, step setup#15 (verdict mismatch, affected_count 1):
  expected_status 200, actual_status 200
  $.status: poll: not in ['DISABLED'] after 40 attempt(s) (got 'ACTIVE')
  divergence_key: service=datazone|GetEnvironment|status=200->200|keys=$.status

Cause 2 — GetEnvironment, fixture datazone-subscription-grant-custom-target-lifecycle, step teardown#36 (verdict mismatch, affected_count 1):
  status: expected 404, got 200
  $: poll: error code None not in ['ResourceNotFoundException'] after 60 attempt(s) — the emulator kept answering the full environment body, including status 'ACTIVE', environmentProfileId '', provider 'Amazon DataZone' and a lastDeployment with deploymentStatus SUCCESSFUL (the ids, names, account, timestamps and the provisioning templateUrl in that body are per-run values; the requirement that fails is the 404 ResourceNotFoundException the read must answer once the environment is deleted).
  divergence_key: service=datazone|GetEnvironment|status=404->200|keys=$,status

Model evidence: smithy_query(shape="EnvironmentStatus") lists DISABLED among the statuses; smithy_query(operation="GetEnvironment,DeleteEnvironment") — GetEnvironment GET .../environments/{identifier} 200 with ResourceNotFoundException (404) modeled, DeleteEnvironment DELETE .../environments/{identifier} 204 @idempotent. Source evidence for cause 2: services/service-com-amazonaws-datazone-datazone/src/ops/delete_environment.rs:3-12 is still the generated scaffold that answers 501 NotImplemented.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: create a V2 DataZone domain (wait AVAILABLE) and a project; ListEnvironmentBlueprints(managed=true) and take 'CustomAwsService'; PutEnvironmentBlueprintConfiguration with enabledRegions and a manageAccessRoleArn; POST /v2/domains/{domainId}/environments for that blueprint WITHOUT associating an environment role; poll GET /v2/domains/{domainId}/environments/{envId} until the status leaves CREATING/UPDATING. Observed: 'ACTIVE' (forever). Expected: 'DISABLED' until AssociateEnvironmentRole, then 'ACTIVE'.
4. Cause 2: DELETE /v2/domains/{domainId}/environments/{envId} (observed: HTTP 501 NotImplemented from the scaffold stub), then poll GET /v2/domains/{domainId}/environments/{envId}. Observed: HTTP 200 with the full ACTIVE environment record, indefinitely. Expected: the delete accepted (204) and the read eventually answering HTTP 404 ResourceNotFoundException.
5. Re-replay both bundled bindings to confirm each cause is closed: datazone-subscription-grant-custom-target-lifecycle#setup#15 and datazone-subscription-grant-custom-target-lifecycle#teardown#36.
