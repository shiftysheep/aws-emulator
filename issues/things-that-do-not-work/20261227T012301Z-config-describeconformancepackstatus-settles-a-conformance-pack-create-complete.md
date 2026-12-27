Issue-Source: trace-sweep-divergence
Issue-Trace: config-conformance-pack-create-inspect-delete
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-conformance-pack-create-inspect-delete
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|DescribeConformancePackStatus|2xx->2xx|$.ConformancePackStatusDetails[*]
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 970936186917e9b8172a67ed4625bbb34687d6df

# config: DescribeConformancePackStatus settles a conformance pack CREATE_COMPLETE with a synthesized StackArn where AWS settles it CREATE_FAILED with a status reason

> _Note: this issue was identified against the code base at commit `970936186917e9b8172a67ed4625bbb34687d6df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConformancePackStatus

## Description
Cause 1 of 1: the terminal state a custom conformance pack settles into is reported as a success when the recorded deployment failed.

AWS: Smithy model com.amazonaws.configservice#DescribeConformancePackStatus returns ConformancePackStatusDetails (list of ConformancePackStatusDetail). ConformancePackStatusDetail.ConformancePackState is the required enum ConformancePackState with values CREATE_IN_PROGRESS, CREATE_COMPLETE, CREATE_FAILED, UPDATE_IN_PROGRESS, UPDATE_COMPLETE, UPDATE_FAILED, DELETE_IN_PROGRESS, DELETE_FAILED; its documentation states Config sets the state to "CREATE_COMPLETE when a conformance pack has been successfully created in your account" and "CREATE_FAILED when a conformance pack creation failed in your account". ConformancePackStatusReason is documented as "The reason of conformance pack creation failure", and StackArn is the "Amazon Resource Name (ARN) of CloudFormation stack", which per the model note "Custom conformance packs populate this field" — i.e. only where a stack was actually deployed. The recording for this fixture shows AWS answering HTTP 200 with a single ConformancePackStatusDetail whose ConformancePackState is CREATE_FAILED, which carries a non-empty ConformancePackStatusReason and carries NO StackArn member at all, for a pack whose Type is CUSTOM. So on AWS a deployment Config could not perform reaches a terminal FAILED state, names the reason, and publishes no stack ARN.

Emulator: for the same pack at the same point in the sequence the emulator answers HTTP 200 with ConformancePackState='CREATE_COMPLETE', no ConformancePackStatusReason, and a populated StackArn of the form arn:aws:cloudformation:<region>:<account>:stack/awsconfigconforms-<pack-name>-<pack-id>/<uuid>, plus LastUpdateRequestedTime and LastUpdateCompletedTime. The ConformancePackName, ConformancePackId, ConformancePackArn and Type members agree; only the outcome of the deployment diverges. The handler's own contract (services/service-com-amazonaws-configservice-starlingdoveservice/src/ops/describe_conformance_pack_status.rs, module doc: "the state is DERIVED from the clock: a pack is CREATE_IN_PROGRESS until the instant its deployment is due and CREATE_COMPLETE from then on") shows the read path only ever moves a created pack to CREATE_COMPLETE, and the deployment-failure predicates PutConformancePack documents (unusable_config_rule / unusable_rule_evaluator / unusable_remediation / unnameable_conformance_pack_rule / unusable_conformance_pack_delivery_location / the Config-rules quota) did not classify this pack's template as undeployable, so the pack was settled as a completion. Hypothesis: the condition that made this deployment fail on AWS is not among the failure predicates the emulator's deployment evaluates, so the pack is settled CREATE_COMPLETE by default.

Why: DescribeConformancePackStatus is the operation a client polls to learn whether its pack deployed. A client relying on AWS's behavior treats CREATE_COMPLETE as "the pack's AWS::Config::ConfigRule and AWS::Config::RemediationConfiguration resources now exist" and proceeds to read them, evaluate compliance, or gate a pipeline on the pack being live; it treats CREATE_FAILED as the signal to read ConformancePackStatusReason and remediate. Here the emulator inverts that: a failed deployment is reported as a success, so the client never surfaces the failure, never reads a reason, and goes on to query rules and compliance for a pack whose resources were never created. The published StackArn compounds this — a client that follows it to CloudFormation is handed a stack ARN for a stack AWS never created for a failed custom pack, where AWS omits the member entirely.

Fix: the conformance-pack deployment outcome in the config service's state (the ConformancePackEntry deployment settle/state derivation in services/service-com-amazonaws-configservice-starlingdoveservice/src/state.rs, reached from DescribeConformancePackStatus via to_status_detail/state_at and written by the PutConformancePack handler). The deployment must classify this template's undeployable condition as a failure and settle the pack in CREATE_FAILED, carry the ConformancePackStatusReason describing why the deployment failed, and leave StackArn absent (and LastUpdateCompletedTime unset) rather than minting a CloudFormation stack ARN for a stack that was never deployed. The read path must report the stored terminal outcome instead of deriving CREATE_COMPLETE from the clock alone.

Traces: fixture config-conformance-pack-create-inspect-delete, step task#3 (DescribeConformancePackStatus), divergence key service=config|DescribeConformancePackStatus|status=200->200|keys=$.ConformancePackStatusDetails[0]. No existing open issue covers conformance packs (a keyword search for 'ConformancePack' over the open issues returns nothing); the nearest config issues (20261220T001242Z StartResourceEvaluation schema validation, 20261225T003443Z config__sqs read-path) are unrelated to pack deployment state.

## Evidence
Fixture config-conformance-pack-create-inspect-delete, step task#3, operation DescribeConformancePackStatus. Expected HTTP 200, actual HTTP 200; the body diverges at $.ConformancePackStatusDetails[0].

Expected (recorded AWS), ConformancePackStatusDetails[0]:
  ConformancePackName: <pack name from the request>
  ConformancePackId:   <service-minted pack id>
  ConformancePackArn:  arn:aws:config:<region>:<account>:conformance-pack/<pack-name>/<pack-id>
  ConformancePackState: "CREATE_FAILED"
  ConformancePackStatusReason: present (non-empty; value shape-asserted only)
  LastUpdateRequestedTime / LastUpdateCompletedTime: present (shape-asserted only)
  Type: "CUSTOM"
  StackArn: ABSENT

Actual (emulator), ConformancePackStatusDetails[0]:
  ConformancePackName / ConformancePackId / ConformancePackArn / Type: agree with the expectation
  ConformancePackState: "CREATE_COMPLETE"   <-- diverges
  ConformancePackStatusReason: ABSENT        <-- diverges (AWS carries the failure reason)
  StackArn: arn:aws:cloudformation:<region>:<account>:stack/awsconfigconforms-<pack-name>-<pack-id>/<uuid>   <-- diverges (AWS omits it)
  LastUpdateRequestedTime / LastUpdateCompletedTime: present

The fixed text here is the enum token itself: AWS serves the modelled ConformancePackState value "CREATE_FAILED" and the emulator serves "CREATE_COMPLETE". The pack name, pack id, ARNs, stack uuid and the two timestamps are values taken from the request and the emulator's own state/clock and are not part of the requirement; the requirement is the state token, the presence of ConformancePackStatusReason, and the absence of StackArn for a pack whose deployment did not complete.

## Steps to Reproduce
1. Replay the wire corpus against the emulator: replay_wire_corpus().
2. Fixture config-conformance-pack-create-inspect-delete creates a CUSTOM conformance pack with PutConformancePack (a TemplateBody whose deployment AWS could not perform), then inspects it.
3. At step task#3 the fixture calls DescribeConformancePackStatus for that pack name.
4. Observe the response's ConformancePackStatusDetails[0]: the emulator reports ConformancePackState='CREATE_COMPLETE' with a populated StackArn and no ConformancePackStatusReason, where the recorded AWS response reports ConformancePackState='CREATE_FAILED' with a ConformancePackStatusReason and no StackArn.
