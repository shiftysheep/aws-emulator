Issue-Source: trace-sweep-divergence
Issue-Trace: ce-anomaly-subscription-match-option-enum
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ce-anomaly-subscription-match-option-enum cost-explorer-anomaly-subscription-subscriber-address-length cost-explorer-subscription-threshold-cost-category-key cost-explorer-subscription-threshold-product-attribute-values ce-custom-monitor-tag-value-length-bound cost-explorer-monitor-specification-match-options cost-explorer-monitor-specification-tag-key-length ce-untag-resource-tag-key-length-bound
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|CreateAnomalySubscription|4xx->4xx|$.message
Issue-Key: ce|CreateAnomalyMonitor|4xx->4xx|$.message
Issue-Key: ce|UntagResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Trace-Services: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# Cost Explorer constraint-violation messages name the list element instead of the collection, truncate the value and drop constraints

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAnomalySubscription

## Description
Three net-new causes, all one fault: when a member of a LIST violates a modeled constraint, Cost Explorer's ValidationException sentence is rendered against the individual element rather than against the collection, so the member path, the rejected value and the constraint clause list all diverge from AWS. The status (400) and the error code (ValidationException) are correct in every case; only the message text diverges.

Cause 1 of 3: CreateAnomalySubscription - an unmodeled MatchOption in ThresholdExpression.
AWS: Smithy: AnomalySubscription.ThresholdExpression -> Expression; CostCategoryValues.MatchOptions / TagValues.MatchOptions target MatchOptions, a list of the MatchOption enum whose value set is [EQUALS, ABSENT, STARTS_WITH, ENDS_WITH, CONTAINS, CASE_SENSITIVE, CASE_INSENSITIVE, GREATER_THAN_OR_EQUAL]. Cost Explorer models no ValidationException shape (smithy_query shape=ValidationException -> "shape 'ValidationException' not found"), so the refusal wording is recorded behavior only. Recorded: HTTP 400, __type ValidationException, message "1 validation error detected: Value '[<offending elements, bracketed>]' at '<path of the matchOptions LIST member>' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [CASE_INSENSITIVE, CASE_SENSITIVE, ENDS_WITH, GREATER_THAN_OR_EQUAL, STARTS_WITH, ABSENT, CONTAINS, EQUALS]]". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [...]]", and the enum value set itself. Variable parts: the rejected values (from the request, rendered as a bracketed list) and the member path, which stops at the collection (e.g. anomalySubscription.thresholdExpression.productAttributes.matchOptions) and carries NO element index and NO '.member' suffix.
Emulator: serves 400/ValidationException with "1 validation error detected: Value 'GREATER_THAN' at 'anomalySubscription.thresholdExpression.productAttributes.matchOptions.1.member' failed to satisfy constraint: Member must satisfy enum value set: [...]" - the path is extended with the element index and '.member', the value is the bare element instead of the bracketed list, and the outer "Member must satisfy constraint: [ ... ]" wrapper is dropped.
Why: a client that parses the ValidationException message to point the user at the offending request member is handed a path that does not exist in the AWS API (a '.N.member' suffix AWS never emits) and a value that is not the list it sent; assertions and error-mapping tables written against AWS text do not match.
Fix: the ce crate's request-validation layer - the shared constraint-violation message formatter, which must render a collection-member violation at the collection path with the bracketed value list and the full bracketed constraint clause.
Traces: ce-anomaly-subscription-match-option-enum#task#1 (cluster of 11 steps, also ce-anomaly-subscription-match-option-enum#task#2, cost-explorer-anomaly-subscription-subscriber-address-length#task#2, cost-explorer-subscription-threshold-cost-category-key#task#1..5, cost-explorer-subscription-threshold-product-attribute-values#task#1..3).

Cause 2 of 3: CreateAnomalyMonitor - an over-long tag value in MonitorSpecification.
AWS: Smithy: AnomalyMonitor.MonitorSpecification -> Expression; TagValues.Values targets Values, a list whose member has @length min 0 max 1024 and @pattern ^[\\S\\s]*$. Recorded: 400, __type ValidationException, message "1 validation error detected: Value '[<the whole rejected value, bracketed and NOT truncated>]' at 'anomalyMonitor.monitorSpecification.tags.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [\\S\\s]*]". Fixed text is that sentence plus the complete, ordered constraint list for the member shape (max-length, then min-length, then pattern) - AWS reports EVERY constraint declared on the member, not only the violated one. Variable parts: the rejected value (from the request) and the collection member path.
Emulator: "1 validation error detected: Value 'sim2real-tag-value-vvvv... [1025 bytes]' at 'anomalyMonitor.monitorSpecification.tags.values.1.member' failed to satisfy constraint: Member must have length less than or equal to 1024" - the value is elided with a '... [N bytes]' marker AWS never emits, the path again carries '.1.member', and only the violated constraint is listed.
Why: the client cannot recover the value it sent from the message (it is truncated), and tooling that matches on the constraint list sees one clause where AWS lists three.
Fix: same formatter as cause 1 - never elide the rejected value, and emit the member shape's full constraint set.
Traces: ce-custom-monitor-tag-value-length-bound#task#1 (cluster of 8, also ce-custom-monitor-tag-value-length-bound#task#2, cost-explorer-monitor-specification-match-options#task#1..3, cost-explorer-monitor-specification-tag-key-length#task#1..3).

Cause 3 of 3: UntagResource - an over-long key in ResourceTagKeys.
AWS: Smithy: UntagResource.ResourceTagKeys targets ResourceTagKeyList (@length 0..200) whose member ResourceTagKey has @length 1..128 and @pattern ^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$. Recorded: 400/ValidationException with "1 validation error detected: Value '[<rejected keys, bracketed>]' at 'resourceTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]" - for this member AWS lists the two LENGTH clauses ONLY and does not report the pattern clause.
Emulator: the same sentence but with a third clause appended, ", Member must satisfy regular expression pattern: ^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$".
Why: the emulator reports a constraint AWS does not report for this member, so a client asserting on the refusal text (or surfacing it to a user) sees a pattern requirement the service never cited.
Fix: same formatter - the per-member constraint clause list must reproduce the clauses AWS emits for that member (length clauses for resourceTagKeys; length + pattern for Expression tag values, per cause 2), rather than deriving the list uniformly from the model.
Traces: ce-untag-resource-tag-key-length-bound#task#1 (cluster of 2, also #task#2).

## Evidence
Cause 1 - fixture ce-anomaly-subscription-match-option-enum step task#1, CreateAnomalySubscription, status 400 expected and 400 got, $.message value_mismatch.
  expected: "1 validation error detected: Value '[GREATER_THAN]' at 'anomalySubscription.thresholdExpression.productAttributes.matchOptions' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [CASE_INSENSITIVE, CASE_SENSITIVE, ENDS_WITH, GREATER_THAN_OR_EQUAL, STARTS_WITH, ABSENT, CONTAINS, EQUALS]]"
  actual:   "1 validation error detected: Value 'GREATER_THAN' at 'anomalySubscription.thresholdExpression.productAttributes.matchOptions.1.member' failed to satisfy constraint: Member must satisfy enum value set: [CASE_INSENSITIVE, CASE_SENSITIVE, ENDS_WITH, GREATER_THAN_OR_EQUAL, STARTS_WITH, ABSENT, CONTAINS, EQUALS]"
  (11 steps in cluster service=ce|CreateAnomalySubscription|status=400->400|keys=$.message)

Cause 2 - fixture ce-custom-monitor-tag-value-length-bound step task#1, CreateAnomalyMonitor, 400 expected and got, $.message value_mismatch.
  expected: "... Value '[<1025-char tag value>]' at 'anomalyMonitor.monitorSpecification.tags.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [\\S\\s]*]"
  actual:   "... Value '<value elided>... [1025 bytes]' at 'anomalyMonitor.monitorSpecification.tags.values.1.member' failed to satisfy constraint: Member must have length less than or equal to 1024"
  (8 steps in cluster service=ce|CreateAnomalyMonitor|status=400->400|keys=$.message)

Cause 3 - fixture ce-untag-resource-tag-key-length-bound step task#1, UntagResource, 400 expected and got, $.message value_mismatch.
  expected constraint list: "[Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"
  actual constraint list:   "[Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$]"
  (2 steps in cluster service=ce|UntagResource|status=400->400|keys=$.message)

Model evidence: smithy_query query=shape on com-amazonaws-costexplorer-awsinsightsindexservice gives MatchOption values [EQUALS, ABSENT, STARTS_WITH, ENDS_WITH, CONTAINS, CASE_SENSITIVE, CASE_INSENSITIVE, GREATER_THAN_OR_EQUAL]; Values.member @length 0..1024 @pattern ^[\\S\\s]*$; ResourceTagKey @length 1..128 @pattern ^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$. ValidationException is NOT a modeled shape in this service, so the sentence form is recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture ce-anomaly-subscription-match-option-enum step task#1: CreateAnomalySubscription with AnomalySubscription.ThresholdExpression whose ProductAttributes.MatchOptions contains a value outside the MatchOption enum. Compare $.message with the recorded response.
3. Replay ce-custom-monitor-tag-value-length-bound step task#1: CreateAnomalyMonitor with MonitorSpecification.Tags.Values containing a 1025-character value. Compare $.message.
4. Replay ce-untag-resource-tag-key-length-bound step task#1: UntagResource with a ResourceTagKeys element longer than 128 characters. Compare the constraint clause list in $.message.
