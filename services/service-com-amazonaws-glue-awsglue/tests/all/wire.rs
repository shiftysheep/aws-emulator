// SPDX-License-Identifier: CC0-1.0

//! The wire harness every suite in this crate drives the emulator through.
//!
//! One copy, shared: a suite makes its calls the way a client does — `POST /` with
//! `X-Amz-Target: AWSGlue.<Operation>` and an `awsJson1_1` body — through the same
//! `MultiServiceRouter::dispatch` the production front door uses, so what a suite
//! asserts is HTTP behaviour and not a direct call into a handler.

use std::sync::Arc;

use serde_json::Value;
use service_com_amazonaws_glue_awsglue::state::CATALOG_RESOURCE_FORM_TYPE_ID;
use smithy_server_runtime::MultiServiceRouter;

/// This emulator's account id, which is also the default `CatalogId`.
pub const ACCOUNT_ID: &str = "000000000000";

/// The access key id every request here is signed with. The router routes on the
/// SigV4 credential scope's service field (`glue`), so this one header is what gets a
/// request to this service. It is a credential id, NOT a principal: the catalog never
/// renders it into an ARN (see [`CALLER_PRINCIPAL`]).
pub const AKID: &str = "AKIDGLUETEST";

/// The principal ARN every request here speaks for: the emulator's single long-term
/// identity, the one `sts:GetCallerIdentity` reports (`arn:aws:iam::<account>:user/
/// emulator`). This is what the catalog records in `Table$CreatedBy`.
pub const CALLER_PRINCIPAL: &str = "arn:aws:iam::000000000000:user/emulator";

/// The `__type` discriminator the Data Catalog writes onto a nested
/// `PrincipalPermissions` it returns: the structure's own Smithy shape name.
///
/// Source: the `__type` member of `com.amazonaws.glue#PrincipalPermissions` in this
/// crate's Smithy model (`smithy_query shape=PrincipalPermissions`), whose documentation
/// states the value is the structure's own shape name. Declared once here so every suite
/// that asserts the tag reads the same spelling.
pub const PRINCIPAL_PERMISSIONS_TAG: &str = "PrincipalPermissions";

/// The same discriminator on a nested `ErrorDetail`. Source: the `__type` member of
/// `com.amazonaws.glue#ErrorDetail` (`smithy_query shape=ErrorDetail`).
pub const ERROR_DETAIL_TAG: &str = "ErrorDetail";

/// A SigV4 `Authorization` header scoped to `glue`: the routing signal the router
/// reads first. Authentication is off on the test router, so the signature is not
/// verified — only the scope is read, including the Region field below, which is what
/// the service reads a request's Region from.
fn authorization_in(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={AKID}/20260101/{region}/glue/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// The Region every call made through [`call`] is served in.
pub const REGION: &str = "us-east-1";

/// An emulator with only this service mounted, on one shared engine, with request
/// authentication off (the test sends no real signature).
pub fn emulator() -> MultiServiceRouter {
    emulator_on(Arc::new(engine::InMemoryEngine::new()))
}

/// The same, on an engine the caller holds — so a test can seed the store directly
/// instead of driving thousands of requests to reach a capacity ceiling.
pub fn emulator_on(engine: Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        engine,
    ));
    router
}

/// An Amazon S3 client over this emulator's own in-process callback: the seam every Glue
/// reading of a table's data takes, so what a suite stages through this client is what the
/// run under test reads.
///
/// ONE copy, shared by every suite that stages the objects behind a table — the column
/// statistics computation, the crawl, a job script and the data quality evaluation — so the
/// client the suites stage through cannot drift from the one the service reads through. The
/// router must have Amazon S3 mounted on the same engine as Glue for it to reach anything.
pub fn s3_client(router: &MultiServiceRouter) -> aws_sdk_s3::Client {
    let callback = smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
    let config = aws_sdk_s3::Config::builder()
        .behavior_version(aws_sdk_s3::config::BehaviorVersion::latest())
        .region(aws_sdk_s3::config::Region::new(REGION))
        .endpoint_url(format!("https://s3.{REGION}.amazonaws.com"))
        // The in-process transport routes on the request's own path, and a virtual-host
        // bucket name is not a host this emulator resolves.
        .force_path_style(true)
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(aws_sdk_s3::config::retry::RetryConfig::disabled())
        .timeout_config(aws_sdk_s3::config::timeout::TimeoutConfig::disabled())
        .identity_cache(aws_sdk_s3::config::IdentityCache::no_cache())
        .stalled_stream_protection(aws_sdk_s3::config::StalledStreamProtectionConfig::disabled())
        .build();
    aws_sdk_s3::Client::from_conf(config)
}

/// Make one awsJson1_1 call and return its HTTP status and parsed body.
pub async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    call_in_region(router, REGION, operation, body).await
}

/// The same, through another Region's endpoint: only the credential scope's Region
/// changes, which is the Region the service serves the request in.
pub async fn call_in_region(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let (status, _headers, parsed) = call_reported(router, region, operation, body).await;
    (status, parsed)
}

/// The same ONE request builder, answering the response's HEADERS beside its status and
/// body — for a suite that asserts something a response reports in a header rather than in
/// its document, as the request a response names itself with is
/// (`tests/all/response_request_id.rs`).
pub async fn call_reported(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, smithy_server_runtime::http::HeaderMap, Value) {
    let response = router.dispatch(request_for(region, operation, body)).await;
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, headers, parsed)
}

/// The same ONE request builder, answering the response body as the TEXT the service
/// serialised it as, beside its status — for a suite whose subject is the wire FORM a value
/// is carried in rather than the value a JSON parser reads back from it, as the resolution a
/// timestamp is carried at is (`tests/all/timestamp_wire_resolution.rs`): a parse into a
/// float loses exactly the digits such a suite is about.
pub async fn call_text(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, String) {
    let response = router
        .dispatch(request_for(REGION, operation, body))
        .await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    (status, text)
}

/// The ONE request every call in this crate's suites is made with: `POST /` carrying the
/// operation in `X-Amz-Target` and the body as `awsJson1_1`, signed into `region`'s scope.
fn request_for(
    region: &str,
    operation: &str,
    body: &Value,
) -> smithy_server_runtime::http::Request<bytes::Bytes> {
    smithy_server_runtime::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSGlue.{operation}"))
        .header("authorization", authorization_in(region))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request")
}

/// Make one call that must succeed, and return its body.
pub async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must answer 200, got {status} with body {parsed}"
    );
    parsed
}

/// Register one usage profile, with the smallest `Configuration` `CreateUsageProfile` admits
/// and the `Description` the caller names, if any.
///
/// The job section defaults the worker type beside the worker count, because the two together
/// are a job's capacity and the service refuses a job configuration that defaults one of them
/// alone (`crate::usage_profile_job_worker_defaults`).
///
/// One copy, shared: every suite that reads usage profiles back stages them the same way, so
/// the request shape the create is driven with is maintained in one place.
pub async fn given_usage_profile(
    router: &MultiServiceRouter,
    name: &str,
    description: Option<&str>,
) {
    let mut body = serde_json::json!({
        "Name": name,
        "Configuration": {
            "JobConfiguration": {
                "numberOfWorkers": { "DefaultValue": "5", "MinValue": "1", "MaxValue": "10" },
                "workerType": { "DefaultValue": "G.1X" },
            },
        },
    });
    if let Some(description) = description {
        body["Description"] = serde_json::json!(description);
    }
    ok(router, "CreateUsageProfile", &body).await;
}

/// Percent-encode one `application/x-www-form-urlencoded` component, leaving only RFC 3986's
/// unreserved characters (`ALPHA / DIGIT / "-" / "." / "_" / "~"`) literal — so a policy
/// document's braces and quotes survive the trip. Byte-wise, which is what the UTF-8 form
/// encoding an AWS SDK sends does.
///
/// ONE copy, shared: several suites here call a service over its awsQuery wire (IAM's roles and
/// policies, CloudFormation's stacks, Lake Formation's grants), and a suite that writes its own
/// encoder drifts from the others and adds a second copy of it to the binary this crate links.
pub fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The inner text of the first `<name>…</name>` element of an awsQuery answer, or `None` where
/// the answer carries no such element.
///
/// ONE copy, shared, for the same reason [`form_encode`] is.
pub fn opt_element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// [`opt_element`] where the element must be there; panics quoting the whole answer.
pub fn element(body: &str, name: &str) -> String {
    opt_element(body, name).unwrap_or_else(|| panic!("no <{name}> element in {body}"))
}

/// Each `<member>` block of an awsQuery answer's LIST, in document order.
///
/// The serializer writes the FIRST member of a list with the service's namespace attribute
/// (`<member xmlns="…">`) and the rest bare, so a block starts after its tag's own closing
/// bracket and ends at its closing tag. The lists read through this carry no member inside a
/// member.
pub fn members_of(xml: &str) -> Vec<&str> {
    xml.split("<member")
        .skip(1)
        .filter_map(|block| block.split_once('>'))
        .filter_map(|(_, body)| body.split("</member>").next())
        .collect()
}

/// Make every CloudFormation stack transition this store owes due NOW, then let a read
/// materialise them.
///
/// Call it once per transition the case is waiting on: a failed create owes its own conclusion
/// and then the rollback that conclusion makes due. ONE copy, shared by every suite here that
/// deploys a stack, so none of them drives the stack clock differently.
pub async fn settle_the_stacks(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
) {
    {
        let state = engine.state::<service_com_amazonaws_cloudformation_cloudformation::state::ComAmazonawsCloudformationCloudformationState>();
        let mut held = state.lock();
        let due = std::time::SystemTime::now() - std::time::Duration::from_secs(1);
        for stack in &mut held.stacks {
            if let Some(pending) = stack.pending.as_mut() {
                pending.due_at = due;
            }
        }
    }
    // Every operation settles the store first, so any read materialises what is now due.
    let request = smithy_server_runtime::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization_in(REGION).replace("/glue/", "/cloudformation/"))
        .body(bytes::Bytes::from_static(
            b"Action=ListStacks&Version=2010-05-15",
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: the settling read must succeed, got {status} with body {body}"
    );
}

/// The awsJson error code of a failure body (`__type`), which may carry a namespace.
pub fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .to_string()
}

/// The `Message` member of a failure body, which carries the refusal's wording.
pub fn error_message(body: &Value) -> String {
    body.get("Message")
        .and_then(Value::as_str)
        .unwrap_or("<no Message>")
        .to_string()
}

/// The refusal BODY the business-metadata catalog behind this API's front end writes for
/// `sentence`: the JSON document `{"Message":"<sentence>"}`, which is what the modelled
/// `Message` of most of that surface's operations carries ([`catalog_refusal_message`] holds
/// that per-operation reading, [`error_message`] reads that member) for every refusal of a
/// glossary, a glossary term, a metadata form type, an asset or an asset type.
///
/// One copy, shared: every suite that reads one of those refusals expects the same form.
pub fn catalog_refusal_document(sentence: &str) -> String {
    serde_json::json!({ "Message": sentence }).to_string()
}

/// What the front end carries out in the lowercase `message` member for a refusal of that
/// catalog ([`constraint_message`] reads that member): the SENTENCE that refusal states, and
/// the catalog's document stating nothing, `{}`, for a refusal whose class is the whole
/// statement and which states no sentence at all.
///
/// One copy, shared: every suite that reads what a client is told about one of those refusals
/// expects the same form.
pub fn carried_catalog_answer(sentence: Option<&str>) -> String {
    match sentence {
        Some(sentence) => sentence.to_string(),
        None => serde_json::json!({}).to_string(),
    }
}

/// The operations of the business-metadata surface whose refusal carries its SENTENCE in the
/// modelled `Message` with nothing wrapping it, where every other operation of that surface
/// carries the catalog's own refusal document around it ([`catalog_refusal_document`]).
///
/// RECORDED, per operation: which front end answers for an operation is a property of the
/// operation and cannot be read off the model, every operation of this surface declaring the
/// same error shapes. The recordings behind it are `UpdateGlossary`'s and
/// `UpdateGlossaryTerm`'s refusal of an identifier that resolves to nothing and
/// `DisassociateGlossaryTerms`' refusal of an asset that does not exist, each of which carries
/// `$.Message` as the sentence alone.
pub const CATALOG_SENTENCE_OPERATIONS: [&str; 3] = [
    "DisassociateGlossaryTerms",
    "UpdateGlossary",
    "UpdateGlossaryTerm",
];

/// The whole value the modelled `Message` of a refusal of `operation` about an ENTITY carries:
/// the sentence alone for [`CATALOG_SENTENCE_OPERATIONS`], and the catalog's own refusal
/// document around it for every other operation of that surface.
///
/// One copy, shared: every suite that reads one of those refusals expects the same form for the
/// same operation.
pub fn catalog_refusal_message(operation: &str, sentence: &str) -> String {
    if CATALOG_SENTENCE_OPERATIONS.contains(&operation) {
        sentence.to_string()
    } else {
        catalog_refusal_document(sentence)
    }
}

/// The wording of a CONSTRAINT refusal, which the awsJson protocols carry in the error
/// shape's lowercase `message` member — the member the boundary validator's own refusals
/// and every refusal stated in AWS's validation wording come back in, where a MODELLED Glue
/// error carries its `Message` ([`error_message`]).
///
/// One copy, shared: every suite that reads a constraint refusal's wording reads the same
/// member.
pub fn constraint_message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// The `Id` a READ of the business-catalog asset type defined under `name` reports: the
/// catalog-qualified form `glue_<accountId>::<name>`, where the record's own identity is the
/// bare `name`.
///
/// One copy, shared: every suite that reads an asset type back expects the same form, and
/// both forms address the record.
pub fn qualified_asset_type_id(name: &str) -> String {
    format!("glue_{ACCOUNT_ID}::{name}")
}

/// Whether a refusal body states NOTHING about the request in the member the model declares
/// for it: it carries no modelled `Message` at all, so the error CLASS is the whole refusal
/// — and what the business-metadata front end then carries out for it is the document stating
/// nothing ([`carried_catalog_answer`] with no sentence;
/// `crate::metadata_front_door_refusal_documents` pins that rule, and [`constraint_message`]
/// and [`error_message`] read the two members a wording can arrive in).
///
/// One copy, shared: the attachment delete answers a name the asset holds nothing under that
/// way, and a suite that drives that refusal asserts the same thing.
pub fn states_no_message(body: &Value) -> bool {
    body.get("Message").is_none()
        && body.get("message").and_then(Value::as_str) == Some(carried_catalog_answer(None).as_str())
}

/// The `Message` the metadata-form surface refuses a write whose form type this account has
/// not registered with: the type it could not resolve, addressed as a form type OF this
/// account's catalog, and the statement that no such type is registered.
///
/// One copy, shared by every suite that drives that refusal, so none of them can disagree
/// about how the one refusal is worded. `identifier` is the form type the request named.
pub fn expected_unknown_form_type(identifier: &str) -> String {
    format!("Unknown form type: Type Form#glue_{ACCOUNT_ID}#{identifier} is not registered")
}

/// The `Message` this surface refuses a `PutAsset` that names its asset type under NEITHER of
/// the member names the request is published under: the member the model names the asset type
/// by, then what is asked of it.
///
/// "The identifier of the asset type for the asset. This field is required."
/// (`PutAssetRequest$AssetTypeIdentifier`) — the member carries no `@required` trait, so the
/// request-boundary walk admits a body without it and this surface states the requirement its
/// documentation declares, worded like the other required-member refusals of the surface.
///
/// One copy, shared, and stated HERE rather than read back off the handler, so a change to the
/// handler's wording is caught by the suite that asserts it
/// (`crate::published_request_member_names`).
pub const ASSET_TYPE_IDENTIFIER_REQUIRED: &str = "AssetTypeIdentifier is required";

/// The `PutAsset`/`PutAttachment` body for a row written in the spelling a READ of the asset
/// reports: the asset type under `AssetTypeId` and each form's form type under `FormTypeId`.
///
/// The WRITE takes the same two values under the names its own input shapes give them —
/// `PutAssetRequest$AssetTypeIdentifier`, `AssetFormInput$FormTypeIdentifier` and
/// `PutAttachmentRequest$FormTypeIdentifier` — while every read reports them as
/// `AssetTypeId` and `AssetFormEntry$FormTypeId`
/// (`smithy_query(query="shape", shape="AssetFormInput,AssetFormEntry")`). A suite writes one
/// row and asserts the read against it, so this is the ONE place the request's own spelling
/// is put on it; a member the row already states in the request's spelling is left alone.
pub fn written_as_reported(row: &Value) -> Value {
    let Value::Object(members) = row else {
        return row.clone();
    };
    let mut request = serde_json::Map::new();
    for (key, value) in members {
        match key.as_str() {
            "AssetTypeId" => {
                request.insert("AssetTypeIdentifier".to_string(), value.clone());
            }
            "FormTypeId" => {
                request.insert("FormTypeIdentifier".to_string(), value.clone());
            }
            "Forms" => {
                request.insert("Forms".to_string(), forms_written_as_reported(value));
            }
            other => {
                request.insert(other.to_string(), value.clone());
            }
        }
    }
    Value::Object(request)
}

/// The `Forms` map of such a row, with every entry's `FormTypeId` put under the name the
/// input shape gives it ([`written_as_reported`]).
fn forms_written_as_reported(forms: &Value) -> Value {
    let Value::Object(entries) = forms else {
        return forms.clone();
    };
    let mut written = serde_json::Map::new();
    for (form_name, entry) in entries {
        written.insert(form_name.clone(), written_as_reported(entry));
    }
    Value::Object(written)
}

/// Assert that `form` is the catalog's OWN form on the asset `read` reports: it names the
/// catalog's own form type and carries, as its content, the catalog's resource document for
/// that asset — the `Name` and, when the asset has one, the `Description` the SAME read
/// reports.
///
/// One copy, shared: every suite that reads an asset back sees that form beside the forms
/// the asset's own puts stored, and what each of them checks is that the document agrees
/// with the record the same read reports. The exact TEXT of the document, member order
/// included, is pinned by `tests/all/asset_attachments.rs`.
pub fn assert_catalog_form(case: &str, read: &Value, form: Option<&Value>) {
    let form = form.unwrap_or_else(|| {
        panic!("case {case}: every read of an asset must report the catalog's own form, got {read}")
    });
    assert_eq!(
        form.get("FormTypeId").and_then(Value::as_str),
        Some(CATALOG_RESOURCE_FORM_TYPE_ID),
        "case {case}: the catalog's own form must name the catalog's own form type, got {form}"
    );

    let content = form
        .get("Content")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case}: the catalog's own form must carry its document, got {form}"));
    let document: Value = serde_json::from_str(content).unwrap_or_else(|error| {
        panic!("case {case}: the document must be JSON, got {content:?} ({error})")
    });

    let mut expected = serde_json::Map::new();
    expected.insert(
        "name".to_string(),
        read.get("Name")
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: the read must report the asset's Name, got {read}")),
    );
    if let Some(description) = read.get("Description") {
        expected.insert("description".to_string(), description.clone());
    }
    assert_eq!(
        document,
        Value::Object(expected),
        "case {case}: the catalog's own form must carry the asset's resource document, got \
         {content:?} for {read}"
    );
}

/// The names in a `GetTables` `TableList`, in the order the service returned them.
///
/// One copy, shared: every suite that pages over tables reads the list the same way.
pub fn table_names(page: &Value) -> Vec<String> {
    page["TableList"]
        .as_array()
        .expect("TableList is a list")
        .iter()
        .map(|table| {
            table["Name"]
                .as_str()
                .expect("Table.Name is a string")
                .to_string()
        })
        .collect()
}

/// The strings of a top-level list member of a response body, which must be present even
/// when it is empty.
///
/// One copy, shared: every suite that reads a flat list of names off an answer — the
/// `*NotFound` list of a batch reader, say — reads it the same way.
pub fn string_list(body: &Value, member: &str) -> Vec<String> {
    body.get(member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the answer must report {member}, got {body}"))
        .iter()
        .map(|name| {
            name.as_str()
                .unwrap_or_else(|| panic!("{member} holds strings, got {name}"))
                .to_string()
        })
        .collect()
}

/// The `Name` of every element of a top-level list member, in the order the service
/// returned them.
///
/// One copy, shared: every suite that reads the names off a list of resource projections
/// (`Triggers`, `Jobs`, `Crawlers`) reads them the same way.
pub fn names_in(body: &Value, member: &str) -> Vec<String> {
    body.get(member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the answer must report a {member} list, got {body}"))
        .iter()
        .map(|element| {
            element
                .get("Name")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("every element of {member} carries a Name, got {element}"))
                .to_string()
        })
        .collect()
}

/// Assert that every member of `sent` reappears, unchanged, on `got`. Recurses into
/// nested structures AND into the elements of a nested list, so a member the server
/// fills with its own default (an absent `Compressed`, say) or ADDS to a nested
/// structure (the `__type` tag the catalog writes onto a nested `PrincipalPermissions`)
/// is not read as a mismatch: the rule under test is that what the client sent comes
/// back, not that the server adds nothing.
///
/// A `null` expectation means the member carries no value: awsJson omits an absent
/// member, so absent or explicitly null both satisfy it.
pub fn assert_echoed(case: &str, sent: &Value, got: &Value) {
    match sent {
        Value::Null => assert!(
            got.is_null(),
            "case {case}: expected no value, got {got}"
        ),
        Value::Object(members) => {
            for (member, value) in members {
                let Some(actual) = got.get(member) else {
                    if value.is_null() {
                        continue;
                    }
                    if value.is_object() || value.is_array() {
                        panic!("case {case}: member {member} is absent from the response {got}");
                    }
                    panic!(
                        "case {case}: member {member} must round-trip; expected {value}, got \
                         nothing in {got}"
                    );
                };
                assert_echoed(case, value, actual);
            }
        }
        Value::Array(items) => {
            let actual = got.as_array().unwrap_or_else(|| {
                panic!("case {case}: expected a list to round-trip as a list, got {got}")
            });
            assert_eq!(
                items.len(),
                actual.len(),
                "case {case}: a list must round-trip element for element; expected {sent}, got \
                 {got}"
            );
            for (element, actual) in items.iter().zip(actual.iter()) {
                assert_echoed(case, element, actual);
            }
        }
        _ => assert_eq!(
            got, sent,
            "case {case}: a scalar must round-trip; expected {sent}, got {got}"
        ),
    }
}
