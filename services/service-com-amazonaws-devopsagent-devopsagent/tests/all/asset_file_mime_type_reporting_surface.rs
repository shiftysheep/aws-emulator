// SPDX-License-Identifier: CC0-1.0

//! The media type an asset file's served `metadata` reports, as an INVARIANT over the
//! files of one asset: the value describes the form the file's own content was stored in, and
//! the name it is stored under says nothing about it.
//!
//! THE RULE (stated as the invariant it implies): the `mimeType` member this service
//! maintains for a stored asset file is the generic media type of the FORM its content was
//! stored in
//! (text is the markdown this plane's assets are authored in, opaque bytes are a binary
//! stream) — so one and the same content stored under
//! names a media-type registry tells apart is reported identically under each of them, and
//! two files are reported alike exactly when the forms their contents are held in agree.
//! Only a media type the caller wrote into the file's own
//! metadata document is reported instead of the maintained one.
//!
//! The catalog below is written out here rather than read off the service: each row names a
//! path suffix together with the media type the IANA media-type registry publishes for it —
//! the value a reader of the name would report, and which this service reports for none of
//! these files. The rows span suffixes the asset
//! plane's other suites store no file under (`.pdf`, `.svg`, `.css`, `.zip`, `.gif`) beside
//! `.md` and `.json`, a suffix written in upper case, a suffix the registry publishes
//! nothing for, and no suffix at all.
//!
//! Every row drives the operations through the same router the emulator serves, so the
//! routes, status codes, protocol envelope and state are all exercised.

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service's signing name (`aidevops`), which is how
/// the router resolves which service claims a request. Signature verification is switched
/// off for these tests, so the signature is a placeholder.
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

/// Send one request and return its status and parsed body (`Value::Null` for an empty
/// body).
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

/// A zip archive carrying `entries`, which is the form a bundle asset's content arrives in.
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

/// Create an asset of a type that holds a SET of files, so the file plane can add each
/// row's file to it, and return its id.
async fn create_bundle_asset(router: &MultiServiceRouter, space: &str, name: &str) -> String {
    let (status, created) = call(
        router,
        "POST",
        &format!("/asset/agent-space/{space}/assets"),
        Some(json!({
            "assetType": "skill",
            "metadata": {"name": name},
            "content": {"zip": {
                "zipFile": aws_smithy_types::base64::encode(
                    zip_bundle(&[("bundled.md", b"bundled")]),
                )
            }},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup {name:?}: expected 201 from CreateAsset, got {status}: {created}"
    );
    created["asset"]["assetId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no assetId in {created}"))
        .to_string()
}

fn asset_file_uri(space: &str, asset: &str, path: &str) -> String {
    format!("/asset/agent-space/{space}/assets/{asset}/files/{path}")
}

fn asset_files_uri(space: &str, asset: &str) -> String {
    format!("/asset/agent-space/{space}/assets/{asset}/files")
}

/// The `mimeType` `ListAssetFiles` reports for the file stored at `path`.
async fn listed_media_type(
    router: &MultiServiceRouter,
    space: &str,
    asset: &str,
    case: &str,
    path: &str,
) -> Value {
    let (status, listed) = call(router, "GET", &asset_files_uri(space, asset), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListAssetFiles, got {status}: {listed}"
    );
    listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items in {listed}"))
        .iter()
        .find(|item| item["path"] == json!(path))
        .map(|item| item["metadata"]["mimeType"].clone())
        .unwrap_or_else(|| panic!("case {case:?}: no summary for {path:?} in {listed}"))
}

/// One row: the suffix a file is stored under, and the media type the registry publishes
/// for that suffix (`None` where it publishes none) — which is what a reader of the file's
/// name would report, and what this service reports for NO file stored under it.
struct ExtensionRow {
    /// The extension, without its dot; the empty string for a path that has none.
    extension: &'static str,
    /// The media type the IANA media-type registry publishes for that suffix.
    named_by_the_suffix: Option<&'static str>,
}

/// The suffixes this suite pins, each with the media type the IANA media-type registry
/// publishes for it. `JSON` repeats `json` in upper case; the last two rows name no media
/// type at all — one suffix the registry does not carry, and no suffix at all — and every
/// row holding one content must agree with every other.
const EXTENSION_ROWS: &[ExtensionRow] = &[
    ExtensionRow {
        extension: "md",
        named_by_the_suffix: Some("text/markdown"),
    },
    ExtensionRow {
        extension: "json",
        named_by_the_suffix: Some("application/json"),
    },
    ExtensionRow {
        extension: "JSON",
        named_by_the_suffix: Some("application/json"),
    },
    ExtensionRow {
        extension: "pdf",
        named_by_the_suffix: Some("application/pdf"),
    },
    ExtensionRow {
        extension: "svg",
        named_by_the_suffix: Some("image/svg+xml"),
    },
    ExtensionRow {
        extension: "css",
        named_by_the_suffix: Some("text/css"),
    },
    ExtensionRow {
        extension: "zip",
        named_by_the_suffix: Some("application/zip"),
    },
    ExtensionRow {
        extension: "gif",
        named_by_the_suffix: Some("image/gif"),
    },
    ExtensionRow {
        extension: "not-a-media-type",
        named_by_the_suffix: None,
    },
    ExtensionRow {
        extension: "",
        named_by_the_suffix: None,
    },
];

/// The path a row's file is stored at, under `prefix`.
fn row_path_in(prefix: &str, row: &ExtensionRow) -> String {
    match row.extension {
        "" => format!("{prefix}/named-nothing"),
        extension => format!("{prefix}/file.{extension}"),
    }
}

/// The media type a file whose content is held in the given form must be reported as: the
/// generic type of THAT form — text is the markdown this plane's
/// assets are authored in, opaque bytes are a binary stream — whatever its name publishes.
fn maintained_media_type(text_body: bool) -> &'static str {
    if text_body {
        "text/markdown"
    } else {
        "application/octet-stream"
    }
}

/// INVARIANT: for one and the same content, every file of an asset is reported as the generic
/// media type of the FORM that content was stored in, whatever its own name publishes — so two
/// files are reported alike exactly when the forms their contents are held in agree, and the
/// create, the read and the listing all report that one value.
#[tokio::test]
async fn one_content_under_many_names_is_reported_as_the_form_it_is_stored_in() {
    let router = new_router();
    let space = create_space(&router, "mime-type-reporting-surface").await;
    let asset = create_bundle_asset(&router, &space, "reporting surface").await;

    // The rows are discriminating: the registry publishes several DIFFERENT media types
    // for these suffixes, none of them a type the stored form answers with, so a service that
    // read the name could not answer them as this invariant requires.
    let published: std::collections::BTreeSet<&str> = EXTENSION_ROWS
        .iter()
        .filter_map(|row| row.named_by_the_suffix)
        .filter(|named| {
            *named != maintained_media_type(true) && *named != maintained_media_type(false)
        })
        .collect();
    assert!(
        published.len() > 1,
        "the suffix catalog publishes only {published:?} beside the types the stored form \
         answers with, so it cannot tell a suffix reader apart"
    );

    // One content per FORM — text whose syntax is a JSON document, and opaque bytes — each
    // stored under every name of the catalog, so what the content parses as cannot be read
    // as the reason a row reports the type it does.
    let forms: [(&str, bool, Value); 2] = [
        ("text", true, json!({"text": "{\"one\": \"content\"}"})),
        ("bytes", false, json!({"bytes": "AAECAw=="})),
    ];
    let mut reported: BTreeMap<String, Value> = BTreeMap::new();
    for (form, text_body, content) in &forms {
        for row in EXTENSION_ROWS {
            let path = row_path_in(form, row);
            let case = format!("{path} created as {form}");
            let uri = asset_file_uri(&space, &asset, &path);
            let (status, created) = call(
                &router,
                "POST",
                &uri,
                Some(json!({"content": content.clone()})),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from CreateAssetFile, got {status}: {created}"
            );
            let served = created["file"]["metadata"]["mimeType"].clone();
            let maintained = maintained_media_type(*text_body);
            assert_eq!(
                served,
                json!(maintained),
                "case {case:?}: CreateAssetFile reported {served:?}, expected {maintained:?} for a \
                 name whose suffix publishes {:?}",
                row.named_by_the_suffix
            );

            // The read and the listing report what the create served.
            let (status, read) = call(&router, "GET", &uri, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from GetAssetFile, got {status}: {read}"
            );
            assert_eq!(
                read["file"]["metadata"]["mimeType"], served,
                "case {case:?}: GetAssetFile reported {:?} where the create reported {served:?}",
                read["file"]["metadata"]["mimeType"]
            );
            let listed = listed_media_type(&router, &space, &asset, &case, &path).await;
            assert_eq!(
                listed, served,
                "case {case:?}: ListAssetFiles reported {listed:?} where the create reported \
                 {served:?}"
            );

            reported.insert(path, served);
        }
    }

    // THE INVARIANT ITSELF: two of these files agree exactly when the FORMS their content was
    // stored in agree, whatever their names publish.
    for (left_form, left_text, _) in &forms {
        for (right_form, right_text, _) in &forms {
            for left in EXTENSION_ROWS {
                for right in EXTENSION_ROWS {
                    let (left_path, right_path) =
                        (row_path_in(left_form, left), row_path_in(right_form, right));
                    if left_path >= right_path {
                        continue;
                    }
                    let case = format!("{left_path} against {right_path}");
                    let same_answer = maintained_media_type(*left_text)
                        == maintained_media_type(*right_text);
                    let same_value = reported[&left_path] == reported[&right_path];
                    assert_eq!(
                        same_value, same_answer,
                        "case {case:?}: reported {:?} and {:?} for one content per form, where \
                         the stored forms are {left_form:?} and {right_form:?}",
                        reported[&left_path], reported[&right_path],
                    );
                }
            }
        }
    }
}

/// RULE (the precedence the maintained value keeps): a media type the caller wrote into a
/// file's own metadata document is the file's DECLARED type, so every operation of the
/// file plane reports it instead of the one the service maintains — including after a write
/// that changes the form the content is carried in.
#[tokio::test]
async fn a_declared_media_type_is_what_every_operation_reports() {
    let router = new_router();
    let space = create_space(&router, "declared-across-the-surface").await;
    let asset = create_bundle_asset(&router, &space, "declared surface").await;

    // A type the registry publishes for none of these suffixes and the service maintains
    // for no stored file, so a response carrying it can only be reporting what the caller
    // declared.
    let declared = "application/vnd.sim2real.declared";
    let described = json!({"mimeType": declared, "reviewed": true});

    for row in EXTENSION_ROWS {
        let path = row_path_in("declared", row);
        let case = format!("{path} declared as {declared}");
        let uri = asset_file_uri(&space, &asset, &path);

        let (status, created) = call(
            &router,
            "POST",
            &uri,
            Some(json!({
                "content": {"text": "# content"},
                "metadata": described.clone(),
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateAssetFile, got {status}: {created}"
        );
        assert_eq!(
            created["file"]["metadata"], described,
            "case {case:?}: CreateAssetFile served {:?}, expected {described:?}",
            created["file"]["metadata"]
        );

        let (status, read) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetAssetFile, got {status}: {read}"
        );
        assert_eq!(
            read["file"]["metadata"], described,
            "case {case:?}: GetAssetFile served {:?}, expected {described:?}",
            read["file"]["metadata"]
        );

        let listed = listed_media_type(&router, &space, &asset, &case, &path).await;
        assert_eq!(
            listed,
            json!(declared),
            "case {case:?}: ListAssetFiles reported {listed:?}, expected {declared:?}"
        );

        // The content changes form; the declared type is the caller's and stays.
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
            updated["file"]["metadata"], described,
            "case {case:?}: UpdateAssetFile served {:?}, expected {described:?}",
            updated["file"]["metadata"]
        );
    }
}
