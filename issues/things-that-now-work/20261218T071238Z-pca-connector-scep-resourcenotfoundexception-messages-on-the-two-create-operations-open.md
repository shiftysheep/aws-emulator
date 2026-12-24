Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pca-connector-scep.create-challenge-on-inactive-connector-rejected pca-connector-scep.create-connector-ca-not-found-rejected
Issue-Shape-Id: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Key: pca-connector-scep.create-challenge-on-inactive-connector-rejected|_assert_error#12|AssertionError|assert error.get("Message") == expected[1], (
Issue-Key: pca-connector-scep.create-connector-ca-not-found-rejected|run#7|AssertionError|assert error.get("Message") == expected_message, (
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Trace-Services: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 8db8d077297eb5d475698244f76c38d19f01e063

# ResourceNotFoundException messages on the two create operations open with the resource TYPE instead of the request member name (CreateChallenge, CreateConnector)

> _Note: this issue was identified against the code base at commit `8db8d077297eb5d475698244f76c38d19f01e063`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChallenge

## Description
Two net-new root causes, both in this service's ResourceNotFoundException wording on the CREATE operations, which open the message with the resource TYPE word where AWS opens it with the name of the request member the identifier arrived in. Both are grounded in replayed checks; the read path (ListChallengeMetadata) is correct today and must stay that way, so this is not a blanket rewording of the one shared builder.

Cause 1 of 2: CreateChallenge with a syntactically valid but nonexistent ConnectorArn.
AWS: recorded behavior only — the Smithy model (CreateChallenge errors: ResourceNotFoundException, httpError 404) fixes the code and status but says nothing about the Message text; ResourceNotFoundException$ResourceType's own doc constrains only that member ("can be either Connector or Challenge"), not the sentence. The recording shows AWS answering ResourceNotFoundException with Message `ConnectorArn was not found: <connector arn>.` — fixed text `"<member> was not found: "` + the ARN + `"."`, where the leading word is the REQUEST MEMBER NAME `ConnectorArn` and the ARN is the value taken verbatim from the request. The same recording shows ListChallengeMetadata on the SAME bogus ARN answering `Connector was not found: <connector arn>.` — i.e. AWS words these two per operation, and that read-path wording is what the emulator already produces and the check accepts.
Emulator: answers ResourceNotFoundException (code and status match) with Message `Connector was not found: arn:aws:pca-connector-scep:<region>:<account>:connector/<uuid>.` — the resource-kind word `Connector` instead of `ConnectorArn`.
Why: a client (or an operator reading a log/dashboard) that distinguishes "the connector reference you passed to CreateChallenge does not resolve" from "the connector you listed metadata for does not resolve" by the message it is handed cannot tell the two apart, because the emulator collapses both sentences onto one word; message-matching assertions and support runbooks written against real AWS text fail.
Fix: the CreateChallenge handler's not-found builder — it must word the create path with the member name rather than reach the shared resource-kind sentence. Belongs with the error construction for that operation, not in the shared type.
Traces: pca-connector-scep.create-challenge-on-inactive-connector-rejected (the ValidationException assertions earlier in that check, on a FAILED connector, passed; only the not-found positive control diverged).

Cause 2 of 2: CreateConnector with a syntactically valid but nonexistent CertificateAuthorityArn.
AWS: recorded behavior only — the model (CreateConnector input CertificateAuthorityArn @required, pattern `^arn:aws(-[a-z]+)*:acm-pca:...:certificate-authority/<uuid>$`; errors include ResourceNotFoundException httpError 404) fixes code and status only. The recording shows Message `CertificateAuthorityArn was not found: <ca arn>.` — fixed text `"<member> was not found: "` + the ARN from the request + `"."`, the leading word being the request member name `CertificateAuthorityArn`.
Emulator: answers ResourceNotFoundException (code and status match) with Message `CertificateAuthority was not found: arn:aws:acm-pca:<region>:<account>:certificate-authority/<uuid>.` — the acm-pca resource type `CertificateAuthority` instead of the member name `CertificateAuthorityArn`. The source states the choice deliberately: services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:1078-1089 (`certificate_authority_not_found`, "never the parameter it arrived in, which is no resource type") via `not_found` at state.rs:1054-1061, with the word supplied by `NotFoundSubject::CertificateAuthority` (state.rs:1020-1028).
Why: a caller that was handed a bad CA ARN gets a sentence naming an acm-pca resource type rather than the input it must correct, so message-based diagnosis and any assertion on AWS's text diverge. Everything else in that check — the 404/ResourceNotFoundException code, no connector left behind, and the positive control against a real ACTIVE CA — passed.
Fix: the CreateConnector handler's CA-reference not-found path (the builder it reaches in state.rs) must word the message with the request member name; the ResourceType member is a separate field and no check asserts a change to it, so this is the Message only.
Traces: pca-connector-scep.create-connector-ca-not-found-rejected.

No already-filed issue covers either cause: the four open pca-connector-scep issues concern ValidationException.Reason values on the two creates, tagging-endpoint 404-vs-400, the unreachable PRIVATECA_INVALID_STATE status reason, and a duplicated ACTIVE-connector rule in the SCEP enrolment — none of them touches the not-found sentence's opening word.

## Evidence
Cause 1 — check pca-connector-scep.create-challenge-on-inactive-connector-rejected, assertion at check_pca_connector_scep_create_challenge_on_inactive_connector_rejected.py:89:
  AssertionError: expected message 'ConnectorArn was not found: arn:aws:pca-connector-scep:us-west-2:000000000000:connector/84e96a89-d25d-472a-b063-3b42af4c3752.', got 'Connector was not found: arn:aws:pca-connector-scep:us-west-2:000000000000:connector/84e96a89-d25d-472a-b063-3b42af4c3752.'
  Error Code matched: ResourceNotFoundException. The same check's ListChallengeMetadata assertion, expecting 'Connector was not found: <same arn>.', PASSED — so the divergence is CreateChallenge-specific, not the shared wording.
  (The uuid, region and account above are that run's values and fill the template; the requirement is the fixed text 'ConnectorArn was not found: ' + the ConnectorArn from the request + '.')

Cause 2 — check pca-connector-scep.create-connector-ca-not-found-rejected, assertion at check_pca_connector_scep_create_connector_ca_not_found_rejected.py:29:
  AssertionError: expected message 'CertificateAuthorityArn was not found: arn:aws:acm-pca:us-west-2:000000000000:certificate-authority/1c92c0ef-8395-4302-87d1-1fd991c7b483.', got 'CertificateAuthority was not found: arn:aws:acm-pca:us-west-2:000000000000:certificate-authority/1c92c0ef-8395-4302-87d1-1fd991c7b483.'
  Error Code matched: ResourceNotFoundException; ListConnectors showed no connector created for the bogus CA, and the positive control against a real ACTIVE CA succeeded.
  (Again the ARN shown is that run's value; the requirement is 'CertificateAuthorityArn was not found: ' + the CertificateAuthorityArn from the request + '.')

Smithy consulted: CreateChallenge / CreateConnector / ListChallengeMetadata (query=operation) — all three model ResourceNotFoundException with httpError 404 and none models the Message text, hence 'recorded behavior only' for the wording.

Emulator source: services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:1054-1061 (`not_found`, formats `"{word} was not found: {resource_id}."`), :1071-1076 (`resource_not_found`, hands it the ResourceKind word), :1087-1089 (`certificate_authority_not_found`, hands it "CertificateAuthority"), :1020-1028 (`NotFoundSubject::as_str`).

## Steps to Reproduce
Cause 1:
1. Call CreateChallenge with a syntactically valid ConnectorArn (matching the modelled pattern, this partition/region/account) for which no connector exists, plus any ClientToken.
2. Observe HTTP 404 ResourceNotFoundException with Message 'Connector was not found: <arn>.'
3. Expected: Message 'ConnectorArn was not found: <arn>.' (member name, not resource kind).
4. Control: ListChallengeMetadata with the same bogus ConnectorArn must keep answering 'Connector was not found: <arn>.' — that wording is correct and must not change.

Cause 2:
1. Call CreateConnector with a syntactically valid but nonexistent CertificateAuthorityArn (arn:aws:acm-pca:<region>:<account>:certificate-authority/<uuid>).
2. Observe HTTP 404 ResourceNotFoundException with Message 'CertificateAuthority was not found: <arn>.'
3. Expected: Message 'CertificateAuthorityArn was not found: <arn>.'
4. Confirm no connector referencing that ARN appears in ListConnectors (already correct), and that CreateConnector against a real ACTIVE CA still succeeds (already correct).
