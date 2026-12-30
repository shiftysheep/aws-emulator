Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rekognition__s3.create-dataset-naming-an-unwritten-manifest-key-rejected-invalid-parameter
Issue-Key: rekognition__s3.create-dataset-naming-an-unwritten-manifest-key-rejected-invalid-parameter|run#17|AssertionError|assert got == want, f"CreateDataset on an unwritten manifest key returned {got!r}, want {want!r}"
Issue-Finder-Service: com.amazonaws.rekognition#RekognitionService
Issue-Trace-Services: com.amazonaws.rekognition#RekognitionService com.amazonaws.s3#AmazonS3
Issue-Commit: 29528e51943b134459deac5d1be3c668a1139717

# Rekognition CreateDataset on a manifest key that was never written is refused InvalidS3ObjectException with a generic message instead of InvalidParameterException naming bucket/key

> _Note: this issue was identified against the code base at commit `29528e51943b134459deac5d1be3c668a1139717`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataset

## Description
Cause 1 of 1: CreateDataset with a DatasetSource.GroundTruthManifest pointing at an S3 key that does not exist is refused under the wrong error class and with a message that names neither the bucket nor the key. Failing check: rekognition__s3.create-dataset-naming-an-unwritten-manifest-key-rejected-invalid-parameter.

AWS: Smithy (services/service-com-amazonaws-rekognition-rekognitionservice/smithy-model/com-amazonaws-rekognition-rekognitionservice.json) models CreateDataset with BOTH InvalidParameterException ("Input parameter violated a constraint", HTTP 400) and InvalidS3ObjectException ("Amazon Rekognition is unable to access the S3 object specified in the request", HTTP 400), so the model alone does not pick one. Recorded behavior only: for a GroundTruthManifest whose S3Object key the bucket does not hold (HeadObject on it answers 404), AWS refuses CreateDataset with HTTP 400, code InvalidParameterException and the message
  "Unable to get <bucket>/<key> object from S3. Check object key, region and/or access permissions."
Its fixed text is "Unable to get ", " object from S3. Check object key, region and/or access permissions."; its variable part is "<bucket>/<key>" taken from the request's DatasetSource.GroundTruthManifest.S3Object (Bucket and Name). The bucket/key of any one run only fill that template.

Emulator: refuses with code InvalidS3ObjectException and the message "Unable to get object metadata from S3. Check object key, region and/or access permissions." — the wrong error code, and a message whose fixed text differs and which drops the bucket/key entirely.

Why: a client catching InvalidParameterException (botocore's rek.exceptions.InvalidParameterException, or a typed `catch` in any SDK) does not catch this refusal at all and the call escapes as an unhandled error class; and because the message names no object, an operator cannot tell WHICH manifest of a multi-source request was unreadable, which is the only diagnostic AWS gives here.

Fix: the CreateDataset handler's dataset-source refusal mapping — it must answer InvalidParameterException for an unreadable/absent manifest object and build the message from the request's bucket and key rather than reusing the generic image-source constant.

Traces: rekognition__s3.create-dataset-naming-an-unwritten-manifest-key-rejected-invalid-parameter — create the bucket, create the project, then CreateDataset naming a manifest key never put into the bucket. Handler citation: services/service-com-amazonaws-rekognition-rekognitionservice/src/ops/create_dataset.rs lines 303-324 (dataset_source_refusal maps UnreadableDatasetSource::UnreadableObject to InvalidS3ObjectException with crate::state::image_source::UNREADABLE_OBJECT_MESSAGE), reached from lines 204-211.

## Evidence
Check rekognition__s3.create-dataset-naming-an-unwritten-manifest-key-rejected-invalid-parameter:

Expected (AWS): ('InvalidParameterException', 'Unable to get <bucket>/<manifest key> object from S3. Check object key, region and/or access permissions.')
Actual (emulator): ('InvalidS3ObjectException', 'Unable to get object metadata from S3. Check object key, region and/or access permissions.')

Suite assertion:
  AssertionError: CreateDataset on an unwritten manifest key returned ('InvalidS3ObjectException', 'Unable to get object metadata from S3. Check object key, region and/or access permissions.'), want ('InvalidParameterException', 'Unable to get sim2real-xsvc-rekmf-1e8ce4d97c6d/lists/frames.manifest object from S3. Check object key, region and/or access permissions.')

The bucket/key in the recorded line are per-run values filling the "<bucket>/<key>" slot; the divergences are (a) the error code and (b) the missing object identity in the fixed message.

Source: services/service-com-amazonaws-rekognition-rekognitionservice/src/ops/create_dataset.rs:315-321.

## Steps to Reproduce
1. s3.CreateBucket(Bucket=<bucket>)
2. rekognition.CreateProject(ProjectName=<name>) -> ProjectArn
3. Do NOT put the manifest object. Confirm s3.HeadObject(Bucket=<bucket>, Key="lists/frames.manifest") answers 404.
4. rekognition.CreateDataset(ProjectArn=<arn>, DatasetType="TRAIN", DatasetSource={"GroundTruthManifest": {"S3Object": {"Bucket": <bucket>, "Name": "lists/frames.manifest"}}})
5. Observe HTTP 400 InvalidS3ObjectException 'Unable to get object metadata from S3. Check object key, region and/or access permissions.'; AWS answers HTTP 400 InvalidParameterException 'Unable to get <bucket>/lists/frames.manifest object from S3. Check object key, region and/or access permissions.'
