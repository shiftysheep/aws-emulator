Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rekognition.create-dataset-second-train-dataset-rejected
Issue-Shape-Id: com.amazonaws.rekognition#RekognitionService
Issue-Key: rekognition.create-dataset-second-train-dataset-rejected|run#9|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.rekognition#RekognitionService
Issue-Trace-Services: com.amazonaws.rekognition#RekognitionService
Issue-Commit: 29528e51943b134459deac5d1be3c668a1139717

# Rekognition CreateDataset: the second-TRAIN-dataset collision is refused with an emulator-authored ResourceAlreadyExistsException message instead of AWS's wording

> _Note: this issue was identified against the code base at commit `29528e51943b134459deac5d1be3c668a1139717`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataset

## Description
Cause 1 of 1: CreateDataset's ResourceAlreadyExistsException message for a dataset type the project already holds is written by the emulator and does not match AWS's sentence. Failing check: rekognition.create-dataset-second-train-dataset-rejected.

AWS: Smithy (services/service-com-amazonaws-rekognition-rekognitionservice/smithy-model/com-amazonaws-rekognition-rekognitionservice.json) models CreateDataset with ResourceAlreadyExistsException (client error, HTTP 400, "A resource with the specified ID already exists") and documents that a project holds one TRAIN dataset and one TEST dataset. The model does not fix the message text, so the message itself is recorded behavior only: AWS refuses the second CreateDataset of a type the project already holds with HTTP 400, code ResourceAlreadyExistsException and the message
  "The dataset can't be created. The <train|test> dataset for project <ProjectArn> already exists. Delete the <train|test> dataset and try again."
Its fixed text is "The dataset can't be created. The ", " dataset for project ", " already exists. Delete the ", " dataset and try again."; its variable parts are the lower-cased DatasetType from the request ("train" for DatasetType=TRAIN) and the request's ProjectArn — the full project ARN, not the bare project name. No value from any single run (a generated project name, a random ARN suffix) is part of the template.

Emulator: answers the same code but the message "The dataset type: TRAIN already exists for the project: <project name>" — different fixed text, the DatasetType echoed in upper case, and the project identified by its NAME instead of its ProjectArn. The status (400) and the code (ResourceAlreadyExistsException) are correct; only the message diverges.

Why: a client that surfaces, logs or string-matches the refusal (and the AWS console/CLI, which print the service message verbatim) reports a sentence AWS never emits, and a caller that parses the project identity out of the message gets a bare name where AWS gives an ARN — so operator tooling that correlates the refusal back to the project ARN fails.

Fix: the message builder behind this refusal — crate::state::modeled_error::dataset_type_already_exists, as called from the CreateDataset handler's "project already holds this dataset type" branch. It must be given the project's ARN (already available on the request as input.project_arn) and the lower-cased dataset type, and must emit AWS's sentence.

Traces: rekognition.create-dataset-second-train-dataset-rejected — CreateProject, CreateDataset(DatasetType=TRAIN), wait CREATE_COMPLETE, then a second CreateDataset(DatasetType=TRAIN) on the same project. Handler citation: services/service-com-amazonaws-rekognition-rekognitionservice/src/ops/create_dataset.rs lines 257-268.

## Evidence
Check rekognition.create-dataset-second-train-dataset-rejected:

Expected (AWS): ('ResourceAlreadyExistsException', "The dataset can't be created. The train dataset for project <ProjectArn> already exists. Delete the train dataset and try again.")
Actual (emulator): ('ResourceAlreadyExistsException', 'The dataset type: TRAIN already exists for the project: <project name>')

Suite assertion:
  AssertionError: a second TRAIN dataset was refused with ('ResourceAlreadyExistsException', 'The dataset type: TRAIN already exists for the project: sim2real-rekds-86c1149b51f9')

(The project name/ARN shown are per-run values; the divergence is the fixed wording and the use of the name in place of the ARN.)

Source: services/service-com-amazonaws-rekognition-rekognitionservice/src/ops/create_dataset.rs:260-268 returns ResourceAlreadyExistsException built by crate::state::modeled_error::dataset_type_already_exists(&input.dataset_type, &project.name).

## Steps to Reproduce
1. rekognition.CreateProject(ProjectName=<name>) -> ProjectArn
2. rekognition.CreateDataset(ProjectArn=<arn>, DatasetType="TRAIN") and poll DescribeDataset until Status=CREATE_COMPLETE
3. rekognition.CreateDataset(ProjectArn=<arn>, DatasetType="TRAIN") a second time
4. Observe HTTP 400 ResourceAlreadyExistsException with message 'The dataset type: TRAIN already exists for the project: <name>'; AWS answers "The dataset can't be created. The train dataset for project <arn> already exists. Delete the train dataset and try again."
