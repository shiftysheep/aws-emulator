Issue-Source: trace-sweep-divergence
Issue-Trace: config-conformance-pack-create-inspect-delete
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-conformance-pack-create-inspect-delete
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|DescribeConformancePackStatus|2xx->2xx|$.ConformancePackStatusDetails[*]
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 333dca340d439d1f92a18d46972993dd69b52624

# config: DescribeConformancePackStatus reports CREATE_COMPLETE for a conformance pack whose deployment failed

> _Note: this issue was identified against the code base at commit `333dca340d439d1f92a18d46972993dd69b52624`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConformancePackStatus

## Description
Cause 1 of 1: the conformance-pack deployment state machine has no failure state — a pack created by PutConformancePack is reported as successfully deployed unconditionally, with a synthesized CloudFormation stack ARN and no status reason.

AWS: Smithy ConformancePackStatusDetail.ConformancePackState (required, enum ConformancePackState with values CREATE_IN_PROGRESS, CREATE_COMPLETE, CREATE_FAILED, UPDATE_IN_PROGRESS, UPDATE_COMPLETE, UPDATE_FAILED, DELETE_IN_PROGRESS, DELETE_FAILED) is documented as 'CREATE_COMPLETE when a conformance pack has been successfully created in your account' and 'CREATE_FAILED when a conformance pack creation failed in your account'. ConformancePackStatusDetail.ConformancePackStatusReason is documented as 'The reason of conformance pack creation failure' and is therefore populated exactly in the failure states. ConformancePackStatusDetail.StackArn is documented 'Amazon Resource Name (ARN) of CloudFormation stack' with the note 'Custom conformance packs populate this field. Managed conformance packs leave it empty' — i.e. it names the stack that actually exists behind the pack. In the recording, DescribeConformancePackStatus answers HTTP 200 for the just-created CUSTOM pack with ConformancePackState = 'CREATE_FAILED', a populated ConformancePackStatusReason, and NO StackArn member, so AWS deployed the pack's template, the deployment did not succeed, and the status row reflects that outcome and carries the reason text. The requirement is the general one: the reported state is the pack's real deployment outcome, the reason member is present whenever that outcome is a failure, and StackArn is present only where a stack backs the pack (its literal ARN, stack id and timestamps are per-environment values, not part of the requirement).

Emulator: DescribeConformancePackStatus answers HTTP 200 but the row for the same pack carries ConformancePackState = 'CREATE_COMPLETE', omits ConformancePackStatusReason entirely, and adds a StackArn of the form arn:aws:cloudformation:<region>:<account>:stack/awsconfigconforms-<pack-name>-<pack-id>/<uuid>. The identity members (ConformancePackName, ConformancePackId, ConformancePackArn, Type=CUSTOM) match; only the deployment outcome diverges. The state is produced the same way for every pack, so CREATE_FAILED, UPDATE_FAILED and DELETE_FAILED are states this emulator can never report and ConformancePackStatusReason is a member it never serves.

Why: a client that puts a conformance pack and then polls DescribeConformancePackStatus until the state leaves CREATE_IN_PROGRESS, branching on CREATE_FAILED to read ConformancePackStatusReason and surface or retry the failure, takes the success branch against the emulator for a pack AWS did not deploy. The failure-handling path of any conformance-pack deployer — console flows, CI gates, Terraform/CloudFormation wrappers — is dead code against this emulator, and tests that assert a bad pack template fails will pass wrongly. Clients that then describe the StackArn against CloudFormation chase a stack that is reported only here.

Fix: the conformance-pack state in the config service's store, and the status projection read by the DescribeConformancePackStatus handler. PutConformancePack must record a deployment outcome rather than assume success, the handler must project CREATE_FAILED with a populated ConformancePackStatusReason for a pack whose deployment did not succeed, and StackArn must be emitted only when a stack actually backs the pack.

Traces: config-conformance-pack-create-inspect-delete#task#3 (DescribeConformancePackStatus, expected 200/CREATE_FAILED, got 200/CREATE_COMPLETE). No open issue owns this replay key; the nearest open config issues (20261218T200539Z-config-3-net-new-causes-remediation-lookups-refuse.md and 20261216T214057Z-config-aggregator-reads-and-remediation-failure-lists-are-served.md) cover aggregate/remediation reads, not conformance-pack deployment state.

## Evidence
Fixture config-conformance-pack-create-inspect-delete, step task#3, operation DescribeConformancePackStatus.

Expected (recorded AWS, HTTP 200), $.ConformancePackStatusDetails[0]:
  ConformancePackName: sim2real-probe-config-cfpack-7ca2ab66
  ConformancePackId: conformance-pack-bft1rn7se
  ConformancePackArn: arn:aws:config:us-west-2:000000000000:conformance-pack/sim2real-probe-config-cfpack-7ca2ab66/conformance-pack-bft1rn7se
  ConformancePackState: CREATE_FAILED
  ConformancePackStatusReason: <present, text not asserted>
  LastUpdateRequestedTime / LastUpdateCompletedTime: <present, value not asserted>
  Type: CUSTOM
  (no StackArn member)

Actual (emulator, HTTP 200), same element:
  ConformancePackState: CREATE_COMPLETE
  StackArn: arn:aws:cloudformation:us-west-2:000000000000:stack/awsconfigconforms-sim2real-probe-config-cfpack-7ca2ab66-conformance-pack-bft1rn7se/d19df5c9-8371-4110-a22f-059e531a3e6e
  ConformancePackStatusReason: absent
  (identity members and Type match)

Diverging members: ConformancePackState (CREATE_COMPLETE instead of CREATE_FAILED), ConformancePackStatusReason (absent instead of present), StackArn (present instead of absent). HTTP status matches at 200; there is no error code involved. The names, ids, ARNs, stack uuid and timestamps above are per-environment values shown only to locate the record.

Model citations: Smithy ConformancePackStatusDetail.ConformancePackState (@required, enum ConformancePackState) doc 'CREATE_FAILED when a conformance pack creation failed in your account'; ConformancePackStatusDetail.ConformancePackStatusReason (@length 0..2000) doc 'The reason of conformance pack creation failure'; ConformancePackStatusDetail.StackArn note 'Custom conformance packs populate this field. Managed conformance packs leave it empty'.

## Steps to Reproduce
1. Replay fixture config-conformance-pack-create-inspect-delete against the emulator (replay_wire_corpus).
2. The fixture creates a CUSTOM conformance pack with PutConformancePack, then calls DescribeConformancePackStatus for that pack name at step task#3.
3. Inspect $.ConformancePackStatusDetails[0] of the task#3 response: the emulator reports ConformancePackState 'CREATE_COMPLETE' with a StackArn and no ConformancePackStatusReason, where the recording has 'CREATE_FAILED' with a ConformancePackStatusReason and no StackArn.
4. Equivalent by hand: PutConformancePack with a custom template, then DescribeConformancePackStatus with ConformancePackNames=[<that name>] — the emulator never reports any *_FAILED state for any pack and never populates ConformancePackStatusReason.
