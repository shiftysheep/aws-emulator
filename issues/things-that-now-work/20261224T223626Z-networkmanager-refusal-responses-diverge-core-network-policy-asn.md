Issue-Source: trace-sweep-divergence
Issue-Trace: core-network-policy-document-refusals-store-no-version
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: core-network-policy-document-refusals-store-no-version networkmanager-network-scope-principal-disassociation-of-unknown-scope-refused
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager|PutCoreNetworkPolicy|4xx->4xx|$.Errors[*].Message
Issue-Key: networkmanager|DisassociateNetworkScopePrincipal|4xx->4xx|$.message
Issue-Key: networkmanager|DisassociateNetworkScopePrincipal|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|DisassociateNetworkScopePrincipal|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: c2765e81953d57ecd90331726393cac1c75f91d4

# networkmanager refusal responses diverge: core-network-policy ASN-range error text and unknown-network-scope principal disassociation

> _Note: this issue was identified against the code base at commit `c2765e81953d57ecd90331726393cac1c75f91d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutCoreNetworkPolicy

## Description
The networkmanager emulator is bootstrapped and serving, but two of its refusal paths answer with a body/status that a client cannot branch on the way it can on AWS. This issue bundles 2 net-new causes; both must be closed before submitting. Neither is covered by any open issue (the open SSE-Connect issues 20261217T030949Z-networkmanager-sse-connect-validation-refusals-carry-no-message.md and 20261220T102055Z-networkmanager-sse-connect-validationexception-bodies-omit-the-required.md, and the customer-gateway issue 20261221T133405Z-networkmanager-customer-gateway-association-errors-use-the-wrong.md, own other operations).

Cause 1 of 2: PutCoreNetworkPolicy reports an invalid ASN range with its own prose instead of AWS's policy-validation message.
AWS: Smithy (services/service-com-amazonaws-networkmanager-networkmanager): PutCoreNetworkPolicy POST /core-networks/{CoreNetworkId}/core-network-policy, error CoreNetworkPolicyException @httpError 400 with required Message and Errors: list<CoreNetworkPolicyError{ErrorCode (required), Message (required), Path}>. For an asn-ranges entry whose left endpoint exceeds its right endpoint, the recorded response is HTTP 400 CoreNetworkPolicyException whose Errors[0].Message is the fixed AWS text "<path>: the left endpoint of ASN ranges must be less than or equal to the right endpoint and the left/right end points must in 16 bit range [64512,65534}] or 32-bit range [4200000000,4294967294]" (that bracket/brace typo and the two literal range bounds are AWS's own fixed text and must be reproduced verbatim). The only variable part is the leading JSON path of the offending element, taken from the submitted policy document ($.core-network-configuration.asn-ranges[<n>] for the n-th entry); the two ASN values from the request appear nowhere in the message. Recorded behavior only for the exact wording — the model documents the shape, not the text.
Emulator: answers the correct status 400 but with Errors[0].Message = "$.core-network-configuration.asn-ranges[0]: start ASN 64705 is greater than end ASN 64700" — emulator-authored prose that interpolates the two request ASN values and drops AWS's statement of the permitted 16-bit and 32-bit ranges.
Why: callers and IaC tooling (CloudFormation/CDK Cloud WAN policy validation, console policy editors) surface CoreNetworkPolicyError.Message verbatim to operators and some match on it to classify a policy error; against the emulator the operator never learns which ASN ranges are legal, and any wording-sensitive assertion or log-matching rule that works on AWS fails here.
Fix: the policy-document validator behind PutCoreNetworkPolicy — the ASN-range rule that builds the CoreNetworkPolicyError entry must emit AWS's fixed sentence with only the JSON path substituted, rather than formatting the request's values into a sentence of its own.
Traces: core-network-policy-document-refusals-store-no-version#task#5.

Cause 2 of 2: DisassociateNetworkScopePrincipal on an unknown network scope answers 404 ResourceNotFoundException instead of AWS's 403 frontend authorization refusal.
AWS: Smithy: DisassociateNetworkScopePrincipal DELETE /network-scopes/{NetworkScopeId}/principals/{Principal}, both members @required @httpLabel; modeled errors include AccessDeniedException @httpError 403 (required Message, plus ReasonCode) and ResourceNotFoundException @httpError 404. Recorded behavior only: for this request AWS refuses before the operation is dispatched and returns HTTP 403 with a body carrying the lowercase member "message" set to the fixed text "Unable to determine service/operation name to be authorized" — the whole string is fixed text with no variable part, and notably it is NOT the modeled AccessDeniedException body (which spells the member "Message"), so the existence of the scope is never consulted. Hypothesis: the DELETE route with a principal label is not resolvable to an authorizable service/operation name at the AWS frontend, so every call on this path is refused identically.
Emulator: returns HTTP 404 with x-amzn-errortype ResourceNotFoundException and $.message "Network scope network-scope-0123456789abcdef0 not found." — it dispatches the operation, looks the scope up in state, and reports the lookup result.
Why: a client gets a retriable/branchable "not found" where AWS gives an unconditional authorization refusal. Code that treats 404 on this path as "already disassociated / nothing to do" (the natural reading for an @idempotent delete) proceeds on the emulator and then breaks against AWS, which refuses the call outright regardless of state; error-handling tests that assert 403 fail here.
Fix: the DisassociateNetworkScopePrincipal route/handler — this path must short-circuit to the 403 frontend refusal body before any state lookup, instead of resolving the scope id and raising ResourceNotFoundException from state.
Traces: networkmanager-network-scope-principal-disassociation-of-unknown-scope-refused#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, 507/522 steps passed, 13 divergence clusters).

Cause 1 — fixture core-network-policy-document-refusals-store-no-version, step task#5, PutCoreNetworkPolicy, expected 400 / actual 400:
  $.Errors[0].Message: value_mismatch
    expected: '$.core-network-configuration.asn-ranges[0]: the left endpoint of ASN ranges must be less than or equal to the right endpoint and the left/right end points must in 16 bit range [64512,65534}] or 32-bit range [4200000000,4294967294]'
    actual:   '$.core-network-configuration.asn-ranges[0]: start ASN 64705 is greater than end ASN 64700'
  (divergence_key service=networkmanager|PutCoreNetworkPolicy|status=400->400|keys=$.Errors[0].Message)

Cause 2 — fixture networkmanager-network-scope-principal-disassociation-of-unknown-scope-refused, step task#1, DisassociateNetworkScopePrincipal, expected 403 / actual 404:
  status: expected 403, got 404
  $.message: value_mismatch
    expected: 'Unable to determine service/operation name to be authorized'
    actual:   'Network scope network-scope-0123456789abcdef0 not found.'
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
  (divergence_key service=networkmanager|DisassociateNetworkScopePrincipal|status=403->404|keys=$.message,$headers.x-amzn-errortype,status)

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture 'core-network-policy-document-refusals-store-no-version' step 'task#5' — PutCoreNetworkPolicy against an existing core network with a policy document whose core-network-configuration.asn-ranges[0] has a left endpoint greater than its right endpoint. Observe HTTP 400 CoreNetworkPolicyException whose Errors[0].Message is emulator prose naming the two request ASN values instead of AWS's fixed 'the left endpoint of ASN ranges must be less than or equal to the right endpoint ...' sentence prefixed by the element's JSON path.
4. Cause 2: replay fixture 'networkmanager-network-scope-principal-disassociation-of-unknown-scope-refused' step 'task#1' — DELETE /network-scopes/{NetworkScopeId}/principals/{Principal} for a network scope id that does not exist. Observe HTTP 404 with x-amzn-errortype ResourceNotFoundException and a '<id> not found.' message, where AWS answers HTTP 403 with body member 'message' = 'Unable to determine service/operation name to be authorized'.
5. Re-replay both fixture steps after the fix; both must pass.
