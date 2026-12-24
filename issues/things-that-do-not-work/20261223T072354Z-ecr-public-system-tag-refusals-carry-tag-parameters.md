Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr-public.tag-resource-invalid-key-characters-rejected ecr-public.tag-resource-reserved-prefix ecr-public.untag-resource-reserved-key-and-deleted-repository-rejected ecr-public.untag-resource-system-tag-key-rejected
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public.tag-resource-invalid-key-characters-rejected|run#11|AssertionError|assert (err.get("Code"), err.get("Message")) == expected, f"expected {expected}, got {err}"
Issue-Key: ecr-public.tag-resource-reserved-prefix|run#6|AssertionError|assert (err.get("Code"), err.get("Message")) == expected, f"expected {expected}, got {err}"
Issue-Key: ecr-public.untag-resource-reserved-key-and-deleted-repository-rejected|run#13|AssertionError|assert reserved == (
Issue-Key: ecr-public.untag-resource-system-tag-key-rejected|run#10|AssertionError|assert lone == ("InvalidTagParameterException", _SYSTEM_TAGS), (
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: 105e7e79d0f8ad9edb876ce942240b732ad60ce6

# ECR Public system-tag refusals carry "Tag parameters are invalid" instead of AWS's "Caller is an end user and not allowed to mutate system tags" (TagResource and UntagResource)

> _Note: this issue was identified against the code base at commit `105e7e79d0f8ad9edb876ce942240b732ad60ce6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UntagResource

## Description
Behavioral replay of simparity-behavioral-aws-v1 against this checkout (140 checks, 119 passed, 85.0%; emulator_up, bootstrap_signal=false). ecr-public IS stood up in this checkout (crate service-com-amazonaws-ecrpublic-spencerfrontendservice, bootstrapped), so this is a fidelity finding, not a bootstrap gap. TWO causes, both grounded in failing behavioral checks.

Note on overlap: open issue 20261223T022507Z-ecr-public-tagresource-refuses-a-system-tag-with.md (wire corpus) describes the TagResource half of this from a different corpus; the behavioral checks below were NOT marked as owned by it, so Cause 1 is filed with its own replay keys and Cause 2 (UntagResource) is net-new relative to that issue's cause list.

=== Cause 1 of 2: TagResource refuses a reserved aws: tag key with the generic tag-parameter message ===
AWS: Smithy (services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json) models TagResource input {resourceArn: Arn @required @length 1..2048, tags: TagList @required @length 0..200} with errors InvalidParameterException, InvalidTagParameterException, RepositoryNotFoundException, TooManyTagsException, UnsupportedCommandException (all client, httpError 400 defaulted) and ServerException (500). The model documents InvalidTagParameterException only as the tag key/value LENGTH class ("Tag keys can have a maximum character length of 128 characters, and tag values can have a maximum length of 256 characters.") and says nothing about reserved keys, so for the reserved-namespace message this is recorded behavior only: an ordinary (non-service) caller that submits a tag whose key lies in the reserved `aws:` namespace is refused HTTP 400, error code InvalidTagParameterException, message "Caller is an end user and not allowed to mutate system tags". That message is ENTIRELY fixed text — it has no variable parts: it does not embed the offending tag key, the resourceArn, the registry id or the caller identity. It is a refusal class distinct from a merely malformed tag (length/character violations), which keeps the generic tag-parameter wording.
Emulator: status 400 and error code InvalidTagParameterException are correct, but the message is "Tag parameters are invalid" — the service's single shared system-tag constant. So the reserved-namespace class and the malformed-tag class are indistinguishable on the wire.
Why: 400 + InvalidTagParameterException is the same for both classes, so the message is the only discriminator. A client that reconciles tags (strip the aws:-prefixed keys and retry) keys on the system-tag sentence; against this emulator it instead sees "your tag parameters are malformed", so it either loops on an unchanged request or surfaces a wrong diagnosis to the user. Automation written against AWS's text never takes the strip-and-retry branch at all.
Fix: the reserved-key refusal text used by TagResource's tag validation (the shared system-tag message in the service's state module, reached from the write path that builds a repository's stored tags) must be AWS's fixed sentence; the generic tag-parameter wording must stay only on the malformed/length class.
Traces: ecr-public.tag-resource-invalid-key-characters-rejected, ecr-public.tag-resource-reserved-prefix. Both assert ('InvalidTagParameterException', 'Caller is an end user and not allowed to mutate system tags') and the emulator answered {'Code': 'InvalidTagParameterException', 'Message': 'Tag parameters are invalid'}. Code citation: services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/state.rs:2368 defines SYSTEM_TAG_KEY_MESSAGE = "Tag parameters are invalid" (reserved prefix at state.rs:408).

=== Cause 2 of 2: UntagResource refuses a reserved aws: tag key with the same generic message ===
AWS: Smithy models UntagResource input {resourceArn: Arn @required @length 1..2048, tagKeys: TagKeyList @required @length 0..200} with the same error set as TagResource (InvalidParameterException, InvalidTagParameterException, RepositoryNotFoundException, TooManyTagsException, UnsupportedCommandException at 400; ServerException at 500). The model states nothing about reserved keys, so recorded behavior only: naming a key in the reserved `aws:` namespace in tagKeys — alone, or alongside user keys — is refused HTTP 400 InvalidTagParameterException with the fixed message "Caller is an end user and not allowed to mutate system tags" (no variable parts), the request removes NOTHING (not even the user keys listed beside the reserved one), and the refusal is decided before the repository is resolved.
Emulator: the refusal is raised at the right point and with the right code/status, and the tag set is correctly left untouched, but the message is again "Tag parameters are invalid".
Why: same client consequence as Cause 1 on the removal path — a caller cannot distinguish "you may not delete aws:-prefixed tags" from "your tagKeys list is malformed", so tag-cleanup tooling that re-issues the request without reserved keys never recognises the condition. It is a second surface of the same defect and must be closed on both paths.
Fix: UntagResource's tagKeys validation (services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/ops/untag_resource.rs maps crate::state::TagProblem::InvalidTagParameter onto InvalidTagParameterException) must carry AWS's fixed system-tag sentence; correcting the shared constant fixes both paths, but BOTH causes must be re-replayed before this issue is closed.
Traces: ecr-public.untag-resource-reserved-key-and-deleted-repository-rejected (untagging key "aws:stage" answered ('InvalidTagParameterException', 'Tag parameters are invalid')), ecr-public.untag-resource-system-tag-key-rejected (untagging "aws:origin" alone, and "owner"+"aws:origin"+"stage" together, answered the same). Code citation: state.rs:2423 removed_tag_keys returns TagProblem::InvalidTagParameter(SYSTEM_TAG_KEY_MESSAGE).

## Evidence
Behavioral suite simparity-behavioral-aws-v1: Total 119/140 passed (85.0%); mismatched 20, errored 1, skipped 0, unloadable 0. Per-service: ecr-public 119/139 (86%), 20 failed. The four checks below are the only ecr-public failures not marked ALREADY FILED (unimplemented scaffold stub) or OWNED by an existing open issue.

[mismatch] ecr-public.tag-resource-reserved-prefix
  TagResource(resourceArn=<repo arn>, tags=[{Key: "aws:reserved", Value: "x"}])
  expected ('InvalidTagParameterException', 'Caller is an end user and not allowed to mutate system tags')
  actual   {'Code': 'InvalidTagParameterException', 'Message': 'Tag parameters are invalid'}

[mismatch] ecr-public.tag-resource-invalid-key-characters-rejected
  TagResource(tags=[{Key: "aws:reserved-key", Value: "should-not-land"}])
  expected ('InvalidTagParameterException', 'Caller is an end user and not allowed to mutate system tags')
  actual   {'Message': 'Tag parameters are invalid', 'Code': 'InvalidTagParameterException'}

[mismatch] ecr-public.untag-resource-reserved-key-and-deleted-repository-rejected
  UntagResource(resourceArn=<repo arn>, tagKeys=["aws:stage"])
  expected ('InvalidTagParameterException', 'Caller is an end user and not allowed to mutate system tags')
  actual   ('InvalidTagParameterException', 'Tag parameters are invalid')

[mismatch] ecr-public.untag-resource-system-tag-key-rejected
  UntagResource(tagKeys=["aws:origin"]) and UntagResource(tagKeys=["owner", "aws:origin", "stage"])
  expected ('InvalidTagParameterException', 'Caller is an end user and not allowed to mutate system tags')
  actual   ('InvalidTagParameterException', 'Tag parameters are invalid')

Status and error code match in all four; only the message text diverges. Message anatomy: the expected sentence is 100% fixed text with no request- or state-derived substitutions, so no per-run value (repository name, registry id, tag key, request id, timestamp) is involved in this divergence.

Model corroboration (smithy_query query="operation" operation="TagResource,UntagResource" on services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json): both operations model InvalidTagParameterException as a client error at httpError 400 (defaulted); neither documents a reserved-namespace rule, hence the "recorded behavior only" basis for the message.

Source of the divergence in this checkout: services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/state.rs:2368 — `pub const SYSTEM_TAG_KEY_MESSAGE: &str = "Tag parameters are invalid";` — consumed by the write path (stored_tags) and by removed_tag_keys (state.rs:2423), which ops/untag_resource.rs:211-227 maps onto InvalidTagParameterException.

All four checks additionally assert effect-absence, and those assertions PASSED where reached: the refused call left the repository's tag set unchanged, and a following valid tag write landed. The divergence is confined to the refusal message.

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay the simparity-behavioral-aws-v1 behavioral suite.
2. Cause 1 (TagResource): CreateRepository, then TagResource on the returned repositoryArn with tags=[{Key:"aws:reserved", Value:"x"}] as an ordinary (non-service) caller. Assert HTTP 400, Error.Code "InvalidTagParameterException", Error.Message exactly "Caller is an end user and not allowed to mutate system tags" (fixed text; no tag key / ARN / account substituted). Re-replay ecr-public.tag-resource-reserved-prefix and ecr-public.tag-resource-invalid-key-characters-rejected.
3. Cause 2 (UntagResource): on a repository created with user tags, call UntagResource(tagKeys=["aws:origin"]) and UntagResource(tagKeys=["owner","aws:origin","stage"]). Assert both are refused 400 InvalidTagParameterException with the same fixed message, and that ListTagsForResource still reports the full pre-call tag set (the mixed request removes nothing). Re-replay ecr-public.untag-resource-system-tag-key-rejected and ecr-public.untag-resource-reserved-key-and-deleted-repository-rejected.
4. Keep the classes separate: TagResource with an UNRESERVED tag whose key/value breaks the modelled length limits must still be refused with the existing generic tag-parameter wording, not the system-tag sentence; and TooManyTagsException must keep its own text.
5. Regression guard: the same suite's passing ecr-public checks (119) must still pass — in particular the successful TagResource / UntagResource / ListTagsForResource legs and the RepositoryNotFoundException refusal for a deleted repository's ARN asserted at the end of ecr-public.untag-resource-reserved-key-and-deleted-repository-rejected.
