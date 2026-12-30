Issue-Source: trace-sweep-divergence
Issue-Trace: states-describe-state-machine-for-execution-invalid-arn-forms
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: states-describe-state-machine-for-execution-invalid-arn-forms states-start-execution-invalid-arn-forms stepfunctions-foreign-owner-and-empty-arn-reads-across-operations stepfunctions-qualified-arn-forms-cross-refused stepfunctions-foreign-owner-reads-missing-machines-and-qualified-arns stepfunctions-state-machine-version-alias-activity-and-tag-refusals
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|DescribeStateMachineForExecution|4xx->4xx|$.message
Issue-Key: states|StartExecution|4xx->4xx|$.message
Issue-Key: states|DescribeStateMachine|4xx->4xx|$.message
Issue-Key: states|DescribeStateMachineAlias|4xx->4xx|$.message
Issue-Key: states|ListStateMachineVersions|2xx->4xx|$.stateMachineVersions
Issue-Key: states|ListStateMachineVersions|2xx->4xx|status
Issue-Key: states|ListStateMachineAliases|4xx->4xx|$.__type
Issue-Key: states|ListStateMachineAliases|4xx->4xx|$.message
Issue-Key: states|DeleteStateMachineVersion|4xx->4xx|$.message
Issue-Key: states|DeleteStateMachineAlias|4xx->4xx|$.message
Issue-Related: 20261230T021320Z-states-foreign-owner-arn-reads-leak-resource-existence.md
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 056aa3de1da122be19852282d7c52662bbf796be

# states ARN-form refusals use emulator wording and the wrong status

> _Note: this issue was identified against the code base at commit `056aa3de1da122be19852282d7c52662bbf796be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStateMachineForExecution

## Description
The emulator's ARN parser produces its own diagnostic sentences instead of the ones Step Functions emits, misclassifies which ARN defect was found, and in one case refuses an ARN form AWS accepts. Every cause below is a request whose ARN is syntactically parseable but wrong for the operation (wrong AWS service, wrong resource type, empty, missing or carrying a qualifier). AWS words each defect with a specific fixed sentence and carries the offending ARN as the only variable part; the emulator substitutes a generic 'Invalid ARN <field>: <value>, expected <value>' template, or falls through to the Smithy length-constraint message, or rejects outright.

Cause 1 of 8: DescribeStateMachineForExecution with an ARN whose RESOURCE TYPE is wrong for the operation (an `arn:aws:lambda:...:function:...` form). AWS: 400 InvalidDefinition-family error `com.amazonaws.swf.service.v2.model#InvalidArn` with message `Invalid Arn: 'Resource type not valid in this context: <resourceType>'` — fixed text `Invalid Arn: 'Resource type not valid in this context: ` + the resource type taken from the request's ARN + `'`. AWS reports the RESOURCE TYPE defect here. Emulator: same status and `__type`, but message `Invalid Arn: 'Invalid ARN service: lambda, expected states'` — it reports a service-mismatch defect with an emulator-authored template. Why: a client that parses or logs the diagnostic is told the wrong field is at fault. Fix: the shared ARN-validation component the states handlers call, and this operation's choice of which ARN component to report. Traces: states-describe-state-machine-for-execution-invalid-arn-forms#task#4.

Cause 2 of 8: StartExecution with an ARN naming a foreign AWS SERVICE. AWS: 400 `com.amazonaws.swf.service.v2.model#InvalidArn`, message `Invalid Arn: 'Service not valid in this context: <service>'` (fixed text with the ARN's service token substituted). Emulator: `Invalid Arn: 'Invalid ARN service: lambda, expected states'`. Fix: same ARN-validation component. Traces: states-start-execution-invalid-arn-forms#task#4.

Cause 3 of 8: DescribeStateMachine with an EMPTY stateMachineArn. AWS: 400 `com.amazonaws.swf.service.v2.model#InvalidArn` with message `Invalid Arn: 'Invalid ARN prefix: '` — i.e. the ARN parser runs and reports a prefix defect; the trailing value is the (empty) prefix from the request. Emulator: 400 with `__type` `ValidationException` and the generic framework constraint sentence `1 validation error detected: Value '' at 'stateMachineArn' failed to satisfy constraint: Member must have length greater than or equal to 1`. The Smithy model does declare @length(min 1) on Arn, but the recording shows AWS reaches its ARN parser first on this operation, so the modelled length check must not pre-empt it. Why: the error type differs (ValidationException vs InvalidArn), so a client's error-type dispatch takes the wrong branch. Fix: the ordering of constraint validation vs ARN parsing in the DescribeStateMachine handler. Traces: stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#33 (cluster also covers stepfunctions-qualified-arn-forms-cross-refused#task#5).

Cause 4 of 8: DescribeStateMachineAlias given an UNQUALIFIED state-machine ARN. AWS: 400, message `State machine alias ARN must contain an alias qualifier: <arn>` — fixed sentence plus the ARN as supplied. Emulator: `Invalid state machine alias ARN was specified for the resource: <arn>`. Fix: the alias-ARN validation in the DescribeStateMachineAlias handler. Traces: stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#36 (cluster also covers stepfunctions-foreign-owner-reads-missing-machines-and-qualified-arns#task#28, #task#29, stepfunctions-qualified-arn-forms-cross-refused#task#6 and stepfunctions-state-machine-version-alias-activity-and-tag-refusals#task#25).

Cause 5 of 8: ListStateMachineVersions is REFUSED for an ARN form AWS accepts. AWS: 200 with `stateMachineVersions: []` (the member is @required in the model, so an empty list is served, not an error). Emulator: 400, and `stateMachineVersions` absent from the body. Why: a client listing versions of a machine that has none gets an exception instead of an empty page, so version-enumeration loops abort. Fix: the ARN-acceptance predicate in the ListStateMachineVersions handler. Traces: stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#37 (cluster also covers stepfunctions-qualified-arn-forms-cross-refused#task#10, #task#11).

Cause 6 of 8: ListStateMachineAliases given an ALIAS-qualified ARN. AWS: 400 `com.amazonaws.swf.service.v2.model#InvalidArn` with message `Invalid State Machine version ARN was specified for the resource: <arn>`. Emulator: `__type` `ValidationException` with the emulator-authored sentence `'<arn>' is the ARN of a state machine alias, which has no aliases of its own`. Why: both the error type and the sentence differ. Fix: the ARN-qualifier validation in the ListStateMachineAliases handler. Traces: stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#38 (cluster also covers stepfunctions-qualified-arn-forms-cross-refused#task#12).

Cause 7 of 8: DeleteStateMachineVersion given an ALIAS-qualified ARN where a version qualifier is required. AWS: 400 with message `Arn missing version qualifier: <arn>`. Emulator: `Invalid Arn: 'Invalid ARN stateMachine version: <arn>'`. Fix: the version-ARN validation in the DeleteStateMachineVersion handler. Traces: stepfunctions-qualified-arn-forms-cross-refused#task#7.

Cause 8 of 8: DeleteStateMachineAlias given a VERSION-qualified ARN. AWS: 400 with message `State machine alias ARN must contain an alias qualifier: <arn>` (the same fixed sentence as cause 4; Smithy declares InvalidArn, ResourceNotFound, ConflictException and ValidationException for this operation). Emulator: `Invalid state machine alias ARN was specified for the resource: <arn>`. Fix: the alias-ARN validation in the DeleteStateMachineAlias handler. Traces: stepfunctions-qualified-arn-forms-cross-refused#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1; 8 mismatch clusters, service=states, stub_path empty, owned_by empty.

Cause 1 — DescribeStateMachineForExecution, states-describe-state-machine-for-execution-invalid-arn-forms#task#4 (400 -> 400):
  $.message: expected "Invalid Arn: 'Resource type not valid in this context: function'", got "Invalid Arn: 'Invalid ARN service: lambda, expected states'"

Cause 2 — StartExecution, states-start-execution-invalid-arn-forms#task#4 (400 -> 400):
  $.message: expected "Invalid Arn: 'Service not valid in this context: lambda'", got "Invalid Arn: 'Invalid ARN service: lambda, expected states'"

Cause 3 — DescribeStateMachine, stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#33 (400 -> 400):
  $.__type: expected 'com.amazonaws.swf.service.v2.model#InvalidArn', got 'ValidationException'
  $.message: expected "Invalid Arn: 'Invalid ARN prefix: '", got "1 validation error detected: Value '' at 'stateMachineArn' failed to satisfy constraint: Member must have length greater than or equal to 1"  (affected 2 steps)

Cause 4 — DescribeStateMachineAlias, stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#36 (400 -> 400):
  $.message: expected 'State machine alias ARN must contain an alias qualifier: arn:aws:states:us-west-2:000000000000:stateMachine:sim2real-probe-sfn-wire-sm-0a1b2c3d', got 'Invalid state machine alias ARN was specified for the resource: <same arn>'  (affected 5 steps)

Cause 5 — ListStateMachineVersions, stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#37:
  status: expected 200, got 400; $.stateMachineVersions: missing (expected [])  (affected 3 steps)

Cause 6 — ListStateMachineAliases, stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#38 (400 -> 400):
  $.__type: expected 'com.amazonaws.swf.service.v2.model#InvalidArn', got 'ValidationException'
  $.message: expected 'Invalid State Machine version ARN was specified for the resource: <arn>', got "'<arn>' is the ARN of a state machine alias, which has no aliases of its own"  (affected 2 steps)

Cause 7 — DeleteStateMachineVersion, stepfunctions-qualified-arn-forms-cross-refused#task#7 (400 -> 400):
  $.message: expected 'Arn missing version qualifier: <arn>', got "Invalid Arn: 'Invalid ARN stateMachine version: <arn>'"

Cause 8 — DeleteStateMachineAlias, stepfunctions-qualified-arn-forms-cross-refused#task#8 (400 -> 400):
  $.message: expected 'State machine alias ARN must contain an alias qualifier: <arn>', got 'Invalid state machine alias ARN was specified for the resource: <arn>'

Smithy (services/service-com-amazonaws-sfn-awsstepfunctions): ListStateMachineVersions output member stateMachineVersions is @required, errors = InvalidArn, InvalidToken, ValidationException; DeleteStateMachineAlias errors = ConflictException, InvalidArn, ResourceNotFound, ValidationException; Arn has @length(min 1, max 256).

## Steps to Reproduce
1. Clone the repo and boot the emulator from it; run replay_wire_corpus.
2. Replay states-describe-state-machine-for-execution-invalid-arn-forms step task#4 and states-start-execution-invalid-arn-forms step task#4 — both pass an ARN naming another AWS service/resource type and get the emulator's 'Invalid ARN service: lambda, expected states' template.
3. Replay stepfunctions-foreign-owner-and-empty-arn-reads-across-operations steps task#33 (empty ARN), task#36, task#37, task#38.
4. Replay stepfunctions-qualified-arn-forms-cross-refused steps task#7 and task#8 — version/alias qualifiers crossed between the Delete* operations.
5. Compare each response's __type, status and message against the recorded AWS values.
