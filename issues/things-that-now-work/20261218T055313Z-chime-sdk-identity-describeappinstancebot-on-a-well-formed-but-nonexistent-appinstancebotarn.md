Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-identity.describe-app-instance-bot-not-found-rejected
Issue-Shape-Id: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Key: chime-sdk-identity.describe-app-instance-bot-not-found-rejected|run#6|AssertionError|assert error["Code"] == "ForbiddenException", f"expected ForbiddenException, got {error!r}"
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Trace-Services: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: a47ce3a5563365d5f662677860ff4f647a2b5aca

# DescribeAppInstanceBot on a well-formed but nonexistent AppInstanceBotArn answers 404 NotFoundException instead of 403 ForbiddenException "You are not allowed to make this request."

> _Note: this issue was identified against the code base at commit `a47ce3a5563365d5f662677860ff4f647a2b5aca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAppInstanceBot

## Description
Cause 1 of 1: DescribeAppInstanceBot classifies an unresolvable AppInstanceBotArn under a LIVE AppInstance as an absence, so it serves the service's 404 shape with a prose "does not exist" sentence where AWS refuses the request as forbidden.

AWS: Smithy: DescribeAppInstanceBot takes AppInstanceBotArn as an @httpLabel on GET /app-instance-bots/{AppInstanceBotArn} and models both ForbiddenException (HTTP 403, "The client is permanently forbidden from making the request.") and NotFoundException (HTTP 404). Recorded behavior: for an ARN that is well-formed and syntactically a bot under an AppInstance the caller owns, but under which no bot was ever created, AWS does NOT disclose the absence — it refuses with HTTP 403, Code "ForbiddenException", Message "You are not allowed to make this request." That message is entirely fixed text: it carries no part of the request or of service state (no ARN, no id, no name), so it is reproduced verbatim for every ARN of this class.

Emulator: the same call returns Code "NotFoundException" with Message "AppInstanceBot <bot-arn> does not exist" — the absence branch of the crate's single unresolved-ARN rule. The replayed check asserted ForbiddenException and got {'Message': 'AppInstanceBot arn:aws:chime:<region>:<account>:app-instance/<instance-id>/bot/<bot-id> does not exist', 'Code': 'NotFoundException'}; the ARN and ids in that recorded message are per-run values from the request, not part of any required template.

Why: a client cannot distinguish the two authorization/existence regimes AWS defines. Code that branches on ForbiddenException to detect a bot ARN it is not permitted to read (and on NotFoundException only for ARN spaces that genuinely never existed, e.g. under a deleted AppInstance) takes the wrong branch and may retry or surface a "bot deleted" condition where AWS says "not allowed". It also leaks existence information AWS deliberately withholds: the emulator echoes the probed bot ARN back in the message.

Fix: the unresolved-bot verdict for this operation — the crate's one unresolved-ARN rule and the per-operation shape mapping it feeds (the Absence/Forbidden classification and the sentence each class carries), as consumed by the DescribeAppInstanceBot handler. The bot-ARN class whose parent AppInstance is live but which holds no bot must map to the modeled ForbiddenException (403) with the fixed sentence "You are not allowed to make this request." and Code "ForbiddenException", not to the absence branch. The check also asserts the positive control still works: after the refusal, ListAppInstanceBots on the parent AppInstance lists no such bot and DescribeAppInstanceBot on the AppInstance itself still succeeds — both must keep holding.

Traces: chime-sdk-identity.describe-app-instance-bot-not-found-rejected. File/line citations: services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/describe_app_instance_bot.rs lines 129-161 (unresolved_bot_refusal maps UnresolvedClass::Absence to NotFoundException) and lines 197-204 (the handler calls crate::state::unresolved_arn_decision for AddressedResource::AppInstanceBot).

## Evidence
Expected (AWS, from the recording): HTTP 403, Error.Code = "ForbiddenException", Error.Message = "You are not allowed to make this request." (fixed text, no request/state values interpolated).
Actual (emulator): HTTP 404, Error.Code = "NotFoundException", Error.Message = "AppInstanceBot <AppInstanceBotArn from the request> does not exist".
Assertion from the replay: `assert error["Code"] == "ForbiddenException"` -> AssertionError: expected ForbiddenException, got {'Message': 'AppInstanceBot arn:aws:chime:us-east-1:000000000000:app-instance/0e6c64df-ea00-4c5f-80e5-6310b444d2d5/bot/f7fb3405-4e6c-424e-b295-502f77901f28 does not exist', 'Code': 'NotFoundException'} (the ARN shown is this run's value, not part of the requirement).

## Steps to Reproduce
1. Against the emulator in us-east-1, call CreateAppInstance (Name=<unique>, Metadata="", ClientRequestToken=<uuid hex>) and keep the returned AppInstanceArn.
2. Build a bot ARN that was never created: fake_bot_arn = f"{AppInstanceArn}/bot/{uuid4()}".
3. Call DescribeAppInstanceBot(AppInstanceBotArn=fake_bot_arn).
4. Observe HTTP 404 with Code "NotFoundException" and a "... does not exist" message; AWS answers HTTP 403 with Code "ForbiddenException" and Message "You are not allowed to make this request.".
5. Confirm the positive controls: ListAppInstanceBots(AppInstanceArn=...) lists no such bot, and DescribeAppInstanceBot(AppInstanceArn=...) on the AppInstance still succeeds.
