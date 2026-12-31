Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: devicefarm__s3.upload-url-put-with-unsigned-content-type-rejected
Issue-Key: devicefarm__s3.upload-url-put-with-unsigned-content-type-rejected|_presigned#19|AssertionError|assert unquote(parts.path) == key, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.devicefarm#DeviceFarm_20150623 com.amazonaws.s3#AmazonS3
Issue-Commit: ce459e0900ae840a5c233e2f4bc74f3fe40391a1

# devicefarm__s3: the presigned upload URL CreateUpload returns does not carry the upload's own object key path

> _Note: this issue was identified against the code base at commit `ce459e0900ae840a5c233e2f4bc74f3fe40391a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUpload

## Description
Cause 1 of 1: the `url` Device Farm's CreateUpload returns is a presigned S3 URL whose path is not the upload's object key, so the whole upload data path (the signed PUT, the refusal classes it is supposed to produce, and the SUCCEEDED upload's read URL) cannot be exercised.

AWS: recorded behavior only for the key layout (the model types `Upload.url` as a plain string). Every recording shows CreateUpload answering an https presigned SigV4 URL whose path, once percent-decoded, is exactly the upload's object key
`/<project ARN>/uploads/<upload ARN>/<file name>`
Fixed text: the literal `/uploads/` segment and the leading `/`. Variable parts taken from the request and the created resource: the project ARN the upload was created under, the upload ARN Device Farm minted (`arn:aws:devicefarm:<region>:<account>:upload:<project id>/<uuid>`), and the `name` the caller passed. The same key appears again on the url of the SUCCEEDED upload (signed for `host` only, whereas the create-time PUT url signs `content-type;host`).

Emulator: the URL's decoded path is something other than that key, so the check stops at CreateUpload before it can PUT. Everything the check grades downstream is therefore unreachable: a PUT carrying a Content-Type other than the signed one must be refused 403 `SignatureDoesNotMatch` with `The request signature we calculated does not match the signature you provided. Check your key and signing method.` while leaving the upload INITIALIZED, the PUT with the signed Content-Type must answer 200, and the SUCCEEDED upload's url must serve back exactly the stored bytes.

Why: a client uploads to the URL Device Farm hands it, and then expects GetUpload and the read URL to name the same object. An URL whose path is not the upload's key means the uploaded artifact is not addressable at the place both the service and the caller believe it lives, and any caller (or test) that derives, logs or re-signs the key from the URL gets the wrong object.

Fix: the CreateUpload handler's presigned-URL minting — the URL's path must be `/<project ARN>/uploads/<upload ARN>/<file name>`, with the same key reused for the SUCCEEDED upload's read URL.

Traces: devicefarm__s3.upload-url-put-with-unsigned-content-type-rejected.

## Evidence
AssertionError at check line 69 (_presigned), reached from line 139:
  'URL path is not /<project ARN>/uploads/<upload ARN>/<file name> of this upload'
The assertion is `unquote(urlsplit(url).path) == f"/{project_arn}/uploads/{upload_arn}/{file_name}"`. CreateUpload's own fields were accepted first (status INITIALIZED, name, type EXTERNAL_DATA, contentType application/octet-stream, a timestamp 'created', an upload ARN under the project), so only the URL path diverges. The failure is raised before any PUT, so the SignatureDoesNotMatch refusal, the 200 for the correctly signed Content-Type and the read-back of the stored bytes were never reached.

## Steps to Reproduce
1. devicefarm.create_project, then create_upload(projectArn=<project ARN>, name=<file name>, type='EXTERNAL_DATA', contentType='application/octet-stream').
2. Take upload['url'] and percent-decode its path.
Expected: the path equals '/<project ARN>/uploads/<upload ARN>/<file name>' (and the query is a SigV4 presign signing 'content-type;host').
Actual: the path is not that key, so the subsequent PUT and read-back cannot be performed.
