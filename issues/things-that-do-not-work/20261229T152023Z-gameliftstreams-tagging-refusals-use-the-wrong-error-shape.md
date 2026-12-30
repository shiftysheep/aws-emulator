Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: gameliftstreams.tag-calls-on-deleted-application-not-found gameliftstreams.tag-resource-past-fifty-tags-on-application-rejected
Issue-Shape-Id: com.amazonaws.gameliftstreams#GameLiftStreams
Issue-Key: gameliftstreams.tag-calls-on-deleted-application-not-found|run#21|AssertionError|assert got == gone, f"{label} on the deleted application answered {got!r}, not {gone!r}"
Issue-Key: gameliftstreams.tag-resource-past-fifty-tags-on-application-rejected|run#22|AssertionError|assert (code, message) == expected, f"a 51st tag was refused with {(code, message)!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.gameliftstreams#GameLiftStreams
Issue-Trace-Services: com.amazonaws.gameliftstreams#GameLiftStreams
Issue-Commit: 43999cde755369b017dd94f6ad4a5e65e6d92fc3

# gameliftstreams tagging refusals use the wrong error shape: ValidationException for a missing resource and for the 50-tag cap, instead of NotFoundException / BadRequestException

> _Note: this issue was identified against the code base at commit `43999cde755369b017dd94f6ad4a5e65e6d92fc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Two distinct root causes in the GameLift Streams tagging surface. Both are in the tagging handlers' refusal path, which answers every tagging refusal as the modeled ValidationException with an emulator-authored message, while AWS answers these two classes with their own tagging-layer error shapes.

Cause 1 of 2: a tagging call whose ResourceArn names no existing resource (e.g. an application that was deleted) is refused as ValidationException, not NotFoundException. Affects TagResource, UntagResource and ListTagsForResource alike.
  AWS:      recorded behavior only — the Smithy model for TagResource / UntagResource / ListTagsForResource declares only AccessDeniedException (403), InternalServerException (500), ThrottlingException (429) and ValidationException (400); it declares NO not-found error for them (smithy_query operation=TagResource,UntagResource,ListTagsForResource on services/service-com-amazonaws-gameliftstreams-gameliftstreams/smithy-model/com-amazonaws-gameliftstreams-gameliftstreams.json). The recording shows that, once the application behind the ARN is gone, all three tagging calls are refused with error code `NotFoundException` and the message `Resource was not found` — fixed text in full, with no variable part and no ' (Internal ID: ...)' suffix (the check strips that suffix before comparing, so the emulator's suffix is not what fails it). Hypothesis: this shape comes from the shared AWS tagging layer rather than from the service model, which is why the model does not list it; by AWS convention that shape carries HTTP 404.
  Emulator: UntagResource on the deleted application answered ('ValidationException', 'no Amazon GameLift Streams resource matches ResourceArn <arn>') — the ARN is interpolated from the request. TagResource and ListTagsForResource take the same path (the handler comment states this choice explicitly: "TagResource models no ResourceNotFoundException, so an ARN that names no taggable resource this store holds is refused with the modelled client-input error instead").
  Why:      a client that distinguishes "this resource is gone" from "your request was malformed" — retry/cleanup logic, CloudFormation-style delete reconciliation, tag reconcilers that treat NotFoundException as already-done — sees a validation failure instead and either aborts or retries forever. The message text also differs, so clients matching on it never match.
  Fix:      the not-found branch of the three tagging handlers' `handle` bodies (and whatever shared error constructor they use): emit the tagging-layer `NotFoundException` with message `Resource was not found` for an ARN that resolves to no stored resource, instead of a ValidationException.
  Traces:   gameliftstreams.tag-calls-on-deleted-application-not-found

Cause 2 of 2: exceeding the 50-tags-per-resource cap is refused as ValidationException with an emulator-authored message, not BadRequestException.
  AWS:      recorded behavior only — the model constrains the Tags map of one request to @length 1..50 but states nothing about the resultant set on the resource, and declares no BadRequestException for TagResource. The recording shows a 51st resultant tag refused with error code `BadRequestException` and message `The resultant tag set must not have more than 50 user tags.` — this message is ENTIRELY fixed text: it names no ARN, no key, no count, and no limit taken from the request or from state. Hypothesis: HTTP 400, the status that shape carries by AWS convention.
  Emulator: the 51st tag was refused with ('ValidationException', 'Tags would take resource <arn> to 51 tags, past the maximum of 50 tags per resource (Internal ID: <uuid>)') — built in services/service-com-amazonaws-gameliftstreams-gameliftstreams/src/ops/tag_resource.rs (the `merged > crate::state::TAGS_PER_RESOURCE` branch), interpolating the request's ARN and the computed count, neither of which AWS's message contains.
  Why:      a client that retries or sheds tags on BadRequestException, or that surfaces the AWS message to a user, gets an unrecognized code and prose AWS never emits; code-based handling of a tag-quota breach cannot work.
  Fix:      the tag-cap branch of the TagResource handler's validation: refuse with `BadRequestException` carrying exactly `The resultant tag set must not have more than 50 user tags.`
  Traces:   gameliftstreams.tag-resource-past-fifty-tags-on-application-rejected

## Evidence
Check gameliftstreams.tag-calls-on-deleted-application-not-found (mismatch):
  AssertionError: UntagResource on the deleted application answered ('ValidationException', 'no Amazon GameLift Streams resource matches ResourceArn arn:aws:gameliftstreams:us-west-2:000000000000:application/a-K9NejdY31'), not ('NotFoundException', 'Resource was not found')
  Expected (all three of UntagResource, TagResource, ListTagsForResource): code NotFoundException, message 'Resource was not found'.
  Actual: code ValidationException, message 'no Amazon GameLift Streams resource matches ResourceArn <arn>'.

Check gameliftstreams.tag-resource-past-fifty-tags-on-application-rejected (mismatch):
  AssertionError: a 51st tag was refused with ('ValidationException', 'Tags would take resource arn:aws:gameliftstreams:us-west-2:000000000000:application/a-Um9mfyBe1 to 51 tags, past the maximum of 50 tags per resource (Internal ID: 59fb9c2d-2f74-00cd-6ce4-3c9584a445e4)'), expected ('BadRequestException', 'The resultant tag set must not have more than 50 user tags.')
  Expected: code BadRequestException, message 'The resultant tag set must not have more than 50 user tags.' (fixed text, no variable parts).
  Actual: code ValidationException with an ARN- and count-interpolated message.

Emulator source backing both: services/service-com-amazonaws-gameliftstreams-gameliftstreams/src/ops/tag_resource.rs lines 205-215 (not-found -> ValidationException, with the comment that no not-found error is modeled) and lines 223-235 (tag cap -> ValidationException with the interpolated message).

Note: no existing open issue covers either cause. The open issues '20261114T150215Z-gameliftstreams-untagresource-empty-success-response-omits-content-length.md' and '20261115T232028Z-gameliftstreams-tagresource-empty-success-response-omits-content-length.md' concern headers on SUCCESSFUL empty tag responses, not these refusal shapes.

## Steps to Reproduce
Cause 1:
1. Create an S3 bucket in the emulator's region and put an object under pkg/.
2. CreateApplication with RuntimeEnvironment {UBUNTU, 22_04_LTS}, ExecutablePath 'start.sh', ApplicationSourceUri s3://<bucket>/pkg/, Tags {sim2real: ..., tier: bronze}; wait for Status READY.
3. DeleteApplication(Identifier=<id>) and poll GetApplication until it answers ResourceNotFoundException.
4. Call UntagResource(ResourceArn=<arn>, TagKeys=['sim2real']), TagResource(ResourceArn=<arn>, Tags={'tier':'silver'}) and ListTagsForResource(ResourceArn=<arn>).
   Observed: each raises ValidationException 'no Amazon GameLift Streams resource matches ResourceArn <arn>'. Expected: NotFoundException 'Resource was not found'.

Cause 2:
1. Create an application as above (its create tags count toward the resource's tag set).
2. TagResource repeatedly until the resource holds 50 tags.
3. TagResource with one further, new key so the resultant set would be 51.
   Observed: ValidationException 'Tags would take resource <arn> to 51 tags, past the maximum of 50 tags per resource'. Expected: BadRequestException 'The resultant tag set must not have more than 50 user tags.'
