Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-get-control
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-get-control
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Aliases
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Arn
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Behavior
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.CreateTime
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Description
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.GovernedProviders
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.GovernedResources
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Implementation
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Name
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.ParameterRequirementSummary
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Parameters
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.RegionConfiguration
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Severity
Issue-Key: controlcatalog|GetControl|2xx->4xx|status
Issue-Key: controlcatalog|GetControl|2xx->2xx|$.RegionConfiguration.DeployableRegions[*]
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: 7d142652c65ff666f1aace7f715a2920c55f414e

# controlcatalog GetControl serves a catalog that omits published controls and over-broad DeployableRegions

> _Note: this issue was identified against the code base at commit `7d142652c65ff666f1aace7f715a2920c55f414e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetControl

## Description
Two net-new causes in controlcatalog's GetControl read path. Both come from the control records the service's seeded catalog holds (`src/state.rs`), which GetControl reads through `state.resolve_control` — so they are one fault with two faces: the catalog does not carry the published Control Catalog estate, and the records it does carry do not carry the control's own region scope. A fixer must close BOTH before submitting.

Cause 1 of 2: GetControl answers ResourceNotFoundException 404 for published controls the catalog should hold.
  AWS: Smithy: GetControl input ControlArn (required, @length 34..2048, pattern ^arn:(aws(?:[-a-z]*)?):(controlcatalog|controltower):[a-zA-Z0-9-]*::control/[0-9a-zA-Z_\-]+$); output Arn/Name/Description/Behavior/RegionConfiguration required, plus Aliases, Severity, Implementation, ParameterRequirementSummary, Parameters, CreateTime, GovernedResources, GovernedProviders. The operation's own doc: "Returns details about a specific control, most notably a list of Amazon Web Services Regions where this control is supported." A control that exists in the Control Catalog is answered HTTP 200 with that record; ResourceNotFoundException (httpError 404) is modeled only for an ARN the catalog holds no control for. Recorded behavior: the fixture addresses well-formed controlcatalog control ARNs (e.g. .../control/55i15zi1ernedla1x1ymgz3gb, the DYNAMODB_AUTOSCALING_ENABLED detective control) and AWS answers 200 with the full record — Behavior DETECTIVE, Implementation {Type: AWS::Config::ConfigRule, Identifier: DYNAMODB_AUTOSCALING_ENABLED}, ParameterRequirementSummary OPTIONAL, the control's Parameters list, Aliases, GovernedProviders [AWS], GovernedResources, CreateTime and RegionConfiguration.
  Emulator: answers HTTP 404 ResourceNotFoundException for 14 of the 15 control ARNs the fixture addresses, with every modeled output member absent (Aliases, Arn, Behavior, CreateTime, Description, GovernedProviders, GovernedResources, Implementation, Name, ParameterRequirementSummary, Parameters, RegionConfiguration, Severity all missing). The handler's lookup (`src/ops/get_control.rs`, the `state.resolve_control(&input.control_arn)` else-branch) is reached because the seeded catalog has no record under those ARNs — i.e. the refusal is a catalog-coverage gap, not a lookup bug. The 404's fixed sentence is the service's single CONTROL_NOT_FOUND_MESSAGE and is correct FOR a genuinely absent control; what is wrong is that these controls are absent.
  Why: a client that resolves a control ARN from ListControls/ListControlMappings, or from a Control Tower enabled-control record, and then calls GetControl to read the control's behavior, implementation, parameters and deployable regions gets a 404 and concludes the control does not exist. Control-governance tooling that enumerates and then describes controls therefore sees an empty or broken catalog, and conditional logic keyed on Behavior/Implementation/Parameters never runs.
  Fix: the seeded control catalog in the controlcatalog crate's state (`src/state.rs`) must carry the published control records GetControl is addressed with, with every modeled member populated; `src/ops/get_control.rs` itself needs no change beyond having records to resolve. This is the GetControl counterpart of the open issue 20261220T134920Z-controlcatalog-list-apis-serve-a-catalog-with-published.md, which covers the LIST APIs only and does not cover GetControl's 404.
  Traces: controlcatalog-catalog-get-control#task#6 (representative; cluster also covers task#7-task#15 and task#17-task#20, 14 steps).

Cause 2 of 2: for the one control the catalog does hold, RegionConfiguration.DeployableRegions is a generic all-Regions list instead of that control's own deployable set.
  AWS: Smithy: GetControl output RegionConfiguration is required; the operation doc states that a control whose Scope is REGIONAL "return[s] a value for the DeployableRegions field" — the Regions where THAT control is supported. The set is per-control, not a service-wide constant. Recorded behavior: for the control addressed at this step AWS answers 200 with DeployableRegions beginning ap-east-1, ap-east-2, ap-northeast-1, ap-northeast-2, ap-south-1, ap-south-2, ap-southeast-1..ap-southeast-5, ap-southeast-7, ca-central-1, ca-west-1, eu-central-1, eu-north-1, eu-west-1, eu-west-2, eu-west-3 — notably WITHOUT af-south-1, ap-northeast-3, ap-southeast-6 or eu-central-2.
  Emulator: answers 200 but with a strictly broader list that starts af-south-1, ap-east-1, ap-east-2, ap-northeast-1, ap-northeast-2, ap-northeast-3, ap-south-1, ap-south-2, ap-southeast-1..ap-southeast-7, ca-central-1, ca-west-1, eu-central-1, eu-central-2, ... — the same broad roster it serves for every control, so each element of the list is shifted and 34 array positions compare unequal (e.g. DeployableRegions[0] expected 'ap-east-1', got 'af-south-1'; [5] expected 'ap-south-2', got 'ap-northeast-3'; [13] expected 'ca-west-1', got 'ap-southeast-6').
  Why: DeployableRegions is exactly what a caller reads to decide where a control may be enabled. A superset makes a client attempt to enable the control in a Region the control is not supported in, which fails at Control Tower enablement time rather than being filtered out up front; a landing-zone planner that diffs supported Regions against its own Region set silently plans unsupported deployments.
  Fix: the per-control RegionConfiguration.deployable_regions stored in the seeded catalog (`src/state.rs`) must be that control's own supported-Region set rather than a shared global roster; `src/ops/get_control.rs` already gates the member correctly on Scope == GLOBAL and needs no change.
  Traces: controlcatalog-catalog-get-control#task#16.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the built emulator (emulator_up true, bootstrap_signal false).

Cause 1 — fixture controlcatalog-catalog-get-control, step task#6 (cluster of 14: task#6..task#15, task#17..task#20), operation GetControl:
  expected status 200, actual status 404.
  detail: "status: expected 200, got 404; $.Aliases: missing (expected ['CONFIG.DYNAMODB.DT.10'], got None); $.Arn: missing (expected 'arn:aws:controlcatalog:::control/55i15zi1ernedla1x1ymgz3gb', got None); $.Behavior: missing (expected 'DETECTIVE', got None); $.CreateTime: missing (expected 1779840000.0, got None); $.Description: missing (expected 'Checks if Amazon DynamoDB tables or global secondary indexes can process read/write capacity using on-demand mode or provisioned mode with auto scaling enabled. The rule is NON_COMPLIANT if either mode is used without auto scaling enabled', got None); $.GovernedProviders: missing (expected ['AWS'], got None); $.GovernedResources: missing (expected ['AWS::DynamoDB::Table'], got None); $.Implementation: missing (expected {'Identifier': 'DYNAMODB_AUTOSCALING_ENABLED', 'Type': 'AWS::Config::ConfigRule'}, got None); $.Name: missing; $.ParameterRequirementSummary: missing (expected 'OPTIONAL', got None); $.Parameters: missing (expected six OPTIONAL capacity/utilization parameters, got None); $.RegionConfiguration: missing; $.Severity: missing".
  Status/error-code requirement: HTTP 200 with the control record. The 404 ResourceNotFoundException the emulator returns carries the crate's one fixed not-found sentence (CONTROL_NOT_FOUND_MESSAGE) with no variable part — that wording is only correct for an ARN the catalog genuinely holds no control for, which is not this case.

Cause 2 — fixture controlcatalog-catalog-get-control, step task#16, operation GetControl:
  expected status 200, actual status 200; 34 DeployableRegions positions mismatch.
  detail (first rows): "$.RegionConfiguration.DeployableRegions[0]: value_mismatch (expected 'ap-east-1', got 'af-south-1'); [1]: expected 'ap-east-2', got 'ap-east-1'; [4]: expected 'ap-south-1', got 'ap-northeast-2'; [5]: expected 'ap-south-2', got 'ap-northeast-3'; [11]: expected 'ap-southeast-7', got 'ap-southeast-4'; [13]: expected 'ca-west-1', got 'ap-southeast-6'; [17]: expected 'eu-west-2', got 'eu-central-1'; [18]: expected 'eu-west-3', got 'eu-central-2'" — i.e. the actual list is the broad roster, offset by the extra Regions it inserts.

Not an environment artifact: no host, port, request id, generated id or clock value is involved — the diverging values are a modeled status code and the contents of modeled catalog members.

## Steps to Reproduce
1. Boot the emulator from this checkout (/__admin/health answers 200; the data listener accepts).
2. Replay fixture controlcatalog-catalog-get-control from trace set simparity-wire-aws-v1.
3. Cause 1 — step task#6: POST /get-control with ControlArn "arn:aws:controlcatalog:::control/55i15zi1ernedla1x1ymgz3gb". AWS answers 200 with the full control record; the emulator answers 404 ResourceNotFoundException with no output members. The same happens for the 13 other control ARNs addressed at task#7-task#15 and task#17-task#20.
4. Cause 2 — step task#16: POST /get-control for the one control the catalog does hold. The response is 200, but compare RegionConfiguration.DeployableRegions against the recording: the emulator's list is the service-wide roster (it includes af-south-1, ap-northeast-3, ap-southeast-6 and eu-central-2, which the control does not support), so every element from index 0 on is shifted and 34 positions compare unequal.
