Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 1133122ce4d65be3ccceb6b461bede1fd1cd1087

# The Filters `FindingReasonCodes` vocabulary is the whole 20-value enum, not the 16 options `Filter$values` lists — and the comment above it claims otherwise

_Filed: 2026-12-28T07:39:11Z_
_Operation: GetEC2InstanceRecommendations | Class: validation_

> _Note: this issue was identified against the code base at commit `1133122ce4d65be3ccceb6b461bede1fd1cd1087`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::resource_filter_vocabulary` — the one place that decides which values a `Filters` entry of the EC2-instance / Auto-Scaling-group surface may carry — checks a `FindingReasonCodes` filter against the whole `InstanceRecommendationFindingReasonCode` enum (20 values), although `Filter$values` enumerates exactly 16 options as valid for that filter name. The four GPU codes (`GPUUnderprovisioned`, `GPUOverprovisioned`, `GPUMemoryUnderprovisioned`, `GPUMemoryOverprovisioned`) are therefore admitted and answered HTTP 200 with a selection of nothing, which is precisely the outcome the function's own doc says the check exists to prevent ("A name or a value outside those sets is refused rather than silently matching nothing"). The same shared validator also admits the export job (`ExportEC2InstanceRecommendations` / `ExportAutoScalingGroupRecommendations` pass it as `filter_rejection`), so a job is recorded and written under a filter value the model does not admit.

Two things make this an internal inconsistency as well as a model contradiction:

1. The doc comment directly above the arm states the rule it does NOT apply: it says `FindingReasonCodes` is checked against "the instance reason codes the member documentation lists". The member documentation lists 16; the constant it actually borrows holds 20.
2. The crate elsewhere knows how to DECLARE a deliberate divergence from this same kind of prose: `job_filter_rejection` carries an explicit note that the enum has outgrown the prose and that the enum is the vocabulary. No such note exists here — instead the opposite claim is made.

This is NOT the gap the already-fixed issue `20261204T230340Z-compute-optimizer-getec2instancerecommendations-validation` describes. That issue named only the `Finding` and `RecommendationSourceType` filter names, and the fix narrowed exactly those two by threading `filtered_source_type` through `resource_filter_vocabulary`; `FindingReasonCodes` was left on the whole enum and the (now false) justifying comment was written alongside it.

## Evidence

Smithy model — `Filter$values` (smithy_query query="doc" shape="Filter" member="values"), verbatim: "Specify one of the following options if you specify the `name` parameter as `FindingReasonCodes`:" followed by exactly sixteen options — `CPUOverprovisioned`, `CPUUnderprovisioned`, `MemoryOverprovisioned`, `MemoryUnderprovisioned`, `EBSThroughputOverprovisioned`, `EBSThroughputUnderprovisioned`, `EBSIOPSOverprovisioned`, `EBSIOPSUnderprovisioned`, `NetworkBandwidthOverprovisioned`, `NetworkBandwidthUnderprovisioned`, `NetworkPPSOverprovisioned`, `NetworkPPSUnderprovisioned`, `DiskIOPSOverprovisioned`, `DiskIOPSUnderprovisioned`, `DiskThroughputOverprovisioned`, `DiskThroughputUnderprovisioned`. No GPU option appears.

The enum the code uses instead (smithy_query query="shape" shape="InstanceRecommendationFindingReasonCode") has twenty values, the last four being `GPUUnderprovisioned`, `GPUOverprovisioned`, `GPUMemoryUnderprovisioned`, `GPUMemoryOverprovisioned` — and the generated constant reproduces all twenty:

services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/types/shared_types.rs:424 —
```
pub const INSTANCE_RECOMMENDATION_FINDING_REASON_CODE_VALUES: &[&str] = &["CPUOverprovisioned", ..., "GPUMemoryOverprovisioned", "GPUMemoryUnderprovisioned", "GPUOverprovisioned", "GPUUnderprovisioned", ...];
```

The code, services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:3289-3291 —
```
        FILTER_FINDING_REASON_CODES => Some(Cow::Borrowed(
            INSTANCE_RECOMMENDATION_FINDING_REASON_CODE_VALUES,
        )),
```

The comment immediately above it, src/state.rs:3268-3272 —
```
/// * `InferredWorkloadTypes` and `FindingReasonCodes` are declared once for the whole
///   surface: the `InferredWorkloadType` value set, and the instance reason codes the member
///   documentation lists — `FindingReasonCodes` selects on either reason-code vocabulary this
///   surface declares and the instance one is the superset, so it is what a filter's values
///   are checked against.
```
…against the rule the same function's own header states, src/state.rs:3168-3169: "A name or a value outside those sets is refused rather than silently matching nothing".

The crate's own way of declaring a deliberate divergence from the same kind of prose, src/state.rs:4288-4290 (`job_filter_rejection`) —
```
/// matching nothing. (The member's prose still names only `Ec2Instance` and
/// `AutoScalingGroup` as resource types, which the `ResourceType` enum has since outgrown;
/// the enum is the vocabulary.)
```
No such note accompanies the `FindingReasonCodes` arm; the comment there asserts conformance instead.

Callers that reach it with no further value check:
- src/ops/get_ec2_instance_recommendations.rs:217-221 — `if let Some(reason) = crate::state::ec2_instance_filter_rejection(input.filters.as_deref().unwrap_or_default()) { return Err(invalid_parameter(reason)); }`
- src/ops/get_auto_scaling_group_recommendations.rs:282-286 — `crate::state::auto_scaling_group_filter_rejection(...)`
- src/ops/export_ec2_instance_recommendations.rs:225 and src/ops/export_auto_scaling_group_recommendations.rs:229 — `filter_rejection: crate::state::ec2_instance_filter_rejection` / `..._auto_scaling_group_filter_rejection`

Test coverage: nothing pins the GPU codes as acceptable. tests/all/filter_values_per_surface_on_the_assembled_emulator.rs:1-27 states the rule ("`Filter$values` states its valid values per filter name AND per resource type filtered, which is narrower than the whole enum each name selects on") but its rows cover only `Finding` (`EVERY_FINDING`, :51-56) and `RecommendationSourceType` (`EVERY_SOURCE_TYPE`, :61-78) — `FindingReasonCodes` has no row. tests/all/ec2_instance_recommendations.rs:1180-1186 exercises `FindingReasonCodes` only with `MemoryOverprovisioned` / `MemoryUnderprovisioned`, both documented options, and tests/all/auto_scaling_group_recommendations.rs:633 only with `CPUOverprovisioned`.

## Steps to Reproduce

1. Start the emulator and opt the account in: UpdateEnrollmentStatus with {"status":"Active","includeMemberAccounts":false}.
2. Call GetEC2InstanceRecommendations with {"filters":[{"name":"FindingReasonCodes","values":["GPUOverprovisioned"]}]}. Expected per `Filter$values` ("Specify one of the following options if you specify the name parameter as FindingReasonCodes", a list of sixteen that contains no GPU option): 400 InvalidParameterValueException. Actual: HTTP 200 with instanceRecommendations: [].
3. Repeat with "GPUUnderprovisioned", "GPUMemoryOverprovisioned" and "GPUMemoryUnderprovisioned" — each is accepted the same way.
4. Call GetAutoScalingGroupRecommendations with the same filter — accepted identically, since both readers share crate::state::resource_filter_vocabulary.
5. Create an S3 destination bucket and call ExportEC2InstanceRecommendations with the same `filters` entry: the export job is admitted and recorded under a filter value the model does not admit.
6. Read src/state.rs:3268-3272 beside src/state.rs:3289-3291: the comment says the vocabulary is "the instance reason codes the member documentation lists" (16) while the code borrows INSTANCE_RECOMMENDATION_FINDING_REASON_CODE_VALUES (20, src/ops/types/shared_types.rs:424).
7. Compare with src/state.rs:4288-4290, where the crate explicitly states and justifies the equivalent enum-over-prose choice for `job_filter_rejection` — the note that is absent here.
