Issue-Source: trace-sweep-divergence
Issue-Trace: elb-proxy-internal-proxy-tag-round-trip
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elb-proxy-internal-proxy-tag-round-trip
Issue-Shape-Id: com.amazonaws.elbproxy#ELBProxy
Issue-Key: elb-proxy|TagResource|4xx->2xx|$
Issue-Key: elb-proxy|TagResource|4xx->2xx|status
Issue-Key: elb-proxy|ListTagsForResource|2xx->2xx|$.tags.aws:owner
Issue-Key: elb-proxy|ListTagsForResource|2xx->2xx|$.tags.stage
Issue-Finder-Service: com.amazonaws.elbproxy#ELBProxy
Issue-Trace-Services: com.amazonaws.elbproxy#ELBProxy
Issue-Commit: 2d47e9239144864fbe110db1808d1ff41dbdd183

# elb-proxy tagging accepts reserved aws: tag keys and reports tags the resource should not carry

> _Note: this issue was identified against the code base at commit `2d47e9239144864fbe110db1808d1ff41dbdd183`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
The tag round-trip for a proxy diverges twice: a write of a reserved `aws:`-prefixed key is accepted instead of refused, and the subsequent read then reports a tag set that does not match what the round trip should have left.

Cause 1 of 2: TagResource does not refuse reserved `aws:` tag keys.
AWS: tag keys beginning with `aws:` are reserved for AWS and cannot be written by a caller; the request is refused whole with HTTP 400 `ValidationException` (Smithy: TagResource errors include ValidationException, httpError 400, `com.amazon.coral.validate#ValidationException`; the reserved-prefix rule itself is recorded behavior only — the model's TagMap/TagKey carry no pattern excluding it). The recorded refusal body is `{"__type": "com.amazon.coral.validate#ValidationException", "message": "An error occurred when calling the tagresource operation: Tag keys beginning with aws: are reserved for AWS use."}`. In that message the fixed text is "An error occurred when calling the " + " operation: Tag keys beginning with aws: are reserved for AWS use."; the one variable part is the operation name, lower-cased, as the request invoked it (`tagresource`). No tag from the refused request is written — the whole write is rejected before any of it is applied, as the handler already does for the per-resource ceiling.
Emulator: answers HTTP 200 with an empty body `{}` and stores the reserved key. The handler validates only resource existence and the tags-per-resource ceiling and then inserts every submitted key unconditionally, so `aws:owner` lands in the proxy's tag set.
Why: a client gets a success for a write AWS rejects, so (a) code paths that assert the reserved-prefix guard — IaC validators, tag-policy tests, anything asserting that `aws:` keys cannot be user-written — pass against the emulator and fail against AWS, and (b) the resource is left carrying an `aws:`-namespaced tag that AWS reserves for its own metadata, poisoning every later read, listing and tag-based filter.
Fix: TagResource's validation, before any insert: refuse a request carrying any key with the reserved `aws:` prefix with the modeled 400 ValidationException and the message wording above, leaving the tag set untouched. The same rule belongs on the shared tag helper so the removal path gets it too. Traces for the code sites: services/service-com-amazonaws-elbproxy-elbproxy/src/ops/tag_resource.rs lines 166-203 (existence and ceiling checks, then the unconditional insert loop) and src/state/tags.rs (no reserved-prefix helper exists).
Traces: fixture `elb-proxy-internal-proxy-tag-round-trip`, step `task#13`.

Cause 2 of 2: ListTagsForResource reports tags the round trip should have left absent.
AWS: `ListTagsForResourceResponse$tags` reports exactly the tag set the resource holds after the preceding writes and removals (Smithy: ListTagsForResource -> ListTagsForResourceOutput.tags, TagMap, readonly). At this point in the round trip the recorded response carries neither the caller tag written earlier in the fixture nor any `aws:`-prefixed key: the reserved-key write was refused (Cause 1) so it was never stored, and the removal that precedes this read took the caller key off.
Emulator: answers 200 with both keys still present — the reserved key it should never have accepted, plus the caller key the removal was supposed to delete, reported as extra members of `$.tags`.
Why: the tag set a client reads back does not reflect the writes and removals it performed. A client that removes a tag and re-reads to confirm sees it still there, and one that lists tags to decide policy sees a reserved `aws:` key no AWS account would return — so tag-driven logic (cost allocation, access conditions, cleanup loops) acts on state AWS never had.
Fix: part of this clears once Cause 1 stops storing reserved keys; the remainder is the removal path — UntagResource is still the 501 scaffold at services/service-com-amazonaws-elbproxy-elbproxy/src/ops/untag_resource.rs line 157, so no removal ever reaches the proxy record and ListTagsForResource keeps reporting removed keys. Implement the removal against the shared tag state (src/state/tags.rs `resource_tags_mut`) so the read projects what the round trip left. ListTagsForResource itself projects state faithfully; both halves of this cause are in the write/remove side.
Traces: fixture `elb-proxy-internal-proxy-tag-round-trip`, step `task#15`.

No open elb-proxy issue covers either cause: the open ones are the CreateProxy IP-addressability validation issue and the GetProxyAttributes / ListCertificateAssociations / DisassociateCertificate / GetProxyUpdate stubs. The reserved-`aws:` issues filed for chime-sdk-* services are different services and do not cover this one.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200, data listener :39087).

Cause 1 — service=elb-proxy|TagResource|status=400->200|keys=$,status:
  status: expected 400, got 200
  $: empty_body (expected {'__type': 'com.amazon.coral.validate#ValidationException', 'message': 'An error occurred when calling the tagresource operation: Tag keys beginning with aws: are reserved for AWS use.'}, got {})
  fixture elb-proxy-internal-proxy-tag-round-trip, step task#13; affected_count 1.
  Expected: 400 with __type `com.amazon.coral.validate#ValidationException` and that message (fixed text around the lower-cased operation name), nothing stored.
  Actual: 200 with body `{}`, reserved key stored.

Cause 2 — service=elb-proxy|ListTagsForResource|status=200->200|keys=$.tags.aws:owner,$.tags.stage:
  $.tags.stage: extra (expected None, got 'beta')
  $.tags.aws:owner: extra (expected None, got 'platform')
  fixture elb-proxy-internal-proxy-tag-round-trip, step task#15; affected_count 1.
  Expected: a tag set carrying neither the caller key removed earlier in the round trip nor any `aws:`-prefixed key.
  Actual: both still reported.

Code sites in the checkout: src/ops/tag_resource.rs:166-203 (no reserved-prefix check before the insert loop), src/state/tags.rs:19-65 (ceiling and accessors only), src/ops/untag_resource.rs:157 (`Scaffolded::not_implemented("UntagResource")`).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Cause 1: fixture elb-proxy-internal-proxy-tag-round-trip, step task#13 — TagResource against the proxy's ARN with a tag key beginning `aws:`. Observe 200 + `{}` instead of 400 ValidationException with the reserved-key message.
4. Cause 2: same fixture, step task#15 — ListTagsForResource on the same ARN after the earlier caller tag was removed. Observe the removed caller key and the reserved `aws:` key both still reported in $.tags.
