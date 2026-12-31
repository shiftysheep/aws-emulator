// SPDX-License-Identifier: CC0-1.0

//! The subnets an EMR Studio is associated with, end to end over the wire: how many a
//! Studio may have, what the backend SAYS when a request names more, and what an update
//! naming an empty list means.
//!
//! THE RULES these cases assert, on both operations that associate subnets with a Studio:
//!
//! * a Studio "can have a maximum of 5 subnets" (`CreateStudio$SubnetIds` and
//!   `UpdateStudio$SubnetIds` docs), so a request naming MORE than that is refused — and
//!   refused with the Studio backend's own FIXED sentence for the class, carried inside the
//!   service detail every refusal that backend raises wears (the backend, the status, the
//!   error code and the response's own request id). The sentence interpolates nothing of the
//!   request: not the member that carried the list and not the number of subnets in it;
//! * a refused request changes nothing — no Studio is created for a refused create, and a
//!   refused update leaves every member of the Studio, the subnets included, as it was;
//! * `SubnetIds` is optional on the update and the model bounds its length nowhere, so an
//!   EMPTY list associates no subnet and asks for no subnet change: it is the member being
//!   absent. The update is applied, the members beside it take effect, the Studio keeps the
//!   subnets it held, and a later update naming subnets still narrows or widens the set.
//!
//! Everything asserted here is read back through `DescribeStudio` and `ListStudios`, so
//! nothing below is taken from a value this suite invented.

use serde_json::{json, Value};

use crate::emr_control_plane::studio_request;
use crate::job_flow_lifecycle::{assert_refused, at, Emr};
use crate::refusal_messages::{message, wrapped_request_id};

/// The most subnets a Studio may be associated with: "A Studio can have a maximum of 5
/// subnets" (`CreateStudio$SubnetIds` doc, Smithy model), which is the bound the service
/// enforces (`crate::state`'s `MAX_STUDIO_SUBNETS`).
const MAX_STUDIO_SUBNETS: usize = 5;

/// The fixed sentence the Studio backend refuses a list past that bound with, as the
/// recordings carry it.
const OVER_THE_MAXIMUM: &str = "At most 5 subnets can be associated with an EMR studio.";

/// `count` subnet ids, each in the form Amazon EC2 gives a subnet ("Resource IDs", Amazon
/// EC2 User Guide: the type prefix and 8 or 17 lowercase hex characters), so what a case
/// exercises is the COUNT and never the form of an entry.
fn subnets(count: usize) -> Vec<String> {
    (1..=count)
        .map(|index| format!("subnet-0a1b2c{index:02x}"))
        .collect()
}

/// A `CreateStudio` body for `name` associating `count` subnets.
fn create_with(name: &str, count: usize) -> Value {
    let mut body = studio_request(name);
    body["SubnetIds"] = json!(subnets(count));
    body
}

/// Assert `payload` is the Studio backend's refusal of `sentence`: HTTP 400, the modelled
/// client error, and the sentence followed by the backend's service detail.
///
/// The request id in that detail is the response's OWN, so it is read out of the message and
/// lifted into the expected text ([`wrapped_request_id`], which also pins its form): what the
/// case compares is the sentence and every fixed label around it.
fn assert_backend_refusal(case: &str, status: u16, payload: &Value, sentence: &str) {
    assert_refused(case, status, payload, "InvalidRequestException");
    let said = message(case, payload);
    let request_id = wrapped_request_id(case, &said);
    let expected = format!(
        "{sentence} (Service: AWSEditors; Status Code: 400; Error Code: \
         InvalidRequestException; Request ID: {request_id}; Proxy: null)"
    );
    assert_eq!(
        said, expected,
        "case {case:?}: expected {expected:?}, got {said:?}"
    );
}

/// The subnets `DescribeStudio` reports for `studio_id`.
async fn described_subnets(emr: &Emr, case: &str, studio_id: &str) -> Vec<String> {
    let studio = emr
        .ok("DescribeStudio", json!({ "StudioId": studio_id }))
        .await;
    at(&studio, &["Studio", "SubnetIds"])
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a Studio reports its subnets, got {studio}"))
        .iter()
        .map(|entry| entry.as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `Name` `DescribeStudio` reports for `studio_id`.
async fn described_name(emr: &Emr, case: &str, studio_id: &str) -> String {
    let studio = emr
        .ok("DescribeStudio", json!({ "StudioId": studio_id }))
        .await;
    at(&studio, &["Studio", "Name"])
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a Studio reports its name, got {studio}"))
        .to_string()
}

/// The names `ListStudios` reports.
async fn listed_names(emr: &Emr) -> Vec<String> {
    let page = emr.ok("ListStudios", json!({})).await;
    page["Studios"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|studio| studio["Name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// THE RULE on the create path: a list past the published maximum is refused with the
/// backend's fixed sentence and creates nothing, while a list up to the maximum is accepted
/// and reported back in full.
///
/// The rows differ along what the rule generalises over: HOW MANY subnets the request names
/// — every count up to the bound, the bound itself, the first count past it, and counts well
/// past it — so neither the acceptance nor the refusal is keyed to one list length.
#[tokio::test]
async fn creating_a_studio_past_the_subnet_maximum_is_refused_and_creates_nothing() {
    let emr = Emr::new();

    for count in [MAX_STUDIO_SUBNETS + 1, MAX_STUDIO_SUBNETS + 2, 12, 40] {
        let case = format!("a create naming {count} subnets");
        let name = format!("refused-{count}");
        let (status, payload) = emr.call("CreateStudio", create_with(&name, count)).await;
        assert_backend_refusal(&case, status, &payload, OVER_THE_MAXIMUM);
        assert!(
            payload.get("StudioId").is_none(),
            "case {case:?}: a refused create hands back no studio, got {payload}"
        );
        let listed = listed_names(&emr).await;
        assert!(
            !listed.contains(&name),
            "case {case:?}: a refused create leaves no studio, got {listed:?}"
        );
    }

    // The same request up to the bound is accepted, and every subnet it named is reported.
    for count in 1..=MAX_STUDIO_SUBNETS {
        let case = format!("a create naming {count} subnets");
        let name = format!("accepted-{count}");
        let created = emr.ok("CreateStudio", create_with(&name, count)).await;
        let studio_id = created["StudioId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a StudioId, got {created}"))
            .to_string();
        assert_eq!(
            described_subnets(&emr, &case, &studio_id).await,
            subnets(count),
            "case {case:?}: the Studio must report every subnet the create named"
        );
    }
}

/// THE SAME RULE on the update path: a list past the maximum is refused with the SAME fixed
/// sentence, nothing of the Studio changes — not even a member sent beside the list — and a
/// list up to the maximum is applied in full.
///
/// The rows differ the same way the create rows do: by how many subnets the update names.
#[tokio::test]
async fn updating_a_studio_past_the_subnet_maximum_is_refused_and_changes_nothing() {
    let emr = Emr::new();
    let created = emr
        .ok("CreateStudio", create_with("updated", MAX_STUDIO_SUBNETS))
        .await;
    let studio_id = created["StudioId"].as_str().expect("a StudioId").to_string();
    let held = subnets(MAX_STUDIO_SUBNETS);

    for count in [MAX_STUDIO_SUBNETS + 1, MAX_STUDIO_SUBNETS + 2, 12, 40] {
        let case = format!("an update naming {count} subnets");
        let (status, payload) = emr
            .call(
                "UpdateStudio",
                json!({
                    "StudioId": &studio_id,
                    "SubnetIds": subnets(count),
                    "Name": format!("renamed-by-{count}"),
                }),
            )
            .await;
        assert_backend_refusal(&case, status, &payload, OVER_THE_MAXIMUM);
        assert_eq!(
            described_subnets(&emr, &case, &studio_id).await,
            held,
            "case {case:?}: a refused update leaves the Studio's subnets alone"
        );
        assert_eq!(
            described_name(&emr, &case, &studio_id).await,
            "updated",
            "case {case:?}: a refused update applies nothing it carried"
        );
    }

    // An update up to the bound is applied, whichever count it names.
    for count in 1..=MAX_STUDIO_SUBNETS {
        let case = format!("an update naming {count} subnets");
        emr.ok(
            "UpdateStudio",
            json!({ "StudioId": &studio_id, "SubnetIds": subnets(count) }),
        )
        .await;
        assert_eq!(
            described_subnets(&emr, &case, &studio_id).await,
            subnets(count),
            "case {case:?}: the Studio must report exactly the subnets the update named"
        );
    }
}

/// THE RULE for an empty list: an `UpdateStudio` whose `SubnetIds` names no subnet is the
/// member being ABSENT — the call is accepted, the members beside it apply, and the Studio
/// keeps the subnets it held — and a later update naming subnets still applies.
///
/// The rows differ along what the rule generalises over: how many subnets the Studio held
/// when the empty list arrived, and WHICH member was sent beside it, since what the rule says
/// about the empty list is that the rest of the request is answered normally.
#[tokio::test]
async fn an_empty_subnet_list_in_an_update_is_the_member_being_absent() {
    let emr = Emr::new();

    for (held_count, member, value) in [
        (1usize, "Name", json!("renamed-from-one")),
        (2, "Name", json!("renamed-from-two")),
        (MAX_STUDIO_SUBNETS, "Description", json!("now described")),
    ] {
        let case = format!("an empty list beside {member} on a Studio of {held_count} subnets");
        let created = emr
            .ok(
                "CreateStudio",
                create_with(&format!("empty-{held_count}-{member}"), held_count),
            )
            .await;
        let studio_id = created["StudioId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a StudioId, got {created}"))
            .to_string();

        let mut update = json!({ "StudioId": &studio_id, "SubnetIds": [] });
        update[member] = value.clone();
        let (status, payload) = emr.call("UpdateStudio", update).await;
        assert_eq!(
            status, 200,
            "case {case:?}: an empty list is no refusal, got {status} with {payload}"
        );
        assert!(
            payload.as_object().is_none_or(|body| body.is_empty()),
            "case {case:?}: the update answers an empty body, got {payload}"
        );

        // The member sent beside the empty list IS applied, and the subnets are untouched.
        let studio = emr
            .ok("DescribeStudio", json!({ "StudioId": &studio_id }))
            .await;
        assert_eq!(
            at(&studio, &["Studio", member]),
            &value,
            "case {case:?}: the member sent beside the empty list must apply, got {studio}"
        );
        assert_eq!(
            described_subnets(&emr, &case, &studio_id).await,
            subnets(held_count),
            "case {case:?}: an empty list changes no subnet"
        );

        // And the empty list poisoned nothing: a following update still narrows the set.
        let narrowed = vec![subnets(held_count)
            .pop()
            .expect("a Studio holds at least one subnet")];
        emr.ok(
            "UpdateStudio",
            json!({ "StudioId": &studio_id, "SubnetIds": narrowed.clone() }),
        )
        .await;
        assert_eq!(
            described_subnets(&emr, &case, &studio_id).await,
            narrowed,
            "case {case:?}: an update after the empty one still applies"
        );
    }
}
