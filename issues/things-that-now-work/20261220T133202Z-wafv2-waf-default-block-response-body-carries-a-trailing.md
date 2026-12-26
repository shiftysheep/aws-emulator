Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wafv2.deploy-ipset-cloudformation-membership-enforced wafv2.deploy-webacl-cfn-blocks-matching-request wafv2.deploy-webacl-cloudformation-enforces-block-rule
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2.deploy-ipset-cloudformation-membership-enforced|run#20|AssertionError|assert member_body == '{"message":"Forbidden"}', f"expected WAF's default block body, got {member_body!r}"
Issue-Key: wafv2.deploy-webacl-cfn-blocks-matching-request|run#19|AssertionError|assert blocked_body == '{"message":"Forbidden"}', f"expected WAF's default block body, got {blocked_body!r}"
Issue-Key: wafv2.deploy-webacl-cloudformation-enforces-block-rule|run#17|AssertionError|assert blocked_body == '{"message":"Forbidden"}', f"expected WAF's default block body, got {blocked_body!r}"
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: a188c5c6c053b55c08305e62a47c5cb922a61342

# WAF default Block response body carries a trailing newline: data plane answers '{"message":"Forbidden"}\n' instead of '{"message":"Forbidden"}'

> _Note: this issue was identified against the code base at commit `a188c5c6c053b55c08305e62a47c5cb922a61342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BlockAction

## Description
Cause 1 of 1: the WAF data plane appends a trailing newline (0x0A) to the body of WAF's own default Block response.

AWS: a rule action or web ACL DefaultAction of BlockAction with no CustomResponse member makes WAF serve its own default blocked response. Smithy: BlockAction.CustomResponse is the OPTIONAL member that "Defines a custom response for the web request" (com.amazonaws.wafv2#BlockAction); CustomResponse.ResponseCode is @required with @range min 200 max 599, so when CustomResponse is absent nothing in the request selects a status or body and WAF's documented default applies. That default (recorded behavior only — the body is a data-plane constant the Smithy model does not model) is HTTP 403 with the response body exactly the 23 bytes `{"message":"Forbidden"}` — all fixed text, with no variable part taken from the request, the web ACL, the rule or the emulator's state, and NO trailing newline or other trailing whitespace.

Emulator: the status is right (403) but the served body is `{"message":"Forbidden"}\n` — the same fixed text with one extra 0x0A byte appended. Replay shows this on every default-Block path exercised in this service: an IPSet-membership Block rule (deploy-ipset-cloudformation-membership-enforced, assert at check line 109) and two header-match Block rules provisioned via CloudFormation (deploy-webacl-cfn-blocks-matching-request line 94, deploy-webacl-cloudformation-enforces-block-rule line 99). Each asserted `body == '{"message":"Forbidden"}'` and got `'{"message":"Forbidden"}\n'`. It is not a per-run value: the divergence is the constant's own bytes, identical across all three checks and independent of which rule, ACL or resource produced the block.

Why: a client that distinguishes a WAF block from an origin or gateway 403 does so by matching this exact body — WAF's documented default blocked response is the signal. Byte-exact comparisons (`body == '{"message":"Forbidden"}'`), hash/length checks, and strict JSON-document equality over the raw payload all fail against the emulator, so code that correctly identifies a WAF block in AWS misclassifies it here. Content-Length also disagrees with AWS by one byte for every blocked request.

Fix: the wafv2 data-plane Block-action response serializer — the branch that renders the default blocked response when BlockAction carries no CustomResponse should emit the body constant with no trailing newline. The same constant must stay newline-free wherever it is shared (default action blocks, rule action blocks, and managed-rule-group blocks that fall back to the default response). CustomResponse-driven bodies are a separate path and are not implicated by these checks.

Traces: wafv2.deploy-ipset-cloudformation-membership-enforced; wafv2.deploy-webacl-cfn-blocks-matching-request; wafv2.deploy-webacl-cloudformation-enforces-block-rule.

## Evidence
Expected (AWS): HTTP 403, body exactly `{"message":"Forbidden"}` (23 bytes, no trailing newline).
Actual (emulator): HTTP 403, body `{"message":"Forbidden"}\n` (24 bytes, trailing 0x0A).

Failing assertions, verbatim from the replay:
- check_wafv2_deploy_ipset_cloudformation_membership_enforced.py:109 — `assert member_body == '{"message":"Forbidden"}'` -> AssertionError: expected WAF's default block body, got '{"message":"Forbidden"}\n'
- check_wafv2_deploy_webacl_cfn_blocks_matching_request.py:94 — `assert blocked_body == '{"message":"Forbidden"}'` -> AssertionError: expected WAF's default block body, got '{"message":"Forbidden"}\n'
- check_wafv2_deploy_webacl_cloudformation_enforces_block_rule.py:99 — `assert blocked_body == '{"message":"Forbidden"}'` -> AssertionError: expected WAF's default block body, got '{"message":"Forbidden"}\n'

Fixed text vs variable parts: the entire body is fixed text. No name, id, value, limit, member name, timestamp or request id appears in it, so there is nothing here that may legitimately differ per run — the extra newline is the whole divergence.

## Steps to Reproduce
1. Create a REGIONAL WebACL whose DefaultAction is Allow and that carries one rule with Action={"Block":{}} (no CustomResponse) — e.g. an IPSet-membership statement, or a ByteMatchStatement on a request header. Provision it directly or via a CloudFormation AWS::WAFv2::WebACL/AWS::WAFv2::IPSet stack.
2. Associate the WebACL with a protected resource and wait for the association to take effect.
3. Send a request that matches the Block rule (a source address inside the IPSet, or the matching header value).
4. Read the response status and the RAW response body bytes.
Expected: 403 with body exactly `{"message":"Forbidden"}`.
Observed: 403 with body `{"message":"Forbidden"}\n` — one extra trailing 0x0A byte.

## Resolution
The trailing byte has no producer on this path: a `Block` with no `CustomResponse` makes WAF
serve nothing of its own (`src/service/edge.rs`, `EdgeDecision::custom_response` is `None` and
`EdgeAction::served_status` is `None`), and the protected resource's own service words the
whole `403` — for a REST stage, API Gateway's `WAF_FILTERED` gateway response, which ends at
its rendered document. All three recorded units replay clean.

Applying the rule the three checks assert one level more general — a `Block` serves exactly the
response its own configuration states and nothing else — turned up a case where the emulator
did NOT: a blocking action configured INSIDE a referenced rule group resolved its
`CustomResponseBodyKey` against the web ACL's `CustomResponseBodies` alone, so a key the rule
group defines in its own map (`RuleGroup$CustomResponseBodies`, where
`CustomResponse$CustomResponseBodyKey` says such a key is defined) served an EMPTY body with no
media type. The evaluation now carries the defining document's map with the terminating outcome
and resolves the key there, leaving every action the web ACL itself writes — a rule's own, the
`DefaultAction`, a `RuleActionOverride`'s `ActionToUse` — resolving in the web ACL's map as
before.

Pinned by `tests/all/blocked_request_response_envelope.rs`, whose rows span which part of the
evaluation blocked (a referenced group's own rule, a managed group's own rule, an overridden
group rule, a rule referencing an `IPSet` the caller's address is in), which document defines
the payload, and its form (compact JSON, text that is not JSON, text ending in a line feed) —
asserting the served bytes verbatim, or that nothing of WAF's is served at all and the refusal
is left to the protected resource under `403`. `tests/all/data_plane_request_inspection.rs`
covers the same rule for the parts of the evaluation the web ACL itself holds.
