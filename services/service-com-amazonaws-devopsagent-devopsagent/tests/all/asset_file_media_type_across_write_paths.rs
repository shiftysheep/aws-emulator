// SPDX-License-Identifier: CC0-1.0

//! The media type an asset file's served `metadata` reports, across every WRITE that can put a
//! file into an asset.
//!
//! THE RULE: `AssetFile$metadata` is an open `Document` and the one member this service
//! maintains in it — `mimeType` — describes the file it is served for. What decides it is the
//! asset's TYPE: an asset whose item IS the single file the caller supplied holds that
//! caller's own file, so the media type the file's NAME publishes answers for it; an asset the
//! plane AUTHORS as a set of files holds each of them in the form it was authored in, so the
//! generic media type of the stored FORM answers (text is the markdown
//! this plane's assets are authored in, opaque bytes are a binary stream). The syntax the
//! content happens to parse as never types it, and a media type the caller wrote into the
//! file's own metadata document is their declaration and is served unchanged.
//!
//! What this suite adds to the other media-type suites is the AXIS the rule has to hold over
//! here: the write a file arrived through. Every row stores its file through a different one —
//! the content a `CreateAsset` carries, a `CreateAssetFile`, an `UpdateAssetFile` that rewrites
//! one, the content an `UpdateAsset` replaces, and an entry of a zip bundle an asset's content
//! arrived as — and every row stores it under a name whose suffix the IANA media-type registry
//! publishes a type for, so the two readings of a file can always be told apart.
//! Each row is read back through `GetAssetFile` and through the
//! `ListAssetFiles` summary, which must agree.

use std::io::Write;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_devopsagent_devopsagent::state::{
    MEDIA_TYPE_MARKDOWN, MEDIA_TYPE_OCTET_STREAM,
};

/// A SigV4 credential scope naming this service's signing name (`aidevops`), which is how the
/// router resolves which service claims a request. Signature verification is switched off for
/// these tests, so the signature is a placeholder.
const AUTHORIZATION: &str = concat!(
    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/aidevops/aws4_request, ",
    "SignedHeaders=host, Signature=0123456789abcdef"
);

/// A media type a CALLER may declare for a file of their own (IANA `text/plain`), which this
/// service maintains for none of the files stored below — none of their names publishes it —
/// so a file reporting it can only be reporting the caller's own document.
const DECLARED_PLAIN_TEXT: &str = "text/plain";

/// One emulator: a single shared engine behind the production router.
fn new_router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_devopsagent_devopsagent::EmulatedService::new(Arc::new(
            engine::InMemoryEngine::new(),
        )),
    );
    router
}

/// Send one request and return its status and parsed body (`Value::Null` for an empty body).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .as_ref()
        .map(|value| Bytes::from(serde_json::to_vec(value).expect("serialize request body")))
        .unwrap_or_default();
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "aidevops.us-west-2.amazonaws.com")
        .header("authorization", AUTHORIZATION);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("build request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "response body is not JSON ({error}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// Create an agent space and return its id.
async fn create_space(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(router, "POST", "/v1/agentspaces", Some(json!({"name": name}))).await;
    assert_eq!(
        status, 201,
        "setup {name:?}: expected 201 from CreateAgentSpace, got {status}: {body}"
    );
    body["agentSpace"]["agentSpaceId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no agentSpaceId in {body}"))
        .to_string()
}

fn assets_uri(space: &str) -> String {
    format!("/asset/agent-space/{space}/assets")
}

fn asset_uri(space: &str, asset: &str) -> String {
    format!("/asset/agent-space/{space}/assets/{asset}")
}

fn asset_file_uri(space: &str, asset: &str, path: &str) -> String {
    format!("{}/files/{path}", asset_uri(space, asset))
}

/// A zip archive carrying `entries`: one of the forms an asset's content arrives in, whose
/// every entry becomes a file of the asset stored as the bytes the archive holds.
fn zip_bundle(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        for (path, content) in entries {
            writer
                .start_file(*path, zip::write::SimpleFileOptions::default())
                .expect("start zip entry");
            writer.write_all(content).expect("write zip entry");
        }
        writer.finish().expect("finish zip");
    }
    buffer.into_inner()
}

/// The `assetId` of a create response.
fn minted_asset(case: &str, created: &Value) -> String {
    created["asset"]["assetId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no assetId in {created}"))
        .to_string()
}

/// The write one row stores its file through.
enum WrittenBy {
    /// The `content` a `CreateAsset` carries, as a single file.
    AssetCreate,
    /// The asset-file plane's own create.
    FileCreate,
    /// An `UpdateAssetFile` that rewrites a file the asset already holds, which the row
    /// creates as text at the same path first.
    FileRewrite,
    /// The `content` an `UpdateAsset` replaces the asset's content with, as a single file.
    AssetContentReplace,
    /// One entry of a zip bundle an asset's content arrived as.
    BundleEntry,
}

/// One row: a write path, the file it stores, and the media type the stored file must report.
struct WriteRow {
    case: &'static str,
    written_by: WrittenBy,
    /// The path the file is stored at. Every one of them carries a suffix the IANA
    /// media-type registry publishes a type for, so what answers for the row — the name or
    /// the stored form — is always visible in the value.
    path: &'static str,
    /// The `AssetFileBody` the content travels in.
    content: Value,
    /// The `metadata` document the write describes the file with, if any.
    described: Option<Value>,
    /// The media type the stored file must be reported as.
    expected: &'static str,
}

/// The generic media type of the FORM an `AssetFileBody` carries its content in \u2014 the other
/// reading of a stored file, written out here from the rule rather than read off the service.
fn served_form_media_type(content: &Value) -> &'static str {
    match (
        content.get("text").and_then(Value::as_str),
        content.get("bytes").and_then(Value::as_str),
    ) {
        (Some(_), _) => MEDIA_TYPE_MARKDOWN,
        (None, Some(_)) => MEDIA_TYPE_OCTET_STREAM,
        (None, None) => panic!("a file's content is text or bytes, got {content}"),
    }
}

/// Whether the asset the row's write path stores its file into is one whose item IS that
/// single file — an artifact, whose file is therefore typed by its own name — rather than a
/// skill, whose files the plane holds in the form they were authored in.
fn typed_by_name(written_by: &WrittenBy) -> bool {
    matches!(written_by, WrittenBy::AssetCreate)
}

/// The rows this suite pins: one per write path, differing along the form the content arrived
/// in (text, opaque bytes, the bytes of a bundle entry), what that content parses as (a JSON
/// document, prose, nothing), the name it is stored under (`.json`, `.png`, `.md`, nested and
/// flat), and whether the write declared a media type of its own.
fn rows() -> Vec<WriteRow> {
    vec![
        WriteRow {
            // The shape a recorded artifact stores: a one-file asset whose text content is a
            // JSON document, stored at a name that names JSON, described with nothing — and
            // reported as what that name names, because the artifact IS that file.
            case: "the content a CreateAsset carries, as text at a JSON name",
            written_by: WrittenBy::AssetCreate,
            path: "data.json",
            content: json!({"text": "{\"stage\": \"published\"}"}),
            described: None,
            expected: "application/json",
        },
        WriteRow {
            case: "the file plane's create, as text at a JSON name",
            written_by: WrittenBy::FileCreate,
            path: "config/settings.json",
            content: json!({"text": "{\"replicas\": 2}"}),
            described: None,
            expected: MEDIA_TYPE_MARKDOWN,
        },
        WriteRow {
            case: "the file plane's create, as opaque bytes at an image name",
            written_by: WrittenBy::FileCreate,
            path: "images/pixels.png",
            content: json!({"bytes": "AAECAw=="}),
            described: None,
            expected: MEDIA_TYPE_OCTET_STREAM,
        },
        WriteRow {
            case: "an update that rewrites a text file as bytes, at a markdown name",
            written_by: WrittenBy::FileRewrite,
            path: "docs/rewritten.md",
            content: json!({"bytes": "BAUGBw=="}),
            described: None,
            expected: MEDIA_TYPE_OCTET_STREAM,
        },
        WriteRow {
            case: "an update that replaces an asset's content, as text at an image name",
            written_by: WrittenBy::AssetContentReplace,
            path: "replaced.png",
            content: json!({"text": "# replaced"}),
            described: None,
            expected: MEDIA_TYPE_MARKDOWN,
        },
        WriteRow {
            // A bundle's entries are stored as the bytes the archive carried, so the entry is
            // a binary stream however the text behind it reads.
            case: "an entry of the bundle an asset's content arrived as, at a JSON name",
            written_by: WrittenBy::BundleEntry,
            path: "bundled/entry.json",
            content: json!({"text": "{\"bundled\": true}"}),
            described: None,
            expected: MEDIA_TYPE_OCTET_STREAM,
        },
        WriteRow {
            case: "the file plane's create, with a media type the caller declared",
            written_by: WrittenBy::FileCreate,
            path: "declared/notes.json",
            content: json!({"text": "{\"declared\": true}"}),
            described: Some(json!({"mimeType": DECLARED_PLAIN_TEXT, "reviewed": true})),
            expected: DECLARED_PLAIN_TEXT,
        },
    ]
}

/// The `metadata` document the row's write must serve, and which every read of the file must
/// serve with it: the members the write described, completed with the expected media type
/// where it described none.
fn expected_metadata(row: &WriteRow) -> Value {
    let mut document = match &row.described {
        Some(Value::Object(members)) => Value::Object(members.clone()),
        _ => json!({}),
    };
    if document.get("mimeType").is_none() {
        document["mimeType"] = json!(row.expected);
    }
    document
}

/// The `metadata` document `ListAssetFiles` reports for the file stored at `path`.
async fn listed_metadata(
    router: &MultiServiceRouter,
    space: &str,
    asset: &str,
    case: &str,
    path: &str,
) -> Value {
    let (status, listed) = call(
        router,
        "GET",
        &format!("{}/files", asset_uri(space, asset)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListAssetFiles, got {status}: {listed}"
    );
    listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items in {listed}"))
        .iter()
        .find(|item| item["path"] == json!(path))
        .map(|item| item["metadata"].clone())
        .unwrap_or_else(|| panic!("case {case:?}: no summary for {path:?} in {listed}"))
}

/// Store the row's file through its write path and return the asset it lives in, plus the
/// `metadata` document that write itself served (`None` for a bundle entry, which no
/// per-file response carries).
async fn store(router: &MultiServiceRouter, space: &str, row: &WriteRow) -> (String, Option<Value>) {
    let case = row.case;
    let mut file = json!({"path": row.path, "body": row.content.clone()});
    if let Some(described) = &row.described {
        file["metadata"] = described.clone();
    }
    match row.written_by {
        WrittenBy::AssetCreate => {
            let (status, created) = call(
                router,
                "POST",
                &assets_uri(space),
                Some(json!({
                    "assetType": "artifact",
                    "metadata": {"title": case},
                    "content": {"file": file},
                })),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from CreateAsset, got {status}: {created}"
            );
            let asset = minted_asset(case, &created);
            (asset, None)
        }
        WrittenBy::FileCreate | WrittenBy::FileRewrite => {
            let asset = create_skill_asset(router, space, case).await;
            let uri = asset_file_uri(space, &asset, row.path);
            if matches!(row.written_by, WrittenBy::FileRewrite) {
                // The file this row rewrites: created as text at the same path, so what the
                // update changes is the FORM its content is held in.
                let (status, created) = call(
                    router,
                    "POST",
                    &uri,
                    Some(json!({"content": {"text": "# before the rewrite"}})),
                )
                .await;
                assert_eq!(
                    status, 201,
                    "case {case:?}: expected 201 from CreateAssetFile, got {status}: {created}"
                );
                assert_eq!(
                    created["file"]["metadata"],
                    json!({"mimeType": MEDIA_TYPE_MARKDOWN}),
                    "case {case:?}: the text the rewrite replaces was served as {:?}",
                    created["file"]["metadata"]
                );
                let mut request = json!({"content": row.content.clone()});
                if let Some(described) = &row.described {
                    request["metadata"] = described.clone();
                }
                let (status, updated) = call(router, "PATCH", &uri, Some(request)).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200 from UpdateAssetFile, got {status}: {updated}"
                );
                return (asset, Some(updated["file"]["metadata"].clone()));
            }
            let mut request = json!({"content": row.content.clone()});
            if let Some(described) = &row.described {
                request["metadata"] = described.clone();
            }
            let (status, created) = call(router, "POST", &uri, Some(request)).await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from CreateAssetFile, got {status}: {created}"
            );
            (asset, Some(created["file"]["metadata"].clone()))
        }
        WrittenBy::AssetContentReplace => {
            let asset = create_skill_asset(router, space, case).await;
            let (status, updated) = call(
                router,
                "PATCH",
                &asset_uri(space, &asset),
                Some(json!({"content": {"file": file}})),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from UpdateAsset, got {status}: {updated}"
            );
            (asset, None)
        }
        WrittenBy::BundleEntry => {
            let text = row.content["text"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the bundle row carries no text"))
                .to_string();
            let (status, created) = call(
                router,
                "POST",
                &assets_uri(space),
                Some(json!({
                    "assetType": "skill",
                    "metadata": {"name": case},
                    "content": {"zip": {
                        "zipFile": aws_smithy_types::base64::encode(zip_bundle(&[(
                            row.path,
                            text.as_bytes(),
                        )])),
                    }},
                })),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from CreateAsset, got {status}: {created}"
            );
            (minted_asset(case, &created), None)
        }
    }
}

/// An asset that holds a SET of files, so a row can add one to it or replace its content.
async fn create_skill_asset(router: &MultiServiceRouter, space: &str, case: &str) -> String {
    let (status, created) = call(
        router,
        "POST",
        &assets_uri(space),
        Some(json!({
            "assetType": "skill",
            "metadata": {"name": case},
            "content": {"file": {"path": "docs/guide.md", "body": {"text": "# guide"}}},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateAsset, got {status}: {created}"
    );
    minted_asset(case, &created)
}

/// RULE: the `mimeType` this service maintains for a stored asset file follows what an item
/// of the asset's TYPE is — the file's own NAME where the item IS that single file, the
/// generic media type of the FORM its content was stored in where the plane authors the
/// item's files — whatever its content parses as, and a
/// media type the caller declared in the file's own metadata document
/// is served unchanged. The write a file arrived through does not change any of that.
#[tokio::test]
async fn every_write_path_reports_the_media_type_of_the_form_it_stored() {
    let router = new_router();
    let space = create_space(&router, "media-type-across-write-paths").await;

    for row in rows() {
        let case = row.case;
        // The rows are discriminating along the two readings a served value could come from:
        // every row's name publishes a media type of its own, and that type is never the one
        // the row's stored form answers with — so a row reported as the name's type cannot
        // have been answered from the form, and a row reported as the form's type cannot have
        // been answered from the name.
        let published = registry_media_type_of_path(row.path);
        assert!(
            published.is_some(),
            "case {case:?}: the name {:?} publishes no media type, so the row cannot tell the \
             two readings apart",
            row.path
        );
        if row.described.is_some() {
            // A declared type answers whatever either reading would say.
        } else if typed_by_name(&row.written_by) {
            assert_eq!(
                Some(row.expected),
                published,
                "case {case:?}: an artifact's file must be reported as the type its name \
                 publishes"
            );
            assert_ne!(
                row.expected,
                served_form_media_type(&row.content),
                "case {case:?}: the row expects the very type its stored form answers with, so \
                 it cannot tell a form reader apart"
            );
        } else {
            assert_ne!(
                Some(row.expected),
                published,
                "case {case:?}: the row expects the very type its name publishes, so it cannot \
                 tell a name reader apart"
            );
        }

        let expected = expected_metadata(&row);
        let (asset, served) = store(&router, &space, &row).await;
        if let Some(served) = served {
            assert_eq!(
                served, expected,
                "case {case:?}: the write served metadata {served:?}, expected {expected:?}"
            );
        }

        let (status, read) = call(
            &router,
            "GET",
            &asset_file_uri(&space, &asset, row.path),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetAssetFile, got {status}: {read}"
        );
        assert_eq!(
            read["file"]["metadata"], expected,
            "case {case:?}: GetAssetFile served {:?}, expected {expected:?}",
            read["file"]["metadata"]
        );

        let listed = listed_metadata(&router, &space, &asset, case, row.path).await;
        assert_eq!(
            listed, expected,
            "case {case:?}: ListAssetFiles served {listed:?}, expected {expected:?}"
        );
    }
}

/// The media type the IANA media-type registry publishes for the suffix of `path`, or `None`
/// where it publishes none. Written out here from the registry rather than read off the
/// service: it is one of the two readings this suite's rows tell apart.
fn registry_media_type_of_path(path: &str) -> Option<&'static str> {
    let file_name = path.rsplit('/').next().unwrap_or(path);
    let (_, suffix) = file_name.rsplit_once('.')?;
    let published = match suffix.to_ascii_lowercase().as_str() {
        "md" | "markdown" => "text/markdown",
        "json" => "application/json",
        "txt" => "text/plain",
        "png" => "image/png",
        _ => return None,
    };
    Some(published)
}
