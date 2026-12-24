Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-clone-upgrade-update-unknown-domain
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-clone-upgrade-update-unknown-domain
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|UpdateClone|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 8835da7893412b2914409d308a74c9408138da0f

# es UpdateClone refuses a retention option with an invented mutual-exclusivity sentence instead of AWS's RetentionInHours rule

> _Note: this issue was identified against the code base at commit `8835da7893412b2914409d308a74c9408138da0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateClone

## Description
Cause 1 of 1: UpdateClone's refusal message is emulator-authored and states a rule AWS does not impose (fixture opensearch-clone-upgrade-update-unknown-domain, step task#2; 3 recorded steps affected - task#2, task#3, task#4).
  AWS: Smithy (com.amazonaws.elasticsearchservice): UpdateClone, POST /2015-01-01/es/domain/{DomainName}/clone, input DomainName (@required @httpLabel, length 3..28, pattern ^[a-z][a-z0-9\-]+$), TrafficSplitOptions (TrafficSplitRequestOptions {Strategy, CloneReadTrafficPercent}), CutoverOptions (CutoverRequestOptions {Target @required, enum ClonedCluster|PrimaryCluster - "The cluster to cut over to"}) and RetentionOptions (a union of RetentionInHours - "The number of hours to keep the cluster that you cut over from. The retention period starts when cutover completes." - and RetentionAction - "Ends the retention period now. Valid only after cutover completes."). Modeled errors: BaseException (400, defaulted), ValidationException (400), DisabledOperationException (409), ResourceNotFoundException (409), InternalException (500). The recording shows AWS answering this request 400 with message "RetentionInHours is only valid when cutting over to the cloned cluster" - the whole sentence is fixed text naming the input member RetentionInHours from the request; it carries no account-, run- or domain-specific values. Note the recording answers on this option rule even though the fixture names a domain that does not exist, i.e. AWS evaluates the retention/cutover combination before resolving the domain and does not answer 409 ResourceNotFoundException here.
  Emulator: answers the same status 400 and the same error class (only $.message diverges; status, x-amzn-errortype and the rest of the envelope match) but with the message "Specify exactly one of TrafficSplitOptions, CutoverOptions, or RetentionOptions" - a mutual-exclusivity rule over the three option members that AWS does not impose, since AWS accepts RetentionOptions alongside a cutover to the cloned cluster and rejects it only when the cutover is not to the cloned cluster.
  Why: a client is told the wrong thing about its own request. It is directed to drop one of three options when the actual constraint is that RetentionInHours is meaningful only when cutting over to the cloned cluster, so a caller following the emulator's advice removes CutoverOptions (making the call a no-op) instead of correcting Target, and any client or test that matches on AWS's sentence fails to classify the refusal.
  Hypothesis: the handler validates the three option members with a one-of/exactly-one check before any semantic check, so the RetentionInHours-versus-CutoverOptions.Target rule is never reached and its sentence never emitted.
  Fix: the operation's input validation in the es crate's UpdateClone handler - replace the exactly-one-of check across TrafficSplitOptions/CutoverOptions/RetentionOptions with AWS's rule (RetentionInHours only valid when CutoverOptions.Target is ClonedCluster) and emit AWS's fixed sentence, still before domain resolution.
  Traces: opensearch-clone-upgrade-update-unknown-domain#task#2 (cluster also covers task#3 and task#4 of the same fixture).

No open issue owns this cluster - the replay reports owned_by empty.

## Evidence
opensearch-clone-upgrade-update-unknown-domain#task#2 (expected 400, got 400; divergence key service=es|UpdateClone|status=400->400|keys=$.message; affected_count 3 - task#2, task#3, task#4):
  $.message: value_mismatch - expected 'RetentionInHours is only valid when cutting over to the cloned cluster', got 'Specify exactly one of TrafficSplitOptions, CutoverOptions, or RetentionOptions'.
The HTTP status (400) and the error type match; the message text is the only divergence. Fixed text of the required message: the entire sentence; variable parts: none beyond the input member name RetentionInHours, which comes from the request.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture `opensearch-clone-upgrade-update-unknown-domain`, step `task#2` (and task#3, task#4) - POST /2015-01-01/es/domain/{DomainName}/clone with a retention option that is not paired with a cutover to the cloned cluster.
3. The emulator answers 400 with "Specify exactly one of TrafficSplitOptions, CutoverOptions, or RetentionOptions"; the recording answers 400 with "RetentionInHours is only valid when cutting over to the cloned cluster".
