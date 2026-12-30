Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__polly.get-lexicon-outside-resource-tag-condition-denied iam__polly.listings-allowed-only-on-lexicon-arns-denied iam__polly.put-lexicon-request-tag-outside-condition-denied iam__polly.put-lexicon-with-tags-without-tag-resource-denied iam__polly.synthesize-speech-scoped-to-one-lexicon-denied-without-it
Issue-Key: iam__polly.get-lexicon-outside-resource-tag-condition-denied|_refusal#12|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Key: iam__polly.listings-allowed-only-on-lexicon-arns-denied|_refusal#23|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Key: iam__polly.put-lexicon-request-tag-outside-condition-denied|_refusal#12|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Key: iam__polly.put-lexicon-with-tags-without-tag-resource-denied|_refusal#18|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Key: iam__polly.synthesize-speech-scoped-to-one-lexicon-denied-without-it|_refusal#14|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Finder-Service: com.amazonaws.polly#Parrot_v1
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.polly#Parrot_v1
Issue-Commit: e93b2fbe652c22db6c6861b1d10559dcccb68c97

# iam__polly: Polly is served without IAM authorization — 5 net-new causes: ABAC resource-tag, request-tag, lexicon-ARN scoping, tagged PutLexicon TagResource, and per-lexicon SynthesizeSpeech denials are all admitted 200

> _Note: this issue was identified against the code base at commit `e93b2fbe652c22db6c6861b1d10559dcccb68c97`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SynthesizeSpeech

## Description
Every Polly request made on an assumed-role session is served as if the session's identity-based policy admitted it. The emulator never evaluates the caller's IAM policy for a polly:* action, so the whole negative-authorization surface of Polly answers 200 where AWS answers AccessDeniedException. The five causes below are the five distinct authorization decisions the suite exercises; each needs its own evaluation input (resource ARN, condition keys, named-lexicon fan-out, implicit tagging action), so each must be closed separately.

In every cause the refusal AWS emits is an AccessDeniedException (HTTP 400 for Polly's REST-JSON protocol, error code `AccessDeniedException`) whose message is the standard IAM template. Fixed text: `User: ` … ` is not authorized to perform: ` … [` on resource: ` …] ` because no identity-based policy allows the ` … ` action`, or, when a Deny statement matched, ` with an explicit deny in an identity-based policy`. Variable parts, taken from the request and from state, are: the caller ARN (the assumed-role session ARN STS returned, `arn:aws:sts::<account>:assumed-role/<role>/<session>`), the action (`polly:GetLexicon`, `polly:PutLexicon`, `polly:TagResource`, `polly:SynthesizeSpeech`, `polly:DescribeVoices`, `polly:ListLexicons`, `polly:ListSpeechSynthesisTasks`) and, where the action has a resource, the lexicon ARN `arn:aws:polly:<region>:<account>:lexicon/<name>`. The names, ids and account in the replay output are per-run values filling that template, not part of it.

Cause 1 of 5: GetLexicon is not decided by the lexicon's own tags (aws:ResourceTag).
AWS: Smithy: GetLexicon GET /v1/lexicons/{Name}; the model declares only LexiconNotFoundException/ServiceFailureException, so the denial is the service-common AccessDeniedException. Polly's service-authorization reference lists polly:GetLexicon as supported on the lexicon resource with the aws:ResourceTag/${TagKey} condition key, so a statement `Allow polly:GetLexicon on arn:aws:polly:*:*:lexicon/* if StringEquals aws:ResourceTag/team = speech` admits only lexicons tagged team=speech; reading a lexicon tagged team=music is denied `User: <caller> is not authorized to perform: polly:GetLexicon on resource: <lexicon arn> because no identity-based policy allows the polly:GetLexicon action`.
Emulator: the read of the team=music lexicon returns 200 with the full Lexicon/LexiconAttributes body (Content, Name, LexiconArn, LexemesCount, Size), i.e. the aws:ResourceTag condition is never populated from the lexicon's tags and the statement is treated as unconditional.
Why: an ABAC-partitioned account reads every other team's lexicon; a client testing tag-scoped read isolation sees it pass against the emulator and fail in AWS.
Fix: the authorization gate for the GetLexicon handler — it must resolve the lexicon's stored tags into aws:ResourceTag/<key> before evaluating the identity policy.
Traces: iam__polly.get-lexicon-outside-resource-tag-condition-denied

Cause 2 of 5: resource-less listings are admitted under a statement scoped to lexicon ARNs.
AWS: DescribeVoices, ListLexicons and ListSpeechSynthesisTasks name no resource, so Polly authorizes them on `*`; a statement whose only Resource is `arn:aws:polly:<region>:<account>:lexicon/*` does not match and each is refused `User: <caller> is not authorized to perform: <action> because no identity-based policy allows the <action> action` (no `on resource:` clause, because the action carries no resource).
Emulator: all three are served 200 under the lexicon-scoped role — DescribeVoices returns the full voice catalog, ListLexicons the lexicons, ListSpeechSynthesisTasks the task list.
Why: a policy author believes a lexicon-ARN-scoped grant cannot enumerate the account; against AWS these calls are denied, so the emulator over-permits and also hides the resource-less message form (which omits `on resource:`).
Fix: the shared Polly authorization gate — resource-less operations must be authorized against `*` and must render the no-resource variant of the message.
Traces: iam__polly.listings-allowed-only-on-lexicon-arns-denied

Cause 3 of 5: PutLexicon is not decided by the tags in the request (aws:RequestTag).
AWS: Smithy: PutLexicon PUT /v1/lexicons/{Name} with optional Tags (TagMap, length 1..200). Under `Allow polly:PutLexicon, polly:TagResource on arn:aws:polly:*:*:lexicon/* if StringEquals aws:RequestTag/team = speech`, a put carrying team=music, and a put carrying no tags at all, both fail the condition and are refused `User: <caller> is not authorized to perform: polly:PutLexicon on resource: <lexicon arn> because no identity-based policy allows the polly:PutLexicon action`, and NOTHING is stored — a subsequent GetLexicon answers LexiconNotFoundException (404) "Lexicon not found".
Emulator: both puts return 200 with an empty body, so the lexicons are created; aws:RequestTag/<key> is never derived from the request's Tags member (and is absent, rather than unmatched, when Tags is omitted).
Why: tag-on-create governance is unenforceable — untagged and wrongly-tagged lexicons are created, and the refused-create-stores-nothing invariant cannot be observed.
Fix: PutLexicon's authorization gate — populate aws:RequestTag/<key> and aws:TagKeys from the request before evaluating, and refuse before any state write.
Traces: iam__polly.put-lexicon-request-tag-outside-condition-denied

Cause 4 of 5: a tagged PutLexicon does not also require polly:TagResource.
AWS: a PutLexicon that carries Tags performs the tagging action too, so the caller needs polly:TagResource on the lexicon ARN in addition to polly:PutLexicon. With only polly:PutLexicon granted, the tagged create is refused naming the TAGGING action: `User: <caller> is not authorized to perform: polly:TagResource on resource: <lexicon arn> because no identity-based policy allows the polly:TagResource action`, and the lexicon is not stored (GetLexicon → LexiconNotFoundException 404 "Lexicon not found"); the same request succeeds once TagResource is granted.
Emulator: the tagged PutLexicon under the TagResource-less role returns 200 and stores the lexicon with its tags; the implicit TagResource authorization is never performed, so the denial (and its action name in the message) never appears.
Why: the privilege boundary between creating and labelling a resource disappears — a principal with write-only permission can also set tags, which is exactly what tag-based access control elsewhere keys on.
Fix: PutLexicon's authorization gate — when Tags is present, authorize polly:TagResource on the target lexicon ARN as well and attribute the denial to that action.
Traces: iam__polly.put-lexicon-with-tags-without-tag-resource-denied

Cause 5 of 5: SynthesizeSpeech is not authorized against each lexicon it names.
AWS: Smithy: SynthesizeSpeech POST /v1/speech, LexiconNames (LexiconNameList, length 0..5). Polly authorizes polly:SynthesizeSpeech once per named lexicon ARN: under `Allow SynthesizeSpeech on *` plus `Deny SynthesizeSpeech on <other lexicon arn>`, any request naming that lexicon — alone or beside an allowed one — is refused `User: <caller> is not authorized to perform: polly:SynthesizeSpeech on resource: <other lexicon arn> with an explicit deny in an identity-based policy`; and under a statement scoped to one lexicon ARN only, a request naming no lexicon is refused with the no-resource form `... is not authorized to perform: polly:SynthesizeSpeech because no identity-based policy allows the polly:SynthesizeSpeech action` while one naming another lexicon is refused with the `on resource: <other lexicon arn>` form.
Emulator: the synthesis naming the explicitly denied lexicon returns 200 with Content-Type audio/pcm, x-amzn-RequestCharacters and an audio body; neither the per-lexicon fan-out nor the explicit Deny is evaluated.
Why: this is a data-plane over-permit — audio is rendered through lexicons the caller is explicitly denied, and an explicit Deny (the strongest IAM control) has no effect on the synthesis path.
Fix: SynthesizeSpeech's authorization gate — authorize the action once per entry of LexiconNames (and once on no resource when the list is empty), honour explicit Deny, and render the matching message variant.
Traces: iam__polly.synthesize-speech-scoped-to-one-lexicon-denied-without-it

## Evidence
All five checks fail in the suite's `_refusal` helper with "expected a refusal, the call returned ...":

1. get-lexicon-outside-resource-tag-condition-denied — expected (AccessDeniedException, "User: arn:aws:sts::<account>:assumed-role/<role>/lexicon-reader is not authorized to perform: polly:GetLexicon on resource: arn:aws:polly:<region>:<account>:lexicon/<miss> because no identity-based policy allows the polly:GetLexicon action"). Got HTTP 200 with {'Lexicon': {'Content': '<?xml ...>', 'Name': 'sim2real...'}, 'LexiconAttributes': {'Alphabet': 'ipa', 'LanguageCode': 'en-US', 'LexiconArn': 'arn:aws:polly:us-west-2:000000000000:lexicon/sim2real...', 'LexemesCount': 1, 'Size': 255}}.

2. listings-allowed-only-on-lexicon-arns-denied — expected (AccessDeniedException, "User: <session arn> is not authorized to perform: polly:DescribeVoices because no identity-based policy allows the polly:DescribeVoices action") for each of polly:DescribeVoices / polly:ListLexicons / polly:ListSpeechSynthesisTasks. Got HTTP 200 with the full Voices catalog (Danielle, Gregory, Ivy, Joanna, ...).

3. put-lexicon-request-tag-outside-condition-denied — expected (AccessDeniedException, "User: <session arn> is not authorized to perform: polly:PutLexicon on resource: <lexicon arn> because no identity-based policy allows the polly:PutLexicon action") for a put tagged team=music and for an untagged put. Got HTTP 200, empty body (content-length 2), for both.

4. put-lexicon-with-tags-without-tag-resource-denied — expected (AccessDeniedException, "User: <session arn> is not authorized to perform: polly:TagResource on resource: <lexicon arn> because no identity-based policy allows the polly:TagResource action"). Got HTTP 200, empty body (content-length 2).

5. synthesize-speech-scoped-to-one-lexicon-denied-without-it — expected (AccessDeniedException, "User: <session arn> is not authorized to perform: polly:SynthesizeSpeech on resource: <denied lexicon arn> with an explicit deny in an identity-based policy"). Got HTTP 200 with ContentType 'audio/pcm', RequestCharacters 58 and a 104320-byte AudioStream.

In every case the positive control in the same check passes (the admitted call is served), so the session, the role, the inline policy and the lexicons are all in place — only the deny decision is missing.

## Steps to Reproduce
1. Create an IAM role trusted by the account root, attach ONE inline policy, and AssumeRole it (the suite's sessions are named lexicon-reader / voice-lister / lexicon-labeller / lexicon-writer / lexicon-speaker).
2. Cause 1: put two lexicons tagged team=speech and team=music; grant `Allow polly:GetLexicon on arn:aws:polly:<region>:<account>:lexicon/* if StringEquals aws:ResourceTag/team = speech`; GetLexicon the team=music one as the role — expect AccessDeniedException, observe 200 with the lexicon body.
3. Cause 2: grant the listings only on `arn:aws:polly:<region>:<account>:lexicon/*`; call DescribeVoices(LanguageCode=en-US), ListLexicons and ListSpeechSynthesisTasks(MaxResults=1) as the role — expect AccessDeniedException with no `on resource:` clause, observe 200.
4. Cause 3: grant `Allow polly:PutLexicon, polly:TagResource on lexicon/* if StringEquals aws:RequestTag/team = speech`; PutLexicon with Tags {team: music} and PutLexicon with no Tags — expect AccessDeniedException on polly:PutLexicon and GetLexicon → LexiconNotFoundException, observe 200 and a stored lexicon.
5. Cause 4: grant only `Allow polly:PutLexicon on lexicon/*`; PutLexicon(Name=..., Content=..., Tags={...}) — expect AccessDeniedException naming polly:TagResource, observe 200 and a tagged lexicon.
6. Cause 5: grant `Allow polly:SynthesizeSpeech on *` plus `Deny polly:SynthesizeSpeech on <other lexicon arn>`; SynthesizeSpeech(Text=..., VoiceId=Joanna, OutputFormat=pcm, SampleRate=8000, LexiconNames=[<other>]) and LexiconNames=[<allowed>, <other>] — expect AccessDeniedException with the explicit-deny wording, observe 200 audio/pcm. Repeat under a role whose only statement is `Allow polly:SynthesizeSpeech on <allowed lexicon arn>` with LexiconNames omitted — expect the no-resource AccessDeniedException form.
