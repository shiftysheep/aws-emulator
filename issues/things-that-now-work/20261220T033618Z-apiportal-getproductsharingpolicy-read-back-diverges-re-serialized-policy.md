Issue-Source: trace-sweep-divergence
Issue-Trace: apiportal-product-sharing-policy-lifecycle
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apiportal-product-sharing-policy-lifecycle
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal|GetProductSharingPolicy|2xx->2xx|$.policyDocument
Issue-Key: apiportal|GetProductSharingPolicy|2xx->2xx|$.tags
Issue-Key: apiportal|GetProductSharingPolicy|4xx->2xx|$.message
Issue-Key: apiportal|GetProductSharingPolicy|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apiportal|GetProductSharingPolicy|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: ef59846ac0efd4b2586d9bbf191792ee08b20353

# apiportal GetProductSharingPolicy read-back diverges: re-serialized policy document, omitted empty tags map, and a stale 200 after the policy is removed

> _Note: this issue was identified against the code base at commit `ef59846ac0efd4b2586d9bbf191792ee08b20353`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProductSharingPolicy

## Description
Three net-new causes on the product sharing-policy sub-resource (`GET /products/{productId}/sharingpolicy`). All three are reported by GetProductSharingPolicy, which is why they are bundled; a fixer must close all THREE before submitting.

Cause 1 of 3: the reported policyDocument is not the document that was stored, it is a re-serialized one (fixture apiportal-product-sharing-policy-lifecycle, step task#4).
AWS: recorded behavior only. `GetProductSharingPolicyResponse.policyDocument` is a required string (Smithy: GetProductSharingPolicy output member `policyDocument` -> `PolicyDocument`, @length min 1 max 307200); the model says nothing about normalizing its contents. The recording shows the service reporting the single-action statement with `Action` in its SCALAR string form, i.e. `"Statement":[{...,"Action":"apiportal:GetProduct",...}]`. The service-identifier/action-name pair, the principal, the resource ARN and the `Version` value are all values taken from the request; the requirement is only that the document the read reports is the document the policy carries, rendered the way the recording shows a single-valued `Action` rendered (a scalar string, not a one-element array).
Emulator: answers 200 but reports `"Action":["apiportal:GetProduct"]` — the one-element array form — for the same stored policy, i.e. the document is parsed and re-emitted with each IAM policy field widened to its list form rather than reported in the form the recording shows.
Why: a client that reads the policy back, edits it and PUTs it again, or that diffs the stored document against the one it submitted, sees a document that is not byte-equal to the recorded/real one; any client comparing `policyDocument` for equality (drift detection, idempotent re-apply, config-management tooling) reports a spurious change on every read.
Fix: the GetProductSharingPolicy handler / its serialization of the stored policy — the policy document must be reported in the stored form rather than round-tripped through an IAM-policy model that canonicalizes `Action` to a list. Hypothesis: the store keeps the document as submitted (`SharingPolicy.policy_document`, "kept as submitted"), so the widening is introduced either by the put-side read of the document or by whatever re-renders it on the read path.

Cause 2 of 3: the response omits `tags` entirely where the recording carries an empty map (same fixture apiportal-product-sharing-policy-lifecycle, step task#4).
AWS: recorded behavior only. The recorded 200 response for a sharing policy carrying no tags contains `"tags": {}` — the member is PRESENT and empty. (Smithy: GetProductSharingPolicy output member `tags` -> `Tags`, a map with @length min 1 max 50; Hypothesis: that length bound governs what a request may SUPPLY, not whether the read reports the member, since the recording plainly reports an empty map.)
Emulator: omits `tags` from the body altogether when the policy carries no tags (the state helper deliberately answers `None` for an empty tag map, citing `Tags` @length min 1).
Why: a client that reads `response['tags']` to enumerate or diff the policy's tags gets a missing key instead of an empty map, so a generated SDK surfaces it as absent/null and tag-reconciliation logic takes the "unknown" branch rather than the "no tags" branch.
Fix: the GetProductSharingPolicy handler / its output construction (and the shared sharing-policy tag reporter it calls) must report an empty tag set as an empty map rather than omitting the member.

Cause 3 of 3: after the sharing policy is removed, the read still answers 200 with the stale policy instead of 404 (fixture apiportal-product-sharing-policy-lifecycle, step task#6).
AWS: `ResourceNotFoundException`, HTTP 404 (Smithy: GetProductSharingPolicy errors include ResourceNotFoundException @httpError 404, "The requested resource does not exist, or you do not have access to it"). The recorded refusal message for a product that exists but carries no sharing policy is `Sharing policy does not exist` — the entire sentence is fixed text, with no part of the request interpolated into it (the product is already named by the URI the caller wrote). That is the same sentence this service's own state module already defines as SHARING_POLICY_NOT_FOUND_MESSAGE.
Emulator: answers HTTP 200 with the previously stored policy body; `message` is absent (expected `Sharing policy does not exist`) and no `x-amzn-errortype` header is sent.
Why: a client cannot tell that the sharing policy was removed — a read after removal reports the product as still shared with the old principals, so revocation appears to have silently failed and any client that gates access decisions or reconciliation on this read keeps acting on a policy that no longer exists.
Fix: the removal path must actually clear the product's sharing-policy record so the GetProductSharingPolicy handler's existing "product exists but carries no policy" branch is reached. Note: `DeleteProductSharingPolicy` in this service is still an unimplemented scaffold (501), which is the likely upstream reason the record is never cleared; that stub is owned by the open issue `20261220T002749Z-apiportal-deleteproductsharingpolicy-stub.md`. That issue does NOT cover this divergence — it asserts nothing about what the READ answers afterwards — so this cause must be confirmed by re-replaying step task#6 after the removal path works. Also note the open issue `20261216T191929Z-apiportal-getproductsharingpolicy-stub.md`, which describes GetProductSharingPolicy as an unimplemented 501 scaffold: it is stale, the operation now answers 200, and none of the three causes above are covered by it.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, /__admin/health 200).

Cause 1 + Cause 2 — fixture `apiportal-product-sharing-policy-lifecycle`, step `task#4`, GetProductSharingPolicy, expected 200 / actual 200:
  $.policyDocument: value_mismatch
    expected: {"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":"apiportal:GetProduct","Resource":"arn:aws:apiportal:<region>:<account>:products/<productId>"}]}
    actual:   {"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":["apiportal:GetProduct"],"Resource":"arn:aws:apiportal:<region>:<account>:products/<productId>"}]}
    (the account id, region and product id are per-run values; the divergence is the scalar `"Action":"..."` vs the one-element array `"Action":["..."]`)
  $.tags: missing (expected {}, got None)

Cause 3 — fixture `apiportal-product-sharing-policy-lifecycle`, step `task#6`, GetProductSharingPolicy:
  status: expected 404, got 200
  $.message: missing (expected 'Sharing policy does not exist', got None)
  $headers.x-amzn-errortype: missing (expected a modeled error type, got None)

Neither cluster carries a `stub_path` or an `owned_by` owner in the replay report, so neither is covered by an already-filed issue.

Model evidence (smithy_query, services/service-com-amazonaws-apiportal-apiportalcontrolservice/smithy-model/com-amazonaws-apiportal-apiportalcontrolservice.json):
  GetProductSharingPolicy: GET /products/{productId}/sharingpolicy, success 200; output { productId (required), policyDocument (required, @length 1..307200), tags (Tags map, @length 1..50) }; errors AccessDeniedException 403, BadRequestException 400, LimitExceededException 429, ResourceNotFoundException 404.

## Steps to Reproduce
1. Boot the apiportal emulator from this checkout.
2. Replay fixture `apiportal-product-sharing-policy-lifecycle`.
3. At step `task#4`, GetProductSharingPolicy answers 200 but renders the stored policy's single-valued `Action` as a one-element array instead of the scalar string, and omits `tags` instead of reporting an empty map (Causes 1 and 2).
4. At step `task#6`, after the step that removes the product's sharing policy, GetProductSharingPolicy answers 200 with the stale policy instead of 404 ResourceNotFoundException with message `Sharing policy does not exist` (Cause 3).
5. Confirm the fix by re-replaying BOTH `apiportal-product-sharing-policy-lifecycle#task#4` and `apiportal-product-sharing-policy-lifecycle#task#6`.
