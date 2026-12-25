Issue-Source: trace-sweep-divergence
Issue-Trace: eks-list-access-entries-page-size-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eks-list-access-entries-page-size-edge eks-list-access-policies-page-size-edge eks-list-pod-identity-associations-max-results-edge describe-cluster-versions-max-results-edge eks-anywhere-subscriptions-list-max-results-edge
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks|ListAccessEntries|4xx->4xx|$.message
Issue-Key: eks|ListAccessPolicies|4xx->4xx|$.message
Issue-Key: eks|ListPodIdentityAssociations|4xx->4xx|$.message
Issue-Key: eks|DescribeClusterVersions|4xx->4xx|$.message
Issue-Key: eks|ListEksAnywhereSubscriptions|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 942b98dfc0f40e999d61621659ed6f0246a1311c

# eks maxResults range refusals use one generic sentence instead of each operation's AWS wording

> _Note: this issue was identified against the code base at commit `942b98dfc0f40e999d61621659ed6f0246a1311c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAccessEntries

## Description
Five net-new causes, one per operation. Every EKS paginated read that refuses an out-of-range maxResults answers with a single shared sentence, 'maxResults needs to be between 1 and 100', regardless of operation. AWS does not have one sentence here: each operation family words the refusal differently, and two of them interpolate values from the request or from the member's modeled range. The HTTP status (400) is correct in all five; only the message body diverges, so the whole bundle is a message-fidelity fault in the shared maxResults validator.

Cause 1 of 5 — ListAccessEntries (fixture eks-list-access-entries-page-size-edge, step task#1).
AWS: Smithy: ListAccessEntries.maxResults targets ListAccessEntriesRequestMaxResults with @range min 1, max 100; modeled error InvalidParameterException (httpError 400). The recorded response is HTTP 400 with message 'maxResults must be a number between 1 and 100.' The whole sentence is fixed text; its only variable parts are the two bounds, which are the member's modeled @range min and max, and it ends in a period.
Emulator: HTTP 400 with message 'maxResults needs to be between 1 and 100' — different verb phrase ('needs to be' for 'must be a number'), different bound separator, and no terminal period.
Why: a client or test that discriminates the paging-bound refusal by its message text (the only distinguishing content, since InvalidParameterException is shared with many other refusals on this operation) does not match, and surfaces an unrecognised error to the caller instead of clamping its page size.
Fix: the shared maxResults range validation used by the EKS list handlers — it must carry per-operation wording rather than one hard-coded sentence.
Traces: eks-list-access-entries-page-size-edge#task#1.

Cause 2 of 5 — ListAccessPolicies (fixture eks-list-access-policies-page-size-edge, step task#1).
AWS: Smithy: ListAccessPolicies.maxResults targets ListAccessPoliciesRequestMaxResults with @range min 1, max 100. The model binds only ServerException to this operation, so the 400 class is recorded behavior only: the recording shows HTTP 400 with message 'maxResults must be a number between 1 and 100.' — same fixed sentence as Cause 1, bounds from the modeled @range.
Emulator: HTTP 400 with 'maxResults needs to be between 1 and 100'.
Why: same as Cause 1 — the refusal is unrecognisable to a client matching AWS's sentence.
Fix: same validator, ListAccessPolicies path.
Traces: eks-list-access-policies-page-size-edge#task#1.

Cause 3 of 5 — ListPodIdentityAssociations (fixture eks-list-pod-identity-associations-max-results-edge, step task#1).
AWS: Smithy: ListPodIdentityAssociations.maxResults targets ListPodIdentityAssociationsMaxResults with @range min 1, max 100; modeled error InvalidParameterException (httpError 400). Recorded response: HTTP 400, message 'maxResults must be a number between 1 and 100.' — fixed sentence, bounds from the modeled range.
Emulator: HTTP 400 with 'maxResults needs to be between 1 and 100'.
Why: same as Cause 1.
Fix: same validator, ListPodIdentityAssociations path.
Traces: eks-list-pod-identity-associations-max-results-edge#task#1.

Cause 4 of 5 — DescribeClusterVersions (fixture describe-cluster-versions-max-results-edge, step task#1; cluster also covers task#2 and task#3 of the same fixture).
AWS: Smithy: DescribeClusterVersions.maxResults targets DescribeClusterVersionMaxResults with @range min 1, max 100; modeled error InvalidParameterException (httpError 400). Recorded response: HTTP 400 with message 'MaxResults must be between 0 to 100'. This operation words it differently from the access-entry family: the member name is rendered capitalised ('MaxResults'), the phrasing is 'must be between <low> to <high>', the low bound is rendered 0 rather than the modeled minimum 1, and there is no terminal period. All of that is fixed text for this operation; nothing in it comes from the request.
Emulator: HTTP 400 with 'maxResults needs to be between 1 and 100' — lower-case member name, different phrasing, different low bound.
Why: this is the operation whose refusal text differs most from the emulator's single sentence, so a client that keys on AWS's DescribeClusterVersions wording never recognises the emulator's refusal; it also reports a different accepted lower bound to anyone reading the message, so a caller retrying with maxResults=0 gets inconsistent guidance between AWS and the emulator.
Fix: the DescribeClusterVersions handler's maxResults validation must emit its own sentence rather than delegating to the shared one.
Traces: describe-cluster-versions-max-results-edge#task#1 (and #task#2, #task#3).

Cause 5 of 5 — ListEksAnywhereSubscriptions (fixture eks-anywhere-subscriptions-list-max-results-edge, step task#1).
AWS: Smithy: ListEksAnywhereSubscriptions.maxResults targets ListEksAnywhereSubscriptionsRequestMaxResults with @range min 1, max 100; modeled errors include ClientException and InvalidParameterException (both httpError 400). Recorded response: HTTP 400 with message of the form 'value <supplied> for MaxResults is greater than required maximum <max>'. The fixed text is 'value ... for MaxResults is greater than required maximum ...'; the variable parts are the value taken from the request's maxResults query parameter and the limit taken from the member's modeled @range max. In the recording those filled in as 101 and 100, which are that run's values and not part of the requirement.
Emulator: HTTP 400 with the static 'maxResults needs to be between 1 and 100' — it neither echoes the supplied value nor uses the greater-than-maximum phrasing.
Why: AWS's message for this operation is value-bearing — it tells the caller which value was rejected — and a client that parses the offending value out of the sentence to clamp and retry gets nothing from the emulator. It also cannot distinguish an over-maximum from an under-minimum refusal, which AWS words separately here.
Fix: the ListEksAnywhereSubscriptions handler's maxResults validation must render the over-maximum template with the request's value.
Traces: eks-anywhere-subscriptions-list-max-results-edge#task#1.

## Evidence
All five steps: expected HTTP 400, got HTTP 400 — status matches, $.message diverges.

1. ListAccessEntries (eks-list-access-entries-page-size-edge#task#1): expected '$.message' = 'maxResults must be a number between 1 and 100.', got 'maxResults needs to be between 1 and 100'.
2. ListAccessPolicies (eks-list-access-policies-page-size-edge#task#1): expected 'maxResults must be a number between 1 and 100.', got 'maxResults needs to be between 1 and 100'.
3. ListPodIdentityAssociations (eks-list-pod-identity-associations-max-results-edge#task#1): expected 'maxResults must be a number between 1 and 100.', got 'maxResults needs to be between 1 and 100'.
4. DescribeClusterVersions (describe-cluster-versions-max-results-edge#task#1, also task#2 and task#3): expected 'MaxResults must be between 0 to 100', got 'maxResults needs to be between 1 and 100'.
5. ListEksAnywhereSubscriptions (eks-anywhere-subscriptions-list-max-results-edge#task#1): expected 'value 101 for MaxResults is greater than required maximum 100' (101 = the request's maxResults, 100 = the modeled @range max), got 'maxResults needs to be between 1 and 100'.

Model grounding (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json): each operation's maxResults member carries @range {min: 1, max: 100}; InvalidParameterException is httpError 400 and models an optional 'message' member.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. GET /clusters/<cluster>/access-entries?maxResults=0 (or any value outside 1..100) -> observe HTTP 400 and read $.message.
3. GET /access-policies?maxResults=0 -> read $.message.
4. GET /clusters/<cluster>/pod-identity-associations?maxResults=0 -> read $.message.
5. GET /cluster-versions?maxResults=<out-of-range> -> read $.message; AWS answers 'MaxResults must be between 0 to 100'.
6. GET /eks-anywhere-subscriptions?maxResults=101 -> read $.message; AWS echoes the supplied value in 'value 101 for MaxResults is greater than required maximum 100'.
In every case the emulator returns the same sentence 'maxResults needs to be between 1 and 100'.
