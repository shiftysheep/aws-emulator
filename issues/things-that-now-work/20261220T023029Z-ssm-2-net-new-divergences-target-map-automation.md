Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.target-maps-automation-starts-one-child-per-map-with-its-parameters ssm.public-parameter-reference-data-readable-not-owned
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.target-maps-automation-starts-one-child-per-map-with-its-parameters|run#19|AssertionError|assert [(st["StepName"], st["Action"]) for st in steps] == [
Issue-Key: ssm.public-parameter-reference-data-readable-not-owned|run#23|AssertionError|assert p["DataType"] == "text", (p["Name"], p.get("DataType"))
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 32f2308b1c3785471bf52a90cbdf0b2b5e660066

# ssm: 2 net-new divergences — target-map automation parent steps are named from the map's values instead of Target_<n>, and AWS public AMI parameters are described with DataType aws:ec2:image instead of text

> _Note: this issue was identified against the code base at commit `32f2308b1c3785471bf52a90cbdf0b2b5e660066`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAutomationExecution

## Description
Two independent net-new root causes in the ssm emulator, both representation defects on calls that otherwise return 200.

Cause 1 of 2: a run started with TargetMaps names the parent's synthetic fan-out steps after the map's VALUES instead of Target_<n>. Failing check: ssm.target-maps-automation-starts-one-child-per-map-with-its-parameters.
AWS: Smithy: StartAutomationExecution.TargetMaps is a TargetMaps list (length 0..300) that fans one run out into one child automation per map; StepExecution.StepName is documented as "The name of this execution step" and StepExecution.Action is constrained to ^aws:[a-zA-Z]{3,40}$ (StepExecution also carries StepExecutionId and ParentStepDetails, and AutomationExecution carries ParentAutomationExecutionId and TargetsSummary). Recorded behavior: for a target-map fan-out the parent's GetAutomationExecution.StepExecutions holds one synthetic step per supplied map, named Target_<n> where n is the 1-based index of that map in the submitted TargetMaps list (fixed text "Target_" plus the index; the index is the only variable part), with Action "aws:executeAutomation"; each step's StepExecutionId is the child run's AutomationExecutionId, the child names the starter in ParentAutomationExecutionId, and the map's values appear only in the CHILD's Parameters. The map's own keys and values are never part of the parent's StepName.
Emulator: the parent's StepExecutions are named from the map's values joined by commas — for maps [{"Hold":["PT1S"],"Label":["first"]}, {"Hold":["PT2S"],"Label":["second"]}] the emulator reports steps [("PT1S,first", "aws:executeAutomation"), ("PT2S,second", "aws:executeAutomation")] where AWS reports [("Target_1", "aws:executeAutomation"), ("Target_2", "aws:executeAutomation")]. The Action is correct; only the StepName is wrong. (The value strings above are this recording's inputs filling the template — the requirement is the Target_<index> form, not those literals.)
Why: a client that correlates a fan-out parent to its children by the documented Target_<n> step name finds no matching step at all, so per-target progress reporting, retry-of-one-target and any UI keyed on StepName break. It also leaks every target map's parameter VALUES into the parent's step identity, which is both unstable (the name changes with the payload) and a disclosure of request data into a field AWS keeps free of it.
Fix: the automation-execution state/handler behind StartAutomationExecution + GetAutomationExecution that mints the parent's synthetic fan-out steps — name step i "Target_" + (i+1) in submitted TargetMaps order, and keep the map's values only in the child's Parameters.
Traces: ssm.target-maps-automation-starts-one-child-per-map-with-its-parameters.

Cause 2 of 2: DescribeParameters describes the AWS public AMI parameters with DataType "aws:ec2:image" instead of "text". Failing check: ssm.public-parameter-reference-data-readable-not-owned.
AWS: Smithy: ParameterMetadata.DataType (string, length 0..128) is documented "The data type of the parameter, such as text, aws:ec2:image, or json. The default is text." Recorded behavior (the check states it was measured on real AWS, us-west-2): DescribeParameters with ParameterFilters [{Key: Path, Option: Recursive, Values: [/aws/service/ami-amazon-linux-latest]}] describes the AWS-owned public parameters under that path with Tier "Standard", Policies [], Version >= 1, an ARN whose account field is empty, and DataType "text" — the public AMI parameters are plain String reference data whose VALUE happens to be an AMI id; they are not declared with the aws:ec2:image data type.
Emulator: the same call returns DataType "aws:ec2:image" for every public parameter under that path (observed on /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-6.1-arm64, but the path name is just the entry this run happened to read first — the defect is the seeded DataType for the whole public namespace). Status is 200 and no error code is involved; the Tier/Policies/Version/ARN assertions that precede it all hold.
Why: a client enumerating the public namespace and branching on DataType classifies AWS reference data as an EC2-image-validated parameter, so it expects put-time AMI existence/ownership validation and image-reference semantics this namespace does not have; any metadata cache, drift check or template diff keyed on DescribeParameters disagrees with AWS on every public AMI parameter.
Fix: the seeded public-parameter (reference data) state for the /aws/service/... namespace behind DescribeParameters / GetParameter / GetParametersByPath — those entries must carry DataType "text" (the modeled default), not aws:ec2:image.
Traces: ssm.public-parameter-reference-data-readable-not-owned.

Related but NOT covering either cause: open issue 20261216T215252Z-ec2-ssm-6-net-new-divergences-sendcommand-refusal.md covers aws:ec2:image handling for ACCOUNT-OWNED image-typed parameters under the ec2__ssm service; it says nothing about the DataType the AWS public namespace is seeded with, and the replay reports this check as owned by nobody.

## Evidence
Cause 1 — ssm.target-maps-automation-starts-one-child-per-map-with-its-parameters:
  AssertionError: the parent's steps were [('PT1S,first', 'aws:executeAutomation'), ('PT2S,second', 'aws:executeAutomation')]
  raised at check line 97: assert [(st["StepName"], st["Action"]) for st in steps] == [("Target_1", "aws:executeAutomation"), ("Target_2", "aws:executeAutomation")]
  Expected: StepName "Target_1" and "Target_2" (fixed text "Target_" + 1-based index in TargetMaps order). Actual: "PT1S,first" and "PT2S,second" — the comma-joined values of each submitted map. The preceding assertions passed: the run ended Success, done["TargetMaps"] echoed the submitted maps, and TargetsSummary was (TotalCount 2, SuccessfulCount 2, FailedCount 0). The assertions the check never reached: each step's StepExecutionId is a UUID naming a child run whose ParentAutomationExecutionId is the parent id, whose status is Success, and whose Parameters equal exactly one of the submitted maps.

Cause 2 — ssm.public-parameter-reference-data-readable-not-owned:
  AssertionError: ('/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-6.1-arm64', 'aws:ec2:image')
  raised at check line 187: assert p["DataType"] == "text", (p["Name"], p.get("DataType"))
  over the rows of ssm.describe_parameters(ParameterFilters=[{"Key": "Path", "Option": "Recursive", "Values": ["/aws/service/ami-amazon-linux-latest"]}])["Parameters"].
  Expected: DataType "text". Actual: "aws:ec2:image". HTTP 200, no error code; Tier "Standard", Policies [], Version >= 1 and the empty-account ARN all matched, as did GetParameter/GetParameters/GetParametersByPath agreement on the resolved AMI id.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from it, then replay simparity-behavioral-aws-v1.
2. Cause 1: ssm.create_document(DocumentType='Automation', schemaVersion '0.3', parameters Hold (String, default PT1S) and Label (String, default unset), one mainStep 'hold' with action aws:sleep and Duration '{{ Hold }}'); wait for DescribeDocument Status 'Active'. Then ssm.start_automation_execution(DocumentName=<runbook>, TargetMaps=[{'Hold': ['PT1S'], 'Label': ['first']}, {'Hold': ['PT2S'], 'Label': ['second']}], MaxConcurrency='2', MaxErrors='0'), poll ssm.get_automation_execution(AutomationExecutionId=<parent>) to Success, and read AutomationExecution.StepExecutions: each StepName must be 'Target_1' / 'Target_2' (Target_ + 1-based map index) with Action 'aws:executeAutomation'; the emulator names them from the map's comma-joined values. Then follow each StepExecutionId with GetAutomationExecution and check the child's ParentAutomationExecutionId and Parameters.
3. Cause 2: ssm.describe_parameters(ParameterFilters=[{'Key': 'Path', 'Option': 'Recursive', 'Values': ['/aws/service/ami-amazon-linux-latest']}]) and inspect every returned ParameterMetadata — DataType must be 'text' for the AWS public parameters; the emulator returns 'aws:ec2:image'.
4. Re-replay both check ids in trace_ids; both must pass before closing this issue (2 causes).
