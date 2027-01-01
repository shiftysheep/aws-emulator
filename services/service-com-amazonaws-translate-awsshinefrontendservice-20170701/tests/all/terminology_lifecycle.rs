// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the custom-terminology lifecycle and the
//! synchronous translate call: `ImportTerminology`, `GetTerminology`,
//! `ListTerminologies`, `TranslateText` and `DeleteTerminology`.
//!
//! Every test drives the service the way the router does — an `http::Request`
//! through [`MultiServiceRouter::dispatch`] — so the wire protocol
//! (`awsJson1_1`: `POST /` with `X-Amz-Target`), the boundary constraint
//! validation and the handlers are all exercised. The store is the one shared
//! engine, so what one request writes is what the next request reads.

use std::sync::Arc;
use std::thread::sleep;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter, UNSERVED_URL_BASE};

use service_com_amazonaws_translate_awsshinefrontendservice_20170701::EmulatedService;

/// The `X-Amz-Target` prefix this service's operations are named under
/// (OPERATIONS.md, "Wire protocol").
const TARGET_PREFIX: &str = "AWSShineFrontendService_20170701";

/// The Region the tests sign for, which is the Region the ARNs carry.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries
/// (`engine::mock_account_id`).
pub(crate) const ACCOUNT: &str = "000000000000";

/// The only `MergeStrategy` the model declares.
const OVERWRITE: &str = "OVERWRITE";

pub(crate) fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service in [`REGION`]. It is what the
/// router routes on, and what the handlers read the ARN Region from.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/translate/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=0000"
    )
}

pub(crate) async fn call(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let payload = Bytes::from(serde_json::to_vec(body).expect("the request body serializes"));
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("authorization", authorization())
        .header("host", format!("translate.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The error code `awsJson1_1` puts in `__type`.
pub(crate) fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

pub(crate) fn message(body: &Value) -> String {
    for member in ["message", "Message"] {
        if let Some(text) = body.get(member).and_then(Value::as_str) {
            return text.to_string();
        }
    }
    String::new()
}

pub(crate) fn string_at(body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

pub(crate) fn number_at(body: &Value, pointer: &str) -> i64 {
    body.pointer(pointer).and_then(Value::as_i64).unwrap_or(-1)
}

fn seconds_at(body: &Value, pointer: &str) -> f64 {
    body.pointer(pointer).and_then(Value::as_f64).unwrap_or(-1.0)
}

/// The blob encoding `awsJson1_1` carries `TerminologyData$File` in, using the
/// codec the wire serializer itself uses (`aws_smithy_types::base64`).
fn blob(file: &[u8]) -> String {
    aws_smithy_types::base64::encode(file)
}

/// The revision segment of a terminology's ARN, as `src/state.rs` derives it:
/// the first 16 hex characters of the imported file's SHA-256.
fn revision_of(file: &[u8]) -> String {
    hex::encode(Sha256::digest(file)).chars().take(16).collect()
}

pub(crate) fn expected_arn(name: &str, file: &[u8]) -> String {
    format!(
        "arn:aws:translate:{REGION}:{ACCOUNT}:terminology/{name}/{}",
        revision_of(file)
    )
}

/// The object an announced location names: everything before its query, which is
/// what carries the presigning. Two reads of one resource name one object; the
/// signature and the instant it was signed at are a presigned URL's own.
fn announced_object(location: &str) -> &str {
    location.split('?').next().unwrap_or(location)
}

fn import_body(name: &str, file: &[u8], format: &str, directionality: Option<&str>) -> Value {
    let mut data = json!({"File": blob(file), "Format": format});
    if let Some(directionality) = directionality {
        data["Directionality"] = json!(directionality);
    }
    json!({"Name": name, "MergeStrategy": OVERWRITE, "TerminologyData": data})
}

pub(crate) async fn import(
    router: &MultiServiceRouter,
    name: &str,
    file: &[u8],
    format: &str,
    directionality: Option<&str>,
) -> (u16, Value) {
    call(
        router,
        "ImportTerminology",
        &import_body(name, file, format, directionality),
    )
    .await
}

/// The CSV terminology the issue's workflow imports: a header row of language
/// codes and one term per later row.
pub(crate) const EN_FR_CSV: &[u8] = b"en,fr\nhello,bonjour\ngoodbye,au revoir\n";

/// The key-value pairs one tag table row states, as owned strings.
///
/// The tag surface is reached by three suites (`resource_tagging`,
/// `resource_tag_removal`, `resource_tag_listing`), so the two renderings of a
/// tag set and the one read of it live here beside the harness those suites
/// already share: the wire shape of a `TagList` is then written once and cannot
/// drift between them.
pub(crate) fn tag_pairs(entries: &[(&str, &str)]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// The `TagList` wire shape of a set of key-value pairs.
pub(crate) fn tag_list(entries: &[(String, String)]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|(key, value)| json!({"Key": key, "Value": value}))
            .collect(),
    )
}

/// The tags one `ListTagsForResource` call reports for `arn`, in the order the
/// resource holds them, asserted to be a 200 that carries the `Tags` member —
/// so a resource holding none is read as an empty list rather than as a missing
/// member.
pub(crate) async fn listed_tags(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> Vec<Value> {
    let (status, body) = call(router, "ListTagsForResource", &json!({"ResourceArn": arn})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListTagsForResource, got {status} {body}"
    );
    let tags = body.pointer("/Tags");
    assert!(
        tags.and_then(Value::as_array).is_some(),
        "case {case:?}: expected a Tags list, got {body}"
    );
    tags.and_then(Value::as_array).cloned().unwrap_or_default()
}

/// The same shape tab-separated.
const EN_ES_TSV: &[u8] = b"en\tes\nhello\thola\n";

/// A TMX terminology: `<header srclang=..>` names the source language and each
/// `<tu>` carries one `<tuv xml:lang=..><seg>` per language.
const EN_DE_TMX: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<tmx version="1.4">
  <header srclang="en" datatype="plaintext" segtype="sentence" creationtool="test" creationtoolversion="1" adminlang="en" o-tmf="test"/>
  <body>
    <tu>
      <tuv xml:lang="en"><seg>computer</seg></tuv>
      <tuv xml:lang="de"><seg>Rechner</seg></tuv>
    </tu>
    <tu>
      <tuv xml:lang="en"><seg>network &amp; cable</seg></tuv>
      <tuv xml:lang="de"><seg>Netzwerk</seg></tuv>
    </tu>
  </body>
</tmx>
"#;

/// A three-language CSV, used for the multi-directional rows.
const EN_FR_DE_CSV: &[u8] = b"en,fr,de\nbook,livre,Buch\n";

/// The whole workflow the issue describes, end to end: import, read back, list,
/// translate with the stored terms, then delete and watch every reader agree.
#[tokio::test]
async fn terminology_lifecycle_is_served_from_stored_state() {
    let router = router();

    let (status, imported) = import(&router, "demo-terms", EN_FR_CSV, "CSV", Some("UNI")).await;
    assert_eq!(status, 200, "ImportTerminology answered {imported}");
    let properties = "/TerminologyProperties";
    assert_eq!(
        string_at(&imported, &format!("{properties}/Name")),
        "demo-terms",
        "the import must report the name it stored, got {imported}"
    );
    assert_eq!(
        number_at(&imported, &format!("{properties}/TermCount")),
        2,
        "TermCount must be the number of rows parsed out of the file, got {imported}"
    );
    assert_eq!(
        number_at(&imported, &format!("{properties}/SizeBytes")),
        i64::try_from(EN_FR_CSV.len()).expect("the file length fits"),
        "SizeBytes must be the uploaded byte length, got {imported}"
    );
    assert_eq!(
        string_at(&imported, &format!("{properties}/Arn")),
        expected_arn("demo-terms", EN_FR_CSV),
        "the ARN must carry the name and a revision derived from the file, got {imported}"
    );
    assert_eq!(
        string_at(&imported, &format!("{properties}/SourceLanguageCode")),
        "en",
        "the first column is the source language, got {imported}"
    );
    assert_eq!(
        imported.pointer(&format!("{properties}/TargetLanguageCodes")),
        Some(&json!(["fr"])),
        "the remaining columns are the target languages, got {imported}"
    );
    assert!(
        seconds_at(&imported, &format!("{properties}/CreatedAt")) > 0.0,
        "CreatedAt must be stamped, got {imported}"
    );
    assert!(
        imported.pointer("/AuxiliaryDataLocation").is_none(),
        "a file with nothing skipped produces no auxiliary location, got {imported}"
    );

    // Read back: the same stored properties, plus a data location.
    let (status, fetched) = call(&router, "GetTerminology", &json!({"Name": "demo-terms"})).await;
    assert_eq!(status, 200, "GetTerminology answered {fetched}");
    assert_eq!(
        fetched.pointer(properties),
        imported.pointer(properties),
        "GetTerminology must report exactly what ImportTerminology stored, got {fetched}"
    );
    assert_eq!(
        string_at(&fetched, "/TerminologyDataLocation/RepositoryType"),
        "S3",
        "the data location names its repository, got {fetched}"
    );
    let location = string_at(&fetched, "/TerminologyDataLocation/Location");
    // The location is an address on the endpoint this emulator is reached on —
    // never a host only AWS serves — presigned, naming the object the import
    // stored. That the object is really served there is pinned across the two
    // services it spans by
    // `core/router/tests/all/translate_terminology_data_locations.rs`.
    assert!(
        location.starts_with(&format!("{UNSERVED_URL_BASE}/")),
        "the location must address the endpoint this emulator is reached on, got {location:?}"
    );
    assert!(
        location.contains("/demo-terms/demo-terms.csv?") && location.contains("X-Amz-Signature="),
        "the location must be a presigned address of the stored file, got {location:?}"
    );
    let (_, fetched_again) =
        call(&router, "GetTerminology", &json!({"Name": "demo-terms"})).await;
    let again = string_at(&fetched_again, "/TerminologyDataLocation/Location");
    assert_eq!(
        announced_object(&again),
        announced_object(&location),
        "two reads of one terminology must name one object, got {fetched_again}"
    );

    // Listed.
    let (status, listed) = call(&router, "ListTerminologies", &json!({})).await;
    assert_eq!(status, 200, "ListTerminologies answered {listed}");
    assert_eq!(
        listed.pointer("/TerminologyPropertiesList/0"),
        imported.pointer(properties),
        "the listing must report the stored properties, got {listed}"
    );
    assert!(
        listed.get("NextToken").is_none(),
        "the last page carries no NextToken, got {listed}"
    );

    // Translated, with the stored terms substituted and reported.
    let (status, translated) = call(
        &router,
        "TranslateText",
        &json!({
            "Text": "hello world",
            "SourceLanguageCode": "en",
            "TargetLanguageCode": "fr",
            "TerminologyNames": ["demo-terms"],
        }),
    )
    .await;
    assert_eq!(status, 200, "TranslateText answered {translated}");
    assert!(
        string_at(&translated, "/TranslatedText").contains("bonjour"),
        "the stored target term must appear in the translation, got {translated}"
    );
    assert_eq!(
        translated.pointer("/AppliedTerminologies"),
        Some(&json!([{
            "Name": "demo-terms",
            "Terms": [{"SourceText": "hello", "TargetText": "bonjour"}],
        }])),
        "only the terms that matched the text are reported, got {translated}"
    );
    assert_eq!(
        string_at(&translated, "/SourceLanguageCode"),
        "en",
        "got {translated}"
    );
    assert_eq!(
        string_at(&translated, "/TargetLanguageCode"),
        "fr",
        "got {translated}"
    );

    // A terminology nothing imported is refused, on the translate path too.
    let (status, missing) = call(
        &router,
        "TranslateText",
        &json!({
            "Text": "hello world",
            "SourceLanguageCode": "en",
            "TargetLanguageCode": "fr",
            "TerminologyNames": ["no-such-terms"],
        }),
    )
    .await;
    assert_eq!(status, 400, "TranslateText answered {missing}");
    assert_eq!(error_code(&missing), "ResourceNotFoundException");
    assert_eq!(
        message(&missing),
        format!("The Terminology for {ACCOUNT} no-such-terms was not found"),
        "the refusal names the terminology the request asked for, got {missing}"
    );

    // Deleted: every reader agrees it is gone.
    let (status, deleted) =
        call(&router, "DeleteTerminology", &json!({"Name": "demo-terms"})).await;
    assert_eq!(status, 200, "DeleteTerminology answered {deleted}");

    let (status, gone) = call(&router, "GetTerminology", &json!({"Name": "demo-terms"})).await;
    assert_eq!(status, 400, "GetTerminology answered {gone}");
    assert_eq!(error_code(&gone), "ResourceNotFoundException");

    let (_, listed) = call(&router, "ListTerminologies", &json!({})).await;
    assert_eq!(
        listed.pointer("/TerminologyPropertiesList"),
        Some(&json!([])),
        "a deleted terminology is no longer listed, got {listed}"
    );

    let (status, translated) = call(
        &router,
        "TranslateText",
        &json!({
            "Text": "hello world",
            "SourceLanguageCode": "en",
            "TargetLanguageCode": "fr",
            "TerminologyNames": ["demo-terms"],
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a translation naming a deleted terminology is refused, got {translated}"
    );

    let (status, again) =
        call(&router, "DeleteTerminology", &json!({"Name": "demo-terms"})).await;
    assert_eq!(status, 400, "a second delete answered {again}");
    assert_eq!(error_code(&again), "ResourceNotFoundException");
}

/// Every input format the model declares, imported and read back. The rows
/// differ in the format, the delimiter, the number of language columns and the
/// directionality — not merely in the resource's name.
#[tokio::test]
async fn every_declared_format_is_parsed_into_stored_terms() {
    struct Row {
        case: &'static str,
        name: &'static str,
        file: &'static [u8],
        format: &'static str,
        directionality: Option<&'static str>,
        source: &'static str,
        targets: Value,
        term_count: i64,
    }

    let rows = [
        Row {
            case: "a two-column CSV",
            name: "csv-terms",
            file: EN_FR_CSV,
            format: "CSV",
            directionality: Some("UNI"),
            source: "en",
            targets: json!(["fr"]),
            term_count: 2,
        },
        Row {
            case: "a tab-separated file",
            name: "tsv-terms",
            file: EN_ES_TSV,
            format: "TSV",
            directionality: None,
            source: "en",
            targets: json!(["es"]),
            term_count: 1,
        },
        Row {
            case: "a TMX file whose segments carry entity references",
            name: "tmx-terms",
            file: EN_DE_TMX,
            format: "TMX",
            directionality: None,
            source: "en",
            targets: json!(["de"]),
            term_count: 2,
        },
        Row {
            case: "a three-column multi-directional CSV",
            name: "multi-terms",
            file: EN_FR_DE_CSV,
            format: "CSV",
            directionality: Some("MULTI"),
            source: "en",
            targets: json!(["fr", "de"]),
            term_count: 1,
        },
    ];

    let router = router();
    for row in &rows {
        let (status, imported) =
            import(&router, row.name, row.file, row.format, row.directionality).await;
        assert_eq!(
            status, 200,
            "case {:?}: ImportTerminology answered {imported}",
            row.case
        );
        let properties = "/TerminologyProperties";
        assert_eq!(
            number_at(&imported, &format!("{properties}/TermCount")),
            row.term_count,
            "case {:?}: expected {} parsed terms, got {imported}",
            row.case,
            row.term_count
        );
        assert_eq!(
            number_at(&imported, &format!("{properties}/SizeBytes")),
            i64::try_from(row.file.len()).expect("the file length fits"),
            "case {:?}: SizeBytes must be the uploaded byte length, got {imported}",
            row.case
        );
        assert_eq!(
            string_at(&imported, &format!("{properties}/Format")),
            row.format,
            "case {:?}: got {imported}",
            row.case
        );
        assert_eq!(
            string_at(&imported, &format!("{properties}/SourceLanguageCode")),
            row.source,
            "case {:?}: got {imported}",
            row.case
        );
        assert_eq!(
            imported.pointer(&format!("{properties}/TargetLanguageCodes")),
            Some(&row.targets),
            "case {:?}: got {imported}",
            row.case
        );
        // "When you create a custom terminology resource without specifying the
        // directionality, ... this parameter will have a null value."
        assert_eq!(
            imported
                .pointer(&format!("{properties}/Directionality"))
                .and_then(Value::as_str),
            row.directionality,
            "case {:?}: got {imported}",
            row.case
        );

        let (status, fetched) =
            call(&router, "GetTerminology", &json!({"Name": row.name})).await;
        assert_eq!(
            status, 200,
            "case {:?}: GetTerminology answered {fetched}",
            row.case
        );
        assert_eq!(
            fetched.pointer(properties),
            imported.pointer(properties),
            "case {:?}: the read must return what the import stored, got {fetched}",
            row.case
        );
    }
}

/// A terminology applies only to the language pairs it covers, and a
/// multi-directional one covers every pair of its languages while a
/// uni-directional one covers only its own source language.
#[tokio::test]
async fn terminology_application_follows_the_resources_directionality() {
    struct Row {
        case: &'static str,
        terminology: &'static str,
        text: &'static str,
        source: &'static str,
        target: &'static str,
        /// The texts the translation must carry, which is how a stored term
        /// that applied (or a word the lexicon left alone) shows in the answer.
        expect_in_translation: &'static [&'static str],
        expect_applied: Option<Value>,
    }

    let rows = [
        Row {
            case: "a uni-directional resource on its own pair",
            terminology: "uni-terms",
            text: "book shelf",
            source: "en",
            target: "fr",
            expect_in_translation: &["livre"],
            expect_applied: Some(json!([{
                "Name": "uni-terms",
                "Terms": [{"SourceText": "book", "TargetText": "livre"}],
            }])),
        },
        Row {
            // The resource does not cover this pair, so the answer reports no
            // applied terminology — what the text itself translates to is the
            // translation's own business.
            case: "a uni-directional resource on the reverse pair",
            terminology: "uni-terms",
            text: "livre shelf",
            source: "fr",
            target: "en",
            expect_in_translation: &[],
            expect_applied: None,
        },
        Row {
            case: "a uni-directional resource on a pair of two of its targets",
            terminology: "uni-terms",
            text: "livre shelf",
            source: "fr",
            target: "de",
            expect_in_translation: &[],
            expect_applied: None,
        },
        Row {
            case: "a multi-directional resource on the reverse pair",
            terminology: "multi-terms",
            text: "livre shelf",
            source: "fr",
            target: "en",
            expect_in_translation: &["book"],
            expect_applied: Some(json!([{
                "Name": "multi-terms",
                "Terms": [{"SourceText": "livre", "TargetText": "book"}],
            }])),
        },
        Row {
            case: "a multi-directional resource between two of its targets",
            terminology: "multi-terms",
            text: "livre shelf",
            source: "fr",
            target: "de",
            expect_in_translation: &["Buch"],
            expect_applied: Some(json!([{
                "Name": "multi-terms",
                "Terms": [{"SourceText": "livre", "TargetText": "Buch"}],
            }])),
        },
        Row {
            case: "a term that only occurs inside a longer word",
            terminology: "multi-terms",
            text: "bookshelf and bookish",
            source: "en",
            target: "fr",
            expect_in_translation: &[],
            expect_applied: None,
        },
        Row {
            case: "a phrase that is preferred over the word inside it",
            terminology: "phrase-terms",
            text: "the new book is here",
            source: "en",
            target: "fr",
            expect_in_translation: &["le nouveau livre"],
            expect_applied: Some(json!([{
                "Name": "phrase-terms",
                "Terms": [{"SourceText": "new book", "TargetText": "le nouveau livre"}],
            }])),
        },
    ];

    let router = router();
    let (status, _) = import(&router, "uni-terms", EN_FR_DE_CSV, "CSV", Some("UNI")).await;
    assert_eq!(status, 200);
    let (status, _) = import(&router, "multi-terms", EN_FR_DE_CSV, "CSV", Some("MULTI")).await;
    assert_eq!(status, 200);
    let (status, _) = import(
        &router,
        "phrase-terms",
        b"en,fr\nbook,livre\nnew book,le nouveau livre\n",
        "CSV",
        Some("UNI"),
    )
    .await;
    assert_eq!(status, 200);

    for row in &rows {
        let (status, translated) = call(
            &router,
            "TranslateText",
            &json!({
                "Text": row.text,
                "SourceLanguageCode": row.source,
                "TargetLanguageCode": row.target,
                "TerminologyNames": [row.terminology],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: TranslateText answered {translated}",
            row.case
        );
        let answer = string_at(&translated, "/TranslatedText");
        for expected in row.expect_in_translation {
            assert!(
                answer.contains(expected),
                "case {:?}: expected {expected:?} in the translation, got {translated}",
                row.case
            );
        }
        // Whatever applied, the answer is a RENDERING of the text: every row's
        // text carries at least one word a stored term or the service's own
        // lexicon holds, so none of them comes back as the text that was sent.
        assert_ne!(
            answer, row.text,
            "case {:?}: the text that was sent must not be answered back, got {translated}",
            row.case
        );
        assert_eq!(
            translated.pointer("/AppliedTerminologies"),
            row.expect_applied.as_ref(),
            "case {:?}: got {translated}",
            row.case
        );
    }
}

/// Amazon Translate translates between the languages it supports, and never
/// from a language into itself. The rows span a pair neither the issue nor the
/// workflow cites, a pair written with a regional variant, the same-language
/// pair, and an unsupported code on each side.
#[tokio::test]
async fn unsupported_language_pairs_are_refused() {
    struct Row {
        case: &'static str,
        /// The text to translate, written in the row's SOURCE language: a
        /// translation renders the words of the text, so a row asks for one in
        /// the language it declares.
        text: &'static str,
        source: &'static str,
        target: &'static str,
        status: u16,
    }

    let rows = [
        Row {
            case: "a supported pair the workflow does not use",
            text: "das Haus ist alt",
            source: "de",
            target: "it",
            status: 200,
        },
        Row {
            case: "a supported pair with a regional variant",
            text: "a casa é pequena",
            source: "pt",
            target: "es-MX",
            status: 200,
        },
        Row {
            case: "the same language on both sides",
            text: "a sentence to translate",
            source: "en",
            target: "en",
            status: 400,
        },
        Row {
            case: "the same regional variant on both sides",
            text: "a sentence to translate",
            source: "zh-TW",
            target: "zh-TW",
            status: 400,
        },
        Row {
            case: "a source language the service does not translate",
            text: "a sentence to translate",
            source: "xx",
            target: "en",
            status: 400,
        },
        Row {
            case: "a target language the service does not translate",
            text: "a sentence to translate",
            source: "en",
            target: "xx",
            status: 400,
        },
        Row {
            case: "auto as the target language",
            text: "a sentence to translate",
            source: "en",
            target: "auto",
            status: 400,
        },
        Row {
            // A pair Amazon Translate serves that this service cannot translate.
            // Its only refusal for a pair is the modelled one: the operation's
            // contract binds no other error, and no other status, to a pair.
            case: "a pair this service cannot translate",
            text: "a sentence to translate",
            source: "en",
            target: "ko",
            status: 400,
        },
    ];

    let router = router();
    for row in &rows {
        let (status, body) = call(
            &router,
            "TranslateText",
            &json!({
                "Text": row.text,
                "SourceLanguageCode": row.source,
                "TargetLanguageCode": row.target,
            }),
        )
        .await;
        assert_eq!(
            status, row.status,
            "case {:?}: expected HTTP {}, got {status} {body}",
            row.case, row.status
        );
        if row.status == 400 {
            assert_eq!(
                error_code(&body),
                "UnsupportedLanguagePairException",
                "case {:?}: got {body}",
                row.case
            );
            // The pair travels in the error shape's own members, which is
            // where the model declares it.
            assert_eq!(
                string_at(&body, "/SourceLanguageCode"),
                row.source,
                "case {:?}: the refusal reports the source language, got {body}",
                row.case
            );
            assert_eq!(
                string_at(&body, "/TargetLanguageCode"),
                row.target,
                "case {:?}: the refusal reports the target language, got {body}",
                row.case
            );
        } else {
            assert_eq!(
                string_at(&body, "/TargetLanguageCode"),
                row.target,
                "case {:?}: got {body}",
                row.case
            );
            // The text is answered in the target language: its words as the
            // service's lexicons write them, never the request's own text
            // handed back as if it had been translated.
            let translated = string_at(&body, "/TranslatedText");
            assert_ne!(
                translated, row.text,
                "case {:?}: the request's own text must not be answered back, got {body}",
                row.case
            );
        }
    }
}

/// Every language this service translates is answered with a translation, and
/// the translation is written in that language's own script. The rows span the
/// scripts the service's lexicons write — Devanagari, Japanese and Latin — and
/// each script is asked for twice, with two sentences made of different content
/// words, so what is checked is the rule rather than one sentence.
#[tokio::test]
async fn a_supported_pair_is_answered_in_the_target_languages_script() {
    /// Devanagari, the script Hindi is written in: the Unicode block
    /// `U+0900..=U+097F`.
    fn devanagari(character: char) -> bool {
        ('\u{0900}'..='\u{097F}').contains(&character)
    }

    /// The scripts Japanese is written in: the kana blocks `U+3040..=U+30FF`
    /// and the CJK unified ideographs `U+4E00..=U+9FFF`.
    fn japanese(character: char) -> bool {
        matches!(character, '\u{3040}'..='\u{30FF}' | '\u{4E00}'..='\u{9FFF}')
    }

    /// The Latin script, including the accented letters of Latin-1 Supplement
    /// the Western European languages write.
    fn latin(character: char) -> bool {
        character.is_ascii_alphabetic() || ('\u{00C0}'..='\u{024F}').contains(&character)
    }

    struct Row {
        case: &'static str,
        target: &'static str,
        text: &'static str,
        /// Whether a letter of the answer belongs to the target language's own
        /// script.
        script: fn(char) -> bool,
    }

    let rows = [
        Row {
            case: "English into Hindi",
            target: "hi",
            text: "The young farmer carries fresh milk to the market every morning.",
            script: devanagari,
        },
        Row {
            case: "English into Hindi, a second sentence",
            target: "hi",
            text: "The teacher reads a new book in the evening.",
            script: devanagari,
        },
        Row {
            case: "English into Japanese",
            target: "ja",
            text: "The young farmer carries fresh milk to the market every morning.",
            script: japanese,
        },
        Row {
            case: "English into Japanese, a second sentence",
            target: "ja",
            text: "The teacher reads a new book in the evening.",
            script: japanese,
        },
        Row {
            case: "English into Spanish",
            target: "es",
            text: "The young farmer carries fresh milk to the market every morning.",
            script: latin,
        },
        Row {
            case: "English into Spanish, a second sentence",
            target: "es",
            text: "The teacher reads a new book in the evening.",
            script: latin,
        },
    ];

    let router = router();
    for row in &rows {
        let (status, body) = call(
            &router,
            "TranslateText",
            &json!({
                "Text": row.text,
                "SourceLanguageCode": "en",
                "TargetLanguageCode": row.target,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200, got {status} {body}",
            row.case
        );
        // The two codes are echoed as the request resolved them.
        assert_eq!(
            string_at(&body, "/SourceLanguageCode"),
            "en",
            "case {:?}: got {body}",
            row.case
        );
        assert_eq!(
            string_at(&body, "/TargetLanguageCode"),
            row.target,
            "case {:?}: got {body}",
            row.case
        );
        let translated = string_at(&body, "/TranslatedText");
        assert_ne!(
            translated, row.text,
            "case {:?}: the request's own text must not be answered back, got {body}",
            row.case
        );
        // Every letter of the answer is a letter of the target language's
        // script: the words of the text as that language writes them, not the
        // words the request sent.
        let foreign: Vec<char> = translated
            .chars()
            .filter(|character| character.is_alphabetic() && !(row.script)(*character))
            .collect();
        assert!(
            foreign.is_empty(),
            "case {:?}: expected only the target script, got {foreign:?} in {translated:?}",
            row.case
        );
        assert!(
            translated.chars().any(|character| (row.script)(character)),
            "case {:?}: expected text in the target script, got {translated:?}",
            row.case
        );
    }
}

/// `auto` is resolved from the text itself, so the reported
/// `SourceLanguageCode` is a concrete code the service translates — and the
/// same text always resolves the same way.
#[tokio::test]
async fn auto_resolves_the_source_language_from_the_text() {
    let rows = [
        (
            "an English paragraph",
            "The quick brown fox jumps over the lazy dog while the gardener waters \
             the roses in the early morning light.",
            "en",
        ),
        (
            "a French paragraph",
            "Le renard brun rapide saute par-dessus le chien paresseux pendant que \
             le jardinier arrose les roses au petit matin.",
            "fr",
        ),
        (
            "a German paragraph",
            "Der schnelle braune Fuchs springt über den faulen Hund, während der \
             Gärtner am frühen Morgen die Rosen gießt.",
            "de",
        ),
    ];

    let router = router();
    for (case, text, expected) in rows {
        let (status, body) = call(
            &router,
            "TranslateText",
            &json!({
                "Text": text,
                "SourceLanguageCode": "auto",
                "TargetLanguageCode": "it",
            }),
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: TranslateText answered {body}");
        assert_eq!(
            string_at(&body, "/SourceLanguageCode"),
            expected,
            "case {case:?}: expected the detected source language {expected:?}, got {body}"
        );
        let (_, repeated) = call(
            &router,
            "TranslateText",
            &json!({
                "Text": text,
                "SourceLanguageCode": "auto",
                "TargetLanguageCode": "it",
            }),
        )
        .await;
        assert_eq!(
            repeated.pointer("/SourceLanguageCode"),
            body.pointer("/SourceLanguageCode"),
            "case {case:?}: the same text must resolve the same way, got {repeated}"
        );
    }
}

/// The settings a request names are applied to the translation, and
/// `AppliedSettings` reports the ones that were.
///
/// `Formality` "controls the level of formal language usage (also known as
/// register) in the translation output", and the register these languages draw
/// is the one between their two second persons — so a formal request writes the
/// formal one and an informal request the other, and the two answers differ.
/// `Profanity` masks the profane words of the output (pinned, with the words
/// themselves, by the translation module's own tests), so a text carrying none
/// is answered exactly as an unset request is. `Brevity` "reduces the length of
/// the translated output" by saying the same thing in fewer words: a
/// translation that writes one word per word of the text holds no shorter
/// rendering of any of them, so it modifies nothing and is not reported as
/// applied.
#[tokio::test]
async fn applied_settings_are_the_settings_the_translation_applied() {
    struct Row {
        case: &'static str,
        settings: Value,
        /// What `AppliedSettings` must report, or `Value::Null` for a request
        /// whose settings modified nothing.
        applied: Value,
        /// The text the translation must answer with.
        expected: &'static str,
    }

    // `you` is the word the register decides; everything around it is written
    // the same way whatever the settings say.
    let text = "you keep the parcel";
    let informal = "tu garder le colis";
    let formal = "vous garder le colis";

    let rows = [
        Row {
            case: "no settings",
            settings: Value::Null,
            applied: Value::Null,
            expected: informal,
        },
        Row {
            case: "formal",
            settings: json!({"Formality": "FORMAL"}),
            applied: json!({"Formality": "FORMAL"}),
            expected: formal,
        },
        Row {
            case: "informal",
            settings: json!({"Formality": "INFORMAL"}),
            applied: json!({"Formality": "INFORMAL"}),
            expected: informal,
        },
        Row {
            case: "masked",
            settings: json!({"Profanity": "MASK"}),
            applied: json!({"Profanity": "MASK"}),
            expected: informal,
        },
        Row {
            case: "brief",
            settings: json!({"Brevity": "ON"}),
            applied: Value::Null,
            expected: informal,
        },
        Row {
            case: "brevity beside a formality",
            settings: json!({"Brevity": "ON", "Formality": "FORMAL"}),
            applied: json!({"Formality": "FORMAL"}),
            expected: formal,
        },
    ];

    let router = router();
    for row in &rows {
        let mut body = json!({
            "Text": text,
            "SourceLanguageCode": "en",
            "TargetLanguageCode": "fr",
        });
        if !row.settings.is_null() {
            body["Settings"] = row.settings.clone();
        }
        let (status, answered) = call(&router, "TranslateText", &body).await;
        assert_eq!(
            status, 200,
            "case {:?}: TranslateText answered {answered}",
            row.case
        );
        assert_eq!(
            answered.get("AppliedSettings"),
            if row.applied.is_null() {
                None
            } else {
                Some(&row.applied)
            },
            "case {:?}: AppliedSettings must report the settings applied, got {answered}",
            row.case
        );
        assert_eq!(
            string_at(&answered, "/TranslatedText"),
            row.expected,
            "case {:?}: expected {:?}, got {answered}",
            row.case,
            row.expected
        );
    }

    // A target language that draws no register distinction "will ignore the
    // formality setting", so nothing is reported as applied for it.
    let (status, answered) = call(
        &router,
        "TranslateText",
        &json!({
            "Text": text,
            "SourceLanguageCode": "fr",
            "TargetLanguageCode": "en",
            "Settings": {"Formality": "FORMAL"},
        }),
    )
    .await;
    assert_eq!(status, 200, "TranslateText answered {answered}");
    assert_eq!(
        answered.get("AppliedSettings"),
        None,
        "a target language with no register of its own ignores the formality, got {answered}"
    );
}

/// The listing pages in name order and resumes exactly where a page ended,
/// across page sizes; a cursor it never issued is refused.
#[tokio::test]
async fn list_terminologies_pages_over_every_stored_terminology() {
    let router = router();
    let names = ["alpha-terms", "beta-terms", "delta-terms", "gamma-terms", "omega-terms"];
    for name in names {
        let (status, body) = import(&router, name, EN_FR_CSV, "CSV", Some("UNI")).await;
        assert_eq!(status, 200, "ImportTerminology answered {body}");
    }

    for page_size in [1_i64, 2, 5, 500] {
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut request = json!({"MaxResults": page_size});
            if let Some(token) = token.as_ref() {
                request["NextToken"] = json!(token);
            }
            let (status, body) = call(&router, "ListTerminologies", &request).await;
            assert_eq!(
                status, 200,
                "page size {page_size}: ListTerminologies answered {body}"
            );
            let page = body
                .pointer("/TerminologyPropertiesList")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            assert!(
                i64::try_from(page.len()).expect("the page length fits") <= page_size,
                "page size {page_size}: a page held {} entries, got {body}",
                page.len()
            );
            for entry in &page {
                seen.push(string_at(entry, "/Name"));
            }
            token = body.get("NextToken").and_then(Value::as_str).map(ToString::to_string);
            pages += 1;
            assert!(
                pages <= names.len() + 1,
                "page size {page_size}: the listing did not terminate after {pages} pages"
            );
            if token.is_none() {
                break;
            }
        }
        let mut expected: Vec<String> = names.iter().map(ToString::to_string).collect();
        expected.sort();
        assert_eq!(
            seen, expected,
            "page size {page_size}: every terminology must be paged exactly once in name order"
        );
    }

    // A cursor no page handed out: not base64 at all, base64 of a bare name
    // (no cursor marker), and base64 of another listing's cursor kind.
    let forged = [
        ("not base64 at all", "!!not-a-token!!".to_string()),
        ("base64 of a bare name", blob(b"alpha-terms")),
        ("base64 of another cursor kind", blob(b"parallel-data:alpha-terms")),
    ];
    for (case, token) in forged {
        let (status, body) = call(
            &router,
            "ListTerminologies",
            &json!({"NextToken": token, "MaxResults": 2}),
        )
        .await;
        assert_eq!(status, 400, "case {case:?}: ListTerminologies answered {body}");
        assert_eq!(
            error_code(&body),
            "InvalidParameterValueException",
            "case {case:?}: got {body}"
        );
        assert!(
            message(&body).contains("NextToken"),
            "case {case:?}: the refusal names the parameter, got {body}"
        );
    }
}

/// Re-importing a name under the only modelled merge strategy replaces that
/// name's terms rather than creating a second resource: the created instant
/// stays, the last-updated instant moves on, and the ARN's revision follows the
/// new file's content.
#[tokio::test]
async fn re_import_overwrites_the_stored_terminology() {
    let router = router();
    let (status, first) = import(&router, "demo-terms", EN_FR_CSV, "CSV", Some("UNI")).await;
    assert_eq!(status, 200, "ImportTerminology answered {first}");

    // The clock has to move for `LastUpdatedAt` to be observably later.
    sleep(Duration::from_millis(10));

    let replacement = b"en,fr\nhello,salut\n".as_slice();
    let (status, second) = import(&router, "demo-terms", replacement, "CSV", Some("UNI")).await;
    assert_eq!(status, 200, "the re-import answered {second}");

    let properties = "/TerminologyProperties";
    assert_eq!(
        number_at(&second, &format!("{properties}/TermCount")),
        1,
        "the re-import must report the replacement file's terms, got {second}"
    );
    assert_eq!(
        seconds_at(&second, &format!("{properties}/CreatedAt")),
        seconds_at(&first, &format!("{properties}/CreatedAt")),
        "an overwrite keeps the instant the resource was created, got {second}"
    );
    assert!(
        seconds_at(&second, &format!("{properties}/LastUpdatedAt"))
            > seconds_at(&first, &format!("{properties}/LastUpdatedAt")),
        "an overwrite moves LastUpdatedAt on, got {second}"
    );
    assert_eq!(
        string_at(&second, &format!("{properties}/Arn")),
        expected_arn("demo-terms", replacement),
        "the ARN's revision follows the imported content, got {second}"
    );

    let (_, listed) = call(&router, "ListTerminologies", &json!({})).await;
    assert_eq!(
        listed
            .pointer("/TerminologyPropertiesList")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1),
        "an overwrite must not create a second resource, got {listed}"
    );

    // The replaced terms are the ones a translation now applies.
    let (_, translated) = call(
        &router,
        "TranslateText",
        &json!({
            "Text": "hello world",
            "SourceLanguageCode": "en",
            "TargetLanguageCode": "fr",
            "TerminologyNames": ["demo-terms"],
        }),
    )
    .await;
    assert!(
        string_at(&translated, "/TranslatedText").contains("salut"),
        "the overwritten term must be the one applied, got {translated}"
    );
    assert!(
        !string_at(&translated, "/TranslatedText").contains("bonjour"),
        "the replaced term must no longer be applied, got {translated}"
    );
}

/// A file the service cannot read as the declared format is refused with the
/// modelled parameter error; a file whose rows it can only partly use is
/// accepted, with the rows it skipped counted and an auxiliary location to
/// report them.
#[tokio::test]
async fn unusable_terminology_files_are_refused_and_partial_ones_counted() {
    let router = router();

    let refused: [(&str, &[u8], &str); 6] = [
        ("an empty file", b"", "CSV"),
        ("a CSV with one language column", b"en\nhello\n", "CSV"),
        (
            "a CSV whose header is not language codes",
            b"source,target\nhello,bonjour\n",
            "CSV",
        ),
        (
            "a CSV declaring one language twice",
            b"en,en\nhello,hi\n",
            "CSV",
        ),
        ("a CSV declared as TMX", EN_FR_CSV, "TMX"),
        (
            "a TMX whose units name one language",
            br#"<tmx version="1.4"><header srclang="en"/><body><tu><tuv xml:lang="en"><seg>hello</seg></tuv></tu></body></tmx>"#,
            "TMX",
        ),
    ];
    for (case, file, format) in refused {
        let (status, body) = import(&router, "refused-terms", file, format, None).await;
        assert_eq!(status, 400, "case {case:?}: ImportTerminology answered {body}");
        assert_eq!(
            error_code(&body),
            "InvalidParameterValueException",
            "case {case:?}: got {body}"
        );
        assert!(
            message(&body).contains("TerminologyData.File"),
            "case {case:?}: the refusal names the parameter, got {body}"
        );
        let (status, fetched) =
            call(&router, "GetTerminology", &json!({"Name": "refused-terms"})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a refused import must store nothing, got {fetched}"
        );
    }

    let partial = b"en,fr\nhello,bonjour\n,\nonly-source,\n".as_slice();
    let (status, imported) = import(&router, "partial-terms", partial, "CSV", None).await;
    assert_eq!(status, 200, "ImportTerminology answered {imported}");
    assert_eq!(
        number_at(&imported, "/TerminologyProperties/TermCount"),
        1,
        "only the usable row is a term, got {imported}"
    );
    assert_eq!(
        number_at(&imported, "/TerminologyProperties/SkippedTermCount"),
        2,
        "the rows the service could not use are counted, got {imported}"
    );
    assert_eq!(
        string_at(&imported, "/AuxiliaryDataLocation/RepositoryType"),
        "S3",
        "a file with skipped rows has warnings to report, got {imported}"
    );
}

/// `GetTerminology`'s format rule: with no format the stored one is reported,
/// and a multi-directional resource may only be retrieved in the format it was
/// imported as.
#[tokio::test]
async fn get_terminology_honours_the_requested_data_format() {
    let router = router();
    let (status, _) = import(&router, "uni-terms", EN_FR_CSV, "CSV", Some("UNI")).await;
    assert_eq!(status, 200);
    let (status, _) = import(&router, "multi-terms", EN_FR_DE_CSV, "CSV", Some("MULTI")).await;
    assert_eq!(status, 200);

    let rows: [(&str, &str, Option<&str>, u16); 5] = [
        ("a uni-directional resource, no format named", "uni-terms", None, 200),
        ("a uni-directional resource in its own format", "uni-terms", Some("CSV"), 200),
        ("a uni-directional resource in another format", "uni-terms", Some("TSV"), 200),
        ("a multi-directional resource in its own format", "multi-terms", Some("CSV"), 200),
        ("a multi-directional resource in another format", "multi-terms", Some("TMX"), 400),
    ];

    for (case, name, format, expected) in rows {
        let mut request = json!({"Name": name});
        if let Some(format) = format {
            request["TerminologyDataFormat"] = json!(format);
        }
        let (status, body) = call(&router, "GetTerminology", &request).await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected}, got {status} {body}"
        );
        if expected == 200 {
            let location = string_at(&body, "/TerminologyDataLocation/Location");
            let extension = format.unwrap_or("CSV").to_ascii_lowercase();
            assert!(
                location.contains(&format!(".{extension}?")),
                "case {case:?}: the location must name the requested format, got {location:?}"
            );
        } else {
            assert_eq!(
                error_code(&body),
                "InvalidParameterValueException",
                "case {case:?}: got {body}"
            );
        }
    }
}

/// A translation request may name one custom terminology resource, so a second
/// one is refused with the modelled request error.
#[tokio::test]
async fn a_translation_names_at_most_one_terminology() {
    let router = router();
    let (status, _) = import(&router, "first-terms", EN_FR_CSV, "CSV", Some("UNI")).await;
    assert_eq!(status, 200);
    let (status, _) = import(&router, "second-terms", EN_FR_CSV, "CSV", Some("UNI")).await;
    assert_eq!(status, 200);

    let (status, body) = call(
        &router,
        "TranslateText",
        &json!({
            "Text": "hello world",
            "SourceLanguageCode": "en",
            "TargetLanguageCode": "fr",
            "TerminologyNames": ["first-terms", "second-terms"],
        }),
    )
    .await;
    assert_eq!(status, 400, "TranslateText answered {body}");
    assert_eq!(error_code(&body), "InvalidRequestException", "got {body}");
}

/// The store only shrinks on a caller's delete, so the account's terminology
/// quota is enforced before a new name is stored — while an overwrite of a name
/// the store already holds, which adds no entry, still succeeds at the quota.
#[tokio::test]
async fn the_terminology_store_is_bounded_by_the_account_quota() {
    /// `state::MAX_STORED_TERMINOLOGIES`, the documented per-account quota.
    const MAX_STORED_TERMINOLOGIES: usize = 100;

    let router = router();
    for index in 0..MAX_STORED_TERMINOLOGIES {
        let name = format!("terms-{index:03}");
        let (status, body) = import(&router, &name, EN_FR_CSV, "CSV", Some("UNI")).await;
        assert_eq!(status, 200, "importing {name}: ImportTerminology answered {body}");
    }

    let (status, body) = import(&router, "terms-over", EN_FR_CSV, "CSV", Some("UNI")).await;
    assert_eq!(status, 400, "the import past the quota answered {body}");
    assert_eq!(error_code(&body), "LimitExceededException", "got {body}");
    let (status, fetched) =
        call(&router, "GetTerminology", &json!({"Name": "terms-over"})).await;
    assert_eq!(
        status, 400,
        "a refused import must store nothing, got {fetched}"
    );

    // An overwrite stores no additional entry, so the quota does not refuse it.
    let (status, body) = import(
        &router,
        "terms-000",
        b"en,fr\nhello,salut\n",
        "CSV",
        Some("UNI"),
    )
    .await;
    assert_eq!(status, 200, "the overwrite at the quota answered {body}");
    assert_eq!(
        number_at(&body, "/TerminologyProperties/TermCount"),
        1,
        "the overwrite must report the replacement file's terms, got {body}"
    );
}

/// The terminology substitution EMITS the stored target text on every match, so
/// it is bounded by what the response's own `TranslatedText` can carry: a row
/// whose cell is longer than a term may carry never enters the store, and a
/// translation whose substitutions would outgrow the output is refused rather
/// than truncated or built.
#[tokio::test]
async fn the_translation_is_bounded_by_the_modelled_output_length() {
    /// `Term$SourceText` / `Term$TargetText`, `length 0..10000`.
    const MAX_TERM_TEXT_CHARS: usize = 10_000;
    /// `TranslatedTextString`, `length 0..20000`.
    const MAX_TRANSLATED_TEXT_CHARS: usize = 20_000;

    let router = router();

    // A cell longer than a term may carry takes its row out of the terminology.
    let oversized = format!(
        "en,fr\nhello,bonjour\nbig,{}\n",
        "x".repeat(MAX_TERM_TEXT_CHARS + 1)
    );
    let (status, imported) =
        import(&router, "capped-terms", oversized.as_bytes(), "CSV", Some("UNI")).await;
    assert_eq!(status, 200, "ImportTerminology answered {imported}");
    assert_eq!(
        number_at(&imported, "/TerminologyProperties/TermCount"),
        1,
        "the over-long row is not a term, got {imported}"
    );
    assert_eq!(
        number_at(&imported, "/TerminologyProperties/SkippedTermCount"),
        1,
        "the over-long row is counted as skipped, got {imported}"
    );

    // Long-but-storable terms, each stated once in the answer: a few of them
    // fit the output ceiling, enough of them do not, and the request is refused
    // rather than answered with less than it should say.
    let long_target = "y".repeat(5_000);
    let mut glossary = String::from("en,fr\n");
    for index in 0..6 {
        glossary.push_str(&format!("w{index},{long_target}\n"));
    }
    let (status, body) = import(&router, "long-terms", glossary.as_bytes(), "CSV", Some("UNI")).await;
    assert_eq!(status, 200, "ImportTerminology answered {body}");

    for (case, text, expected) in [
        (
            "three long terms, within the output ceiling",
            "w0 w1 w2",
            200_u16,
        ),
        ("six long terms, past the output ceiling", "w0 w1 w2 w3 w4 w5", 400),
    ] {
        let (status, body) = call(
            &router,
            "TranslateText",
            &json!({
                "Text": text,
                "SourceLanguageCode": "en",
                "TargetLanguageCode": "fr",
                "TerminologyNames": ["long-terms"],
            }),
        )
        .await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected}, got {status} {body}"
        );
        if expected == 200 {
            let translated = string_at(&body, "/TranslatedText");
            assert!(
                translated.chars().count() <= MAX_TRANSLATED_TEXT_CHARS,
                "case {case:?}: the translation must fit the modelled output length, got {} characters",
                translated.chars().count()
            );
            assert!(
                translated.contains(&long_target),
                "case {case:?}: the stored term must be substituted, got {} characters",
                translated.chars().count()
            );
        } else {
            assert_eq!(
                error_code(&body),
                "TextSizeLimitExceededException",
                "case {case:?}: got {body}"
            );
        }
    }
}

/// A terminology carrying more tags than one resource may hold is refused, and
/// the tags a request does state are stored on the resource.
#[tokio::test]
async fn tags_are_stored_with_the_terminology_and_bounded() {
    let router = router();

    let mut body = import_body("tagged-terms", EN_FR_CSV, "CSV", Some("UNI"));
    body["Tags"] = Value::Array(
        (0..51)
            .map(|index| json!({"Key": format!("k{index}"), "Value": "v"}))
            .collect(),
    );
    let (status, answered) = call(&router, "ImportTerminology", &body).await;
    assert_eq!(status, 400, "ImportTerminology answered {answered}");
    assert_eq!(
        error_code(&answered),
        "TooManyTagsException",
        "got {answered}"
    );

    body["Tags"] = json!([{"Key": "owner", "Value": "platform"}]);
    let (status, answered) = call(&router, "ImportTerminology", &body).await;
    assert_eq!(status, 200, "ImportTerminology answered {answered}");

    // The tagged resource is the one a read reports, and an overwrite that
    // states no tags keeps the ones it already carried.
    let (status, reimported) = import(&router, "tagged-terms", EN_ES_TSV, "TSV", None).await;
    assert_eq!(status, 200, "the re-import answered {reimported}");
    let (status, fetched) =
        call(&router, "GetTerminology", &json!({"Name": "tagged-terms"})).await;
    assert_eq!(status, 200, "GetTerminology answered {fetched}");
    assert_eq!(
        string_at(&fetched, "/TerminologyProperties/Format"),
        "TSV",
        "the overwrite's format is the stored one, got {fetched}"
    );
}

// The two sections below mount a SECOND service beside this one, on the same
// engine, because what they read is observable nowhere else: where a terminology
// file's announced location leads, and which language a translated text is
// written in. Both services are ones this crate's own test target links, so the
// cases live here rather than in the target that links every service crate.

/// The base URL the emulator is reached on in the location cases. A value of its
/// own, so an announced address is pinned to the endpoint the request arrived on
/// rather than to whatever a default happens to be.
const LOCATION_URL_BASE: &str = "https://emulator.test:9443";

/// One emulator carrying this service and the object store over ONE shared
/// engine, reached at [`LOCATION_URL_BASE`], exactly as the production router
/// builds them.
fn locations_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are verified by the emulator, never by a service; these cases
    // are about the address announced and what it serves, so they sign with a
    // fixed scope and verify nothing.
    router.set_request_authentication(false);
    router.set_url_base(EndpointUrl::parse(LOCATION_URL_BASE).expect("a usable endpoint"));
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// The bucket this account's terminology files live in, as the crate names it.
fn location_bucket() -> String {
    format!("translate-terminology-{ACCOUNT}-{REGION}")
}

/// One call that must succeed, answered with its body.
async fn location_ok(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
    case: &str,
) -> Value {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} {parsed}"
    );
    parsed
}

/// Fetch an announced location the way a client that was handed it does: a `GET`
/// of exactly that URL, carrying no credentials of its own — the signature the
/// URL carries is the authority the fetch presents.
async fn fetch_announced(router: &MultiServiceRouter, url: &str) -> (u16, Bytes) {
    let authority = url
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .expect("an announced location names a host");
    let request = http::Request::builder()
        .method("GET")
        .uri(url)
        .header("host", authority)
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (response.status().as_u16(), response.into_body())
}

/// The three formats a terminology file is imported and retrieved in
/// (`smithy_query shape=TerminologyDataFormat`).
const TERMINOLOGY_FORMATS: [&str; 3] = ["CSV", "TSV", "TMX"];

/// One row of the location table: a terminology file, the format it is imported
/// in, the directionality it declares, and what its content amounts to.
struct LocationCase {
    name: &'static str,
    file: &'static [u8],
    format: &'static str,
    directionality: Option<&'static str>,
    /// The languages the file declares, source first.
    languages: &'static [&'static str],
    /// How many of its rows state a term.
    terms: i64,
    /// How many of its rows the service cannot use, which is what decides
    /// whether the resource has an auxiliary file at all.
    skipped: i64,
}

impl LocationCase {
    /// Whether a read of this resource may be asked for a format other than the
    /// one it was imported in: a multi-directional resource may not.
    fn multi_directional(&self) -> bool {
        self.directionality == Some(DIRECTIONALITY_MULTI)
    }

    /// This row's own import request body.
    fn import(&self) -> Value {
        import_body(self.name, self.file, self.format, self.directionality)
    }
}

/// The `Directionality` value a resource whose every language may be a source
/// states (`smithy_query shape=Directionality`).
const DIRECTIONALITY_MULTI: &str = "MULTI";

/// The other one (same shape).
const DIRECTIONALITY_UNI: &str = "UNI";

/// The rows: each format, each directionality, and a file with warnings to
/// report beside the files that have none.
const LOCATION_CASES: &[LocationCase] = &[
    LocationCase {
        name: "csv-terms",
        file: b"en,fr\nhello,bonjour\nworld,monde\n",
        format: "CSV",
        directionality: None,
        languages: &["en", "fr"],
        terms: 2,
        skipped: 0,
    },
    LocationCase {
        name: "tsv-terms",
        file: b"en\tde\nhello\thallo\n",
        format: "TSV",
        directionality: Some(DIRECTIONALITY_UNI),
        languages: &["en", "de"],
        terms: 1,
        skipped: 0,
    },
    LocationCase {
        name: "tmx-terms",
        file: br#"<?xml version="1.0" encoding="UTF-8"?>
<tmx version="1.4">
  <header srclang="en"/>
  <body>
    <tu><tuv xml:lang="en"><seg>hello</seg></tuv><tuv xml:lang="es"><seg>hola</seg></tuv></tu>
  </body>
</tmx>
"#,
        format: "TMX",
        directionality: None,
        languages: &["en", "es"],
        terms: 1,
        skipped: 0,
    },
    LocationCase {
        name: "multi-terms",
        file: b"en,fr,de\nhello,bonjour,hallo\n",
        format: "CSV",
        directionality: Some(DIRECTIONALITY_MULTI),
        languages: &["en", "fr", "de"],
        terms: 1,
        skipped: 0,
    },
    LocationCase {
        name: "partial-terms",
        file: b"en,it\nhello,ciao\n,\nonly-source,\n",
        format: "CSV",
        directionality: None,
        languages: &["en", "it"],
        terms: 1,
        skipped: 2,
    },
];

/// RULE: a location an operation reports for a CALLER to fetch is an address on
/// the endpoint that caller reached this emulator on, serving the object it
/// names. `GetTerminology` reports `TerminologyDataLocation` ("The Amazon S3
/// location of the most recent custom terminology input file that was
/// successfully imported into Amazon Translate. The location is returned as a
/// presigned URL that has a 30-minute expiration"), so the documented workflow is
/// to read the resource and then download the file from the value returned. This
/// emulator is reachable at its own endpoint alone and no production AWS hostname
/// resolves to it, so an address on such a hostname would be a dead link.
///
/// The rows differ along what the rule generalises over: the format the file was
/// imported in (each of the three the model declares), the directionality of the
/// resource, whether the input file held rows the service skipped, and the format
/// a read asks the file back in.
#[tokio::test]
async fn an_announced_terminology_location_serves_the_imported_file() {
    let router = locations_router();
    for case in LOCATION_CASES {
        let name = case.name;
        let imported = location_ok(&router, "ImportTerminology", &case.import(), name).await;
        assert_eq!(
            imported.pointer("/TerminologyProperties/TermCount"),
            Some(&json!(case.terms)),
            "case {name:?}: expected {} term(s), got {imported}",
            case.terms
        );

        let read = location_ok(&router, "GetTerminology", &json!({"Name": name}), name).await;
        let location = string_at(&read, "/TerminologyDataLocation/Location");
        assert_eq!(
            string_at(&read, "/TerminologyDataLocation/RepositoryType"),
            "S3",
            "case {name:?}: the location names its repository, got {read}"
        );
        let expected_prefix = format!(
            "{LOCATION_URL_BASE}/{}/{name}/{name}.{}?",
            location_bucket(),
            case.format.to_ascii_lowercase()
        );
        assert!(
            location.starts_with(&expected_prefix),
            "case {name:?}: expected a location at {expected_prefix:?}, got {location:?}"
        );
        assert!(
            !location.contains("amazonaws.com"),
            "case {name:?}: a location must name no host this emulator does not serve, \
             got {location:?}"
        );
        for field in [
            "X-Amz-Algorithm=AWS4-HMAC-SHA256",
            "X-Amz-Expires=1800",
            "X-Amz-Signature=",
        ] {
            assert!(
                location.contains(field),
                "case {name:?}: expected a presigned location carrying {field:?}, \
                 got {location:?}"
            );
        }

        let (status, body) = fetch_announced(&router, &location).await;
        assert_eq!(
            status, 200,
            "case {name:?}: a fetch of {location:?} answered {status} {}",
            String::from_utf8_lossy(&body)
        );
        assert_eq!(
            body.as_ref(),
            case.file,
            "case {name:?}: the location must serve the imported file, got {:?}",
            String::from_utf8_lossy(&body)
        );
    }
}

/// RULE: a read asked for another format announces a location serving that same
/// terminology rendered into it — so every format a read may ask for names an
/// object that is there. A multi-directional resource is refused another format,
/// so it has none of these.
#[tokio::test]
async fn a_location_in_another_format_serves_that_terminology_rendered_into_it() {
    let router = locations_router();
    for case in LOCATION_CASES {
        let name = case.name;
        location_ok(&router, "ImportTerminology", &case.import(), name).await;

        for format in TERMINOLOGY_FORMATS {
            if format == case.format {
                continue;
            }
            let request = json!({"Name": name, "TerminologyDataFormat": format});
            let (status, read) = call(&router, "GetTerminology", &request).await;
            if case.multi_directional() {
                assert_eq!(
                    status, 400,
                    "case {name:?} in {format}: a multi-directional resource is only \
                     retrievable in its own format, got {status} {read}"
                );
                continue;
            }
            assert_eq!(
                status, 200,
                "case {name:?} in {format}: expected 200, got {status} {read}"
            );
            let location = string_at(&read, "/TerminologyDataLocation/Location");
            assert!(
                location.starts_with(&format!(
                    "{LOCATION_URL_BASE}/{}/{name}/{name}.{}?",
                    location_bucket(),
                    format.to_ascii_lowercase()
                )),
                "case {name:?} in {format}: expected a location of this emulator naming that \
                 format, got {location:?}"
            );
            let (status, body) = fetch_announced(&router, &location).await;
            assert_eq!(
                status, 200,
                "case {name:?} in {format}: a fetch of {location:?} answered {status} {}",
                String::from_utf8_lossy(&body)
            );

            // What it serves is a terminology file of that format holding this
            // resource's terms: importing it back states the same languages and
            // the same number of terms.
            let round_trip = format!("{name}-as-{}", format.to_ascii_lowercase());
            let reimported = location_ok(
                &router,
                "ImportTerminology",
                &import_body(&round_trip, body.as_ref(), format, case.directionality),
                &round_trip,
            )
            .await;
            assert_eq!(
                reimported.pointer("/TerminologyProperties/TermCount"),
                Some(&json!(case.terms)),
                "case {name:?} in {format}: the rendered file must hold the same terms, \
                 got {reimported}"
            );
            assert_eq!(
                string_at(&reimported, "/TerminologyProperties/SourceLanguageCode"),
                case.languages[0],
                "case {name:?} in {format}: the rendered file must declare the same source \
                 language, got {reimported}"
            );
            assert_eq!(
                reimported.pointer("/TerminologyProperties/TargetLanguageCodes"),
                Some(&json!(case.languages[1..])),
                "case {name:?} in {format}: the rendered file must declare the same target \
                 languages, got {reimported}"
            );
        }
    }
}

/// RULE: the auxiliary location exists exactly for an import that had warnings to
/// report ("The Amazon S3 location of a file that provides any errors or warnings
/// that were produced by your input file"), and it serves those warnings — one row
/// per warning under a header row.
#[tokio::test]
async fn the_auxiliary_location_serves_the_warnings_the_import_produced() {
    let router = locations_router();
    for case in LOCATION_CASES {
        let name = case.name;
        let imported = location_ok(&router, "ImportTerminology", &case.import(), name).await;
        let read = location_ok(&router, "GetTerminology", &json!({"Name": name}), name).await;

        if case.skipped == 0 {
            for (operation, body) in [("ImportTerminology", &imported), ("GetTerminology", &read)] {
                assert!(
                    body.pointer("/AuxiliaryDataLocation").is_none(),
                    "case {name:?}: an import that skipped nothing has no auxiliary file, \
                     got {operation} {body}"
                );
            }
            continue;
        }

        for (operation, body) in [("ImportTerminology", &imported), ("GetTerminology", &read)] {
            let location = string_at(body, "/AuxiliaryDataLocation/Location");
            assert!(
                location.starts_with(&format!(
                    "{LOCATION_URL_BASE}/{}/{name}/{name}-auxiliary.csv?",
                    location_bucket()
                )),
                "case {name:?}: {operation} must announce the auxiliary file on this \
                 emulator, got {location:?}"
            );
            let (status, served) = fetch_announced(&router, &location).await;
            assert_eq!(
                status, 200,
                "case {name:?}: a fetch of {operation}'s {location:?} answered {status} {}",
                String::from_utf8_lossy(&served)
            );
            let text = String::from_utf8_lossy(&served).to_string();
            let rows: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
            assert_eq!(
                rows.first().copied(),
                Some("Number,Warning"),
                "case {name:?}: the auxiliary file's first row names its columns, got {text:?}"
            );
            assert_eq!(
                i64::try_from(rows.len() - 1).unwrap_or_default(),
                case.skipped,
                "case {name:?}: expected one row per skipped row of the input file, \
                 got {text:?}"
            );
        }
    }
}

/// RULE: a deleted terminology serves nothing where its locations pointed: the
/// resource is gone, so the file behind the address it announced is withdrawn
/// with it.
#[tokio::test]
async fn deleting_a_terminology_withdraws_the_file_its_location_named() {
    let router = locations_router();
    for case in LOCATION_CASES {
        let name = case.name;
        location_ok(&router, "ImportTerminology", &case.import(), name).await;
        let read = location_ok(&router, "GetTerminology", &json!({"Name": name}), name).await;
        let location = string_at(&read, "/TerminologyDataLocation/Location");
        let (status, _) = fetch_announced(&router, &location).await;
        assert_eq!(
            status, 200,
            "case {name:?}: the location must serve the file before the delete"
        );

        location_ok(&router, "DeleteTerminology", &json!({"Name": name}), name).await;
        let (status, body) = fetch_announced(&router, &location).await;
        assert_eq!(
            status, 404,
            "case {name:?}: a withdrawn file must answer 404, got {status} {}",
            String::from_utf8_lossy(&body)
        );
    }
}

/// The `X-Amz-Target` prefix Amazon Comprehend's operations are named under,
/// from that crate's `OPERATIONS.md`.
const COMPREHEND_TARGET_PREFIX: &str = "Comprehend_20171127";

/// One emulator carrying this service and Amazon Comprehend over ONE shared
/// engine, as the production router builds them.
fn language_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_comprehend_comprehend_20171127::EmulatedService::new(engine),
    );
    router
}

/// Which language Amazon Comprehend reads `text` as: the first element of its
/// `Languages` list, which "is sorted in descending order of the score (the
/// dominant language is always the first element in the array)".
async fn dominant_language(router: &MultiServiceRouter, case: &str, text: &str) -> String {
    let payload = Bytes::from(
        serde_json::to_vec(&json!({"Text": text})).expect("the request body serializes"),
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/comprehend/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .header("host", format!("comprehend.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("{COMPREHEND_TARGET_PREFIX}.DetectDominantLanguage"),
        )
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: DetectDominantLanguage must answer 200, got {status} {body}"
    );
    string_at(&body, "/Languages/0/LanguageCode")
}

/// The text one `TranslateText` call answers with, asserted to be a success that
/// echoes the pair it was asked for.
async fn answered_translation(
    router: &MultiServiceRouter,
    case: &str,
    text: &str,
    source: &str,
    target: &str,
) -> String {
    let body = json!({
        "Text": text,
        "SourceLanguageCode": source,
        "TargetLanguageCode": target,
    });
    let answered = location_ok(router, "TranslateText", &body, case).await;
    assert_eq!(
        string_at(&answered, "/TargetLanguageCode"),
        target,
        "case {case:?}: the answer echoes the target language, got {answered}"
    );
    string_at(&answered, "/TranslatedText")
}

/// RULE: the text a served translation answers with is written in the language
/// `TargetLanguageCode` names — not in the source language — which is what Amazon
/// Comprehend's own identification engine reads it as. Which language a text is
/// in cannot be asserted by writing the expected sentence down: that would pin
/// one rendering rather than the rule, so each row asks THAT service, in the same
/// emulator, which language the translation came back in.
///
/// The rows span what the rule generalises over: the target language, the
/// direction of the pair, the text itself, and the case and punctuation it is
/// written in.
#[tokio::test]
async fn a_translation_comes_back_in_the_language_it_was_asked_for() {
    struct Row {
        case: &'static str,
        text: &'static str,
        source: &'static str,
        target: &'static str,
    }

    let rows = [
        Row {
            case: "an OCR'd English page line into Spanish",
            text: "the harbor lights glow at night and the parcel arrives on the sixth of \
                   august",
            source: "en",
            target: "es",
        },
        Row {
            case: "a longer English sentence into Spanish",
            text: "The old farmer walked slowly across the green field to feed his hungry \
                   brown cows.",
            source: "en",
            target: "es",
        },
        Row {
            case: "the source language detected rather than declared",
            text: "the old bridge crosses a wide river near the village and the market is \
                   quiet in the morning",
            source: "auto",
            target: "es",
        },
        Row {
            case: "English into French",
            text: "The young teacher reads a new book in the small garden behind the old \
                   house every evening.",
            source: "en",
            target: "fr",
        },
        Row {
            case: "English into German",
            text: "The farmer brings bread and milk to the village market before the first \
                   train arrives.",
            source: "en",
            target: "de",
        },
        Row {
            case: "English into Italian",
            text: "The family eats fruit and bread in the kitchen while the rain falls on the \
                   quiet street.",
            source: "en",
            target: "it",
        },
        Row {
            case: "English into Portuguese",
            text: "The doctor and the student wait for the bus near the hospital on a cold \
                   winter morning.",
            source: "en",
            target: "pt",
        },
    ];

    let router = language_router();
    for row in &rows {
        let answer = answered_translation(&router, row.case, row.text, row.source, row.target).await;
        let read = dominant_language(&router, row.case, &answer).await;
        assert_eq!(
            read, row.target,
            "case {:?}: expected a translation read as {:?}, got {read:?}: {answer:?}",
            row.case, row.target
        );
        assert_ne!(
            answer.to_lowercase(),
            row.text.to_lowercase(),
            "case {:?}: the source text is not its own translation, got {answer:?}",
            row.case
        );
    }
}

/// RULE: a text written in the EVERYDAY VOCABULARY of ordinary prose — the trades a
/// town names, the premises each of them works in and what they work with — comes
/// back with every one of its words written in the target language, so Amazon
/// Comprehend reads the answer as that language and no word of the source stands in
/// it. A word of that vocabulary no entry of the lexicon accounts for in any form is a
/// word the translation can only write back as it arrived, which leaves the answer
/// part target language and part source and has it read as the source language.
///
/// The rows span what the rule generalises over: which trade the sentence names, the
/// target language, the length of the text and whether the source language is declared
/// or detected. Each row also asserts that the answer carries none of the content
/// words the English text was written with, which is what "written in the target
/// language" means word by word.
#[tokio::test]
async fn a_text_of_everyday_trades_comes_back_with_no_source_word_left() {
    struct Row {
        case: &'static str,
        text: &'static str,
        source: &'static str,
        target: &'static str,
        /// The words of the text whose rendering the answer must not write back in
        /// English.
        content: &'static [&'static str],
    }

    let rows = [
        Row {
            case: "a bakery line into Spanish",
            text: "the bakery sells fresh bread",
            source: "en",
            target: "es",
            content: &["bakery", "sells", "fresh", "bread"],
        },
        Row {
            case: "a trade the line names beside what it works with, into Spanish",
            text: "the baker heats the oven and weighs the flour for the dough",
            source: "en",
            target: "es",
            content: &["baker", "oven", "flour", "dough"],
        },
        Row {
            case: "another trade of the same class, into Spanish",
            text: "the butcher and the dairy open early near the old mill",
            source: "en",
            target: "es",
            content: &["butcher", "dairy", "mill"],
        },
        Row {
            case: "the source language detected rather than declared",
            text: "the laundry and the workshop stand behind the depot on the quiet street",
            source: "auto",
            target: "es",
            content: &["laundry", "workshop", "depot"],
        },
        Row {
            case: "the same class of words into French",
            text: "the pharmacy is near the cinema and the bakery in the small town",
            source: "en",
            target: "fr",
            content: &["pharmacy", "cinema", "bakery"],
        },
        Row {
            case: "a brewery line into Italian",
            text: "the brewery and the winery send their wine to the market every week",
            source: "en",
            target: "it",
            content: &["brewery", "winery", "wine", "market"],
        },
        Row {
            case: "a depot line into Portuguese",
            text: "the depot keeps the bread and the cheese for the baker",
            source: "en",
            target: "pt",
            content: &["depot", "bread", "cheese", "baker"],
        },
    ];

    let router = language_router();
    for row in &rows {
        let answer = answered_translation(&router, row.case, row.text, row.source, row.target).await;
        let read = dominant_language(&router, row.case, &answer).await;
        assert_eq!(
            read, row.target,
            "case {:?}: expected a translation read as {:?}, got {read:?}: {answer:?}",
            row.case, row.target
        );
        let lowered = answer.to_lowercase();
        for word in row.content {
            assert!(
                !lowered
                    .split(|character: char| !character.is_alphanumeric())
                    .any(|carried| carried == *word),
                "case {:?}: the source word {word:?} must be written in {:?}, got {answer:?}",
                row.case,
                row.target
            );
        }
    }
}

/// RULE: a text whose words a reader upstream recovered IMPERFECTLY is still
/// translated word by word, so the answer is read as the language
/// `TargetLanguageCode` names — a minority of tokens no lexicon accounts for
/// stands as it was written and does not move the language the answer is read
/// as. This is what an OCR -> translate -> detect chain observes: the text a page
/// reader hands `TranslateText` carries its own mis-readings.
///
/// The rows span what the rule generalises over: how many of the line's words
/// were mis-recognised and where they sit, how long the line is, which language
/// it is translated into, and whether the source language is declared or
/// detected.
#[tokio::test]
async fn an_imperfectly_read_line_is_still_answered_in_the_target_language() {
    struct Row {
        case: &'static str,
        text: &'static str,
        source: &'static str,
        target: &'static str,
    }

    let rows = [
        Row {
            case: "the page line as read, with no mis-recognised word",
            text: "the parcel arrives on the sixth of august",
            source: "auto",
            target: "es",
        },
        Row {
            case: "one mis-recognised word in the middle of the line",
            text: "the paroel arrives on the sixth of august",
            source: "auto",
            target: "es",
        },
        Row {
            case: "one mis-recognised word at the end of the line",
            text: "the parcel arrives on the sixth of augusb",
            source: "auto",
            target: "es",
        },
        Row {
            case: "two mis-recognised words of eight",
            text: "the paroel arrives on the sixth of augusb",
            source: "auto",
            target: "es",
        },
        Row {
            case: "a mis-recognised verb, which no lexicon entry accounts for",
            text: "the parcel arrlves on the sixth of august",
            source: "auto",
            target: "es",
        },
        Row {
            case: "a mis-recognised ordinal",
            text: "the parcel arrives on the slxth of august",
            source: "auto",
            target: "es",
        },
        Row {
            case: "a mis-recognised word with the source language declared",
            text: "the paroel arrives on the sixth of august",
            source: "en",
            target: "es",
        },
        Row {
            case: "a longer line carrying a mis-recognised word",
            text: "the harbor lights glow at night and the paroel arrives on the sixth of \
                   august",
            source: "auto",
            target: "es",
        },
        Row {
            case: "the same line into Portuguese",
            text: "the paroel arrives on the sixth of august",
            source: "auto",
            target: "pt",
        },
        Row {
            case: "the same line into Italian",
            text: "the paroel arrives on the sixth of august",
            source: "auto",
            target: "it",
        },
        Row {
            case: "the same line into French",
            text: "the paroel arrives on the sixth of august",
            source: "auto",
            target: "fr",
        },
    ];

    let router = language_router();
    for row in &rows {
        let answer = answered_translation(&router, row.case, row.text, row.source, row.target).await;
        let read = dominant_language(&router, row.case, &answer).await;
        assert_eq!(
            read, row.target,
            "case {:?}: expected a translation read as {:?}, got {read:?}: {answer:?}",
            row.case, row.target
        );
    }
}

/// RULE: the rule holds in both directions of a pair, so a text answered in the
/// target language is read back into English — and what comes back carries the
/// content words the English text was written with rather than the intermediate.
#[tokio::test]
async fn a_translation_read_back_recovers_the_english_it_was_made_from() {
    /// The content words a round trip must recover, each of which the lexicon
    /// holds for both legs.
    const CONTENT_WORDS: [&str; 4] = ["parcel", "arrives", "harbor", "night"];

    let english = "the parcel arrives at the harbor on a cold night";
    let router = language_router();
    for target in ["es", "fr", "it", "pt"] {
        let case = format!("en -> {target} -> en");
        let forward = answered_translation(&router, &case, english, "en", target).await;
        let back = answered_translation(&router, &case, &forward, target, "en").await;
        let back_lowered = back.to_lowercase();
        for word in CONTENT_WORDS {
            assert!(
                back_lowered.contains(word),
                "case {case:?}: the round trip must recover {word:?}, got {back:?} from \
                 {forward:?}"
            );
        }
        let read = dominant_language(&router, &case, &back).await;
        assert_eq!(
            read, "en",
            "case {case:?}: the back translation is read as English, got {read:?}: {back:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The customer managed key a terminology is kept under
// ---------------------------------------------------------------------------
//
// `ImportTerminology` takes an `EncryptionKey`, "the encryption key used to
// encrypt this object" (`smithy_query shape=EncryptionKey`), so these cases
// mount AWS KMS — where that key lives — and the object store — where the files
// sealed under it are kept — beside this service on ONE engine, exactly as the
// production router builds them. The key is created, disabled and re-enabled
// through KMS's own operations rather than assumed into being.

/// The `X-Amz-Target` prefix AWS KMS routes on (its service shape is
/// `TrentService`).
const KMS_TARGET_PREFIX: &str = "TrentService";

/// The header a read of an object reports its server-side encryption in
/// (`HeadObjectOutput$ServerSideEncryption`).
const SSE_HEADER: &str = "x-amz-server-side-encryption";

/// The header a read reports the KMS key an SSE-KMS object is sealed under in
/// (`HeadObjectOutput$SSEKMSKeyId`).
const SSE_KEY_HEADER: &str = "x-amz-server-side-encryption-aws-kms-key-id";

/// Server-side encryption with KMS keys, as `ServerSideEncryption` names it.
const SSE_KMS: &str = "aws:kms";

/// How long a poll keeps looking before it gives up. Generous on purpose: it
/// only bounds a wait that would otherwise never end, so neither a slow nor a
/// loaded host decides the outcome.
const GRANT_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks.
const GRANT_INTERVAL: Duration = Duration::from_millis(10);

/// This service, AWS KMS and the object store over ONE shared engine.
fn key_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.set_url_base(EndpointUrl::parse(LOCATION_URL_BASE).expect("a usable endpoint"));
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        engine,
    ));
    router
}

/// One AWS KMS call, answered with its status and body.
async fn kms_call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let payload = Bytes::from(serde_json::to_vec(body).expect("the request body serializes"));
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/kms/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .header("host", format!("kms.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{KMS_TARGET_PREFIX}.{operation}"))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One AWS KMS call that must succeed.
async fn kms_ok(router: &MultiServiceRouter, operation: &str, body: &Value, case: &str) -> Value {
    let (status, parsed) = kms_call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected kms:{operation} to answer 200, got {status} {parsed}"
    );
    parsed
}

/// A customer managed key of this account, as `(key id, key ARN)`.
async fn customer_key(router: &MultiServiceRouter, case: &str) -> (String, String) {
    let created = kms_ok(router, "CreateKey", &json!({}), case).await;
    (
        string_at(&created, "/KeyMetadata/KeyId"),
        string_at(&created, "/KeyMetadata/Arn"),
    )
}

/// The `KeyState` KMS reports for `key_id` right now.
async fn key_state(router: &MultiServiceRouter, case: &str, key_id: &str) -> String {
    let described = kms_ok(router, "DescribeKey", &json!({"KeyId": key_id}), case).await;
    string_at(&described, "/KeyMetadata/KeyState")
}

/// The grants KMS holds on `key_id` whose `SourceArn` constraint names
/// `resource_arn`.
async fn grants_for(
    router: &MultiServiceRouter,
    case: &str,
    key_id: &str,
    resource_arn: &str,
) -> Vec<Value> {
    let listed = kms_ok(router, "ListGrants", &json!({"KeyId": key_id}), case).await;
    listed["Grants"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|grant| string_at(grant, "/Constraints/SourceArn") == resource_arn)
        .collect()
}

/// Look again until the grants `key_id` holds for `resource_arn` satisfy
/// `settled`, and answer them then.
///
/// The CONDITION is waited for rather than a span of wall clock: the deadline is
/// generous and only bounds a wait that would never end.
async fn grants_until(
    router: &MultiServiceRouter,
    case: &str,
    key_id: &str,
    resource_arn: &str,
    expectation: &str,
    settled: impl Fn(&[Value]) -> bool,
) -> Vec<Value> {
    let since = std::time::Instant::now();
    loop {
        let found = grants_for(router, case, key_id, resource_arn).await;
        if settled(&found) {
            return found;
        }
        assert!(
            since.elapsed() < GRANT_DEADLINE,
            "case {case:?}: kms:ListGrants never reported {expectation} for {resource_arn}; it \
             last reported {found:?}"
        );
        tokio::time::sleep(GRANT_INTERVAL).await;
    }
}

/// What `HeadObject` reports about one object of the terminology bucket: the
/// status, the encryption algorithm and the key it is sealed under.
async fn head_encryption(
    router: &MultiServiceRouter,
    key: &str,
) -> (u16, Option<String>, Option<String>) {
    let bucket = location_bucket();
    let request = http::Request::builder()
        .method("HEAD")
        .uri(format!("https://s3.{REGION}.amazonaws.com/{bucket}/{key}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string)
    };
    (
        response.status().as_u16(),
        header(SSE_HEADER),
        header(SSE_KEY_HEADER),
    )
}

/// One row of the import-key table: what is done to the key before the import,
/// the `KeyState` KMS then reports it in, and whether the import goes through.
struct ImportKeyCase {
    name: &'static str,
    /// The KMS operations that move the key out of `Enabled`, in order.
    moves: &'static [&'static str],
    /// The `KeyState` KMS must report the key in once those moves are made —
    /// the values of that service's own `KeyState` enum
    /// (`smithy_query(query="shape",shape="KeyState",
    /// model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
    expected_state: &'static str,
}

/// The rows: every way a key of this account can be one KMS will not take a
/// grant on, which is what an import under it is judged by.
const IMPORT_KEY_CASES: &[ImportKeyCase] = &[
    ImportKeyCase {
        name: "a key its owner turned off",
        moves: &["DisableKey"],
        expected_state: "Disabled",
    },
    ImportKeyCase {
        name: "a key whose deletion is scheduled",
        moves: &["ScheduleKeyDeletion"],
        expected_state: "PendingDeletion",
    },
];

/// RULE: an import whose `EncryptionKey` names a key AWS KMS will not take a
/// grant on — a key in any state that admits no cryptographic use, and a key
/// this account does not hold — is refused with
/// `InvalidParameterValueException` naming that key, and no terminology is
/// created; the identical import under a key KMS does grant on is accepted.
///
/// The rows differ along WHY KMS refuses the grant, which is what the rule
/// generalises over rather than any one key state.
#[tokio::test]
async fn an_import_under_a_key_kms_will_not_grant_on_is_refused_and_creates_nothing() {
    let router = key_router();

    for (index, case) in IMPORT_KEY_CASES.iter().enumerate() {
        let name = case.name;
        let (key_id, key_arn) = customer_key(&router, name).await;
        for operation in case.moves {
            let body = if *operation == "ScheduleKeyDeletion" {
                json!({"KeyId": key_id, "PendingWindowInDays": 7})
            } else {
                json!({"KeyId": key_id})
            };
            kms_ok(&router, operation, &body, name).await;
        }
        let state = key_state(&router, name, &key_id).await;
        assert_eq!(
            state, case.expected_state,
            "case {name:?}: expected KMS to report the KeyState {:?}, got {state:?}",
            case.expected_state
        );

        let terminology = format!("unusable-key-{index}");
        let mut body = import_body(&terminology, EN_FR_CSV, "CSV", None);
        body["EncryptionKey"] = json!({"Type": "KMS", "Id": key_arn});
        let (status, refused) = call(&router, "ImportTerminology", &body).await;
        assert_eq!(
            status, 400,
            "case {name:?}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "InvalidParameterValueException",
            "case {name:?}: got {refused}"
        );
        assert_eq!(
            message(&refused),
            format!("Unable to create Grant for the KMS key {key_arn}"),
            "case {name:?}: got {refused}"
        );

        // Nothing was created: the read of the name the import asked for
        // answers as it does for a name no import ever stored.
        let (status, read) = call(&router, "GetTerminology", &json!({"Name": terminology})).await;
        assert_eq!(
            status, 400,
            "case {name:?}: expected the terminology not to exist, got {status} {read}"
        );
        assert_eq!(
            error_code(&read),
            "ResourceNotFoundException",
            "case {name:?}: got {read}"
        );
    }

    // The same refusal for a key identifier of the right form that names no key
    // of this account at all: there is no key to take a grant on either.
    let case = "a key this account does not hold";
    let absent_key =
        format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/1234abcd-12ab-34cd-56ef-1234567890ab");
    let mut body = import_body("absent-key-terms", EN_FR_CSV, "CSV", None);
    body["EncryptionKey"] = json!({"Type": "KMS", "Id": absent_key});
    let (status, refused) = call(&router, "ImportTerminology", &body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "InvalidParameterValueException",
        "case {case:?}: got {refused}"
    );
    assert_eq!(
        message(&refused),
        format!("Unable to create Grant for the KMS key {absent_key}"),
        "case {case:?}: got {refused}"
    );
    let (status, read) = call(
        &router,
        "GetTerminology",
        &json!({"Name": "absent-key-terms"}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the terminology not to exist, got {status} {read}"
    );
    assert_eq!(
        error_code(&read),
        "ResourceNotFoundException",
        "case {case:?}: got {read}"
    );

    // The control: the identical import under a key KMS does grant on goes
    // through and reports that key back.
    let case = "a key KMS takes a grant on";
    let (_, usable_arn) = customer_key(&router, case).await;
    let mut body = import_body("usable-key-terms", EN_FR_CSV, "CSV", None);
    body["EncryptionKey"] = json!({"Type": "KMS", "Id": usable_arn});
    let accepted = location_ok(&router, "ImportTerminology", &body, case).await;
    assert_eq!(
        accepted.pointer("/TerminologyProperties/EncryptionKey").cloned(),
        Some(json!({"Type": "KMS", "Id": usable_arn})),
        "case {case:?}: expected the import to report the key it was given, got {accepted}"
    );
}

/// RULE: a terminology imported under a customer managed key holds this
/// service's grant on that key while it exists — and every file the import
/// stored for it is sealed under that key — so deleting the resource retires
/// the grant again.
///
/// The files are asserted over every format a read of the resource may be
/// asked for, which is what the rule generalises over.
#[tokio::test]
async fn an_imported_terminologys_files_are_sealed_under_its_customer_key() {
    let case = "a terminology under a customer managed key";
    let router = key_router();
    let (key_id, key_arn) = customer_key(&router, case).await;

    let name = "sealed-terms";
    let mut body = import_body(name, EN_FR_CSV, "CSV", None);
    body["EncryptionKey"] = json!({"Type": "KMS", "Id": key_arn});
    let imported = location_ok(&router, "ImportTerminology", &body, case).await;
    let arn = string_at(&imported, "/TerminologyProperties/Arn");
    assert_eq!(
        arn,
        expected_arn(name, EN_FR_CSV),
        "case {case:?}: expected the resource's own ARN, got {imported}"
    );

    // The authorization the resource holds on the key is a real grant of KMS's,
    // confined to this resource.
    let held = grants_until(&router, case, &key_id, &arn, "one grant", |found| {
        found.len() == 1
    })
    .await;
    assert_eq!(
        string_at(&held[0], "/Constraints/SourceArn"),
        arn,
        "case {case:?}: expected the grant to be confined to the resource, got {held:?}"
    );

    // Every file the import stored for the resource is sealed under the key.
    for format in TERMINOLOGY_FORMATS {
        let object = format!("{name}/{name}.{}", format.to_lowercase());
        let (status, algorithm, sealed_with) = head_encryption(&router, &object).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HeadObject {object} to answer 200, got {status}"
        );
        assert_eq!(
            algorithm.as_deref(),
            Some(SSE_KMS),
            "case {case:?}: expected {object} to report {SSE_KMS:?}, got {algorithm:?}"
        );
        assert_eq!(
            sealed_with.as_deref(),
            Some(key_arn.as_str()),
            "case {case:?}: expected {object} to be sealed under {key_arn}, got {sealed_with:?}"
        );
    }

    // The resource is gone, so nothing of it holds permission on the key.
    location_ok(&router, "DeleteTerminology", &json!({"Name": name}), case).await;
    let left = grants_until(&router, case, &key_id, &arn, "no grant", <[Value]>::is_empty).await;
    assert!(
        left.is_empty(),
        "case {case:?}: expected the grant to be retired, got {left:?}"
    );
}
