Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-describe-algorithm-name-pattern-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-describe-algorithm-name-pattern-edge sagemaker-describe-feature-group-length-edges sagemaker-describe-pipeline-name-and-alias-length-edge sagemaker-model-package-group-delete-name-length-bound sagemaker-model-package-group-delete-name-pattern-bound sagemaker-model-package-group-describe-name-length-bound sagemaker-model-package-group-describe-name-pattern-bound sagemaker-hub-name-and-description-pattern-edges sagemaker-capacity-reservations-list-filter-bounds
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeAlgorithm|4xx->4xx|$.message
Issue-Key: sagemaker|DescribeFeatureGroup|4xx->4xx|$.Message
Issue-Key: sagemaker|DescribeFeatureGroup|4xx->4xx|$.__type
Issue-Key: sagemaker|DescribePipeline|4xx->4xx|$.__type
Issue-Key: sagemaker|DeleteModelPackageGroup|4xx->4xx|$.message
Issue-Key: sagemaker|DescribeModelPackageGroup|4xx->4xx|$.message
Issue-Key: sagemaker|CreateHub|4xx->4xx|$.__type
Issue-Key: sagemaker|ListCapacityReservations|4xx->4xx|$.message
Issue-Related: 20261217T032737Z-sagemaker-validation-messages-elide-the-offending-value-instead.md
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: e5052b3ec8230b5fd4eda6ed9ea38a201c87c22a

# SageMaker name and ARN constraint checks are skipped or mis-ordered against resource lookup

> _Note: this issue was identified against the code base at commit `e5052b3ec8230b5fd4eda6ed9ea38a201c87c22a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlgorithm

## Description
7 net-new causes, one shared fault: the emulator decides WHETHER a request is well formed in the wrong place. For name/ARN inputs it resolves the supplied string into an ARN and does a store lookup first, so a value that violates the member's modeled @pattern/@length comes back as a not-found instead of AWS's ValidationException; in one case it does the inverse and validates where AWS looks up; in two more it checks a uniqueness conflict, or renders a list-member constraint, before/differently from AWS's own ordering. Every cause diverges in the error code and/or the error message while the status stays 400. Shared fix direction: input-constraint validation must run to completion, in the modeled member order, BEFORE any state lookup or conflict check, and must render AWS's wording for the refusal it produces. Related open issues that do NOT carry these replay keys and do not cover them: 20261216T194000Z-sagemaker-lineage-and-algorithm-lookups-mis-answer-createinferencerouter.md and 20261210T034307Z-sagemaker-create-time-refusal-messages-use-emulator-wording.md.

Cause 1 of 7: DescribeAlgorithm resolves a pattern-invalid AlgorithmName instead of refusing it.
AWS: Smithy: DescribeAlgorithm.AlgorithmName targets ArnOrName with @length min 1 max 170 and @pattern ^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:[a-z\-]*\/)?([a-zA-Z0-9]([a-zA-Z0-9-]){0,62})(?<!-)$. A name with a trailing '-' fails the negative lookbehind, so AWS answers 400 ValidationException "1 validation error detected: Value '<algorithmName>' at 'algorithmName' failed to satisfy constraint: Member must satisfy regular expression pattern: <that pattern>" - fixed text as quoted, with the value taken from the request and the pattern taken from the model.
Emulator: 400 with "Algorithm <algorithmArn> does not exist." - it built an algorithm ARN from the malformed name and reported the store miss.
Why: a client branching on the error type retries or creates the algorithm instead of correcting its input, and never learns which member was malformed.
Fix: DescribeAlgorithm's input validation, ahead of the algorithm lookup in its handler.
Traces: sagemaker-describe-algorithm-name-pattern-edge#task#1 (same cluster: #task#2).

Cause 2 of 7: DescribeFeatureGroup refuses ValidationException where AWS answers ResourceNotFound.
AWS: Smithy: DescribeFeatureGroup.FeatureGroupName targets FeatureGroupNameOrArn @length min 1 max 256, NextToken @length min 0 max 8192, and the operation models error ResourceNotFound (httpError 400). For a well-formed but unknown feature-group name AWS answers 400 with __type 'ResourceNotFound' and Message "Resource Not Found: Amazon SageMaker can't find a FeatureGroup with name <featureGroupName>" - fixed text as quoted with the name taken from the request.
Emulator: 400 with __type 'ValidationException' and no $.Message at all.
Why: the client sees a malformed-input error for an input AWS accepts, and gets no message to log.
Fix: DescribeFeatureGroup's input validation / handler - the name must pass validation and fall through to the ResourceNotFound path.
Traces: sagemaker-describe-feature-group-length-edges#task#1.

Cause 3 of 7: DescribePipeline reports not-found for an unconstructable ARN.
AWS: Smithy: DescribePipeline.PipelineName targets PipelineNameOrArn @length min 1 max 2048 @pattern ^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:([0-9]{12}|aws):pipeline/.*)?([a-zA-Z0-9](-*[a-zA-Z0-9]){0,255})$. Given an ARN-form value with an empty region segment, AWS answers 400 ValidationException with message "Unable to construct ARN given <the supplied value>" - 'Unable to construct ARN given ' is the fixed text, the value comes from the request.
Emulator: 400 with __type 'ResourceNotFound' and a not-found message.
Why: the error code and wording both differ, so a client cannot distinguish 'your ARN is malformed' from 'the pipeline is gone'.
Fix: DescribePipeline's ARN parsing/validation, which must refuse before the pipeline lookup.
Traces: sagemaker-describe-pipeline-name-and-alias-length-edge#task#2.

Cause 4 of 7: DeleteModelPackageGroup accepts an ARN whose resource type is not model-package-group.
AWS: Smithy: DeleteModelPackageGroup.ModelPackageGroupName targets ArnOrName @length min 1 max 170 @pattern ^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:[a-z\-]*\/)?([a-zA-Z0-9]([a-zA-Z0-9-]){0,62})(?<!-)$. When the ARN's resource-type segment is not a known SageMaker type, AWS answers 400 ValidationException "Invalid resource type: <the resource-type segment of the supplied ARN>" - 'Invalid resource type: ' is the fixed text, the segment comes from the request.
Emulator: 400 with "ModelPackageGroup <arn> does not exist."
Why: as cause 1 - a client treats a malformed ARN as a missing group.
Fix: DeleteModelPackageGroup's ARN parsing/validation ahead of the group lookup.
Traces: sagemaker-model-package-group-delete-name-length-bound#task#1 (same cluster: sagemaker-model-package-group-delete-name-pattern-bound#task#2).

Cause 5 of 7: DescribeModelPackageGroup skips the modelPackageGroupArn pattern check.
AWS: Smithy: DescribeModelPackageGroup.ModelPackageGroupName targets ArnOrName; AWS validates the ARN form against the model-package-group ARN grammar and answers 400 ValidationException "1 validation error detected: Value '<the supplied ARN>' at 'modelPackageGroupArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:model-package-group/[\S]{1,2048}$". Note AWS names the member 'modelPackageGroupArn' (not the input member name) and quotes that pattern - both are fixed text; only the value comes from the request.
Emulator: 400 with "ModelPackageGroup <arn> does not exist."
Why: as cause 1.
Fix: DescribeModelPackageGroup's input validation ahead of the group lookup.
Traces: sagemaker-model-package-group-describe-name-length-bound#task#1 (same cluster: sagemaker-model-package-group-describe-name-pattern-bound#task#2).

Cause 6 of 7: CreateHub checks the name conflict before validating HubDescription.
AWS: Smithy: CreateHub.HubDescription targets HubDescription @length min 0 max 1023 @pattern .* - '.*' does not match a line terminator, so a description containing a newline is refused 400 ValidationException "1 validation error detected: Value '<hubDescription>' at 'hubDescription' failed to satisfy constraint: Member must satisfy regular expression pattern: .*" even when a hub of that name already exists; input validation precedes the uniqueness check.
Emulator: 400 with __type 'ResourceInUse' and "A hub with name <hubName> already exists. Please use a different name and try again."
Why: the client is told to rename the hub when the real problem is the newline in its description, so the corrected retry fails again.
Fix: CreateHub's input validation, which must run before the existing-hub conflict check in its handler.
Traces: sagemaker-hub-name-and-description-pattern-edges#task#4.

Cause 7 of 7: ListCapacityReservations reports a list-member constraint at the wrong path and without AWS's aggregation.
AWS: Smithy: ListCapacityReservations.Filters targets CapacityReservationFilters (@length 1..1) whose member CapacityReservationFilter.Values is CapacityReservationFilterValues (@length 1..10); the documented valid values are Scheduled, Active, Expired, case sensitive. For a lowercase 'active' AWS answers 400 ValidationException "1 validation error detected: Value '[active]' at 'filters.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: (Scheduled|Active|Expired), Member must not be null]" - i.e. the path stops at the list member 'values', the value is rendered as the whole list in brackets, and ALL of the element constraints are aggregated into one bracketed clause.
Emulator: 400 with "1 validation error detected: Value 'active' at 'filters.1.member.values.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: (Scheduled|Active|Expired)" - it descends one level further into the element, renders the bare element value, and emits only the one clause that failed.
Why: a client matching on the member path or the aggregated clause list sees a path and a message shape that AWS never emits.
Fix: the validation renderer's handling of constraints on list elements (aggregate element constraints onto the list member), used by ListCapacityReservations' input validation.
Traces: sagemaker-capacity-reservations-list-filter-bounds#task#5.

## Evidence
Cause 1 sagemaker-describe-algorithm-name-pattern-edge#task#1 (DescribeAlgorithm, 400 -> 400): expected $.message "1 validation error detected: Value 'sim2real-probe-sm-algo-pat-5cd658b0-' at 'algorithmName' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:[a-z\-]*\/)?([a-zA-Z0-9]([a-zA-Z0-9-]){0,62})(?<!-)"; actual "Algorithm arn:aws:sagemaker:us-west-2:000000000000:algorithm/sim2real-probe-sm-algo-pat-5cd658b0- does not exist."
Cause 2 sagemaker-describe-feature-group-length-edges#task#1 (DescribeFeatureGroup, 400 -> 400): expected $.__type 'ResourceNotFound' and $.Message "Resource Not Found: Amazon SageMaker can't find a FeatureGroup with name sim2real-probe-sm-fgtok-ee6b5748f7f32dbb"; actual $.__type 'ValidationException', $.Message absent.
Cause 3 sagemaker-describe-pipeline-name-and-alias-length-edge#task#2 (DescribePipeline, 400 -> 400): expected $.__type 'ValidationException' / $.message 'Unable to construct ARN given arn:aws:sagemaker::000000000000:pipeline/aaaa...'; actual $.__type 'ResourceNotFound'.
Cause 4 sagemaker-model-package-group-delete-name-length-bound#task#1 (DeleteModelPackageGroup, 400 -> 400): expected $.message 'Invalid resource type: model-package-group-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx'; actual 'ModelPackageGroup arn:aws:sagemaker:us-west-2:000000000000:model-package-group/sim2real-probe-smmpgx-... does not exist.'
Cause 5 sagemaker-model-package-group-describe-name-length-bound#task#1 (DescribeModelPackageGroup, 400 -> 400): expected $.message "1 validation error detected: Value 'arn:aws:sagemaker:xxxxxxxxx:000000000000:model-package-group-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx/sim2real-probe-smmpgd-...' at 'modelPackageGroupArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:model-package-group/[\S]{1,2048}$"; actual 'ModelPackageGroup ... does not exist.'
Cause 6 sagemaker-hub-name-and-description-pattern-edges#task#4 (CreateHub, 400 -> 400): expected $.__type 'ValidationException' / $.message "1 validation error detected: Value 'first line\nsecond line' at 'hubDescription' failed to satisfy constraint: Member must satisfy regular expression pattern: .*"; actual $.__type 'ResourceInUse' / 'A hub with name sim2real-probe-sm-hubpat-c57f6901 already exists. Please use a different name and try again.'
Cause 7 sagemaker-capacity-reservations-list-filter-bounds#task#5 (ListCapacityReservations, 400 -> 400): expected $.message "1 validation error detected: Value '[active]' at 'filters.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: (Scheduled|Active|Expired), Member must not be null]"; actual "1 validation error detected: Value 'active' at 'filters.1.member.values.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: (Scheduled|Active|Expired)".

## Steps to Reproduce
1. Replay sagemaker-describe-algorithm-name-pattern-edge step task#1: DescribeAlgorithm with AlgorithmName ending in '-'. Expect 400 ValidationException naming 'algorithmName' and the model's pattern; the emulator answers 'Algorithm <arn> does not exist.'
2. sagemaker-describe-feature-group-length-edges#task#1: DescribeFeatureGroup for a well-formed, unknown feature-group name - expect 400 ResourceNotFound with the "Resource Not Found: Amazon SageMaker can't find a FeatureGroup with name <name>" message; the emulator answers ValidationException with no Message.
3. sagemaker-describe-pipeline-name-and-alias-length-edge#task#2: DescribePipeline with an ARN missing its region - expect ValidationException 'Unable to construct ARN given <value>'.
4. sagemaker-model-package-group-delete-name-length-bound#task#1 and sagemaker-model-package-group-describe-name-length-bound#task#1: Delete/DescribeModelPackageGroup with an ARN whose resource-type segment is wrong - expect 'Invalid resource type: <segment>' and the 'modelPackageGroupArn' pattern violation respectively.
5. sagemaker-hub-name-and-description-pattern-edges#task#4: CreateHub re-using an existing HubName AND a HubDescription containing a newline - expect the hubDescription pattern ValidationException, not ResourceInUse.
6. sagemaker-capacity-reservations-list-filter-bounds#task#5: ListCapacityReservations with Filters[0].Values=['active'] - expect the aggregated clause at path 'filters.1.member.values'.
