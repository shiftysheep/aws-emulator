Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: d5fd57dfc3899c9915771136bec489846b989615

# The three creates' comments name ResourceLimitExceededException for the tag-ceiling refusal they answer with BadRequestException

_Filed: 2026-12-30T16:44:18Z_
_Operation: CreateAppInstance | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d5fd57dfc3899c9915771136bec489846b989615`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All three creates of this service that carry `Tags` (`CreateAppInstance`, `CreateAppInstanceUser`, `CreateAppInstanceBot`) make their create-time tag write through `crate::state::publish_created_resource` -> `crate::state::write_tags`, and each carries a comment stating that the refusal that write can earn — the merged set would take the resource past the tag count the family's `TagList` bounds it by, so the directory stores none of the pairs — "is the resource-limit error this operation models". The code immediately under each of those comments builds the modelled `BadRequestException`, not `ResourceLimitExceededException`. Both shapes are declared on these operations and both render HTTP 400, but they are different error shapes carrying different `Code` values (`BadRequest` vs `ResourceLimitExceeded`), and a client branches on exactly that member, so the comment describes an answer the handler never gives.

The crate's single statement of that refusal agrees with the CODE and not with the comments: `crate::state::tagging_arn::TooManyTagsRefusal` is documented as "The modelled `BadRequestException` (HTTP 400) a tag WRITE earns" and carries `code: BAD_REQUEST_CODE` (= "BadRequest"), and the sibling route in this same crate, `TagResource`, maps the identical `write_tags` refusal to `BadRequestException` too. So three handler comments are the only places in the crate that name the other shape, and anyone auditing the create path against the model is told the wrong one. The responses and the existing tests should stay exactly as they are (`crate::state::tagging_arn` and `TagResource` settle the shape); what is wrong is the three comments that contradict them.

## Evidence

The comment, in each of the three creates:

* services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/create_app_instance.rs:271-275 — "// ([`crate::state::publish_created_resource`]). The tag write REFUSES a write that\n// would take the resource past the tag count the family's `TagList` bounds it by and\n// stores NONE of the pairs when it does. That refusal is the resource-limit error this\n// operation models, and the instance this create had just stored is taken back out, so\n// a refused create leaves nothing behind."
* services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/create_app_instance_user.rs:358-359 — "// refusal is the resource-limit error this operation models, and the user this create\n// had just stored is taken back out, so a refused create leaves nothing behind"
* services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/create_app_instance_bot.rs:316-318 — "// stores NONE of the pairs when it does. That refusal is the resource-limit error this\n// operation models, and the bot this create had just stored is taken back out, so a\n// refused create leaves nothing behind."

The code directly under each of them answers the OTHER shape:

* create_app_instance.rs:304-312 — `if let Err(refusal) = written { return Err(CreateAppInstanceErrorModeled::BadRequestException(BadRequestException { code: Some(refusal.code), message: Some(refusal.message) }).into()); }`
* create_app_instance_user.rs:383-391 — `CreateAppInstanceUserErrorModeled::BadRequestException(BadRequestException { code: Some(refusal.code), message: Some(refusal.message) })`
* create_app_instance_bot.rs:341-349 — `CreateAppInstanceBotErrorModeled::BadRequestException(BadRequestException { code: Some(refusal.code), message: Some(refusal.message) })`

The crate's ONE statement of that refusal, which the code matches and the comments do not:

* services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/tagging_arn.rs:185-197 — "/// The modelled `BadRequestException` (HTTP 400) a tag WRITE earns, as the two\n/// members it carries." ... `pub struct TooManyTagsRefusal { pub code: String, pub message: String }`
* services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/tagging_arn.rs:221-227 — `match directory.tag(resource_arn, pairs) { Tagged::Stored => Ok(()), Tagged::TooManyTags(_) => Err(TooManyTagsRefusal { code: BAD_REQUEST_CODE.to_string(), message: too_many_tags_message() }) }` with `pub const BAD_REQUEST_CODE: &str = "BadRequest";` (tagging_arn.rs:93)
* services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/tag_resource.rs:266-275 — the sibling route on the same helper: `match crate::state::write_tags(&mut tags, &input.resource_arn, pairs) { Ok(()) => Ok(TagResourceOutput), Err(refusal) => Err(TagResourceErrorModeled::BadRequestException(BadRequestException { code: Some(refusal.code), message: Some(refusal.message) }).into()) }`

That the two shapes are distinct on these operations: `smithy_query(query="operation",operation="CreateAppInstance")` lists both `{"shape": "BadRequestException", "httpError": 400}` and `{"shape": "ResourceLimitExceededException", "httpError": 400}`.

Test coverage: tests/all/resource_tagging.rs:637-660 drives "The three creates of this service that take a `TagList`", each "sending the largest set the" model admits, and the create-time rollback half of the refusal is pinned where the write is stated (src/state/tagging_arn.rs tests, header at 566-579: "a create whose rollback ran under the tag guard would establish an order between two of them..."). No test asserts the error SHAPE of the refused create-time tag write, so nothing pins either reading — only the comments and the code disagree.

## Steps to Reproduce

1. Open services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/create_app_instance.rs and read lines 271-275: the comment states the tag-ceiling refusal "is the resource-limit error this operation models".
2. Read lines 304-312 of the same file: the handler returns `CreateAppInstanceErrorModeled::BadRequestException`, carrying `refusal.code`.
3. Follow `refusal` to src/state/tagging_arn.rs:213-228: `write_tags` builds `TooManyTagsRefusal { code: BAD_REQUEST_CODE, .. }` with `BAD_REQUEST_CODE = "BadRequest"` (line 93), documented at lines 185-186 as "The modelled `BadRequestException` (HTTP 400) a tag WRITE earns".
4. Compare with the sibling route src/ops/tag_resource.rs:266-275, which maps the identical refusal to `BadRequestException` as well.
5. Repeat for src/ops/create_app_instance_user.rs:358-359 vs 383-391 and src/ops/create_app_instance_bot.rs:316-318 vs 341-349 — the same comment over the same `BadRequestException`.
6. Expected (by the crate's one statement of the refusal and by the sibling route): every comment over that write names the modelled `BadRequestException` the code answers with.
7. Actual: three handler comments name `ResourceLimitExceededException` instead, the only places in the crate that do.
