Issue-Source: trace-sweep-divergence
Issue-Trace: route53-reusable-delegation-set-list-marker-length-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-reusable-delegation-set-list-marker-length-edge
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ListReusableDelegationSets|4xx->2xx|$.ErrorResponse
Issue-Key: route53|ListReusableDelegationSets|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: acde3ee3f3a2984b24b44af0dcb6062f319a8618

# route53 ListReusableDelegationSets accepts a marker it never issued instead of refusing it InvalidInput

> _Note: this issue was identified against the code base at commit `acde3ee3f3a2984b24b44af0dcb6062f319a8618`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReusableDelegationSets

## Description
Cause 1 of 1: ListReusableDelegationSets does not validate the `marker` query parameter.
  AWS: Smithy — ListReusableDelegationSets GET /2013-04-01/delegationset, success code 200, input Marker (httpQuery 'marker', target PageMarker, @length 0..64), sole modeled error InvalidInput (httpError 400, 'The input is not valid.'). A marker Route 53 did not issue is refused rather than paginated from: recorded behavior only — AWS answers HTTP 400 with ErrorResponse.Error.Type 'Sender', Code 'InvalidInput' and Message 'The specified marker is not valid.' That message is entirely fixed text — it interpolates nothing from the request — and RequestId is per-run.
  Emulator: answers HTTP 200 with a normal delegation-set listing; the ErrorResponse element is absent (replay: 'status: expected 400, got 200', '$.ErrorResponse: missing').
  Why: a client that walks pages and relies on Route 53 rejecting a stale, truncated or fabricated marker instead gets a 200 that silently restarts the listing from the beginning, so it cannot distinguish a corrupt cursor from a legitimate page and can loop or report a wrong result set as complete.
  Fix: ListReusableDelegationSets' validation — check the `marker` query value against the markers the emulator issues (and its PageMarker length bound) before the handler lists, and raise InvalidInput with the sentence above for a marker it did not issue.
  Traces: route53-reusable-delegation-set-list-marker-length-edge#task#1.

No open issue covers this operation. The nearest open one, 20261217T123620Z-route53-constraint-refusals-use-a-generic-validation-sentence.md, is about the WORDING of Route 53's XML schema-validation refusals on other operations; here no refusal is produced at all. (A comparable cursor-validation gap was filed for a different service in 20261220T052452Z-route53-recovery-cluster-listroutingcontrols-validation.md; that is route53-recovery-cluster, not route53.)

## Evidence
Fixture route53-reusable-delegation-set-list-marker-length-edge, step task#1:
  expected: HTTP 400, body {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': 'The specified marker is not valid.'}, 'RequestId': <shaped-not-asserted>}
  actual:   HTTP 200, no $.ErrorResponse element (divergence key service=route53|ListReusableDelegationSets|status=400->200|keys=$.ErrorResponse,status)

Model evidence: Smithy ListReusableDelegationSets input Marker -> PageMarker, httpQuery 'marker', @length min 0 max 64; errors: [InvalidInput, client, httpError 400]; http {GET /2013-04-01/delegationset, code 200}.

## Steps to Reproduce
1. Replay fixture route53-reusable-delegation-set-list-marker-length-edge against the emulator.
2. At task#1, GET /2013-04-01/delegationset?marker=<a marker value the emulator never issued, at the PageMarker length edge>.
3. Expect HTTP 400 with Error.Code 'InvalidInput' and Message 'The specified marker is not valid.'; the emulator instead answers HTTP 200 with a delegation-set listing.
