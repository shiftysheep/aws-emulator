Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-runtime__s3.converse-sixth-s3-document-in-one-request-rejected
Issue-Key: bedrock-runtime__s3.converse-sixth-s3-document-in-one-request-rejected|run#20|AssertionError|assert got == ("ValidationException", _TOO_MANY), (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService com.amazonaws.s3#AmazonS3
Issue-Commit: 0cd2a49d147af9d0e7b1309d65580e831811e088

# bedrock-runtime Converse: the over-the-document-limit ValidationException message is not AWS's wording

> _Note: this issue was identified against the code base at commit `0cd2a49d147af9d0e7b1309d65580e831811e088`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Converse

## Description
Cause 1 of 1: Converse refuses a request carrying more documents than the per-request document limit with the right error class but the wrong message text.

AWS: recorded behavior only for the message — the Smithy model (services/service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice) models Converse's ValidationException as a client error with httpError 400 but states no document-count rule; the limit itself is the Amazon Nova document limit of 5 documents per request (https://docs.aws.amazon.com/nova/latest/userguide/modalities-document.html). A Converse request whose message content carries a sixth document block (here each document's source is an s3Location) is refused with HTTP 400, error code ValidationException and the message "You can’t include more than 5 documents in a request. Reduce the number of documents and retry your request." That sentence is entirely fixed text apart from the limit itself (5, the model's document-count limit); note the typographic apostrophe U+2019 in "can’t". The refusal leaves every object in the bucket untouched, and a follow-up request of five documents (including the one that had been sixth) is answered normally.

Emulator: the call is refused with the modelled code and status (ValidationException / HTTP 400), but the message is "Too many documents in the request. You can include up to five documents." — different fixed text, and it spells the limit as the word "five" rather than the numeral AWS uses. The replayed check reports: `AssertionError: six S3 documents in one request gave ('ValidationException', 'Too many documents in the request. You can include up to five documents.')`.

Why: the error message is part of the contract. A client that surfaces, logs, or matches on the refusal sentence (including tests and operator runbooks keyed to AWS's "You can’t include more than 5 documents in a request. Reduce the number of documents and retry your request.") sees text it cannot recognise, and a user is shown guidance AWS never emits. The numeral-vs-word rendering of the limit also means a client parsing the limit out of the message reads nothing.

Fix: belongs in the bedrock-runtime Converse request validation — the document-count check that raises ValidationException for the Converse handler in the bedrock-runtime service crate. Only the message template needs to change; the code and status are already right.

Traces: bedrock-runtime__s3.converse-sixth-s3-document-in-one-request-rejected. The earlier legs of the same check (five s3Location documents answered from their content, the refused request leaving every note in place) passed, so only the refusal wording diverges.

## Evidence
Expected (AWS): HTTP 400, Error.Code=ValidationException, Error.Message="You can’t include more than 5 documents in a request. Reduce the number of documents and retry your request."
Actual (emulator): HTTP 400, Error.Code=ValidationException, Error.Message="Too many documents in the request. You can include up to five documents."
Replay output: AssertionError: six S3 documents in one request gave ('ValidationException', 'Too many documents in the request. You can include up to five documents.')
Fixed text vs variable parts: the whole sentence is fixed text; the only variable part is the limit (5), which comes from the model's per-request document limit, not from the request.

## Steps to Reproduce
1. Create a general-purpose bucket and put six small text/plain objects under a prefix (shelf/note-1.txt .. shelf/note-6.txt).
2. Call bedrock-runtime Converse with modelId amazon.nova-lite-v1:0 and one user message whose content is five document blocks ({"document": {"format": "txt", "name": ..., "source": {"s3Location": {"uri": "s3://<bucket>/<key>"}}}}) plus a text block — this is answered.
3. Repeat the call with all six document blocks in the one message.
4. Observe the refusal: the emulator answers ValidationException with "Too many documents in the request. You can include up to five documents." where AWS answers "You can’t include more than 5 documents in a request. Reduce the number of documents and retry your request."
