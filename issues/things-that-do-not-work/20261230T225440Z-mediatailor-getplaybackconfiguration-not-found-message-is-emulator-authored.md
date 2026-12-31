Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediatailor.playback-configuration-unknown-insertion-mode-rejected
Issue-Shape-Id: com.amazonaws.mediatailor#MediaTailor
Issue-Key: mediatailor.playback-configuration-unknown-insertion-mode-rejected|run#14|AssertionError|assert gone_message == f"configuration {fresh} not found for awsAccountId: {ctx.account}", f"unexpected not-found message {gone_message!r}"
Issue-Finder-Service: com.amazonaws.mediatailor#MediaTailor
Issue-Trace-Services: com.amazonaws.mediatailor#MediaTailor
Issue-Commit: 4d0b814e01891b8044457a74306abaaddc08a34a

# mediatailor: GetPlaybackConfiguration not-found message is emulator-authored ("PlaybackConfiguration <name> not found") instead of AWS's "configuration <name> not found for awsAccountId: <accountId>"

> _Note: this issue was identified against the code base at commit `4d0b814e01891b8044457a74306abaaddc08a34a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPlaybackConfiguration

## Description
A behavioral check that reads back a playback-configuration name the service never stored gets the right HTTP status and the right error code, but a refusal MESSAGE the emulator wrote itself. 1 cause.

Cause 1 of 1: GetPlaybackConfiguration on an unknown configuration name returns a non-AWS not-found sentence.
AWS: Smithy: GetPlaybackConfiguration is GET /playbackConfiguration/{Name} with Name an @required @httpLabel; the model declares NO error on the operation, so recorded behavior only. The recorded refusal is HTTP 404 with error code NotFoundException and body member `message` = "configuration <name> not found for awsAccountId: <accountId>". Fixed text, in order: "configuration " (lower-case noun), then " not found for awsAccountId: ". The ONLY variable parts are the Name taken from the request URI and the caller's AWS account id taken from the signing credentials/emulator account; nothing else in the sentence varies.
Emulator: HTTP status and code are correct (404 / NotFoundException), but the message is "PlaybackConfiguration <name> not found" — capitalised shape-name noun instead of "configuration", the name placed before "not found" with no " for awsAccountId: <accountId>" clause at all. In the replay the emulator answered 'PlaybackConfiguration sim2real-mt-badnew-<id> not found' where AWS answers 'configuration sim2real-mt-badnew-<id> not found for awsAccountId: <account>' (those identifiers are this run's values; the requirement is the fixed text with the request/account-derived parts substituted).
Why: the error message is part of the error class. A client that matches, logs or asserts on MediaTailor's documented not-found sentence shares no fixed text with the emulator's version, so refusal-specific handling and log scraping silently stop firing even though the status and code look right; and the dropped account clause is how a caller distinguishes "no such configuration in THIS account" from a cross-account lookup, so the diagnostic a caller shows an operator is wrong.
Fix: the not-found message builder behind GetPlaybackConfiguration — `crate::state::playback_configuration_not_found_message` in services/service-com-amazonaws-mediatailor-mediatailor/src/state.rs, called from services/service-com-amazonaws-mediatailor-mediatailor/src/ops/get_playback_configuration.rs (the miss branch of `handle`). It must render AWS's fixed sentence with the request Name and the caller's account id substituted, rather than a generic "<ShapeName> <id> not found" template.
Traces: mediatailor.playback-configuration-unknown-insertion-mode-rejected.

Related open issue: 20261229T205659Z-mediatailor-refusal-messages-are-emulator-authored-smithy-constraint.md describes the same emulator wording as its Cause 7, but it was filed from the WIRE corpus and carries only wire replay keys (mediatailor|GetPlaybackConfiguration|4xx->4xx|$.message) — it does not carry this behavioral check, and the replay report did not mark this check as owned by it. If that issue is fixed first, this check should pass; fixing either must re-replay the check id listed above.

## Evidence
Failing check mediatailor.playback-configuration-unknown-insertion-mode-rejected ([mismatch]).

The check first PUTs a playback configuration, confirms InsertionMode defaults to STITCHED_ONLY, then submits a PutPlaybackConfiguration with InsertionMode=GUIDED_ONLY under a fresh name. The refusal of that put is correct: code BadRequestException and message "InsertionMode has an invalid value. Accepted values are: ['STITCHED_ONLY', 'PLAYER_SELECT']" both match. It then reads the fresh name back to prove the refused put created nothing; the code NotFoundException also matches. The assertion that fails is the message of that read:

  check_mediatailor_playback_configuration_unknown_insertion_mode_rejected.py:76
  assert gone_message == f"configuration {fresh} not found for awsAccountId: {ctx.account}"
  AssertionError: unexpected not-found message 'PlaybackConfiguration sim2real-mt-badnew-38e940f1140b not found'

  expected: "configuration <name> not found for awsAccountId: <accountId>"
  actual:   "PlaybackConfiguration <name> not found"

Diverging fixed text: the noun ("configuration" vs "PlaybackConfiguration"), the clause order, and the entirely missing " for awsAccountId: <accountId>" suffix. The configuration name and account id above are this run's values; the requirement is the fixed text plus the Name from the request URI and the caller's account id.

Source of the emulator's wording: services/service-com-amazonaws-mediatailor-mediatailor/src/ops/get_playback_configuration.rs `handle` returns `Scaffolded::not_found(crate::state::playback_configuration_not_found_message(&input.name))`, which takes only the name and therefore cannot emit the account clause.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Run check mediatailor.playback-configuration-unknown-insertion-mode-rejected, or reproduce directly:
   a. PUT /playbackConfiguration with a name, VideoContentSourceUrl and AdDecisionServerUrl (accepted, InsertionMode defaults to STITCHED_ONLY).
   b. PUT /playbackConfiguration under a second, never-created name with InsertionMode=GUIDED_ONLY -> correctly refused 400 BadRequestException.
   c. GET /playbackConfiguration/{that second name} -> 404 NotFoundException.
3. Compare the 404 body's `message` member: the emulator returns "PlaybackConfiguration <name> not found"; AWS returns "configuration <name> not found for awsAccountId: <accountId>".
