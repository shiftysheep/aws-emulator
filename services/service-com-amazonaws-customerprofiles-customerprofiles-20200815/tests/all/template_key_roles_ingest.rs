// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHERE an ingest reads the key roles of a type built from a published
//! template out of the submitted object.
//!
//! The rule under test: a definition that names a `TemplateId` is read through the
//! template's own mapping — "when a user sends a ProfileObject, using the PutProfileObject
//! API, with an ObjectTypeName that matches one of the TemplateIds, it uses the mappings
//! from the template" — and a field of that mapping reads its value at the path its `Source`
//! states ("_source.FirstName, where '_source' is a ProfileObjectType ... and 'FirstName' is
//! a field in that ObjectType"). So an object that carries the values of the template's keys
//! at exactly those paths is ingested, and the same data written at any other path carries no
//! value for a declared key role and is refused with the service's fixed sentence.
//!
//! The table is the WHOLE published catalogue, read through
//! `ListProfileObjectTypeTemplates` and `GetProfileObjectTypeTemplate`: the rows therefore
//! differ along the kind of template (one of the service's own standard object types, one
//! reading another application's object), how many keys it declares, which roles they carry,
//! how many fields one key reads, and whether a key's field sits at a top-level member of the
//! source object or inside one of the source's own structures. No expected path is a literal
//! in this file — each row's object is built from the template the service publishes.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::service_state;

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator, REGION};
use crate::profile_object_type_template_surface::listed_templates;

/// The sentence an object carrying none of a declared key role's values is refused with:
/// fixed text for the class, interpolating nothing of the request.
const KEY_DOES_NOT_EXIST: &str =
    "The UNIQUE key or PROFILE key does not exist in the profile object";

/// A member name no published template's field reads at: wrapping an object in it moves every
/// value the keys read off the path the mapping states, without changing the values
/// themselves or making the `Object` anything other than a JSON object.
const UNREAD_ENVELOPE: &str = "envelopeNoFieldReads";

/// `GetProfileObjectTypeTemplate` over the wire, asserting the template was served.
async fn published_template(emulator: &Emulator, template_id: &str) -> Value {
    let (status, body) = emulator
        .send("GET", &format!("/templates/{template_id}"), None)
        .await;
    assert_eq!(
        status, 200,
        "case {template_id:?}: expected the published template to be served, got \
         {status} {body:?}"
    );
    body
}

/// `PutProfileObjectType` naming a template, asserting the definition was stored.
async fn put_template_type(emulator: &Emulator, domain: &str, name: &str, template_id: &str) {
    let (status, body) = emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/object-types/{name}"),
            Some(json!({ "Description": "built from a template", "TemplateId": template_id })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {template_id:?}: expected the type built from it to be stored, got \
         {status} {body:?}"
    );
}

/// `PutProfileObject` over the wire, with the object serialized as the member holds it.
async fn put_object(
    emulator: &Emulator,
    domain: &str,
    object_type: &str,
    object: &Value,
) -> (u16, Value) {
    emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/profiles/objects"),
            Some(json!({ "ObjectTypeName": object_type, "Object": object.to_string() })),
        )
        .await
}

/// The paths in the SOURCE object that one published template's keys read their values at:
/// every field name its key definitions name, resolved through the template's own `Fields` to
/// that field's `Source`, whose leading segment names the object type the data came from and
/// so is not part of the path into the object itself.
fn key_source_paths(template: &Value) -> Vec<Vec<String>> {
    let fields = template.get("Fields").and_then(Value::as_object);
    let mut paths: Vec<Vec<String>> = Vec::new();
    for definitions in template
        .get("Keys")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(_, definitions)| definitions)
    {
        for definition in definitions.as_array().into_iter().flatten() {
            for field_name in definition
                .get("FieldNames")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let source = fields
                    .and_then(|fields| fields.get(field_name))
                    .and_then(|field| field.get("Source"))
                    .and_then(Value::as_str)
                    .unwrap_or(field_name);
                let mut segments = source.split('.');
                if source.split('.').count() > 1 {
                    segments.next();
                }
                let path: Vec<String> = segments.map(str::to_string).collect();
                if !path.is_empty() && !paths.contains(&path) {
                    paths.push(path);
                }
            }
        }
    }
    paths
}

/// A JSON object carrying one value at each of `paths`, each path's leading segments being
/// the structures of the source object the value sits inside.
fn object_at_paths(paths: &[Vec<String>]) -> Value {
    let mut built = json!({});
    for (index, path) in paths.iter().enumerate() {
        let (member, containers) = path
            .split_last()
            .expect("a key field reads at least one member");
        let mut current = &mut built;
        for container in containers {
            let entry = current
                .as_object_mut()
                .expect("the object under construction is a JSON object")
                .entry(container.clone())
                .or_insert_with(|| json!({}));
            if !entry.is_object() {
                *entry = json!({});
            }
            current = entry;
        }
        current
            .as_object_mut()
            .expect("the structure under construction is a JSON object")
            .insert(member.clone(), Value::String(format!("value-{index}")));
    }
    built
}

/// How many profile objects the domain holds, read through the store the router shares: the
/// count an accepted ingest moves and a refused one does not.
fn objects_held(emulator: &Emulator, domain: &str) -> usize {
    let state = service_state(&*emulator.engine).expect("the store");
    let store = state.lock();
    store
        .domain(REGION, domain)
        .expect("the domain")
        .profile_objects
        .len()
}

/// RULE: for every template the service publishes, an object carrying the values of that
/// template's keys at the paths the template's own `Fields` state is ingested, and the same
/// values written at any other path carry no value for a declared key role and are refused
/// with the service's fixed sentence, storing nothing.
#[tokio::test]
async fn every_published_template_reads_its_key_roles_at_the_paths_it_declares() {
    let emulator = Emulator::new();
    let domain = "templatekeyrolesdom";
    emulator.create_domain(domain, 90).await;

    let (catalogue, _) =
        listed_templates(&emulator, "the whole catalogue", "?max-results=100").await;
    assert!(
        catalogue.len() >= 3,
        "expected the catalogue to publish several templates, got {catalogue:?}"
    );

    for (index, item) in catalogue.iter().enumerate() {
        let template_id = item
            .get("TemplateId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("expected a TemplateId on the listed template {item:?}"))
            .to_string();
        let case = template_id.clone();
        let published = published_template(&emulator, &template_id).await;
        let paths = key_source_paths(&published);
        assert!(
            !paths.is_empty(),
            "case {case:?}: expected the template's keys to read fields it defines, got \
             {published:?}"
        );

        let type_name = format!("KeyRoles{index}");
        put_template_type(&emulator, domain, &type_name, &template_id).await;

        // The object as the source writes it: a value at every path the template's keys read.
        let held = objects_held(&emulator, domain);
        let written = object_at_paths(&paths);
        let (status, body) = put_object(&emulator, domain, &type_name, &written).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected an object carrying {paths:?} to be ingested, got \
             {status} {body:?}"
        );
        let unique_key = body
            .get("ProfileObjectUniqueKey")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no ProfileObjectUniqueKey in {body:?}"))
            .to_string();
        assert!(
            !unique_key.is_empty() && unique_key.len() <= 255,
            "case {case:?}: expected a key within the modelled 1..255 characters, got \
             {unique_key:?}"
        );
        assert_eq!(
            objects_held(&emulator, domain),
            held + 1,
            "case {case:?}: expected the ingested object to be held by the domain"
        );

        // The same values at any other path are values of no field the mapping reads, so the
        // declared roles carry nothing and the ingest is refused.
        let moved = json!({ UNREAD_ENVELOPE: written });
        let (status, body) = put_object(&emulator, domain, &type_name, &moved).await;
        assert_eq!(
            (status, error_code(&body), error_message(&body)),
            (400, "BadRequestException", KEY_DOES_NOT_EXIST),
            "case {case:?}: expected the same values outside {paths:?} to be refused with \
             400 BadRequestException {KEY_DOES_NOT_EXIST:?}, got {status} {body:?}"
        );
        assert_eq!(
            objects_held(&emulator, domain),
            held + 1,
            "case {case:?}: a refused ingest stores nothing"
        );
    }
}
