Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__lexv2-models__lexv2-runtime.code-hook-event-carries-ranked-transcriptions-with-inferred-slots
Issue-Key: lambda__lexv2-models__lexv2-runtime.code-hook-event-carries-ranked-transcriptions-with-inferred-slots|run#26|AssertionError|assert isinstance(inferred, list) and inferred and all(
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2 com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Commit: f01d9d8d0ee08c4e0b8f6ae764b03ed7eb3355bd

# lambda__lexv2-models__lexv2-runtime: RecognizeUtterance's dialog code-hook event carries transcriptions with an empty resolvedSlots — slot values spoken in the audio are never inferred per transcription

> _Note: this issue was identified against the code base at commit `f01d9d8d0ee08c4e0b8f6ae764b03ed7eb3355bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeUtterance

## Description
1 net-new root cause (Cause 1 of 1) in the Lex V2 runtime's speech path. Failing check id: lambda__lexv2-models__lexv2-runtime.code-hook-event-carries-ranked-transcriptions-with-inferred-slots.

AWS: recorded behavior only as far as the Smithy model goes — the Lex Runtime V2 model (services/service-com-amazonaws-lexruntimev2-awsdeepsenseruntimeserviceapi2-0, restJson1, RecognizeUtterance POST /bots/{botId}/botAliases/{botAliasId}/botLocales/{localeId}/sessions/{sessionId}/utterance) describes only the wire envelope, not the Lambda code-hook event. The event format is documented (https://docs.aws.amazon.com/lexv2/latest/dg/lambda-input-format.html and https://docs.aws.amazon.com/lexv2/latest/dg/using-transcript-confidence-scores.html): for speech input Lex passes the dialog code hook a `transcriptions` list of one to three entries, each with `transcription`, a `transcriptionConfidence` between 0 and 1 (the top-scoring entry first), a `resolvedContext` naming the intent that transcription resolves to, and a `resolvedSlots` map of the slots that transcription infers — each slot carrying value.resolvedValues with the interpreted value. For the typed-text path the same event carries exactly one transcription at confidence 1.0 with its resolvedSlots populated; the emulator gets that leg right, so only the speech path diverges.

Emulator: for a RecognizeUtterance with PCM audio of an utterance that names a slot value, the code hook's event does carry ranked transcriptions with sane confidences and the correct resolvedContext.intent, but the top transcription's `resolvedSlots` is the empty object {} — no slot is inferred from the spoken utterance at all. The equivalent RecognizeText call on the same bot resolves the same slot correctly.

Why: a dialog code hook that reads transcriptions[i].resolvedSlots to decide between alternative recognitions — the documented purpose of transcript confidence scores — sees no slot data for any speech turn and cannot distinguish a transcription that resolves the slot from one that does not. Bots that disambiguate or re-prompt on per-transcription slot resolution behave differently for speech than for text, and a client cannot tell a genuinely unresolvable utterance from the emulator's blanket empty map.

Fix: the Lex V2 runtime's speech-recognition path in the service's RecognizeUtterance handler — the per-transcription slot inference that fills each transcription's resolvedSlots (value.resolvedValues) before the dialog code-hook event is built, which already works on the RecognizeText path and must be applied to each ranked speech transcription.

## Evidence
Check: lambda__lexv2-models__lexv2-runtime.code-hook-event-carries-ranked-transcriptions-with-inferred-slots [mismatch]

Setup: a built bot with one intent and a numeric slot, a DRAFT alias whose botAliasLocaleSettings enable a lambdaCodeHook (codeHookInterfaceVersion '1.0') on the locale, and a handler that stores the event's transcriptions into sessionAttributes.

Typed leg (passes): recognize_text -> sessionAttributes.mode 'Text', exactly one transcription, transcription equal to the typed text at transcriptionConfidence 1.0, resolvedContext.intent correct, and resolvedSlots[<slot>].value.resolvedValues == ['4'].

Speech leg (diverges): polly:SynthesizeSpeech (pcm, 8000) of the same utterance, then lexv2-runtime:RecognizeUtterance with requestContentType audio/l16 pcm and that audio.
  Expected (AWS, documented): sessionAttributes.mode 'Speech'; one to three transcriptions, confidences in [0,1] with the first the maximum, top.resolvedContext.intent the bot's intent, and top.resolvedSlots[<slot>].value.resolvedValues a non-empty list of digit strings — the slot value spoken in the audio. (The particular digits are a per-run value; the requirement is that the slot resolves to a number.)
  Actual (emulator): mode, transcription count, confidences and resolvedContext.intent all match; resolvedSlots is empty.
    AssertionError: the top spoken transcription inferred slots {}, expected nights resolved to a number

## Steps to Reproduce
1. Create a Lambda function that writes the code-hook event's `transcriptions` (and inputMode) into the response's sessionState.sessionAttributes, and grant lexv2.amazonaws.com invoke permission scoped to the bot alias ARN.
2. lexv2-models: create and build a bot with one intent and a numeric slot; on its DRAFT alias call UpdateBotAlias with botAliasLocaleSettings={<locale>: {'enabled': True, 'codeHookSpecification': {'lambdaCodeHook': {'lambdaARN': <fn arn>, 'codeHookInterfaceVersion': '1.0'}}}} and wait for botAliasStatus 'Available'.
3. lexv2-runtime:RecognizeText with an utterance that fills the slot; read sessionAttributes.transcripts.
   Expected and actual: one transcription at confidence 1.0 with resolvedSlots[<slot>].value.resolvedValues populated.
4. polly:SynthesizeSpeech(OutputFormat='pcm', SampleRate='8000') of the same utterance, then lexv2-runtime:RecognizeUtterance(requestContentType='audio/l16; rate=8000; channels=1', inputStream=<audio>) on the same bot/alias/locale; gunzip+base64-decode the response's sessionState and read sessionAttributes.transcripts.
   Expected: the top transcription's resolvedSlots names the slot with value.resolvedValues holding the spoken number.
   Actual: resolvedSlots is {}.
