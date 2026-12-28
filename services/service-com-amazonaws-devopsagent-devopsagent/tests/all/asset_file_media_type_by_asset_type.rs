// SPDX-License-Identifier: CC0-1.0

//! What decides the media type this service maintains for a stored asset file: the TYPE of the
//! asset the file belongs to.
//!
//! THE RULE: `AssetFile$metadata` is an open `Document` and the one member this service
//! maintains in it — `mimeType` — describes the file it is served for. An asset whose item IS
//! the single file the caller supplied (an artifact, an attachment) holds that caller's own
//! file, so the media type the file's NAME publishes is what answers for it; an asset whose
//! item the agent plane authors as a set of files (a skill) holds each of them in the form it
//! was authored in, so the generic media type of the stored FORM answers (text is the markdown
//! this plane's assets are authored in, opaque bytes are a binary stream). A name that
//! publishes no media type leaves only the stored form, whatever the asset's type. A media
//! type the caller wrote into the file's own metadata document is their declaration and is
//! served instead of either.
//!
//! The rows differ along everything the rule generalises over: the asset's type, what the
//! file's name publishes (a data format, an image, a stylesheet, a document, an archive,
//! nothing at all, nothing because there is no suffix), the case the suffix is written in, the
//! form the content travels in, what that content parses as, and whether the caller declared a
//! media type of their own. The expected media types are written out here from the IANA
//! media-type registry — the catalogue this tree reads a file name with lives in
//! `services/common/src/web_media_type.rs` — rather than read off the service.
//!
//! Every case drives `CreateAsset`, `GetAssetFile`, `ListAssetFiles` and `UpdateAssetFile`
//! through the same router the emulator serves, so the routes, status codes, protocol envelope
//! and state are all exercised.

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

fn asset_file_uri(space: &str, asset: &str, path: &str) -> String {
    format!("/asset/agent-space/{space}/assets/{asset}/files/{path}")
}

/// The `metadata` document an asset of `asset_type` must carry: each type names its items by
/// a member of its own, so a create without it is refused.
fn describing_metadata(asset_type: &str, case: &str) -> Value {
    match asset_type {
        "skill" => json!({"name": case}),
        "artifact" => json!({"title": case}),
        "attachment" => json!({"filename": case}),
        other => panic!("case {case:?}: no asset type {other:?} in this suite"),
    }
}

/// Create an asset of `asset_type` whose content IS the file the row describes, and return its
/// id. Each type takes a single file as its content, so one write path serves every row.
async fn create_asset_holding(
    router: &MultiServiceRouter,
    space: &str,
    case: &str,
    asset_type: &str,
    file: Value,
) -> String {
    let (status, created) = call(
        router,
        "POST",
        &format!("/asset/agent-space/{space}/assets"),
        Some(json!({
            "assetType": asset_type,
            "metadata": describing_metadata(asset_type, case),
            "content": {"file": file},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateAsset, got {status}: {created}"
    );
    created["asset"]["assetId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no assetId in {created}"))
        .to_string()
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
        &format!("/asset/agent-space/{space}/assets/{asset}/files"),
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

/// One row: the asset type a file belongs to, the file itself, and the media type the service
/// must report for it.
struct TypeRow {
    case: &'static str,
    asset_type: &'static str,
    path: &'static str,
    /// The `AssetFileBody` the content travels in.
    content: Value,
    /// The `metadata` document the create describes the file with, if any.
    described: Option<Value>,
    /// The media type the stored file must be reported as.
    expected: &'static str,
}

/// The rows this suite pins.
///
/// Every media type named here is the one the IANA registry publishes for that suffix (see the
/// module header for where this tree reads a name with); `text/markdown` and
/// `application/octet-stream` additionally are the generic types of the two stored forms.
fn rows() -> Vec<TypeRow> {
    vec![
        TypeRow {
            case: "a skill's text file at a JSON name",
            asset_type: "skill",
            path: "docs/notes.json",
            content: json!({"text": "{\"stage\": \"draft\"}"}),
            described: None,
            expected: MEDIA_TYPE_MARKDOWN,
        },
        TypeRow {
            case: "an artifact's text file at a JSON name",
            asset_type: "artifact",
            path: "docs/notes.json",
            content: json!({"text": "{\"stage\": \"draft\"}"}),
            described: None,
            expected: "application/json",
        },
        TypeRow {
            case: "an attachment's text file at a JSON name",
            asset_type: "attachment",
            path: "docs/notes.json",
            content: json!({"text": "{\"stage\": \"draft\"}"}),
            described: None,
            expected: "application/json",
        },
        TypeRow {
            case: "a skill's bytes at an image name",
            asset_type: "skill",
            path: "images/pixels.png",
            content: json!({"bytes": "AAECAw=="}),
            described: None,
            expected: MEDIA_TYPE_OCTET_STREAM,
        },
        TypeRow {
            case: "an artifact's bytes at an image name",
            asset_type: "artifact",
            path: "images/pixels.png",
            content: json!({"bytes": "AAECAw=="}),
            described: None,
            expected: "image/png",
        },
        TypeRow {
            case: "an artifact's text file at a stylesheet name",
            asset_type: "artifact",
            path: "styles/site.css",
            content: json!({"text": "body { color: #000; }"}),
            described: None,
            expected: "text/css",
        },
        TypeRow {
            case: "an attachment's bytes at an archive name",
            asset_type: "attachment",
            path: "bundles/pack.zip",
            content: json!({"bytes": "AAECAw=="}),
            described: None,
            expected: "application/zip",
        },
        TypeRow {
            case: "an artifact's bytes at a document name",
            asset_type: "artifact",
            path: "report.pdf",
            content: json!({"bytes": "AAECAw=="}),
            described: None,
            expected: "application/pdf",
        },
        TypeRow {
            // The suffix is read case-insensitively: a file may be named in upper case.
            case: "an artifact's text file at an upper-case JSON name",
            asset_type: "artifact",
            path: "DATA.JSON",
            content: json!({"text": "{\"upper\": true}"}),
            described: None,
            expected: "application/json",
        },
        TypeRow {
            // A suffix the registry publishes nothing for: only the stored form is left.
            case: "an artifact's text file at an unpublished suffix",
            asset_type: "artifact",
            path: "data.not-a-media-type",
            content: json!({"text": "{\"unpublished\": true}"}),
            described: None,
            expected: MEDIA_TYPE_MARKDOWN,
        },
        TypeRow {
            // No suffix at all, under a directory that carries a dot: the name publishes
            // nothing, so the stored form answers.
            case: "an artifact's bytes at a name with no suffix",
            asset_type: "artifact",
            path: "archive.v2/README",
            content: json!({"bytes": "AAECAw=="}),
            described: None,
            expected: MEDIA_TYPE_OCTET_STREAM,
        },
        TypeRow {
            // The caller's own declaration answers for a file of either kind of asset.
            case: "an artifact's file the caller declared a type for",
            asset_type: "artifact",
            path: "declared.json",
            content: json!({"text": "{\"declared\": true}"}),
            described: Some(json!({"mimeType": "text/plain", "reviewed": true})),
            expected: "text/plain",
        },
        TypeRow {
            case: "a skill's file the caller declared a type for",
            asset_type: "skill",
            path: "declared/notes.md",
            content: json!({"text": "# declared"}),
            described: Some(json!({"mimeType": "text/plain"})),
            expected: "text/plain",
        },
    ]
}

/// The `metadata` document a row must be served with: the members the create described, with
/// the expected media type where it described none.
fn expected_metadata(row: &TypeRow) -> Value {
    let mut document = match &row.described {
        Some(Value::Object(members)) => Value::Object(members.clone()),
        _ => json!({}),
    };
    if document.get("mimeType").is_none() {
        document["mimeType"] = json!(row.expected);
    }
    document
}

/// RULE: the media type this service maintains for a stored file is the one the file's NAME
/// publishes where the asset's type says the item IS that file, and the generic media type of
/// the stored FORM where the plane authors the item's files or the name publishes nothing —
/// reported alike by the read of one file and by the listing it appears in, and never
/// replacing a media type the caller declared.
#[tokio::test]
async fn an_assets_type_decides_what_names_its_files_media_type() {
    let router = new_router();
    let space = create_space(&router, "media-type-by-asset-type").await;

    for row in rows() {
        let case = row.case;
        let mut file = json!({"path": row.path, "body": row.content.clone()});
        if let Some(described) = &row.described {
            file["metadata"] = described.clone();
        }
        let asset = create_asset_holding(&router, &space, case, row.asset_type, file).await;

        let expected = expected_metadata(&row);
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

/// RULE (what the two readings do when the file is rewritten): rewriting a file's content in
/// the other form moves the media type reported for a file the plane AUTHORS, because the form
/// it is held in is what types it, and leaves the media type of a file whose asset IS that
/// file, because its name has not changed.
#[tokio::test]
async fn a_rewrite_moves_only_the_media_type_the_stored_form_answers_with() {
    let router = new_router();
    let space = create_space(&router, "media-type-after-a-rewrite").await;

    // Both rows store the same content under the same name, so the asset's TYPE is the only
    // thing that differs between them.
    let rewritten: &[(&str, &str, &str, &str)] = &[
        (
            "a skill's file rewritten as bytes",
            "skill",
            MEDIA_TYPE_MARKDOWN,
            MEDIA_TYPE_OCTET_STREAM,
        ),
        (
            "an artifact's file rewritten as bytes",
            "artifact",
            "application/json",
            "application/json",
        ),
    ];

    for (case, asset_type, before, after) in rewritten {
        let path = "config/settings.json";
        let asset = create_asset_holding(
            &router,
            &space,
            case,
            asset_type,
            json!({"path": path, "body": {"text": "{\"replicas\": 2}"}}),
        )
        .await;
        let uri = asset_file_uri(&space, &asset, path);

        let (status, read) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetAssetFile, got {status}: {read}"
        );
        assert_eq!(
            read["file"]["metadata"],
            json!({"mimeType": before}),
            "case {case:?}: GetAssetFile served {:?} before the rewrite, expected mimeType \
             {before:?}",
            read["file"]["metadata"]
        );

        let (status, updated) = call(
            &router,
            "PATCH",
            &uri,
            Some(json!({"content": {"bytes": "AAECAw=="}})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from UpdateAssetFile, got {status}: {updated}"
        );
        assert_eq!(
            updated["file"]["metadata"],
            json!({"mimeType": after}),
            "case {case:?}: UpdateAssetFile served {:?}, expected mimeType {after:?}",
            updated["file"]["metadata"]
        );

        let (status, reread) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetAssetFile, got {status}: {reread}"
        );
        assert_eq!(
            reread["file"]["metadata"],
            json!({"mimeType": after}),
            "case {case:?}: GetAssetFile served {:?} after the rewrite, expected mimeType \
             {after:?}",
            reread["file"]["metadata"]
        );
        let listed = listed_metadata(&router, &space, &asset, case, path).await;
        assert_eq!(
            listed,
            json!({"mimeType": after}),
            "case {case:?}: ListAssetFiles served {listed:?}, expected mimeType {after:?}"
        );
    }
}
