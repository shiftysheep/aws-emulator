Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.put-object-encoded-word-metadata-spellings-read-back-as-one-value
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.put-object-encoded-word-metadata-spellings-read-back-as-one-value|run#10|AssertionError|assert label["q-spelling"] == label["b-spelling"], (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 60fd4ccfe79d3f9a15ccd143ffbf20184aaf9585

# s3 PutObject stores an RFC 2047 encoded-word user-metadata value verbatim, so the Q and B spellings of one text read back as two different values

> _Note: this issue was identified against the code base at commit `60fd4ccfe79d3f9a15ccd143ffbf20184aaf9585`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
Cause 1 of 1: user metadata written as an RFC 2047 encoded word is kept byte-for-byte as sent instead of being normalised, so two requests that carry the SAME non-ASCII text in the two legal encoded-word spellings (Q quoted-printable and B base64) read back as two different values. Failing check id: s3.put-object-encoded-word-metadata-spellings-read-back-as-one-value.

AWS: PutObject binds user metadata with httpPrefixHeaders "x-amz-meta-" into the Metadata map and HeadObject/GetObject return it from the same prefix (Smithy: PutObject.Metadata -> Metadata, httpPrefixHeaders x-amz-meta-; HeadObject.Metadata, GetObject.Metadata, same binding) — the model states nothing about header-value encoding, so this is recorded behavior only, against the rule S3 documents for non-ASCII metadata (https://docs.aws.amazon.com/AmazonS3/latest/userguide/UsingMetadata.html): a non-US-ASCII value must be sent as an RFC 2047 encoded word, and S3 decodes it and reports ONE canonical spelling back. On the recording, PUTs of x-amz-meta-label: "=?UTF-8?Q?caf=C3=A9?=" and of x-amz-meta-label: "=?UTF-8?B?Y2Fmw6k=?=" — the Q and B spellings of the same text "café" — read back from HeadObject as the SAME single value, and that value RFC 2047-decodes to "café". An ASCII-only value ("AMAZONS3") reads back verbatim, and that part is already correct here.

Emulator: the two spellings survive unchanged and stay distinguishable: HeadObject returns Metadata {"label": "=?UTF-8?Q?caf=C3=A9?="} for the object written with the Q spelling and Metadata {"label": "=?UTF-8?B?Y2Fmw6k=?="} for the one written with the B spelling. The assertion reads "the Q spelling read back as '=?UTF-8?Q?caf=C3=A9?=' and the B spelling of the same text as '=?UTF-8?B?Y2Fmw6k=?='; expected one value for both". The two quoted strings are this recording's example text; the requirement is the general one — whichever encoded-word spelling the client chose, the value read back is the single canonical encoding of the decoded text, so the two spellings of one text compare equal.

Why: a client that round-trips non-ASCII metadata cannot compare or key on it. Two writers that encode the same label differently (an SDK that prefers base64 and a tool that prefers quoted-printable) produce objects whose metadata compares unequal, so deduplication, conditional copies and metadata-driven routing split one logical value in two, and code that re-encodes a value it read back gets a third spelling.

Fix: the PutObject handler's user-metadata ingestion and the object state it writes — an x-amz-meta-* value that is an RFC 2047 encoded word must be decoded and stored in S3's canonical encoded form, so HeadObject's and GetObject's Metadata serialisation reports one value per text.

Traces: s3.put-object-encoded-word-metadata-spellings-read-back-as-one-value.

## Evidence
Expected: after PutObject of key "q-spelling" with Metadata {"label": "=?UTF-8?Q?caf=C3=A9?="} and of key "b-spelling" with Metadata {"label": "=?UTF-8?B?Y2Fmw6k=?="}, HeadObject on both returns the same "label" value and that value RFC 2047-decodes to "café"; GetObject returns the identical value.
Actual (AssertionError from the replay): "the Q spelling read back as '=?UTF-8?Q?caf=C3=A9?=' and the B spelling of the same text as '=?UTF-8?B?Y2Fmw6k=?='; expected one value for both" — each value was returned exactly as the request header spelled it. The sibling assertion on the ASCII-only value "AMAZONS3" passed, so only the encoded-word normalisation is missing. HTTP status is 200 on every call; no error code is involved.

## Steps to Reproduce
1. CreateBucket.
2. PutObject key "ascii" with Metadata {"label": "AMAZONS3"}, key "q-spelling" with Metadata {"label": "=?UTF-8?Q?caf=C3=A9?="}, key "b-spelling" with Metadata {"label": "=?UTF-8?B?Y2Fmw6k=?="} — the last two are the Q and B RFC 2047 spellings of the same text "café".
3. HeadObject each key and read Metadata["label"].
4. The two encoded-word objects report different values; AWS reports one value for both, and that value decodes to "café".
