// SPDX-License-Identifier: CC0-1.0

//! THE SENTENCE an `UpdateHybridAD` that asks for no change at all is refused with, driven
//! end to end over HTTP.
//!
//! Each case goes through the same front door a client uses (`crate::harness`): `POST /` with
//! `X-Amz-Target: DirectoryService_20150416.UpdateHybridAD` and an `awsJson1_1` body.
//!
//! The rule under test: that refusal is Directory Service's own FIXED text for the class, so
//! the whole sentence — the unsubstituted directory placeholder it carries included — is the
//! same for every request that asks for no change, whatever directory the request names and
//! whether the account holds one under that id at all; the only part of the answer that
//! varies between calls is the request id, which this service reports in the modelled
//! `RequestId` member and repeats as the ` : RequestId: <id>` suffix of every refusal.
//!
//! The rows differ along what the rule generalises over: the FORM of the pattern-valid
//! `DirectoryId` the request names (all-zero, all-f, mixed), whether the account holds a
//! directory under it, and — for the contrast leg — which of the two optional update members
//! the request carries, since a request that carries one of them is past this guard and is
//! answered by the directory lookup instead.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::directory_lifecycle::{create_directory, minimal_create};
use crate::harness::{call, service};

/// The suffix every refusal of this service closes its `Message` with.
const REQUEST_ID_SEPARATOR: &str = " : RequestId: ";

/// The fixed text an `UpdateHybridAD` carrying neither update member is refused with — the
/// whole sentence, with the directory placeholder left unsubstituted in it exactly as the
/// service emits it, so no part of it comes from the request.
const NO_UPDATE_REQUESTED: &str =
    "Unable to update directory %s. Please provide the required Secret ARN or instance updates.";

/// A `SecretArn` of the form the modelled pattern admits, for the contrast rows: no owner of
/// secrets is mounted beside this service here, so nothing below rests on its value.
const SECRET_ARN: &str =
    "arn:aws:secretsmanager:us-east-1:000000000000:secret:hybrid-ad-service-account-AbCdEf";

/// Well-formed `DirectoryId` values the account holds no directory under: three forms the
/// modelled `^d-[0-9a-f]{10}$` admits, so what answers a row naming one is the handler rather
/// than the request boundary's constraint walk.
const ABSENT_DIRECTORY_IDS: [&str; 3] = ["d-0000000000", "d-ffffffffff", "d-9c3e71a04b"];

/// The modelled error code and the whole `Message` of an `UpdateHybridAD` answer, asserted to
/// be a 400 whose `Message` closes with the request id the answer itself reported.
async fn refusal(router: &MultiServiceRouter, body: Value, case: &str) -> (String, String) {
    let (status, parsed) = call(router, "UpdateHybridAD", body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected UpdateHybridAD to answer 400, got {status} with {parsed}"
    );
    let code = parsed["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    let request_id = parsed["RequestId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the modelled RequestId, got {parsed}"))
        .to_string();
    let message = parsed["Message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Message, got {parsed}"))
        .to_string();
    assert!(
        message.ends_with(&format!("{REQUEST_ID_SEPARATOR}{request_id}")),
        "case {case:?}: expected the Message to close with the request id the answer reported \
         ({request_id}), got {message:?}"
    );
    (code, message)
}

/// `message` with the request-id suffix stripped: the sentence the service worded.
fn stated(message: &str) -> &str {
    message
        .rsplit_once(REQUEST_ID_SEPARATOR)
        .map_or(message, |(text, _)| text)
}

/// The update body asking for self-managed instance settings, positionally paired as the
/// operation documents.
fn self_managed_settings(dns_ips: [&str; 2], instance_ids: [&str; 2]) -> Value {
    json!({ "CustomerDnsIps": dns_ips, "InstanceIds": instance_ids })
}

/// RULE: the refusal of an update that asks for no change states this service's FIXED
/// sentence for the class, placeholder included and nothing read from the request, for every
/// directory a request can name — so a caller matching on the text sees one sentence.
#[tokio::test]
async fn an_update_asking_for_no_change_states_the_services_fixed_sentence() {
    let router = service();
    // A directory the account really holds, so one row names a resolvable id and the rest
    // name none: the sentence is the same either way, because the guard is about the request.
    let held = create_directory(
        &router,
        minimal_create("no-change-refusal.example.com"),
        "a directory the account holds",
    )
    .await;

    let mut rows: Vec<(String, String)> = ABSENT_DIRECTORY_IDS
        .iter()
        .map(|id| (format!("an id naming no directory, {id}"), (*id).to_string()))
        .collect();
    rows.push(("an id naming a directory the account holds".to_string(), held));

    for (case, directory_id) in &rows {
        let (code, message) = refusal(
            &router,
            json!({ "DirectoryId": directory_id }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), stated(&message)),
            ("InvalidParameterException", NO_UPDATE_REQUESTED),
            "case {case:?}: expected the fixed no-change refusal, got {code:?} with {message:?}"
        );
        assert!(
            !stated(&message).contains(directory_id.as_str()),
            "case {case:?}: expected the sentence to carry nothing from the request, got \
             {message:?}"
        );
    }
}

/// RULE: carrying either optional update member — or both — gets a request PAST that guard,
/// so it is answered by what the directory lookup finds: the absent directory for an id the
/// account holds none under, and the operation's own unsupported answer for a directory that
/// is not a hybrid one. Neither answer is the fixed no-change sentence.
#[tokio::test]
async fn an_update_asking_for_a_change_is_answered_by_the_directory_it_names() {
    let router = service();
    let held = create_directory(
        &router,
        minimal_create("asks-for-a-change.example.com"),
        "a directory that is not a hybrid one",
    )
    .await;

    // The three shapes a request that DOES ask for a change can take.
    let shapes: [(&str, Value); 3] = [
        (
            "the administrator account alone",
            json!({ "HybridAdministratorAccountUpdate": { "SecretArn": SECRET_ARN } }),
        ),
        (
            "the self-managed instances alone",
            json!({
                "SelfManagedInstancesSettings":
                    self_managed_settings(
                        ["10.24.34.100", "10.24.34.200"],
                        ["i-10243410", "i-10243420"],
                    )
            }),
        ),
        (
            "both updates",
            json!({
                "HybridAdministratorAccountUpdate": { "SecretArn": SECRET_ARN },
                "SelfManagedInstancesSettings":
                    self_managed_settings(
                        ["192.168.10.5", "192.168.11.5"],
                        ["mi-0123456789abcdef0", "i-0f1e2d3c4b5a69788"],
                    )
            }),
        ),
    ];

    for (shape, update) in &shapes {
        for directory_id in ABSENT_DIRECTORY_IDS {
            let case = format!("{shape} on {directory_id}");
            let mut body = update.clone();
            body["DirectoryId"] = json!(directory_id);
            let (code, message) = refusal(&router, body, &case).await;
            assert_eq!(
                (code.as_str(), stated(&message)),
                (
                    "DirectoryDoesNotExistException",
                    format!("Directory: '{directory_id}' does not exist.").as_str()
                ),
                "case {case:?}: expected the directory lookup to answer it, got {code:?} with \
                 {message:?}"
            );
        }

        let case = format!("{shape} on a directory that is not a hybrid one");
        let mut body = update.clone();
        body["DirectoryId"] = json!(&held);
        let (code, message) = refusal(&router, body, &case).await;
        assert_eq!(
            code, "UnsupportedOperationException",
            "case {case:?}: expected the unsupported answer for a directory with no hybrid \
             side, got {code:?} with {message:?}"
        );
        assert!(
            stated(&message) != NO_UPDATE_REQUESTED,
            "case {case:?}: expected something other than the no-change sentence, got \
             {message:?}"
        );
    }
}
