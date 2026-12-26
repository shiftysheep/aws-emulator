Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-configuration-listings-page-size-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-configuration-listings-page-size-bounds kafka-list-assessment-findings-max-results-range kafka-list-nodes-max-results-past-maximum kafka-list-replicators-max-results-bounds kafka-list-replicators-max-results-upper-edge kafka-list-vpc-connections-max-results-bounds kafka-list-clusters-page-size-outside-model-range-accepted
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|ListConfigurationRevisions|4xx->4xx|$.invalidParameter
Issue-Key: kafka|ListConfigurations|4xx->4xx|$.invalidParameter
Issue-Key: kafka|ListAssessmentFindings|4xx->4xx|$.invalidParameter
Issue-Key: kafka|ListAssessmentFindings|4xx->4xx|$.message
Issue-Key: kafka|ListNodes|4xx->4xx|$.invalidParameter
Issue-Key: kafka|ListReplicators|4xx->4xx|$.invalidParameter
Issue-Key: kafka|ListVpcConnections|4xx->4xx|$.invalidParameter
Issue-Key: kafka|ListClusters|2xx->4xx|$.clusterInfoList
Issue-Key: kafka|ListClusters|2xx->4xx|status
Issue-Key: kafka|ListClusters|4xx->4xx|$.invalidParameter
Issue-Key: kafka|ListClusters|4xx->4xx|$.message
Issue-Key: kafka|ListClusters|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kafka|ListClustersV2|2xx->4xx|$.clusterInfoList
Issue-Key: kafka|ListClustersV2|2xx->4xx|status
Issue-Key: kafka|ListClustersV2|4xx->4xx|$.invalidParameter
Issue-Key: kafka|ListClustersV2|4xx->4xx|$.message
Issue-Key: kafka|ListClustersV2|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: eae8cc0f40ac2fdc2ef53ffbe4538195f82542d7

# MSK list pagination: maxResults refusals omit invalidParameter, and ListClusters/ListClustersV2 reject page sizes AWS accepts (10 causes)

> _Note: this issue was identified against the code base at commit `eae8cc0f40ac2fdc2ef53ffbe4538195f82542d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListClusters

## Description
TEN net-new root causes from the wire replay of trace set simparity-wire-aws-v1, all in the kafka (MSK) service, all in how the paginated list operations validate the `maxResults` query parameter. None of the ten clusters carries a stub_path or an owned_by. Adjacent open kafka issues that do NOT cover any of these: 20261213T194033Z-kafka-msk-resource-not-found-refusals-diverge-on-the.md (UpdateConnectivity/DescribeReplicator not-found text), 20261117T225957Z-kafka-msk-response-payloads-omit-modeled-fields-tagging-204s.md (omitted response members on success paths), 20261216T210351Z-kafka-msk-control-plane-diverges-on-six-contracts-assessment.md (behavioral control-plane contracts). A fixer must close all ten causes before submitting.

Shared fault: MSK answers an out-of-range or unparsable `maxResults` with a BadRequestException whose `invalidParameter` member names the offending parameter (`maxResults`) and whose `message` is MSK's own text; the emulator either omits `invalidParameter` entirely, substitutes its own parse prose, or applies the modeled range where MSK does not apply it at all.

=== Cause 1 of 10: ListConfigurationRevisions maxResults refusal omits invalidParameter ===
AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models ListConfigurationRevisions as GET /v1/configurations/{Arn}/revisions with MaxResults (httpQuery maxResults) targeting com.amazonaws.kafka#MaxResults, @range min 1 max 100, and BadRequestException (400) among its errors; BadRequestException carries InvalidParameter (jsonName `invalidParameter`, doc "The parameter that caused the error") and Message. Recorded behavior: a maxResults outside 1..100 is refused 400 BadRequestException with BOTH members set — `invalidParameter` is the fixed token `maxResults` (the member name from the request's query string) and `message` is MSK's generic parameter sentence, which the emulator already reproduces.
Emulator: the 400 and the message are right but `invalidParameter` is absent from the body (expected 'maxResults', got None).
Why: `invalidParameter` is the machine-readable half of the refusal — a client that branches on which parameter it got wrong (retry with a clamped page size vs surface a user error) sees no parameter at all and must fall back to parsing prose.
Fix: the BadRequestException construction in the ListConfigurationRevisions handler's maxResults validation in the kafka crate — populate InvalidParameter with the query-parameter name.
Traces: kafka-configuration-listings-page-size-bounds#task#3 (also #task#4).

=== Cause 2 of 10: ListConfigurations maxResults refusal omits invalidParameter ===
AWS: Smithy models ListConfigurations as GET /v1/configurations, MaxResults @range 1..100, BadRequestException(400) with InvalidParameter/Message. Recorded behavior: the out-of-range refusal sets `invalidParameter` to `maxResults`.
Emulator: `invalidParameter` missing (expected 'maxResults', got None); status and message match.
Why: same as Cause 1 — the refusal cannot be handled programmatically.
Fix: ListConfigurations' maxResults validation in the kafka crate.
Traces: kafka-configuration-listings-page-size-bounds#task#5.

=== Cause 3 of 10: ListAssessmentFindings refuses an out-of-range maxResults with the generic sentence and no invalidParameter ===
AWS: Smithy models ListAssessmentFindings as GET /v1/clusters/{ClusterArn}/assessments/{AssessmentArn}/findings with MaxResults targeting __integerMin1Max500 (@range min 1 max 500) and BadRequestException(400). Recorded behavior: a maxResults outside 1..500 is refused 400 with `invalidParameter` = `maxResults` and the bound-naming message 'maxResults must be between 1 and 500.' — fixed text 'maxResults must be between ' / ' and ' / '.' with the two numbers being this member's modeled range bounds, not per-run values.
Emulator: `invalidParameter` absent and the message is the generic 'One or more of the parameters are not valid.'
Why: the recorded message is the only place the caller learns the accepted bound (500 here, not the 100 the other list operations use); a client that reads the message to clamp its page size learns nothing and keeps resending a rejected request.
Fix: the maxResults validation in the ListAssessmentFindings handler in the kafka crate — emit the bound-naming message built from the member's range and set InvalidParameter.
Traces: kafka-list-assessment-findings-max-results-range#task#1 (also #task#3).

=== Cause 4 of 10: ListNodes maxResults refusal omits invalidParameter ===
AWS: Smithy models ListNodes as GET /v1/clusters/{ClusterArn}/nodes, MaxResults @range 1..100, BadRequestException(400) with InvalidParameter/Message. Recorded behavior: a maxResults past the maximum is refused 400 with `invalidParameter` = `maxResults`.
Emulator: `invalidParameter` missing (expected 'maxResults', got None).
Why: same as Cause 1.
Fix: ListNodes' maxResults validation in the kafka crate.
Traces: kafka-list-nodes-max-results-past-maximum#task#1.

=== Cause 5 of 10: ListReplicators maxResults refusal omits invalidParameter ===
AWS: Smithy models ListReplicators as GET /replication/v1/replicators, MaxResults @range 1..100, BadRequestException(400) with InvalidParameter/Message. Recorded behavior: both the below-minimum and the above-maximum refusal carry `invalidParameter` = `maxResults`, including at the upper edge of the range.
Emulator: `invalidParameter` missing on all of them.
Why: same as Cause 1.
Fix: ListReplicators' maxResults validation in the kafka crate.
Traces: kafka-list-replicators-max-results-bounds#task#2 (also #task#3 and kafka-list-replicators-max-results-upper-edge#task#1).

=== Cause 6 of 10: ListVpcConnections maxResults refusal omits invalidParameter ===
AWS: Smithy models ListVpcConnections as GET /v1/vpc-connections, MaxResults @range 1..100, BadRequestException(400) with InvalidParameter/Message. Recorded behavior: the out-of-range refusal carries `invalidParameter` = `maxResults`.
Emulator: `invalidParameter` missing.
Why: same as Cause 1.
Fix: ListVpcConnections' maxResults validation in the kafka crate.
Traces: kafka-list-vpc-connections-max-results-bounds#task#2 (also #task#3).

=== Cause 7 of 10: ListClusters rejects a maxResults outside the modeled range that MSK accepts ===
AWS: Smithy models ListClusters as GET /v1/clusters with MaxResults @range 1..100. Recorded behavior: MSK does NOT enforce that range on this operation — a maxResults value outside 1..100 is accepted and answered HTTP 200 with the modeled body (clusterInfoList present, empty when the account holds no clusters). The modeled @range is a client-side hint the service itself does not apply here.
Emulator: the same request is refused HTTP 400 and the body carries no clusterInfoList (expected 200 with clusterInfoList []).
Why: a client or SDK paginator that asks for a larger page than the model's hint gets a hard failure where real MSK returns results, so listing breaks outright rather than degrading.
Fix: the maxResults handling in the ListClusters handler in the kafka crate — do not apply the modeled range as a server-side refusal for this operation.
Traces: kafka-list-clusters-page-size-outside-model-range-accepted#task#2 (also #task#3).

=== Cause 8 of 10: ListClusters answers a non-numeric maxResults with a Rust parse message and an unmodeled error type ===
AWS: Smithy models ListClusters.MaxResults as an integer bound to httpQuery maxResults; BadRequestException(400) with InvalidParameter/Message is the modeled client error, and ValidationException is not in the model at all. Recorded behavior: a non-numeric maxResults is refused 400 with `invalidParameter` = `maxResults` and the message 'One or more of the parameters are not valid.' (fixed text, no request values interpolated).
Emulator: 400 with no `invalidParameter`, the message 'invalid i32 `abc`: invalid digit found in string' — the deserializer's own Rust text, with the offending token quoted from the request — and x-amzn-errortype 'ValidationException', an error class the kafka model does not define.
Why: the error code selects the client's exception type; an SDK handed an unmodeled 'ValidationException' for kafka falls through to a generic error instead of BadRequestException, and the leaked parse prose tells an operator nothing MSK would say.
Fix: the query-parameter deserialization path for ListClusters in the kafka crate — map an unparsable integer query parameter to BadRequestException with the generic message and InvalidParameter set, instead of surfacing the parse error.
Traces: kafka-list-clusters-page-size-outside-model-range-accepted#task#4.

=== Cause 9 of 10: ListClustersV2 rejects a maxResults outside the modeled range that MSK accepts ===
AWS: Smithy models ListClustersV2 as GET /api/v2/clusters with MaxResults @range 1..100. Recorded behavior: as with ListClusters, a value outside the range is accepted and answered 200 with clusterInfoList (empty for an account with no clusters).
Emulator: refused 400 with no clusterInfoList.
Why: same as Cause 7, on the v2 listing clients use for serverless/provisioned discovery.
Fix: the maxResults handling in the ListClustersV2 handler in the kafka crate.
Traces: kafka-list-clusters-page-size-outside-model-range-accepted#task#6 (also #task#7).

=== Cause 10 of 10: ListClustersV2 answers a non-numeric maxResults with a Rust parse message and an unmodeled error type ===
AWS: as Cause 8, for GET /api/v2/clusters — recorded refusal is 400 BadRequestException, `invalidParameter` = `maxResults`, message 'One or more of the parameters are not valid.'
Emulator: 400 with no `invalidParameter`, message 'invalid i32 `abc`: invalid digit found in string', x-amzn-errortype 'ValidationException'.
Why: same as Cause 8.
Fix: the query-parameter deserialization path for ListClustersV2 in the kafka crate.
Traces: kafka-list-clusters-page-size-outside-model-range-accepted#task#8.

Requirement vs per-run values: required are the statuses, the error codes, the presence and value of `invalidParameter`, and the fixed text of each message (with the range bounds coming from the member's model). NOT requirements: the account id, region, cluster/configuration names, ARNs, timestamps or request ids of any single recorded run.

## Evidence
Wire replay of simparity-wire-aws-v1 against the emulator built from this checkout: 308/342 steps passed, 34 mismatched, score 90.1%; all 21 divergence clusters are kafka.

Cause 1 — kafka-configuration-listings-page-size-bounds#task#3 (ListConfigurationRevisions, affected also #task#4), status 400 -> 400:
  $.invalidParameter: missing (expected 'maxResults', got None)
Cause 2 — kafka-configuration-listings-page-size-bounds#task#5 (ListConfigurations), status 400 -> 400:
  $.invalidParameter: missing (expected 'maxResults', got None)
Cause 3 — kafka-list-assessment-findings-max-results-range#task#1 (ListAssessmentFindings, affected also #task#3), status 400 -> 400:
  $.invalidParameter: missing (expected 'maxResults', got None)
  $.message: value_mismatch (expected 'maxResults must be between 1 and 500.', got 'One or more of the parameters are not valid.')
Cause 4 — kafka-list-nodes-max-results-past-maximum#task#1 (ListNodes), status 400 -> 400:
  $.invalidParameter: missing (expected 'maxResults', got None)
Cause 5 — kafka-list-replicators-max-results-bounds#task#2 (ListReplicators, affected also #task#3 and kafka-list-replicators-max-results-upper-edge#task#1), status 400 -> 400:
  $.invalidParameter: missing (expected 'maxResults', got None)
Cause 6 — kafka-list-vpc-connections-max-results-bounds#task#2 (ListVpcConnections, affected also #task#3), status 400 -> 400:
  $.invalidParameter: missing (expected 'maxResults', got None)
Cause 7 — kafka-list-clusters-page-size-outside-model-range-accepted#task#2 (ListClusters, affected also #task#3):
  status: expected 200, got 400
  $.clusterInfoList: missing (expected [], got None)
Cause 8 — kafka-list-clusters-page-size-outside-model-range-accepted#task#4 (ListClusters), status 400 -> 400:
  $.invalidParameter: missing (expected 'maxResults', got None)
  $.message: value_mismatch (expected 'One or more of the parameters are not valid.', got 'invalid i32 `abc`: invalid digit found in string')
  $headers.x-amzn-errortype: got 'ValidationException'
Cause 9 — kafka-list-clusters-page-size-outside-model-range-accepted#task#6 (ListClustersV2, affected also #task#7):
  status: expected 200, got 400
  $.clusterInfoList: missing (expected [], got None)
Cause 10 — kafka-list-clusters-page-size-outside-model-range-accepted#task#8 (ListClustersV2), status 400 -> 400:
  $.invalidParameter: missing (expected 'maxResults', got None)
  $.message: value_mismatch (expected 'One or more of the parameters are not valid.', got 'invalid i32 `abc`: invalid digit found in string')
  $headers.x-amzn-errortype: got 'ValidationException'

## Steps to Reproduce
1. Build and boot the emulator from this checkout with the kafka service mounted, then replay the wire corpus simparity-wire-aws-v1.
2. Causes 1-2: GET /v1/configurations/{configurationArn}/revisions?maxResults=<out of 1..100> and GET /v1/configurations?maxResults=<out of 1..100>. Assert 400 BadRequestException whose body carries invalidParameter == 'maxResults' alongside the message.
3. Cause 3: GET /v1/clusters/{clusterArn}/assessments/{assessmentArn}/findings?maxResults=<out of 1..500>. Assert 400 with invalidParameter 'maxResults' and message 'maxResults must be between 1 and 500.'
4. Causes 4-6: GET /v1/clusters/{clusterArn}/nodes?maxResults=<past max>, GET /replication/v1/replicators?maxResults=<below min and past max, including the upper edge>, GET /v1/vpc-connections?maxResults=<out of range>. Assert invalidParameter == 'maxResults' in each 400 body.
5. Causes 7 and 9: GET /v1/clusters?maxResults=<value outside the modeled 1..100 range> and GET /api/v2/clusters with the same. Assert HTTP 200 and a clusterInfoList member in the body (empty list when no clusters exist) — not a 400.
6. Causes 8 and 10: GET /v1/clusters?maxResults=abc and GET /api/v2/clusters?maxResults=abc. Assert 400, a kafka-modeled error type (BadRequestException, never ValidationException), message 'One or more of the parameters are not valid.' and invalidParameter == 'maxResults'; assert no Rust parse text ('invalid i32') appears.
7. Re-replay these fixture steps: kafka-configuration-listings-page-size-bounds#task#3, #task#4, #task#5; kafka-list-assessment-findings-max-results-range#task#1, #task#3; kafka-list-nodes-max-results-past-maximum#task#1; kafka-list-replicators-max-results-bounds#task#2, #task#3; kafka-list-replicators-max-results-upper-edge#task#1; kafka-list-vpc-connections-max-results-bounds#task#2, #task#3; kafka-list-clusters-page-size-outside-model-range-accepted#task#2, #task#3, #task#4, #task#6, #task#7, #task#8.
