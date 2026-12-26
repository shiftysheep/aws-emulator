Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-evidence-annotations-of-unassessed-version
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-evidence-annotations-of-unassessed-version assurance-evidence-content-by-version assurance-evidence-delete-and-reupload assurance-evidence-metadata-update-keeps-version assurance-evidence-read-scoped-to-project assurance-evidence-upload-versions-and-read assurance-evidence-text-upload-lifecycle
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|GetEvidence|2xx->2xx|$.checksum
Issue-Key: assurance|GetEvidence|2xx->2xx|$.contentSizeBytes
Issue-Key: assurance|GetEvidence|2xx->2xx|$.version
Issue-Key: assurance|GetEvidence|2xx->2xx|$.description
Issue-Key: assurance|GetEvidence|2xx->2xx|$.title
Issue-Key: assurance|GetEvidence|2xx->2xx|$.lastAutoAnalysisStartedAt
Issue-Key: assurance|GetEvidence|2xx->2xx|$.linkMode
Issue-Key: assurance|GetEvidence|2xx->2xx|$.status
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: df46cebb54e632787ec056672d38aaa879a24c98

# Evidence read-back returns hex checksum, omits contentSizeBytes, and loses metadata and auto-analysis state

> _Note: this issue was identified against the code base at commit `df46cebb54e632787ec056672d38aaa879a24c98`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEvidence

## Description
GetEvidence answers 200 but its body does not describe the evidence AWS would describe: the content digest is encoded in the wrong alphabet, the content size member is dropped entirely, metadata updates are not visible on the read path, and content-bearing uploads never enter the auto-analysis state. Four causes, all in the assurance GetEvidence read path. No open assurance issue covers evidence (the open ones cover GetControl/CreateControl/control groups/environments).

Cause 1 of 4: checksum is serialized as lower-case hex instead of base64.
AWS: Smithy GetEvidenceOutput.checksum (String) documents "The checksum of the evidence content. Uploaded and Amazon S3 evidence use SHA-256." The recordings show that digest base64-encoded: a 44-character, '='-padded string (recorded behavior for the encoding, which the model does not state).
Emulator: returns the same SHA-256 digest rendered as 64 lower-case hex characters. The recorded pair proves it is only an encoding difference - the expected base64 string decodes to exactly the hex bytes the emulator returned for the same content.
Why: a client that base64-decodes the checksum to compare it against a locally computed SHA-256 (the normal integrity check on uploaded evidence) either fails to decode or compares unequal, so every uploaded evidence item looks corrupted.
Fix: the GetEvidence output serializer (and any other evidence read that emits checksum) must base64-encode the stored digest rather than hex-encode it.
Traces: assurance-evidence-annotations-of-unassessed-version#task#4 (cluster of 11 steps across the evidence-content/version/read fixtures), assurance-evidence-delete-and-reupload#task#10, assurance-evidence-metadata-update-keeps-version#task#6, assurance-evidence-text-upload-lifecycle#task#4.

Cause 2 of 4: contentSizeBytes is omitted from GetEvidence.
AWS: recorded behavior only - the member is not in the on-disk GetEvidenceOutput shape, but every recorded GetEvidence for content-bearing evidence carries contentSizeBytes, whose value is the byte length of the content supplied to PutEvidence (34, 53, 32 and 60 bytes in the four recordings).
Emulator: the member is absent from the response (got None).
Why: a client that sizes a download buffer, displays the evidence size, or checks that the stored content length matches what it uploaded sees nothing at all and cannot distinguish "zero-length" from "not reported".
Fix: store the content length when PutEvidence accepts content and emit it from the GetEvidence response builder for every version.
Traces: assurance-evidence-annotations-of-unassessed-version#task#4, assurance-evidence-delete-and-reupload#task#10, assurance-evidence-metadata-update-keeps-version#task#6, assurance-evidence-text-upload-lifecycle#task#4.

Cause 3 of 4: an evidence metadata update is not reflected by the next read.
AWS: Smithy UpdateEvidence takes title and description and is @idempotent with empty output; GetEvidenceOutput.title/description are the current values. The recording updates the metadata of an existing evidence item (the version deliberately stays 1) and the following GetEvidence returns the new title and description.
Emulator: the read still returns the values from the original PutEvidence - expected title 'Access review signed' and description 'Second description', got the pre-update 'Access review draft' / 'First description'.
Why: a client writes metadata, re-reads to confirm, and sees its write silently lost; any read-your-write workflow over evidence titles/descriptions is broken.
Fix: the UpdateEvidence handler must mutate the stored evidence record's title/description in place (same version) and the GetEvidence read must serve the stored record rather than a cached/original copy.
Traces: assurance-evidence-metadata-update-keeps-version#task#6.

Cause 4 of 4: content uploads never enter the auto-link analysis state.
AWS: Smithy LinkMode documents AUTO as "AWS Assurance analyzes the evidence content and links the controls it is relevant to", GetEvidenceOutput.linkMode as the mode "AWS Assurance sets ... when you add the evidence", EvidenceStatus.VALID_AUTO_ANALYZED as "Evidence passed malware scanning AND was auto-analyzed by the classifier", and lastAutoAnalysisStartedAt as the start time of the most recent automatic linking analysis, "absent if no analysis of this version has started". The recording of a content (text) upload that does not specify linkMode comes back with linkMode AUTO, status VALID_AUTO_ANALYZED and a populated lastAutoAnalysisStartedAt (asserted as shaped, not as a literal time).
Emulator: linkMode MANUAL, status VALID, lastAutoAnalysisStartedAt absent.
Why: a client waiting for auto-analysis to produce control links polls status for VALID_AUTO_ANALYZED and reads lastAutoAnalysisStartedAt to know analysis began; against the emulator it concludes analysis is disabled and never looks for the auto links.
Fix: the PutEvidence handler's defaulting - when content is supplied and the request does not set linkMode, default linkMode to AUTO, set the version's status to VALID_AUTO_ANALYZED and stamp lastAutoAnalysisStartedAt - plus the GetEvidence serializer for lastAutoAnalysisStartedAt.
Traces: assurance-evidence-text-upload-lifecycle#task#4.

## Evidence
Cause 1 - assurance-evidence-annotations-of-unassessed-version#task#4, GetEvidence, 200 vs 200: $.checksum expected 'qrKoiggGFdWmFdCJg6dsDwKw0aR1LuVLKzGSTVAgZRw=', got 'aab2a88a080615d5a615d08983a76c0f02b0d1a4752ee54b2b31924d5020651c' (base64 of the expected value decodes to the returned hex bytes). Same shape at assurance-evidence-delete-and-reupload#task#10 ('QbSbT7L5CDWnpcBKfNTK3oN2CEthqvK09QvEqUc7NLI=' vs '41b49b4fb2f90835a7a5c04a7cd4cade8376084b61aaf2b4f50bc4a9473b34b2'), assurance-evidence-metadata-update-keeps-version#task#6 and assurance-evidence-text-upload-lifecycle#task#4.
Cause 2 - same steps: $.contentSizeBytes missing (expected 34 / 53 / 32 / 60, got None) - the recorded value equals the byte length of the uploaded content.
Cause 3 - assurance-evidence-metadata-update-keeps-version#task#6, GetEvidence 200 vs 200: $.title expected 'Access review signed', got 'Access review draft'; $.description expected 'Second description', got 'First description'.
Cause 4 - assurance-evidence-text-upload-lifecycle#task#4, GetEvidence 200 vs 200: $.linkMode expected 'AUTO', got 'MANUAL'; $.status expected 'VALID_AUTO_ANALYZED', got 'VALID'; $.lastAutoAnalysisStartedAt expected present (shaped, not asserted on value), got None.
Cluster 1 affects 11 replayed steps across assurance-evidence-content-by-version, -delete-and-reupload, -metadata-update-keeps-version, -read-scoped-to-project and -upload-versions-and-read.

## Steps to Reproduce
1. Replay the simparity-wire-aws-v1 corpus against the emulator.
2. Cause 1/2: fixture assurance-evidence-annotations-of-unassessed-version, step task#4 - PutEvidence with inline content, then GetEvidence; compare $.checksum encoding and the presence of $.contentSizeBytes.
3. Cause 3: fixture assurance-evidence-metadata-update-keeps-version, step task#6 - update the evidence title/description, then GetEvidence and compare $.title/$.description.
4. Cause 4: fixture assurance-evidence-text-upload-lifecycle, step task#4 - PutEvidence with text content and no linkMode, then GetEvidence and compare $.linkMode, $.status and the presence of $.lastAutoAnalysisStartedAt.
