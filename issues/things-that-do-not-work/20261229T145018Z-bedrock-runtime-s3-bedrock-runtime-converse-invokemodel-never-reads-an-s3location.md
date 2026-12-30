Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-runtime__s3.converse-document-from-s3-location-answers-with-the-text-it-holds bedrock-runtime__s3.converse-document-s3-location-of-an-unwritten-key-rejected bedrock-runtime__s3.converse-image-read-from-s3-location-bills-the-tokens-of-its-inline-bytes bedrock-runtime__s3.converse-sixth-s3-document-in-one-request-rejected
Issue-Key: bedrock-runtime__s3.converse-document-from-s3-location-answers-with-the-text-it-holds|run#18|AssertionError|assert code in "".join(texts), (
Issue-Key: bedrock-runtime__s3.converse-document-s3-location-of-an-unwritten-key-rejected|_refusal#21|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: bedrock-runtime__s3.converse-image-read-from-s3-location-bills-the-tokens-of-its-inline-bytes|run#18|AssertionError|assert located["usage"]["inputTokens"] > text_only["usage"]["inputTokens"], (
Issue-Key: bedrock-runtime__s3.converse-sixth-s3-document-in-one-request-rejected|run#18|AssertionError|assert first_label in said and last_label not in said, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# bedrock-runtime Converse/InvokeModel never reads an s3Location content block: no text, no tokens, and a missing object is not refused

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Converse

## Description
Three net-new root causes around content blocks that carry an S3 location instead of inline bytes.

Cause 1 of 3: a document/image/video block given as s3Location is never fetched, so the reply cannot reflect its content.
AWS: Converse resolves a document block's source.s3Location (s3Uri plus optional bucketOwner) by reading that object with the caller's identity and feeds its bytes to the model, so the reply can quote text that only the S3 object holds. Smithy: DocumentSource/ImageSource/VideoSource each carry an s3Location member of type S3Location {uri, bucketOwner}; the fetch itself is recorded behavior only.
Emulator: the reply is the fixed sentence "No language model runs in this emulator. <modelId> generated no text for this request." and never contains the token held in the S3 object, including when five documents are supplied and only one of them holds the token.
Why: a client that passes large documents by reference instead of inline bytes gets a reply that is not grounded in them at all; every behavioural check of the S3 document path is unverifiable.
Fix: the Converse handler's content-block resolution — resolve s3Location sources against S3 state and pass the retrieved bytes into the same path inline bytes take.
Traces: bedrock-runtime__s3.converse-document-from-s3-location-answers-with-the-text-it-holds, bedrock-runtime__s3.converse-sixth-s3-document-in-one-request-rejected.

Cause 2 of 3: an s3Location naming a key that was never written is answered 200 instead of refused.
AWS: when the referenced object does not exist (or the caller cannot read it), Converse refuses the request with a 400 ValidationException whose message names the unreadable S3 location, rather than answering with a model turn.
Emulator: the call returns HTTP 200 with output.message, stopReason 'end_turn' and a usage block.
Why: a client cannot distinguish "the model saw my document" from "the document was silently ignored"; a typo'd key produces a confident, ungrounded answer.
Fix: the Converse handler's content-block resolution — a failed S3 read must raise the modeled ValidationException before any model turn is produced.
Traces: bedrock-runtime__s3.converse-document-s3-location-of-an-unwritten-key-rejected.

Cause 3 of 3: an image supplied by s3Location is billed no input tokens.
AWS: usage.inputTokens for a request carrying an image is strictly greater than for the same request without it, and an image read from S3 is billed exactly like the same bytes supplied inline.
Emulator: inputTokens is 7 both with and without the S3 image, i.e. the image contributes nothing.
Why: a client that sizes requests or estimates cost from usage.inputTokens reads zero for every by-reference attachment.
Fix: the Converse handler's token accounting — count the resolved s3Location payload the same way inline bytes are counted.
Traces: bedrock-runtime__s3.converse-image-read-from-s3-location-bills-the-tokens-of-its-inline-bytes.

## Evidence
converse-document-from-s3-location-answers-with-the-text-it-holds: AssertionError: the answer must quote 'TK-D10941AE28A7', which only the S3 object holds; got ['No language model runs in this emulator. amazon.nova-lite-v1:0 generated no text for this request. The request carried 1 message(s) and 32 input token(s).'].
converse-document-s3-location-of-an-unwritten-key-rejected: AssertionError: the call was expected to be refused but returned {... 'HTTPStatusCode': 200 ..., 'stopReason': 'end_turn', 'usage': {'inputTokens': 9, ...}}.
converse-image-read-from-s3-location-bills-the-tokens-of-its-inline-bytes: AssertionError: the S3 image should add input tokens over the bare question; with image 7, without 7.

## Steps to Reproduce
1. Put an object into S3 whose body contains a unique token.
2. Call bedrock-runtime Converse with a document content block whose source is {s3Location: {uri: 's3://<bucket>/<key>'}} and a prompt asking for the token; observe the reply never contains it.
3. Repeat with a key that was never written; observe HTTP 200 instead of a 400 ValidationException.
4. Call Converse twice with and without an image block supplied by s3Location and compare usage.inputTokens.
