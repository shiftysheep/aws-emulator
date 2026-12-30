Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mwaa__s3.update-environment-team-bucket-arn-validated-before-environment-lookup
Issue-Key: mwaa__s3.update-environment-team-bucket-arn-validated-before-environment-lookup|run#16|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.mwaa#AmazonMWAA
Issue-Trace-Services: com.amazonaws.mwaa#AmazonMWAA com.amazonaws.s3#AmazonS3
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# mwaa UpdateEnvironment: the pattern-constraint message renders the S3 bucket ARN regex with "(-[a-z]+)?" instead of AWS's "(-[a-z]+)*"

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEnvironment

## Description
Cause 1 of 1: the regular expression quoted in a @pattern constraint violation is not the one AWS quotes.

AWS: Smithy: UpdateEnvironment.Teams -> UpdateTeamsInput, whose AddOrUpdate values carry SourceBucketArn -> S3BucketArn with @length 1..1224 and @pattern ^arn:aws(-[a-z]+)?:s3:::[a-z0-9.\-]+$; error ValidationException (client, httpError 400). Recorded behavior: a Teams.AddOrUpdate entry whose SourceBucketArn names a bucket S3 itself rejects (an underscore in the name) is refused BEFORE the environment is looked up, with HTTP 400, code ValidationException and the message "1 validation error detected: Value '<the ARN sent>' at 'teams.addOrUpdate.<team name>.member.sourceBucketArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[a-z]+)*:s3:::[a-z0-9.\-]+". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ", and the quoted regex "arn:aws(-[a-z]+)*:s3:::[a-z0-9.\-]+" itself; the variable parts are the ARN copied from the request and the team key inside the member path. Note how AWS renders the pattern: the ^ and $ anchors are stripped, and the optional partition suffix group is quoted with the * quantifier, not the ? the model carries.
Emulator: gets the whole message right except the quoted regex, which it renders straight from the model as "arn:aws(-[a-z]+)?:s3:::[a-z0-9.\-]+" — anchors stripped but the quantifier left as ?. The status, error code, member path (including the ".member." segment for a map value) and the pre-lookup ordering all match.
Why: the message is a client-visible contract; anything that matches the refusal text, snapshots it, or surfaces the quoted pattern to a user to explain the naming rule sees a regex AWS never emits, and a test or support tool comparing against AWS's text fails on it.
Fix: the pattern-constraint message renderer used by the mwaa handlers' input validation — it must reproduce AWS's rendering of the S3 bucket ARN pattern, not re-emit the model's raw @pattern with only the anchors removed.
Traces: mwaa__s3.update-environment-team-bucket-arn-validated-before-environment-lookup.

## Evidence
UpdateEnvironment(Name=<a name no environment uses>, Teams={"AddOrUpdate": {"crew-east": {"SourceBucketArn": "arn:aws:s3:::<name with underscores>", "DagS3Path": "teams/crew-east/"}}}), sent with botocore parameter validation disabled so the service judges the value. S3 CreateBucket for the same name correctly answers ("InvalidBucketName", "The specified bucket is not valid.").

  expected (ValidationException, HTTP 400):
    "1 validation error detected: Value '<the ARN sent>' at 'teams.addOrUpdate.crew-east.member.sourceBucketArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[a-z]+)*:s3:::[a-z0-9.\-]+"
  actual (ValidationException, HTTP 400):
    "1 validation error detected: Value '<the ARN sent>' at 'teams.addOrUpdate.crew-east.member.sourceBucketArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[a-z]+)?:s3:::[a-z0-9.\-]+"

The sole difference is the quantifier on the partition group: AWS quotes (-[a-z]+)* , the emulator quotes (-[a-z]+)? . The ARN value and team key shown are the per-run inputs; the requirement is the quoted regex, which is fixed text.

## Steps to Reproduce
1. With an S3 client, CreateBucket a name containing underscores and confirm S3 answers InvalidBucketName / "The specified bucket is not valid."; also create one valid bucket in the same region.
2. With an mwaa client built with botocore parameter_validation disabled, call UpdateEnvironment(Name=<a name no environment uses>, Teams={"AddOrUpdate": {"crew-east": {"SourceBucketArn": "arn:aws:s3:::<the underscore name>", "DagS3Path": "teams/crew-east/"}}}) and compare Error.Message against AWS's text — the quoted pattern must read arn:aws(-[a-z]+)*:s3:::[a-z0-9.\-]+ .
3. Legal neighbour: repeat with the valid bucket's ARN; it must pass validation and answer ResourceNotFoundException "Environment <name> not found."
Or re-replay mwaa__s3.update-environment-team-bucket-arn-validated-before-environment-lookup.
