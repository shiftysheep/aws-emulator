Issue-Source: trace-sweep-divergence
Issue-Trace: es-clone-upgrade-management-on-unknown-domain-errors
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-clone-upgrade-management-on-unknown-domain-errors
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|UpdateClone|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: dceaa425fc5f7b878b8c29137234ded1afe90906

# es UpdateClone rejects a cutover carrying RetentionOptions with the generic mutual-exclusion message instead of the RetentionAction post-cutover error

> _Note: this issue was identified against the code base at commit `dceaa425fc5f7b878b8c29137234ded1afe90906`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateClone

## Description
Cause 1 of 1: UpdateClone's validation of the RetentionOptions union against an in-flight cutover is missing, so the emulator falls back to its generic "exactly one of" mutual-exclusion refusal and never produces the specific RetentionAction error AWS returns. Fixture es-clone-upgrade-management-on-unknown-domain-errors, step task#3.

AWS: UpdateClone (POST /2015-01-01/es/domain/{DomainName}/clone) validates the RetentionOptions union against the cutover being requested and refuses a RetentionAction supplied together with a cutover with HTTP 400 and the message "RetentionAction is only valid post-cutover; it cannot be provided with a cutover." — that whole sentence is fixed text for this error class, with the member name RetentionAction coming from the request's RetentionOptions union. Smithy: UpdateClone input members TrafficSplitOptions (TrafficSplitRequestOptions), CutoverOptions (CutoverRequestOptions), RetentionOptions (RetentionOptions); the RetentionOptions union member RetentionAction is documented "Ends the retention period now. Valid only after cutover completes.", and the union doc requires "exactly one of RetentionInHours or RetentionAction". The operation doc states the broader rule "Specify exactly one of TrafficSplitOptions, CutoverOptions, or RetentionOptions in each request", but the recorded AWS response shows the RetentionAction/cutover check is the one that fires and reports, and the recorded status for it is 400 with the error shape the emulator already selects (only $.message diverged). Modelled client error for this case: ValidationException (httpError 400); BaseException is the defaulted 400 alternative.

Emulator: answers the same step with HTTP 400 but the message "Specify exactly one of TrafficSplitOptions, CutoverOptions, or RetentionOptions" — i.e. it only implements the coarse top-level mutual-exclusion test and treats any request naming two of the three option members as the same fault, so the RetentionAction-after-cutover rule is never evaluated and its message is never emitted.

Why: a client driving a cloned blue/green upgrade keys its recovery off the refusal text. Against AWS it learns that the retention *action* is what is premature (RetentionAction is only legal once cutover has completed) and can retry the cutover alone, then end retention afterwards. Against the emulator it is told its request shape is wrong — that it named more than one of the three option members — which is a different and in this case incorrect diagnosis, so the client rewrites a request that was never malformed that way, and any assertion or log scrape on the AWS wording fails.

Fix: UpdateClone's request validation (the es/elasticsearchservice UpdateClone handler's validation stage, which currently performs only the one-of-three presence check before dispatching), which must evaluate the RetentionOptions union against the requested cutover and emit the RetentionAction-post-cutover refusal with AWS's wording, ordered ahead of the generic mutual-exclusion message.

Traces: es-clone-upgrade-management-on-unknown-domain-errors#task#3 (expected 400 + "RetentionAction is only valid post-cutover; it cannot be provided with a cutover.", got 400 + "Specify exactly one of TrafficSplitOptions, CutoverOptions, or RetentionOptions").

## Evidence
Replay of fixture es-clone-upgrade-management-on-unknown-domain-errors, step task#3, operation UpdateClone (service es):
  expected_status: 400, actual_status: 400 (status matches; error shape matches)
  $.message: value_mismatch
    expected: 'RetentionAction is only valid post-cutover; it cannot be provided with a cutover.'
    actual:   'Specify exactly one of TrafficSplitOptions, CutoverOptions, or RetentionOptions'
Divergence key: service=es|UpdateClone|status=400->400|keys=$.message
Affected steps in cluster: es-clone-upgrade-management-on-unknown-domain-errors#task#3 (affected_count 1).
Model evidence (com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json): RetentionOptions is a union of RetentionInHours and RetentionAction; RetentionAction is documented "Ends the retention period now. Valid only after cutover completes." UpdateClone errors include ValidationException (400) and BaseException (400, defaulted).
Message anatomy: fixed text = "RetentionAction is only valid post-cutover; it cannot be provided with a cutover."; the only variable part is the union member name taken from the request (RetentionAction). No per-run values (ids, timestamps, hosts) appear in this message.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay fixture es-clone-upgrade-management-on-unknown-domain-errors (replay_wire_corpus), or issue step task#3 directly: POST /2015-01-01/es/domain/{DomainName}/clone for the fixture's domain with a body that supplies CutoverOptions together with RetentionOptions carrying RetentionAction.
3. Observe HTTP 400 whose $.message is 'Specify exactly one of TrafficSplitOptions, CutoverOptions, or RetentionOptions'.
4. AWS, as recorded, answers 400 with $.message = 'RetentionAction is only valid post-cutover; it cannot be provided with a cutover.'
