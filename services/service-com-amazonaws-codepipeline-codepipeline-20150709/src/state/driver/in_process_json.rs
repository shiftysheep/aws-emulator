// SPDX-License-Identifier: CC0-1.0

//! ONE awsJson call this service puts to another emulated service, over the framework's
//! in-process callback.
//!
//! # Why the request is rendered here
//!
//! A service that calls another emulated service is a CALLER like any other: it addresses
//! the endpoint of the Region it signs for ([`super::super::in_process_endpoint`]), carries
//! the signature this emulator's own verifier expects (the workspace's one in-process
//! signer, [`::service_common::in_process_sigv4`]) and reads the answer that service
//! rendered. Those three are all an awsJson hop needs, and they are the same for every one
//! of them — so the driver's hops are made through this one helper rather than by linking a
//! generated client per service into every binary this crate is part of, which is compiled
//! code every binary pays for whether or not it ever makes the call.
//!
//! The error SHAPE a refusal names is read through this workspace's one reading of a JSON
//! failure ([`::service_common::error_type_locator`]), so a refusal of such a hop is told
//! apart exactly as every other service tells one apart.

use ::serde_json::Value;

/// The wire a service's awsJson front door speaks: what a request signs under, the
/// `X-Amz-Target` prefix it binds its operations under, and the media type it carries.
///
/// Each value is the addressed service's own, from its model (`sigv4Name`, the service
/// shape's name and the protocol it declares), so a hop cannot be addressed at one service
/// and worded for another.
#[derive(Debug, Clone, Copy)]
pub(super) struct JsonPlane {
    /// The SigV4 signing name, which is also the endpoint prefix this emulator addresses.
    pub signing_name: &'static str,
    /// The `X-Amz-Target` prefix: the service shape's own name.
    pub target_prefix: &'static str,
    /// The media type the protocol carries (`application/x-amz-json-1.0` or `1.1`).
    pub content_type: &'static str,
}

/// What one such call ANSWERED: the status, the error shape a refusal named, and the
/// document itself.
#[derive(Debug)]
pub(super) struct Answered {
    /// The HTTP status the answer carried.
    pub status: u16,
    /// The error SHAPE a refusal named, as the workspace's one reading of a JSON failure
    /// resolves it.
    pub shape: Option<String>,
    /// The answer's own document.
    pub document: Value,
}

/// The member a JSON error envelope carries its sentence in.
const ERROR_MESSAGE_MEMBER: &str = "message";

impl Answered {
    /// What the answer says about a call it REFUSED — the error's own CODE and MESSAGE, the
    /// two facts the answering service published about it — and `None` for one it served.
    ///
    /// The same two facts [`super::service_error_detail`] states for a refusal a generated
    /// client held, worded the same way, so an action reports a refusal of one of these
    /// hops exactly as it reports every other service's.
    pub fn refusal(&self) -> Option<String> {
        if (200..300).contains(&self.status) {
            return None;
        }
        let message = self
            .document
            .get(ERROR_MESSAGE_MEMBER)
            .and_then(Value::as_str)
            .map(str::to_string);
        Some(match (self.shape.clone(), message) {
            (Some(code), Some(message)) => format!("{code}: {message}"),
            (Some(code), None) => code,
            (None, Some(message)) => message,
            // An answer that published neither states which status it was answered under,
            // and nothing of this emulator's own call (see [`super::service_error_detail`]).
            (None, None) => format!("the call was answered {}", self.status),
        })
    }

    /// One STRING member of the answered document, or `None` where the answer carries none.
    pub fn member(&self, name: &str) -> Option<String> {
        self.document
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// Put `operation` of `plane` in `region`, with `asked` as its request document, and answer
/// what the addressed service answered.
///
/// `Err` carries why the call could not be PUT at all — a fact about this process rather
/// than an answer from that service — for the caller to report as its action's failure.
pub(super) async fn call(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    plane: JsonPlane,
    operation: &str,
    asked: &Value,
) -> Result<Answered, String> {
    use ::aws_smithy_runtime_api::client::http::HttpConnector as _;

    // The endpoint of the Region the call is signed for, and the authority it addresses:
    // one reading of both ([`super::super::in_process_endpoint`]), so a call cannot be
    // addressed at one Region's endpoint while signing under another's scope.
    let endpoint = crate::state::in_process_endpoint(plane.signing_name, region);
    let host = endpoint.trim_start_matches("https://").to_string();
    let mut request = ::http::Request::builder()
        .method("POST")
        .uri(format!("{endpoint}/"))
        .header("host", &host)
        .header("content-type", plane.content_type)
        .header(
            "x-amz-target",
            format!("{}.{operation}", plane.target_prefix),
        )
        .body(asked.to_string().into_bytes())
        .map_err(|error| format!("the call could not be built ({error})"))?;
    // The emulator verifies every request signature, so this call carries one too: the
    // credential the framework hands this service, signed through the workspace's one
    // in-process signer, under the signing name the addressed plane authenticates.
    ::service_common::in_process_sigv4::sign_callback_request(
        &mut request,
        plane.signing_name,
        region,
        callback,
    )
    .await
    .map_err(|error| format!("the call could not be signed ({error})"))?;
    let (parts, payload) = request.into_parts();
    let signed = ::http::Request::from_parts(
        parts,
        ::aws_smithy_types::body::SdkBody::from(::bytes::Bytes::from(payload)),
    );
    let request = ::aws_smithy_runtime_api::http::Request::try_from(signed)
        .map_err(|error| format!("the call could not be addressed ({error})"))?;
    let connector = callback.http_connector();
    let answer = connector
        .call(request)
        .await
        .map_err(|error| format!("the call could not be dispatched ({error})"))?;
    let status = answer.status().as_u16();
    let shape = ::service_common::error_type_locator::answered_error_shape(&answer);
    let document = answer
        .body()
        .bytes()
        .and_then(|bytes| ::serde_json::from_slice::<Value>(bytes).ok())
        .unwrap_or(Value::Null);
    Ok(Answered {
        status,
        shape,
        document,
    })
}
