// SPDX-License-Identifier: CC0-1.0

//! The ONE in-process call an emulated service INGESTS an asset property value to IoT SiteWise
//! with, so no two services put that hop together differently — the sibling of
//! [`crate::cloudwatch_client`] and [`crate::kinesis_client`] for an asset property's time
//! series.
//!
//! A service that writes a data point onto an asset property on another principal's behalf — the
//! AWS IoT rules engine's `iotSiteWise` topic-rule action, which performs its write as the role
//! the action names — reaches IoT SiteWise the way any emulated service reaches another: a
//! signed request put over the emulator's own in-process transport, through the operation
//! callback ([`smithy_server_runtime::OperationContext::callback`]). The transport is what makes
//! the call in-process: no socket is opened, no name is resolved, and nothing outside this
//! process is reachable from it. The host below is addressing for that transport, not a host this
//! process connects to, and it is built from the Region alone — so a Region a request carries
//! selects an endpoint of THIS emulator and can never be an address.
//!
//! The call is `BatchPutAssetPropertyValue`, which the IoT SiteWise model binds to
//! `POST /properties` on its DATA endpoint, and the answer is read as that operation's own:
//! `errorEntries`, "a list of the errors (if any) associated with the batch put request", each
//! keyed by the `entryId` of the entry that failed. So the caller learns which of its entries
//! landed and which IoT SiteWise refused, in IoT SiteWise's own words — including the per-entry
//! authorization that service takes over the principal the call is SIGNED as, which is why this
//! hop takes a credential rather than always presenting the emulator's own.

use ::aws_smithy_runtime_api::client::http::HttpConnector;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::EmbeddedEmulator;

/// The signing name IoT SiteWise authenticates its requests under, which is also the first label
/// of the host they are addressed to.
pub const IOTSITEWISE: &str = "iotsitewise";

/// The host prefix the IoT SiteWise model binds its DATA endpoint to — the plane that reads and
/// writes the time series an asset's properties publish.
const DATA_ENDPOINT_PREFIX: &str = "data.";

/// The path the model binds `BatchPutAssetPropertyValue` to (`POST /properties`).
const PROPERTIES_PATH: &str = "/properties";

const APPLICATION_JSON: &str = "application/json";

/// The header a temporary credential's session token travels in, as AWS serves one.
const SESSION_TOKEN_HEADER: &str = "x-amz-security-token";

/// The credential one call presents: the access key id and the secret of a session the calling
/// service minted, or the emulator's own where the call is the service's own.
///
/// Held as borrowed text for the ONE call it signs: nothing here keeps a secret, writes one to a
/// file or a log, or puts one anywhere but that request's `Authorization`.
#[derive(Clone, Copy)]
pub struct CallCredential<'a> {
    /// The access key id the request is signed under, which is what the serving service resolves
    /// the calling principal from.
    pub access_key_id: &'a str,
    /// Its secret, used for the signature and nothing else.
    pub secret_access_key: &'a str,
    /// The session token a TEMPORARY credential is served only with, which travels in the
    /// `x-amz-security-token` header exactly as AWS serves one; `None` for a long-term
    /// credential, which needs none.
    pub session_token: Option<&'a str>,
}

/// Prints the access key id, which names the credential, and never its secret.
impl ::std::fmt::Debug for CallCredential<'_> {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("CallCredential")
            .field("access_key_id", &self.access_key_id)
            .finish_non_exhaustive()
    }
}

/// ONE entry IoT SiteWise refused, as `BatchPutAssetPropertyValueResponse$errorEntries` reports
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedEntry {
    /// "The ID of the failed entry" — the `entryId` the caller gave it.
    pub entry_id: String,
    /// The `BatchPutAssetPropertyValueErrorCode` the entry was refused under.
    pub error_code: String,
    /// IoT SiteWise's own sentence for that refusal.
    pub error_message: String,
}

/// Ingest `entries` with `BatchPutAssetPropertyValue`, signed as `credential` where one is given
/// and with the emulator's own credential otherwise.
///
/// `entries` are the operation's own `PutAssetPropertyValueEntry` documents, as the caller
/// rendered them; they travel as the request's `entries` and nothing of them is read here. The
/// caller holds them to the bounds that operation states (at most ten entries per request).
///
/// `Ok` carries the entries IoT SiteWise REFUSED, empty when every entry landed. `Err` is a call
/// that could not be made or that IoT SiteWise refused WHOLE — the request could not be built or
/// signed, the transport did not answer, or the answer was a failure — worded by whatever refused
/// it, never by a sentence invented here.
pub async fn batch_put_asset_property_value(
    callback: &EmbeddedEmulator,
    region: &str,
    credential: Option<CallCredential<'_>>,
    entries: &[::serde_json::Value],
) -> Result<Vec<RefusedEntry>, String> {
    // The Region lands in an authority, so it is held to the Region-label form — the same
    // reading every other in-process hop of this crate holds it to.
    let region = crate::arn::region_label(region).ok_or(NOT_A_REGION)?;
    let host = format!("{DATA_ENDPOINT_PREFIX}{IOTSITEWISE}.{region}.amazonaws.com");
    let body = ::serde_json::json!({ "entries": entries }).to_string().into_bytes();
    let mut builder = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}{PROPERTIES_PATH}"))
        .header("host", &host)
        .header("content-type", APPLICATION_JSON)
        .header("accept", APPLICATION_JSON);
    // A temporary credential is served only with its own session token, so the request carries it
    // where the caller holds one — set BEFORE the signature, which is computed over it.
    if let Some(token) = credential.and_then(|credential| credential.session_token) {
        builder = builder.header(SESSION_TOKEN_HEADER, token);
    }
    let mut request = builder.body(body).map_err(|error| error.to_string())?;
    // The emulator verifies every request signature, so this call carries one too, through the
    // tree's one in-process signer: as the session the caller holds, where the write is made for
    // another principal, and as the credential the framework hands this handler otherwise.
    match credential {
        Some(credential) => {
            crate::in_process_sigv4::sign_in_process_request_as(
                &mut request,
                IOTSITEWISE,
                region,
                credential.access_key_id,
                credential.secret_access_key,
            )
            .await?
        }
        None => {
            crate::in_process_sigv4::sign_callback_request(
                &mut request,
                IOTSITEWISE,
                region,
                callback,
            )
            .await?
        }
    }
    let (parts, body) = request.into_parts();
    let request = ::http::Request::from_parts(parts, SdkBody::from(::bytes::Bytes::from(body)));
    let request = ::aws_smithy_runtime_api::http::Request::try_from(request)
        .map_err(|error| error.to_string())?;
    let connector = callback.http_connector();
    let answer = HttpConnector::call(&connector, request)
        .await
        .map_err(|error| error.to_string())?;
    let status = answer.status().as_u16();
    let answered: ::serde_json::Value = answer
        .body()
        .bytes()
        .and_then(|bytes| ::serde_json::from_slice(bytes).ok())
        .unwrap_or(::serde_json::Value::Null);
    if status != OK_STATUS {
        // A refusal of the whole call is the SERVING service's answer, so it is reported in that
        // service's own words where it worded one, and by the shape it named where it did not.
        return Err(refusal(&answered, status));
    }
    Ok(refused_entries(&answered))
}

/// What a call the hop could not even address states: the Region it was asked for is no Region
/// label, so there is no endpoint of this emulator to put it to.
const NOT_A_REGION: &str = "the Region is not one this emulator serves an endpoint for";

/// The status IoT SiteWise answers an accepted batch with.
const OK_STATUS: u16 = 200;

/// What a refusal of the whole call SAYS: the serving service's own message where its answer
/// carries one, the error shape it named where it does not, and the status alone otherwise.
fn refusal(answered: &::serde_json::Value, status: u16) -> String {
    answered
        .get("message")
        .and_then(::serde_json::Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            answered
                .get("__type")
                .and_then(::serde_json::Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| format!("IoT SiteWise answered {status}"))
}

/// The entries the answer reports as refused, each with the first error it carries: an entry's
/// `errors` list is one element per error code it hit, and the first names why nothing of it was
/// stored.
fn refused_entries(answered: &::serde_json::Value) -> Vec<RefusedEntry> {
    let Some(entries) = answered.get("errorEntries").and_then(::serde_json::Value::as_array) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| {
            let first = entry.get("errors")?.as_array()?.first()?;
            Some(RefusedEntry {
                entry_id: entry
                    .get("entryId")
                    .and_then(::serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                error_code: first
                    .get("errorCode")
                    .and_then(::serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                error_message: first
                    .get("errorMessage")
                    .and_then(::serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the entries an answer reports as refused are read off `errorEntries`, each carrying
    /// the entry id it names and the first error it holds — and an answer carrying none reports
    /// no refusal at all.
    #[test]
    fn the_refused_entries_are_the_ones_the_answer_names() {
        // The rows differ along what the answer carries: no member at all, an empty list, one
        // refused entry, two of them, and an entry whose `errors` list is empty (which names no
        // refusal).
        let rows: &[(&str, ::serde_json::Value, Vec<RefusedEntry>)] = &[
            ("an answer carrying no errorEntries", ::serde_json::json!({}), Vec::new()),
            (
                "an accepted batch",
                ::serde_json::json!({"errorEntries": []}),
                Vec::new(),
            ),
            (
                "one refused entry",
                ::serde_json::json!({"errorEntries": [{
                    "entryId": "e-1",
                    "errors": [{
                        "errorCode": "AccessDeniedException",
                        "errorMessage": "no identity-based policy allows it",
                        "timestamps": [{"timeInSeconds": 1}],
                    }],
                }]}),
                vec![RefusedEntry {
                    entry_id: "e-1".to_string(),
                    error_code: "AccessDeniedException".to_string(),
                    error_message: "no identity-based policy allows it".to_string(),
                }],
            ),
            (
                "two refused entries, each with its own code",
                ::serde_json::json!({"errorEntries": [
                    {
                        "entryId": "e-1",
                        "errors": [{
                            "errorCode": "ResourceNotFoundException",
                            "errorMessage": "no such property",
                            "timestamps": [],
                        }],
                    },
                    {
                        "entryId": "e-2",
                        "errors": [{
                            "errorCode": "TimestampOutOfRangeException",
                            "errorMessage": "outside the window",
                            "timestamps": [],
                        }],
                    },
                ]}),
                vec![
                    RefusedEntry {
                        entry_id: "e-1".to_string(),
                        error_code: "ResourceNotFoundException".to_string(),
                        error_message: "no such property".to_string(),
                    },
                    RefusedEntry {
                        entry_id: "e-2".to_string(),
                        error_code: "TimestampOutOfRangeException".to_string(),
                        error_message: "outside the window".to_string(),
                    },
                ],
            ),
            (
                "an entry carrying an empty errors list",
                ::serde_json::json!({"errorEntries": [{"entryId": "e-1", "errors": []}]}),
                Vec::new(),
            ),
        ];
        for (case, answered, expected) in rows {
            let actual = refused_entries(answered);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a refusal of the whole call is reported in the SERVING service's own words — its
    /// message where the answer carries one, the shape it named where it does not, and the status
    /// alone otherwise.
    #[test]
    fn a_whole_call_refusal_is_reported_in_the_serving_services_words() {
        let rows: &[(&str, ::serde_json::Value, &str)] = &[
            (
                "an answer carrying a message",
                ::serde_json::json!({"__type": "InvalidRequestException", "message": "bad entry"}),
                "bad entry",
            ),
            (
                "an answer naming only its shape",
                ::serde_json::json!({"__type": "ThrottlingException"}),
                "ThrottlingException",
            ),
            (
                "an answer carrying neither",
                ::serde_json::Value::Null,
                "IoT SiteWise answered 503",
            ),
        ];
        for (case, answered, expected) in rows {
            let actual = refusal(answered, 503);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
