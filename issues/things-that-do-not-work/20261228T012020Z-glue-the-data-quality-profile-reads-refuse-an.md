Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.data-quality-profile-unknown-id-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.data-quality-profile-unknown-id-rejected|run#6|AssertionError|assert msg1 == "Unable to find Model Result", f"unexpected message: {msg1!r}"
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 0e89f43af3e107b7a0d15b6c8faf46c22a2feef1

# glue: the data-quality profile reads refuse an unknown ProfileId with emulator-authored wording instead of AWS's 'Unable to find Model Result'

> _Note: this issue was identified against the code base at commit `0e89f43af3e107b7a0d15b6c8faf46c22a2feef1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDataQualityModel

## Description
REOPENS 20261117T183344Z-glue-6-net-new-causes-cancelmltaskrun-updatecatalog-startcrawlerschedule.md: its fix left the call refused. That issue's cause 4 promised GetDataQualityModel / GetDataQualityModelResult / PutDataQualityProfileAnnotation would refuse an unminted profile id with 400 EntityNotFoundException carrying AWS's text; the error CLASS now matches but the message is still the emulator's own sentence, so the same check fails one assertion later (its replay key moved from the code assertion to the message assertion, which is why the suite does not report it as owned).

Cause 1 of 1: the EntityNotFoundException message for a well-formed but unminted data-quality ProfileId.

AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json): GetDataQualityModel input {StatisticId HashString len 1..255, ProfileId HashString @required len 1..255}; declared errors EntityNotFoundException (client, httpError 400), InvalidInputException (400), OperationTimeoutException (400), InternalServiceException (500). GetDataQualityModelResult {StatisticId @required, ProfileId @required} and PutDataQualityProfileAnnotation {ProfileId @required, InclusionAnnotation @required} declare the same not-found class. Recorded behavior: a profile id that is well formed ('dqprofile-' followed by hex) but that no statistics run ever produced is refused 400 EntityNotFoundException, and the two model reads carry the FIXED sentence 'Unable to find Model Result' with NO variable part — the requested id is deliberately not echoed. PutDataQualityProfileAnnotation's message for the same id is 'Cannot find Data Profile in account <accountId> with id <profileId>': fixed text 'Cannot find Data Profile in account ' / ' with id ', variable parts the caller's account id and the ProfileId from the request (so two different unknown ids must not produce the identical message). An id that is not even profile-id-shaped is a different class — 400 InvalidInputException with the fixed sentence 'Invalid profileId format. Valid identifiers begin with dqprofile-' — which is what proves the EntityNotFoundException above is about lookup rather than generic validation.

Emulator: GetDataQualityModel answers 400 EntityNotFoundException (correct class) with the emulator-authored message 'No data profile found with profileId <profileId>' — wrong fixed text, and it echoes the requested id where AWS's text has no variable part at all. The check stops at that first message assertion, so the GetDataQualityModelResult, PutDataQualityProfileAnnotation and malformed-id wordings listed above are the remaining assertions of the same cause and are not yet observed; they belong to the same handler family and must be served as AWS words them.

Why: a client that branches on the refusal text (and the many SDK/tooling layers that surface it verbatim to an operator) sees a sentence AWS never emits; worse, a caller that distinguishes 'this profile id is malformed' from 'this profile id was never minted' cannot rely on the message to do so, and a message that names the id where AWS names none leaks a difference between the two model reads and the annotation write that AWS does not have.

Fix: the refusal path of the GetDataQualityModel / GetDataQualityModelResult / PutDataQualityProfileAnnotation handlers and the shared not-found sentences their data-quality statistics-profile state lookup renders.

Traces: glue.data-quality-profile-unknown-id-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 871/1018 passed; this check is listed under service heading 'glue' with no 'OWNED by' owner and no 'ALREADY FILED' marker.

check_glue_data_quality_profile_unknown_id_rejected.py line 38: `assert msg1 == "Unable to find Model Result", f"unexpected message: {msg1!r}"` -> "AssertionError: unexpected message: 'No data profile found with profileId dqprofile-6275e18cf6cc8c204520f07d3193b03809cc4b23'". The preceding assertion (code1 == 'EntityNotFoundException') passed, so the class is right and only the text diverges. The id in that string is this run's randomly fabricated value, not part of the requirement — the requirement is that the message for the two model reads is the fixed sentence 'Unable to find Model Result' with no id in it.

Still-unreached assertions of the same cause in that check: GetDataQualityModelResult(StatisticId='st-'+32 hex, ProfileId=same) -> EntityNotFoundException 'Unable to find Model Result'; PutDataQualityProfileAnnotation(ProfileId, InclusionAnnotation='INCLUDE'|'EXCLUDE') -> EntityNotFoundException 'Cannot find Data Profile in account <accountId> with id <profileId>' and two distinct ids must yield two distinct messages; GetDataQualityModel(ProfileId='not-a-profile-id') -> InvalidInputException 'Invalid profileId format. Valid identifiers begin with dqprofile-'.

Model evidence: GetDataQualityModel errors = [EntityNotFoundException, InternalServiceException, InvalidInputException, OperationTimeoutException]; ProfileId is a plain HashString (len 1..255, printable pattern) with no 'dqprofile-' constraint in the model.

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. glue.get_data_quality_model(ProfileId='dqprofile-' + 40 hex chars) with an id no statistics run produced; read Error.Code and Error.Message. Expected 400 EntityNotFoundException / 'Unable to find Model Result'; observed EntityNotFoundException / 'No data profile found with profileId <id>'.
3. glue.get_data_quality_model_result(StatisticId='st-'+32 hex, ProfileId=same) — same expected message.
4. glue.put_data_quality_profile_annotation(ProfileId=same, InclusionAnnotation='INCLUDE'), then again with a second, differently fabricated id — expect 'Cannot find Data Profile in account <accountId> with id <profileId>' naming each id.
5. glue.get_data_quality_model(ProfileId='not-a-profile-id') — expect InvalidInputException 'Invalid profileId format. Valid identifiers begin with dqprofile-'.
6. Re-replay glue.data-quality-profile-unknown-id-rejected to confirm.
