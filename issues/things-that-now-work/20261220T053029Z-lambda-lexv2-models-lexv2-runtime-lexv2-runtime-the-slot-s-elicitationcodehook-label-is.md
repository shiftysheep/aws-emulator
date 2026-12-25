Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__lexv2-models__lexv2-runtime.code-hook-runs-at-each-configured-dialog-step-and-at-fulfillment lambda__lexv2-models__lexv2-runtime.slot-retry-invokes-elicitation-code-hook-with-its-label
Issue-Key: lambda__lexv2-models__lexv2-runtime.code-hook-runs-at-each-configured-dialog-step-and-at-fulfillment|run#14|AssertionError|assert steps == want, f"a captured zone left the steps {steps!r}, expected {want!r}"
Issue-Key: lambda__lexv2-models__lexv2-runtime.slot-retry-invokes-elicitation-code-hook-with-its-label|run#35|AssertionError|assert labelled == [retry, late_retry, capture], (
Issue-Finder-Service: com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2 com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Commit: e124e678cad51bffe60ed16971de3996aef13069

# lexv2-runtime: the slot's elicitationCodeHook label is not invoked on the turn that answers a re-elicited slot prompt — RecognizeText jumps straight from the retry prompt to the capture code hook

> _Note: this issue was identified against the code base at commit `e124e678cad51bffe60ed16971de3996aef13069`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeText

## Description
Cause 1 of 1: on the turn whose input answers a slot prompt that is currently being RE-elicited (the previous answer failed to capture), the emulator does not invoke the dialog code hook under the slot's `valueElicitationSetting.slotCaptureSetting.elicitationCodeHook.invocationLabel`. It goes directly to the slot-capture code hook, so exactly one labelled invocation is missing from the turn. Failing checks: lambda__lexv2-models__lexv2-runtime.code-hook-runs-at-each-configured-dialog-step-and-at-fulfillment, lambda__lexv2-models__lexv2-runtime.slot-retry-invokes-elicitation-code-hook-with-its-label.

AWS: Smithy (lexmodelsv2) SlotCaptureSetting.elicitationCodeHook -> ElicitationCodeHookInvocationSetting {enableCodeHookInvocation (required), invocationLabel @length 1..100 @pattern ^([0-9a-zA-Z][_-]?){1,100}$}, documented as "Settings that specify the dialog code hook that is called by Amazon Lex between eliciting slot values" / "Code hook called when Amazon Lex doesn't capture a slot value". Per the Lambda input format (https://docs.aws.amazon.com/lexv2/latest/dg/lambda-input-format.html, https://docs.aws.amazon.com/lexv2/latest/dg/lambda-attach-api.html), each such invocation reaches the function with invocationSource="DialogCodeHook" and invocationLabel set to that label. Recorded behavior: while a slot is in the re-elicitation state, AWS invokes the elicitation code hook under its label on EVERY input for that slot — both the input that fails to capture (hook sees the slot with no value) and the next input that does capture (hook sees the slot already carrying its interpretedValue) — and only then runs the slotCaptureSetting.codeHook under the capture label. So the labelled sequence over a session that misses once and then answers is: <retryLabel> (slot value null), <retryLabel> (slot value = the captured value), <captureLabel> (slot value = the captured value).

Emulator: the second <retryLabel> invocation is never made. In the step check the session attribute the function accumulates ended as 'DialogCodeHook:opening,DialogCodeHook:zoneRetry,DialogCodeHook:zoneCaptured' where AWS leaves 'DialogCodeHook:opening,DialogCodeHook:zoneRetry,DialogCodeHook:zoneRetry,DialogCodeHook:zoneCaptured' (the fixed text is the '<invocationSource>:<invocationLabel>' pair per call; 'opening', 'zoneRetry' and 'zoneCaptured' are the labels configured by the request). In the retry-label check the labelled calls the function recorded were [{label:<retryLabel>, source:DialogCodeHook, size:null}, {label:<captureLabel>, source:DialogCodeHook, size:<captured value>}] where AWS records [{label:<retryLabel>, size:null}, {label:<retryLabel>, size:<captured value>}, {label:<captureLabel>, size:<captured value>}]; the same omission shows in the function's own CloudWatch log, so it is the invocation that is missing, not just the session attribute.

Why: a bot that does per-attempt work in its elicitation hook (counting retries, re-prompt wording, logging the answer that finally captured, writing session attributes before capture) silently loses one invocation on every slot that was retried. The hook never sees the value that resolved the retry, so retry counters, branch conditions driven off session attributes the hook writes, and any audit of the elicitation step are wrong against the emulator while being right against AWS — and the divergence only appears on the error path, after a failed capture.

Fix: the slot-elicitation dialog step of the RecognizeText/RecognizeUtterance turn handler in the lexv2-runtime service — the state machine that decides which code hooks a turn invokes. When the turn's slot is in the re-elicitation state, the elicitationCodeHook invocation (invocationSource=DialogCodeHook, invocationLabel = the slot's elicitation label, sessionState carrying the slot as resolved for this input) must run before the capture branch, not be skipped once the input captures. The per-turn hook order and the labels themselves are already right for the first failure and for the capture, so only the retry-turn path is missing.

Traces: lambda__lexv2-models__lexv2-runtime.code-hook-runs-at-each-configured-dialog-step-and-at-fulfillment (asserts the steps attribute after the third turn); lambda__lexv2-models__lexv2-runtime.slot-retry-invokes-elicitation-code-hook-with-its-label (asserts the labelled call list and the function's log after the capturing turn). Neither is covered by the open issue 20261213T063102Z-lambda-lexv2-models-lexv2-runtime-2-net-new.md, which bundles the transcription resolvedSlots and scalar-slot causes on this same code-hook path.

## Evidence
Check code-hook-runs-at-each-configured-dialog-step-and-at-fulfillment, after turn 3 ("north" answering a re-elicited DeskZone slot):
  AssertionError: a captured zone left the steps 'DialogCodeHook:opening,DialogCodeHook:zoneRetry,DialogCodeHook:zoneCaptured', expected 'DialogCodeHook:opening,DialogCodeHook:zoneRetry,DialogCodeHook:zoneRetry,DialogCodeHook:zoneCaptured'

Check slot-retry-invokes-elicitation-code-hook-with-its-label, after the turn that finally captures the size:
  AssertionError: over the session the labelled calls were [{'label': 'SizeNotCaught', 'source': 'DialogCodeHook', 'size': None}, {'label': 'SizeCaught', 'source': 'DialogCodeHook', 'size': 'large'}], expected [{'label': 'SizeNotCaught', 'source': 'DialogCodeHook', 'size': None}, {'label': 'SizeNotCaught', 'source': 'DialogCodeHook', 'size': 'large'}, {'label': 'SizeCaught', 'source': 'DialogCodeHook', 'size': 'large'}]

Expected (AWS): the elicitation label is invoked once per input while the slot is being re-elicited, including the input that captures, and carries that input's resolved slot value; the capture label then follows.
Actual (emulator): exactly one elicitation-labelled invocation per session (the one for the failed capture); the capturing input goes straight to the capture-labelled invocation.

## Steps to Reproduce
1. Create a bot locale with a custom slot type (e.g. values north/south) and a Required slot whose valueElicitationSetting.slotCaptureSetting sets codeHook {enableCodeHookInvocation: true, invocationLabel: "<captureLabel>"} and elicitationCodeHook {enableCodeHookInvocation: true, invocationLabel: "<retryLabel>"}; enable the intent's dialogCodeHook and attach a Lambda code hook to the DRAFT alias locale. Build the locale and wait for Available.
2. The Lambda handler appends "<invocationSource>:<invocationLabel>" (and the slot's interpretedValue) to a session attribute and returns Delegate.
3. RecognizeText turn 1: the intent-triggering utterance -> the slot is elicited.
4. RecognizeText turn 2: a value NOT in the slot type -> capture fails, Lex invokes the hook with invocationLabel=<retryLabel> and the slot value null, then re-elicits.
5. RecognizeText turn 3: a valid slot value.
6. Read the accumulated session attribute (or GetSession, or the function's log group): the emulator shows <retryLabel> once and then <captureLabel>; AWS shows <retryLabel>, <retryLabel> (now carrying the captured value), then <captureLabel>.
