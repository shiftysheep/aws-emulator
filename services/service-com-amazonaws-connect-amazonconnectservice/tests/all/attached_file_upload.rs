// SPDX-License-Identifier: CC0-1.0

//! The ATTACHED FILES of an instance, end to end: the upload a start opens, the content that
//! arrives at the target it publishes, the confirmation that settles the file, the download a
//! read publishes, and the delete that withdraws both.
//!
//! One emulator, reached over HTTP through the same router the emulator serves with, so every
//! step here is the step a client makes: the control-plane call, the `PUT` to the published
//! upload URL, the `GET` of the published download URL, and the control-plane call again.
//!
//! RULE under test: `StartAttachedFileUpload` mints an attached-file resource of the instance
//! it names, in the status of a file whose content the service is still waiting on, and
//! publishes a pre-signed target that accepts exactly the content the request declared — so the
//! bytes that arrive there are the bytes a later read serves back, for as long as that read's
//! own window, and an upload outside what the instance allows is refused before any target is
//! published.
//!
//! The rows span what the rule generalises over: the KIND of resource a file is attached to
//! (a case, a contact of the instance), the SIZE declared (one byte, several kilobytes, the
//! ceiling the instance is configured with, one byte past it), the NAME and its extension
//! against a configured extension set, the use case the file is uploaded for, and the window a
//! caller asks a published URL for.

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{json, Value};

use service_com_amazonaws_connect_amazonconnectservice::state::{
    ATTACHED_FILES_PER_INSTANCE_QUOTA, MAX_ATTACHED_FILE_BYTES,
    TOTAL_ATTACHED_FILE_BYTES_PER_INSTANCE,
};

use super::harness::{connect_managed, looks_like_a_uuid, Answer, Connect, RESOURCE_NOT_FOUND};

/// A case of an Amazon Connect Cases domain — one of the resources `AssociatedResourceArn`
/// documents ("The supported resources are Cases, Email, and Task").
const CASE_ARN: &str = "arn:aws:cases:us-east-1:000000000000:domain/d1/case/c1";

/// `FileUseCaseType$ATTACHMENT`, the use case an attached file of a case is uploaded for.
const ATTACHMENT_USE_CASE: &str = "ATTACHMENT";

/// `AttachmentScope$CASE`, the scope whose configuration governs the files attached to a case.
const CASE_SCOPE: &str = "CASE";

/// One value as a query component: everything outside the alphanumerics travels
/// percent-encoded, so an ARN carrying `:` and `/` reaches the handler spelled as the caller
/// wrote it rather than as the query grammar would read it.
fn query_value(value: &str) -> String {
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

impl Connect {
    /// `StartAttachedFileUpload`: `PUT /attached-files/{InstanceId}?associatedResourceArn=…`.
    async fn start_attached_file_upload(
        &self,
        instance_id: &str,
        associated_resource_arn: &str,
        body: Value,
    ) -> Answer {
        self.send_answer(
            "PUT",
            &format!(
                "/attached-files/{instance_id}?associatedResourceArn={}",
                query_value(associated_resource_arn)
            ),
            Some(body),
        )
        .await
    }

    /// `CompleteAttachedFileUpload`: `POST /attached-files/{InstanceId}/{FileId}`.
    async fn complete_attached_file_upload(
        &self,
        instance_id: &str,
        file_id: &str,
        associated_resource_arn: &str,
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!(
                "/attached-files/{instance_id}/{file_id}?associatedResourceArn={}",
                query_value(associated_resource_arn)
            ),
            None,
        )
        .await
    }

    /// `GetAttachedFile`: `GET /attached-files/{InstanceId}/{FileId}`, with the optional window
    /// and disposition members the model binds to the query string.
    async fn get_attached_file(
        &self,
        instance_id: &str,
        file_id: &str,
        associated_resource_arn: &str,
        extra: &[(&str, String)],
    ) -> Answer {
        let mut query = format!(
            "associatedResourceArn={}",
            query_value(associated_resource_arn)
        );
        for (name, value) in extra {
            query.push_str(&format!("&{name}={}", query_value(value)));
        }
        self.send_answer(
            "GET",
            &format!("/attached-files/{instance_id}/{file_id}?{query}"),
            None,
        )
        .await
    }

    /// `DeleteAttachedFile`: `DELETE /attached-files/{InstanceId}/{FileId}`.
    async fn delete_attached_file(
        &self,
        instance_id: &str,
        file_id: &str,
        associated_resource_arn: &str,
    ) -> Answer {
        self.send_answer(
            "DELETE",
            &format!(
                "/attached-files/{instance_id}/{file_id}?associatedResourceArn={}",
                query_value(associated_resource_arn)
            ),
            None,
        )
        .await
    }

    /// `BatchGetAttachedFileMetadata`: `POST /attached-files/{InstanceId}`, whose `FileIds`
    /// list travels in the body.
    async fn batch_get_attached_file_metadata(
        &self,
        instance_id: &str,
        associated_resource_arn: &str,
        file_ids: &[String],
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!(
                "/attached-files/{instance_id}?associatedResourceArn={}",
                query_value(associated_resource_arn)
            ),
            Some(json!({ "FileIds": file_ids })),
        )
        .await
    }

    /// `UpdateAttachedFilesConfiguration`: what the instance allows to be attached to one
    /// attachment scope, which is what an upload is judged against —
    /// `POST /attached-files-configurations/{InstanceId}/{AttachmentScope}`.
    async fn configure_attached_files(
        &self,
        instance_id: &str,
        scope: &str,
        body: Value,
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!("/attached-files-configurations/{instance_id}/{scope}"),
            Some(body),
        )
        .await
    }
}

/// A minimal valid `StartAttachedFileUpload` body, with `extra`'s members merged onto it —
/// which is how one row differs from the next.
fn upload_body(file_name: &str, size_in_bytes: i64, extra: &Value) -> Value {
    let mut body = json!({
        "FileName": file_name,
        "FileSizeInBytes": size_in_bytes,
        "FileUseCaseType": ATTACHMENT_USE_CASE,
    });
    for (member, value) in extra.as_object().expect("the row's extra members") {
        body[member.as_str()] = value.clone();
    }
    body
}

/// `content` bytes of filler: the content a row uploads, written here rather than read off
/// anything the emulator holds.
fn content_of(size: usize) -> Vec<u8> {
    (0..size).map(|index| (index % 251) as u8).collect()
}

/// The headers a published upload target states, as the headers a client sends back with the
/// content.
fn headers_to_include(case: &str, metadata: &Value) -> Vec<(String, String)> {
    metadata["HeadersToInclude"]
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected HeadersToInclude, got {metadata}"))
        .iter()
        .map(|(name, value)| {
            (
                name.clone(),
                value
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: a header value is text, got {value}"))
                    .to_string(),
            )
        })
        .collect()
}

/// One member of an answer as text.
fn member(case: &str, answer: &Answer, key: &str) -> String {
    answer.body[key]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {key}, got {}", answer.body))
        .to_string()
}

/// Assert `value` is an `ISO8601Datetime`: `yyyy-MM-ddThh:mm:ss.SSSZ`, the form the model
/// documents ("It's specified in ISO 8601 format: yyyy-MM-ddThh:mm:ss.SSSZ. For example,
/// 2024-05-03T02:41:28.172Z"). Checked here independently of the service's own formatter.
fn assert_iso8601_millis(case: &str, value: &str) {
    let chars: Vec<char> = value.chars().collect();
    assert_eq!(
        chars.len(),
        24,
        "case {case:?}: expected a 24-character yyyy-MM-ddThh:mm:ss.SSSZ timestamp, got {value:?}"
    );
    for (at, expected) in [(4, '-'), (7, '-'), (10, 'T'), (13, ':'), (16, ':'), (19, '.'), (23, 'Z')]
    {
        assert_eq!(
            chars[at], expected,
            "case {case:?}: expected {expected:?} at {at} of {value:?}, got {:?}",
            chars[at]
        );
    }
    for at in [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18, 20, 21, 22] {
        assert!(
            chars[at].is_ascii_digit(),
            "case {case:?}: expected a digit at {at} of {value:?}, got {:?}",
            chars[at]
        );
    }
}

/// An instance to attach files to, and its ARN.
async fn live_instance(connect: &Connect, alias: &str) -> (String, String) {
    connect.create_instance(connect_managed(alias)).await
}

/// RULE: an upload mints a file of the instance in the status of content the service is still
/// waiting on, publishes a target that takes exactly what was declared, and the bytes that
/// arrive there are the bytes the read serves back — until the delete withdraws both.
///
/// The rows span the size declared (one byte, a few kilobytes, the largest content this
/// emulator holds), the name and extension, the use case, and whether the request asked for a
/// window of its own.
#[tokio::test]
async fn an_attached_file_round_trips_from_upload_to_download() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = live_instance(&connect, "attachedfiles").await;

    // (case, the file name, the size it declares, the extra members of the start)
    let rows: Vec<(&str, &str, usize, Value)> = vec![
        ("a one-byte file", "note.txt", 1, json!({})),
        (
            "a few kilobytes with tags and a creator",
            "transcript.pdf",
            4_096,
            json!({
                "Tags": { "team": "support" },
                "CreatedBy": { "ConnectUserArn": "arn:aws:connect:us-east-1:000000000000:instance/i/agent/a" },
            }),
        ),
        (
            "a window of its own and another use case",
            "message.eml",
            16,
            json!({ "UrlExpiryInSeconds": 5, "FileUseCaseType": "EMAIL_MESSAGE" }),
        ),
        (
            "the largest content this emulator holds",
            "big.bin",
            usize::try_from(MAX_ATTACHED_FILE_BYTES).expect("the bound fits a size"),
            json!({}),
        ),
    ];

    for (case, file_name, size, extra) in rows {
        let declared = i64::try_from(size).expect("a declared size");
        let started = connect
            .start_attached_file_upload(
                &instance_id,
                CASE_ARN,
                upload_body(file_name, declared, &extra),
            )
            .await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: StartAttachedFileUpload got {} {} {}",
            started.status, started.error_code, started.body
        );
        let file_id = member(case, &started, "FileId");
        assert!(
            looks_like_a_uuid(&file_id),
            "case {case:?}: expected a minted FileId, got {file_id:?}"
        );
        assert_eq!(
            member(case, &started, "FileArn"),
            format!("{instance_arn}/file/{file_id}"),
            "case {case:?}: the file's ARN hangs off its instance's, got {}",
            started.body
        );
        assert_eq!(
            member(case, &started, "FileStatus"),
            "PROCESSING",
            "case {case:?}: a file whose content has not arrived is PROCESSING, got {}",
            started.body
        );
        assert_iso8601_millis(case, &member(case, &started, "CreationTime"));
        let metadata = started.body["UploadUrlMetadata"].clone();
        let upload_url = metadata["Url"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected an upload Url, got {metadata}"))
            .to_string();
        assert_iso8601_millis(
            case,
            metadata["UrlExpiry"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a UrlExpiry, got {metadata}")),
        );
        let headers = headers_to_include(case, &metadata);
        assert!(
            headers
                .iter()
                .any(|(name, value)| name == "content-length" && value == &declared.to_string()),
            "case {case:?}: the headers state the declared length, got {headers:?}"
        );

        // A read before the upload is confirmed reports the file and publishes no download at
        // all: there is no content to serve yet.
        let drafting = connect
            .get_attached_file(&instance_id, &file_id, CASE_ARN, &[])
            .await;
        assert_eq!(
            drafting.status, 200,
            "case {case:?}: GetAttachedFile got {} {}",
            drafting.status, drafting.body
        );
        assert_eq!(
            drafting.body["FileStatus"].as_str(),
            Some("PROCESSING"),
            "case {case:?}: got {}",
            drafting.body
        );
        assert_eq!(
            drafting.body.get("DownloadUrlMetadata"),
            None,
            "case {case:?}: an open upload publishes no download, got {}",
            drafting.body
        );

        // The content arrives at the published target, with the headers it stated.
        let content = content_of(size);
        let uploaded = connect
            .follow("PUT", &upload_url, &headers, content.clone())
            .await;
        assert_eq!(
            uploaded.status,
            200,
            "case {case:?}: the published upload target must take the content, got {} {}",
            uploaded.status,
            String::from_utf8_lossy(&uploaded.body)
        );

        let completed = connect
            .complete_attached_file_upload(&instance_id, &file_id, CASE_ARN)
            .await;
        assert_eq!(
            completed.status, 200,
            "case {case:?}: CompleteAttachedFileUpload got {} {} {}",
            completed.status, completed.error_code, completed.body
        );

        // The read now reports the confirmed file and publishes the download.
        let read = connect
            .get_attached_file(&instance_id, &file_id, CASE_ARN, &[])
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetAttachedFile got {} {}",
            read.status, read.body
        );
        for (key, expected) in [
            ("FileId", json!(file_id)),
            ("FileArn", json!(format!("{instance_arn}/file/{file_id}"))),
            ("FileName", json!(file_name)),
            ("FileSizeInBytes", json!(declared)),
            ("FileStatus", json!("APPROVED")),
            ("AssociatedResourceArn", json!(CASE_ARN)),
            (
                "FileUseCaseType",
                extra
                    .get("FileUseCaseType")
                    .cloned()
                    .unwrap_or_else(|| json!(ATTACHMENT_USE_CASE)),
            ),
        ] {
            assert_eq!(
                read.body[key], expected,
                "case {case:?}: expected {key} {expected}, got {}",
                read.body
            );
        }
        for key in ["Tags", "CreatedBy"] {
            assert_eq!(
                read.body.get(key).cloned().unwrap_or(Value::Null),
                extra.get(key).cloned().unwrap_or(Value::Null),
                "case {case:?}: expected {key} as the start carried it, got {}",
                read.body
            );
        }
        let download_url = read.body["DownloadUrlMetadata"]["Url"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a download Url, got {}", read.body))
            .to_string();
        assert_iso8601_millis(
            case,
            read.body["DownloadUrlMetadata"]["UrlExpiry"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a download UrlExpiry, got {}", read.body)
                }),
        );

        // The published download serves the very bytes that were uploaded.
        let served = connect.follow("GET", &download_url, &[], Vec::new()).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the published download must serve the content, got {} {}",
            served.status,
            String::from_utf8_lossy(&served.body)
        );
        assert!(
            served.body == content,
            "case {case:?}: expected the {} uploaded bytes back, got {} bytes",
            content.len(),
            served.body.len()
        );
        assert_eq!(
            served.content_disposition.as_deref(),
            Some("attachment"),
            "case {case:?}: the default disposition downloads the file, got {:?}",
            served.content_disposition
        );

        // The delete withdraws the file and the object its targets addressed.
        let deleted = connect
            .delete_attached_file(&instance_id, &file_id, CASE_ARN)
            .await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: DeleteAttachedFile got {} {} {}",
            deleted.status, deleted.error_code, deleted.body
        );
        let gone = connect
            .get_attached_file(&instance_id, &file_id, CASE_ARN, &[])
            .await;
        assert_eq!(
            (gone.status, gone.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: a deleted file is gone, got {} {} {}",
            gone.status,
            gone.error_code,
            gone.body
        );
        assert_eq!(
            gone.body["Message"].as_str(),
            Some(RESOURCE_NOT_FOUND),
            "case {case:?}: the refusal is the service's fixed sentence, got {}",
            gone.body
        );
        let after = connect.follow("GET", &download_url, &[], Vec::new()).await;
        assert!(
            after.status >= 400,
            "case {case:?}: nothing is served for a deleted file, got {} {}",
            after.status,
            String::from_utf8_lossy(&after.body)
        );
        let again = connect
            .delete_attached_file(&instance_id, &file_id, CASE_ARN)
            .await;
        assert_eq!(
            again.status, 404,
            "case {case:?}: deleting a file that is gone reports it, got {} {}",
            again.status, again.body
        );
    }
}

/// One row of the limits table: the case, the file name, the size it declares, the status the
/// upload earns, the error code a refusal names, and the reason it carries.
type LimitRow = (&'static str, &'static str, i64, u16, &'static str, Option<&'static str>);

/// RULE: an upload is judged against what the instance ALLOWS to be attached to the resource's
/// scope — the configured size ceiling and extension set — and against the file name itself,
/// each refusal carrying the reason the model declares for it, before any target is published.
///
/// The rows walk the configured ceiling (well inside it, exactly on it, one byte past it, past
/// what this emulator holds whatever is configured), the extension set (one it names, one it
/// does not, the same spelled in another case), and the name (one that holds nothing, one that
/// carries a path separator).
#[tokio::test]
async fn an_upload_outside_what_the_instance_allows_is_refused() {
    let connect = Connect::new();
    let (instance_id, _) = live_instance(&connect, "attachedlimits").await;
    let ceiling = 4_096i64;
    let configured = connect
        .configure_attached_files(
            &instance_id,
            CASE_SCOPE,
            json!({
                "MaximumSizeLimitInBytes": ceiling,
                "ExtensionConfiguration": { "AllowedExtensions": [ { "Extension": "pdf" } ] },
            }),
        )
        .await;
    assert_eq!(
        configured.status, 200,
        "setup: UpdateAttachedFilesConfiguration got {} {}",
        configured.status, configured.body
    );

    // (case, the file name, the declared size, the status, the error code, the reason)
    let rows: Vec<LimitRow> = vec![
        ("well inside the ceiling", "a.pdf", 1, 200, "", None),
        ("exactly on the ceiling", "b.pdf", ceiling, 200, "", None),
        (
            "one byte past the ceiling",
            "c.pdf",
            ceiling + 1,
            400,
            "InvalidRequestException",
            Some("INVALID_FILE_SIZE"),
        ),
        (
            "past what this emulator holds",
            "d.pdf",
            MAX_ATTACHED_FILE_BYTES + 1,
            400,
            "InvalidRequestException",
            Some("INVALID_FILE_SIZE"),
        ),
        (
            "the configured extension in another case",
            "e.PDF",
            1,
            200,
            "",
            None,
        ),
        (
            "an extension the scope does not name",
            "f.exe",
            1,
            400,
            "InvalidRequestException",
            Some("INVALID_FILE_TYPE"),
        ),
        (
            "no extension at all",
            "g",
            1,
            400,
            "InvalidRequestException",
            Some("INVALID_FILE_TYPE"),
        ),
        (
            "a name holding nothing but whitespace",
            "   ",
            1,
            400,
            "InvalidRequestException",
            Some("INVALID_FILE_NAME"),
        ),
        (
            "a name carrying a path separator",
            "dir/h.pdf",
            1,
            400,
            "InvalidRequestException",
            Some("INVALID_FILE_NAME"),
        ),
    ];

    for (case, file_name, size, status, error_code, reason) in rows {
        let answer = connect
            .start_attached_file_upload(&instance_id, CASE_ARN, upload_body(file_name, size, &json!({})))
            .await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} {} {}",
            answer.status, answer.error_code, answer.body
        );
        if status == 200 {
            assert!(
                answer.body["UploadUrlMetadata"]["Url"].is_string(),
                "case {case:?}: an accepted upload publishes a target, got {}",
                answer.body
            );
            continue;
        }
        assert_eq!(
            answer.error_code, error_code,
            "case {case:?}: expected {error_code}, got {} {}",
            answer.error_code, answer.body
        );
        assert_eq!(
            answer.body["Reason"]["AttachedFileInvalidRequestExceptionReason"].as_str(),
            reason,
            "case {case:?}: expected the reason {reason:?}, got {}",
            answer.body
        );
        assert!(
            answer.body["Message"].as_str().is_some_and(|message| !message.is_empty()),
            "case {case:?}: a refusal states why, got {}",
            answer.body
        );
    }
}

/// RULE: a request that cannot address a file at all is refused rather than answered — an
/// `AssociatedResourceArn` that is no ARN, an instance this account does not hold, a file id
/// that names nothing, and a file of ANOTHER associated resource.
#[tokio::test]
async fn an_upload_that_addresses_nothing_is_refused() {
    let connect = Connect::new();
    let (instance_id, _) = live_instance(&connect, "attachedaddress").await;
    let other_case = "arn:aws:cases:us-east-1:000000000000:domain/d1/case/c2";

    let started = connect
        .start_attached_file_upload(&instance_id, CASE_ARN, upload_body("a.txt", 4, &json!({})))
        .await;
    let file_id = member("setup", &started, "FileId");

    // (case, the instance the call names, the associated resource, the file, the status)
    let rows: Vec<(&str, String, &str, String, u16)> = vec![
        (
            "a file of another associated resource",
            instance_id.clone(),
            other_case,
            file_id.clone(),
            404,
        ),
        (
            "a file id that names nothing",
            instance_id.clone(),
            CASE_ARN,
            "11111111-2222-3333-4444-555555555555".to_string(),
            404,
        ),
        (
            "an instance this account does not hold",
            "11111111-2222-3333-4444-555555555555".to_string(),
            CASE_ARN,
            file_id.clone(),
            404,
        ),
    ];
    for (case, instance, associated, file, status) in rows {
        for (operation, answer) in [
            (
                "GetAttachedFile",
                connect
                    .get_attached_file(&instance, &file, associated, &[])
                    .await,
            ),
            (
                "CompleteAttachedFileUpload",
                connect
                    .complete_attached_file_upload(&instance, &file, associated)
                    .await,
            ),
            (
                "DeleteAttachedFile",
                connect.delete_attached_file(&instance, &file, associated).await,
            ),
        ] {
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (status, "ResourceNotFoundException"),
                "case {case:?} ({operation}): expected HTTP {status}, got {} {} {}",
                answer.status,
                answer.error_code,
                answer.body
            );
            // Whichever of the two resources these calls could not resolve — the file they
            // address or the instance that would contain it — the refusal is this service's one
            // fixed not-found sentence, which takes nothing from the request.
            assert_eq!(
                answer.body["Message"].as_str(),
                Some(RESOURCE_NOT_FOUND),
                "case {case:?} ({operation}): expected {RESOURCE_NOT_FOUND:?}, got {}",
                answer.body
            );
        }
    }

    // An `AssociatedResourceArn` that is no ARN addresses no resource, so no file is minted.
    for (case, associated) in [
        ("no ARN at all", "not-an-arn"),
        ("too few fields", "arn:aws:cases"),
        ("an empty resource", "arn:aws:cases:us-east-1:000000000000:"),
    ] {
        let answer = connect
            .start_attached_file_upload(&instance_id, associated, upload_body("a.txt", 4, &json!({})))
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: expected the request to be refused, got {} {} {}",
            answer.status,
            answer.error_code,
            answer.body
        );
    }

    // An instance this account does not hold mints nothing either.
    let orphan = connect
        .start_attached_file_upload(
            "11111111-2222-3333-4444-555555555555",
            CASE_ARN,
            upload_body("a.txt", 4, &json!({})),
        )
        .await;
    assert_eq!(
        (orphan.status, orphan.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "an upload into an instance that is not there is refused, got {} {} {}",
        orphan.status,
        orphan.error_code,
        orphan.body
    );
}

/// RULE: a repeated `ClientToken` is answered with the file the first call minted — the same
/// id and the very target it published — and a different token mints a file of its own.
#[tokio::test]
async fn a_repeated_client_token_answers_the_first_upload() {
    let connect = Connect::new();
    let (instance_id, _) = live_instance(&connect, "attachedtoken").await;

    let first = connect
        .start_attached_file_upload(
            &instance_id,
            CASE_ARN,
            upload_body("a.txt", 8, &json!({ "ClientToken": "token-1" })),
        )
        .await;
    let file_id = member("the first call", &first, "FileId");
    let upload_url = first.body["UploadUrlMetadata"]["Url"].clone();

    let repeated = connect
        .start_attached_file_upload(
            &instance_id,
            CASE_ARN,
            upload_body("a.txt", 8, &json!({ "ClientToken": "token-1" })),
        )
        .await;
    assert_eq!(
        repeated.status, 200,
        "a repeated token is served, got {} {}",
        repeated.status, repeated.body
    );
    assert_eq!(
        member("the repeat", &repeated, "FileId"),
        file_id,
        "a repeated token answers the first file, got {}",
        repeated.body
    );
    assert_eq!(
        repeated.body["UploadUrlMetadata"]["Url"], upload_url,
        "a repeated token answers the first target, got {}",
        repeated.body
    );

    let other = connect
        .start_attached_file_upload(
            &instance_id,
            CASE_ARN,
            upload_body("a.txt", 8, &json!({ "ClientToken": "token-2" })),
        )
        .await;
    assert_ne!(
        member("another token", &other, "FileId"),
        file_id,
        "another token mints a file of its own, got {}",
        other.body
    );
}

/// RULE: the published target takes exactly the content the upload declared, inside the window
/// it was published for, and only until the upload is confirmed; and nothing is served at a
/// download address for content that never arrived or that no read has published a window for.
#[tokio::test]
async fn the_published_targets_hold_an_upload_to_what_it_declared() {
    let connect = Connect::new();
    let (instance_id, _) = live_instance(&connect, "attachedplane").await;
    let declared = 32i64;

    // (case, the bytes offered, the length declared in the request, the status)
    let rows: Vec<(&str, usize, Option<i64>, u16)> = vec![
        ("fewer bytes than declared", 8, Some(8), 400),
        ("more bytes than declared", 64, Some(64), 400),
        ("the declared length with another body", 8, Some(declared), 400),
        ("no declared length at all", 32, None, 411),
        ("exactly what was declared", 32, Some(declared), 200),
    ];

    for (case, offered, content_length, status) in rows {
        let started = connect
            .start_attached_file_upload(
                &instance_id,
                CASE_ARN,
                upload_body("a.bin", declared, &json!({})),
            )
            .await;
        let file_id = member(case, &started, "FileId");
        let url = started.body["UploadUrlMetadata"]["Url"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected an upload Url, got {}", started.body))
            .to_string();
        let headers = content_length
            .map(|length| vec![("content-length".to_string(), length.to_string())])
            .unwrap_or_default();
        let answered = connect
            .follow("PUT", &url, &headers, content_of(offered))
            .await;
        assert_eq!(
            answered.status,
            status,
            "case {case:?}: expected HTTP {status} from the upload target, got {} {}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );

        if status != 200 {
            // Nothing arrived, so nothing is served even once the upload is confirmed and a
            // download window has been published.
            connect
                .complete_attached_file_upload(&instance_id, &file_id, CASE_ARN)
                .await;
            let read = connect
                .get_attached_file(&instance_id, &file_id, CASE_ARN, &[])
                .await;
            let url = read.body["DownloadUrlMetadata"]["Url"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a download Url, got {}", read.body))
                .to_string();
            let served = connect.follow("GET", &url, &[], Vec::new()).await;
            assert_eq!(
                served.status, 404,
                "case {case:?}: no content is invented for a file nothing uploaded, got {} {}",
                served.status,
                String::from_utf8_lossy(&served.body)
            );
            continue;
        }

        // A download address nobody published a window for serves nothing: the window is what a
        // read announces, and the plane is held to it.
        let unpublished = connect.follow("GET", &url, &[], Vec::new()).await;
        assert_eq!(
            unpublished.status, 403,
            "case {case:?}: nothing is served before a read publishes a window, got {} {}",
            unpublished.status,
            String::from_utf8_lossy(&unpublished.body)
        );

        // The target described ONE upload, and the confirmation closes it.
        connect
            .complete_attached_file_upload(&instance_id, &file_id, CASE_ARN)
            .await;
        let after = connect
            .follow(
                "PUT",
                &url,
                &[("content-length".to_string(), declared.to_string())],
                content_of(offered),
            )
            .await;
        assert_eq!(
            after.status, 403,
            "case {case:?}: a confirmed upload takes no more content, got {} {}",
            after.status,
            String::from_utf8_lossy(&after.body)
        );
    }
}

/// RULE: the store is bounded — an instance holds at most the quota's worth of attached files
/// and at most its quota of declared bytes across them, and an upload past either is refused
/// with the modelled quota error stating which bound it reached.
#[tokio::test]
async fn an_upload_past_the_stores_bounds_is_refused() {
    // (case, the size each file declares, how many are accepted, the reason the next earns)
    let rows: Vec<(&str, i64, usize, &str)> = vec![
        (
            "as many files as the instance holds",
            1,
            ATTACHED_FILES_PER_INSTANCE_QUOTA,
            "TOTAL_FILE_COUNT_EXCEEDED",
        ),
        (
            "as many bytes as the instance holds",
            MAX_ATTACHED_FILE_BYTES,
            usize::try_from(TOTAL_ATTACHED_FILE_BYTES_PER_INSTANCE / MAX_ATTACHED_FILE_BYTES)
                .expect("the bound fits a count"),
            "TOTAL_FILE_SIZE_EXCEEDED",
        ),
    ];

    for (case, size, accepted, reason) in rows {
        let connect = Connect::new();
        let (instance_id, _) = live_instance(&connect, "attachedquota").await;
        for index in 0..accepted {
            let answer = connect
                .start_attached_file_upload(
                    &instance_id,
                    CASE_ARN,
                    upload_body(&format!("file{index}.txt"), size, &json!({})),
                )
                .await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: upload {index} is inside the bound, got {} {} {}",
                answer.status, answer.error_code, answer.body
            );
        }
        let past = connect
            .start_attached_file_upload(
                &instance_id,
                CASE_ARN,
                upload_body("one-too-many.txt", size, &json!({})),
            )
            .await;
        assert_eq!(
            (past.status, past.error_code.as_str()),
            (402, "ServiceQuotaExceededException"),
            "case {case:?}: the upload past the bound is refused, got {} {} {}",
            past.status,
            past.error_code,
            past.body
        );
        assert_eq!(
            past.body["Reason"]["AttachedFileServiceQuotaExceededExceptionReason"].as_str(),
            Some(reason),
            "case {case:?}: expected the reason {reason:?}, got {}",
            past.body
        );
    }
}

/// RULE: how the content is presented is stated by the URL a read published — the disposition
/// the request asked for — so two reads of one file can serve it two ways.
#[tokio::test]
async fn the_published_download_serves_the_disposition_the_read_asked_for() {
    let connect = Connect::new();
    let (instance_id, _) = live_instance(&connect, "attacheddisposition").await;
    let content = content_of(12);
    let started = connect
        .start_attached_file_upload(
            &instance_id,
            CASE_ARN,
            upload_body("a.txt", i64::try_from(content.len()).expect("a size"), &json!({})),
        )
        .await;
    let file_id = member("setup", &started, "FileId");
    let headers = headers_to_include("setup", &started.body["UploadUrlMetadata"]);
    let upload_url = started.body["UploadUrlMetadata"]["Url"]
        .as_str()
        .expect("an upload Url")
        .to_string();
    connect
        .follow("PUT", &upload_url, &headers, content.clone())
        .await;
    connect
        .complete_attached_file_upload(&instance_id, &file_id, CASE_ARN)
        .await;

    // (case, the disposition the read asks for, the header the download is served under)
    for (case, asked, expected) in [
        ("none at all", None, "attachment"),
        ("the documented default", Some("ATTACHMENT"), "attachment"),
        ("displayed in the browser", Some("INLINE"), "inline"),
    ] {
        let extra: Vec<(&str, String)> = asked
            .map(|value| vec![("urlContentDisposition", value.to_string())])
            .unwrap_or_default();
        let read = connect
            .get_attached_file(&instance_id, &file_id, CASE_ARN, &extra)
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetAttachedFile got {} {}",
            read.status, read.body
        );
        let download_url = read.body["DownloadUrlMetadata"]["Url"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a download Url, got {}", read.body))
            .to_string();
        let served = connect.follow("GET", &download_url, &[], Vec::new()).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the download is served, got {}",
            served.status
        );
        assert_eq!(
            served.content_disposition.as_deref(),
            Some(expected),
            "case {case:?}: expected the content served as {expected:?}, got {:?}",
            served.content_disposition
        );
        assert!(
            served.body == content,
            "case {case:?}: expected the uploaded bytes back, got {} bytes",
            served.body.len()
        );
    }
}

/// RULE: the batch metadata read answers for every identifier the request names — the file's
/// metadata when the associated resource holds one under it, and that identifier's own error
/// otherwise — so a client learns which of the files it asked for exist.
///
/// The rows span what an identifier can be: a file of the resource, a file of ANOTHER resource
/// of the same instance, and an identifier naming nothing at all.
#[tokio::test]
async fn the_batch_read_answers_for_every_identifier_it_was_given() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = live_instance(&connect, "attachedbatch").await;
    let other_case = "arn:aws:cases:us-east-1:000000000000:domain/d1/case/c2";

    let mine = {
        let started = connect
            .start_attached_file_upload(&instance_id, CASE_ARN, upload_body("a.txt", 4, &json!({})))
            .await;
        member("setup: this resource's file", &started, "FileId")
    };
    let other = {
        let started = connect
            .start_attached_file_upload(
                &instance_id,
                other_case,
                upload_body("b.txt", 4, &json!({})),
            )
            .await;
        member("setup: another resource's file", &started, "FileId")
    };
    let absent = "11111111-2222-3333-4444-555555555555".to_string();

    let batch = connect
        .batch_get_attached_file_metadata(
            &instance_id,
            CASE_ARN,
            &[mine.clone(), other.clone(), absent.clone()],
        )
        .await;
    assert_eq!(
        batch.status, 200,
        "BatchGetAttachedFileMetadata got {} {} {}",
        batch.status, batch.error_code, batch.body
    );
    let files = batch.body["Files"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        files.len(),
        1,
        "only this resource's file is reported, got {}",
        batch.body
    );
    assert_eq!(
        files[0]["FileId"].as_str(),
        Some(mine.as_str()),
        "got {}",
        batch.body
    );
    assert_eq!(
        files[0]["FileArn"].as_str(),
        Some(format!("{instance_arn}/file/{mine}").as_str()),
        "got {}",
        batch.body
    );
    assert_eq!(
        files[0]["AssociatedResourceArn"].as_str(),
        Some(CASE_ARN),
        "got {}",
        batch.body
    );

    let errors = batch.body["Errors"].as_array().cloned().unwrap_or_default();
    let reported: Vec<&str> = errors
        .iter()
        .filter_map(|error| error["FileId"].as_str())
        .collect();
    assert_eq!(
        reported,
        vec![other.as_str(), absent.as_str()],
        "every identifier this resource holds no file for is reported, got {}",
        batch.body
    );
    for error in &errors {
        assert_eq!(
            error["ErrorCode"].as_str(),
            // `AttachedFileError$ErrorCode` is documented as a "Status code describing the
            // failure", and a file that is not there is this service's modelled 404.
            Some("404"),
            "got {}",
            batch.body
        );
        assert_eq!(
            error["ErrorMessage"].as_str(),
            Some(
                format!(
                    "Failed to find resource for fileId: {}",
                    error["FileId"].as_str().unwrap_or_default()
                )
                .as_str()
            ),
            "got {}",
            batch.body
        );
    }

    // A batch read of an instance this account does not hold is the call's own refusal rather
    // than a batch of per-file errors.
    let orphan = connect
        .batch_get_attached_file_metadata(
            "11111111-2222-3333-4444-555555555555",
            CASE_ARN,
            std::slice::from_ref(&mine),
        )
        .await;
    assert_eq!(
        (orphan.status, orphan.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "got {} {} {}",
        orphan.status,
        orphan.error_code,
        orphan.body
    );
}

/// RULE: the batch metadata read answers per identifier rather than refusing the call, so the
/// reason it reports for an identifier the associated resource resolves no file for is the
/// batch's OWN fixed sentence (`Failed to find resource for fileId: ` plus that identifier as
/// the request spelled it, under status code `404`) — the same reason for every way an
/// identifier can resolve to nothing, and a different sentence from the one the single read of
/// such a file is refused with.
///
/// The rows span the ways an identifier resolves to nothing: never issued at all, issued for
/// another resource of the same instance, issued for this resource and then removed by a
/// delete, and a spelling no identifier this service mints ever takes.
#[tokio::test]
async fn the_batch_read_words_its_own_reason_for_every_unresolvable_identifier() {
    let connect = Connect::new();
    let (instance_id, _) = live_instance(&connect, "attachedreason").await;
    let other_case = "arn:aws:cases:us-east-1:000000000000:domain/d1/case/c9";

    let file_of_another_resource = {
        let started = connect
            .start_attached_file_upload(
                &instance_id,
                other_case,
                upload_body("elsewhere.txt", 4, &json!({})),
            )
            .await;
        member("setup: another resource's file", &started, "FileId")
    };
    let deleted = {
        let started = connect
            .start_attached_file_upload(
                &instance_id,
                CASE_ARN,
                upload_body("withdrawn.txt", 4, &json!({})),
            )
            .await;
        let file_id = member("setup: the file a delete removes", &started, "FileId");
        let removed = connect
            .delete_attached_file(&instance_id, &file_id, CASE_ARN)
            .await;
        assert_eq!(
            removed.status, 200,
            "setup: DeleteAttachedFile got {} {} {}",
            removed.status, removed.error_code, removed.body
        );
        file_id
    };

    // (case, the identifier the request names)
    let rows: Vec<(&str, String)> = vec![
        (
            "an identifier this instance never issued",
            "9f1c6b4e-7a2d-4c31-9e58-6b0d3f27a841".to_string(),
        ),
        (
            "a file of another resource of the same instance",
            file_of_another_resource,
        ),
        ("a file a delete has removed", deleted),
        (
            // `FileId` is modelled as a string of 1..256 characters with no pattern, so an
            // identifier reaches the handler spelled however the caller wrote it and the
            // sentence's variable part is that spelling verbatim.
            "a spelling no minted identifier takes",
            "not-a-file-id".to_string(),
        ),
    ];

    for (case, file_id) in rows {
        let batch = connect
            .batch_get_attached_file_metadata(
                &instance_id,
                CASE_ARN,
                std::slice::from_ref(&file_id),
            )
            .await;
        assert_eq!(
            batch.status, 200,
            "case {case:?}: BatchGetAttachedFileMetadata got {} {} {}",
            batch.status, batch.error_code, batch.body
        );
        let files = batch.body["Files"].as_array().cloned().unwrap_or_default();
        assert!(
            files.is_empty(),
            "case {case:?}: expected no file reported, got {}",
            batch.body
        );
        let errors = batch.body["Errors"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            errors.len(),
            1,
            "case {case:?}: expected one error entry, got {}",
            batch.body
        );
        assert_eq!(
            errors[0]["FileId"].as_str(),
            Some(file_id.as_str()),
            "case {case:?}: expected the requested identifier echoed, got {}",
            batch.body
        );
        assert_eq!(
            errors[0]["ErrorCode"].as_str(),
            Some("404"),
            "case {case:?}: expected ErrorCode \"404\", got {}",
            batch.body
        );
        assert_eq!(
            errors[0]["ErrorMessage"].as_str(),
            Some(format!("Failed to find resource for fileId: {file_id}").as_str()),
            "case {case:?}: expected the batch's own reason, got {}",
            batch.body
        );

        // The single read of the same identifier is refused as the call's own error, in the
        // sentence that refusal words — the two are not the same text.
        let single = connect
            .get_attached_file(&instance_id, &file_id, CASE_ARN, &[])
            .await;
        assert_eq!(
            (single.status, single.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: GetAttachedFile got {} {} {}",
            single.status,
            single.error_code,
            single.body
        );
        assert_eq!(
            single.body["Message"].as_str(),
            Some(RESOURCE_NOT_FOUND),
            "case {case:?}: the single read keeps the service's fixed sentence, got {}",
            single.body
        );
    }
}
