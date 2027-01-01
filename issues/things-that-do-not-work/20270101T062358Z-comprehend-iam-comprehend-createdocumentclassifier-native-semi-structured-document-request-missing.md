Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend__iam.native-document-classifier-without-documents-rejected
Issue-Key: comprehend__iam.native-document-classifier-without-documents-rejected|run#21|AssertionError|assert got == ("InvalidRequestException", _MISSING), f"the request without Documents got {got!r}"
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 7bcd88af765b9212c0b015fbd79b241e9de0e878

# comprehend CreateDocumentClassifier: native (SEMI_STRUCTURED_DOCUMENT) request missing InputDataConfig.Documents is refused with the wrong InvalidRequestException message

> _Note: this issue was identified against the code base at commit `7bcd88af765b9212c0b015fbd79b241e9de0e878`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDocumentClassifier

## Description
Cause 1 of 1: CreateDocumentClassifier refuses a semi-structured (native) document-model request that omits InputDataConfig.Documents with an InvalidRequestException whose message text is not the one AWS emits for that refusal class. Failing check id: comprehend__iam.native-document-classifier-without-documents-rejected.

AWS: Smithy (com.amazonaws.comprehend, CreateDocumentClassifier) models DocumentClassifierInputDataConfig.DocumentType as enum DocumentClassifierDocumentTypeFormat {PLAIN_TEXT_DOCUMENT, SEMI_STRUCTURED_DOCUMENT} and DocumentClassifierInputDataConfig.Documents (shape DocumentClassifierDocuments, whose S3Uri member is @required) documents: "The S3 location of the training documents. This parameter is required in a request to create a native document model." The modeled refusal is InvalidRequestException (errorKind client, httpError 400, members Message/Reason/Detail). The recorded AWS response for this refusal carries code InvalidRequestException with message text: "CLASSIFIER_INVALID_INPUT: You need to provide documents S3 Uri when using semi-structured document type." In that message the whole string is FIXED text for this error class — the reason prefix "CLASSIFIER_INVALID_INPUT: " plus the sentence "You need to provide documents S3 Uri when using semi-structured document type." — it interpolates no value from the request or from state (no classifier name, bucket, role ARN or member path appears in it).

Emulator: the same request is refused with code InvalidRequestException but message "INVALID_INPUT_DATA_CONFIG: Documents is required in a request to create a native document model" — a different reason prefix (INVALID_INPUT_DATA_CONFIG instead of CLASSIFIER_INVALID_INPUT) and a different sentence, which reads as the Smithy member documentation restated rather than AWS's refusal wording. The HTTP status and the error code itself agree; only the message diverges.

Why: clients and SDK wrappers that branch on, log, or surface Comprehend's reason-prefixed message (the "<REASON_TOKEN>: <sentence>" convention Comprehend uses on InvalidRequestException) see an unknown reason token and unknown prose, so a handler keyed on CLASSIFIER_INVALID_INPUT never fires and operator-facing output does not match what the same request produces against AWS. An error message is part of the contract for an error class, so this is a fidelity defect even though the status and code match.

Fix: in the comprehend CreateDocumentClassifier handler's input validation — the branch that rejects InputDataConfig with DocumentType == SEMI_STRUCTURED_DOCUMENT and no Documents — emit the refusal with the CLASSIFIER_INVALID_INPUT reason prefix and AWS's sentence rather than a message derived from the model's member documentation. Keep the existing 400 / InvalidRequestException classification.

Traces: comprehend__iam.native-document-classifier-without-documents-rejected (assertion at check line 140: the request without Documents got ('InvalidRequestException', 'INVALID_INPUT_DATA_CONFIG: Documents is required in a request to create a native document model')).

## Evidence
Expected (AWS, per recorded refusal): HTTP 400, Error.Code = "InvalidRequestException", Error.Message = "CLASSIFIER_INVALID_INPUT: You need to provide documents S3 Uri when using semi-structured document type." (entire message is fixed text for this error class).

Actual (emulator): HTTP 400, Error.Code = "InvalidRequestException", Error.Message = "INVALID_INPUT_DATA_CONFIG: Documents is required in a request to create a native document model".

Suite output:
  [mismatch] comprehend__iam.native-document-classifier-without-documents-rejected
  AssertionError: the request without Documents got ('InvalidRequestException', 'INVALID_INPUT_DATA_CONFIG: Documents is required in a request to create a native document model')

Model support: DocumentClassifierInputDataConfig.Documents doc — "This parameter is required in a request to create a native document model"; DocumentClassifierDocuments.S3Uri is @required; InvalidRequestException is errorKind client / httpError 400 with a Message member (@length min 1).

## Steps to Reproduce
1. Create an S3 bucket and put an annotations CSV at labels/annotations.csv.
2. Create an IAM role trusted by comprehend.amazonaws.com with s3:ListBucket/GetObject/PutObject on that bucket.
3. Call comprehend CreateDocumentClassifier with DocumentClassifierName=<name>, DataAccessRoleArn=<role arn>, LanguageCode="en", Mode="MULTI_CLASS", OutputDataConfig={"S3Uri": "s3://<bucket>/results/"} and InputDataConfig={"DataFormat": "COMPREHEND_CSV", "S3Uri": "s3://<bucket>/labels/annotations.csv", "DocumentType": "SEMI_STRUCTURED_DOCUMENT"} — i.e. a native document model request with NO InputDataConfig.Documents.
4. Observe the refusal's (Error.Code, Error.Message). Expected code InvalidRequestException with message "CLASSIFIER_INVALID_INPUT: You need to provide documents S3 Uri when using semi-structured document type."; the emulator answers the same code with "INVALID_INPUT_DATA_CONFIG: Documents is required in a request to create a native document model".
