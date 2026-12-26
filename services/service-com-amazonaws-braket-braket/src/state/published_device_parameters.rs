// SPDX-License-Identifier: CC0-1.0

//! The `deviceParameters` SCHEMA a published device-capability document carries.
//!
//! A capability document's `deviceParameters` section is the schema of the
//! device-parameters MODEL a task for that device carries a document of: the model the
//! device's own parameters-schema name designates, whose documents
//! [`super::device_parameters`] builds and the read paths report. A client reads the
//! section BEFORE it submits anything, to decide whether its own `deviceParameters`
//! document is one the device accepts — so what the section states is that model's
//! members, the schema headers a document defaults to and the member every document must
//! carry, not that any document whatsoever will do.
//!
//! Everything in it is derived from that one parameters-schema name
//! ([`super::device_parameters::parameters_schema_for`]), so the schema a device publishes
//! and the document the service builds for a task on that device are the same model: a
//! client that validates against the published section accepts exactly the documents this
//! service reports.
//!
//! The section is a schema EXPORTED from that model rather than a JSON Schema document
//! written by hand: it is titled with the model's name, every member it describes carries a
//! title of its own, the models it is built out of are carried under `definitions` and
//! referenced, and it declares no JSON Schema dialect ([`published_schema`]).
//!
//! The members are therefore the ones [`super::device_parameters`] builds for EVERY device
//! — a task states its program's register in the gate-model paradigm parameters whatever
//! device it names, because that is the document this service builds, reports and runs a
//! task under. A member some provider's own published model carries instead is deliberately
//! not published here: a section describing a document this service neither builds nor
//! accepts would send a client to validate against a contract nothing behind it enforces,
//! which is the defect this section used to have in its widest form.

use super::device_parameters::{
    DISABLE_QUBIT_REWIRING_DEFAULT, GATE_MODEL_PARAMETERS_SCHEMA, SCHEMA_VERSION,
};

/// The model of the schema header every Braket device-schema document leads with, and the
/// reference a member of that type is published as.
const SCHEMA_HEADER_MODEL: &str = "BraketSchemaHeader";
/// See [`SCHEMA_HEADER_MODEL`].
const SCHEMA_HEADER_REF: &str = "#/definitions/BraketSchemaHeader";
/// The model of the gate-model paradigm parameters a device-parameters document states the
/// program's register in, and the reference it is published as.
const PARADIGM_MODEL: &str = "GateModelParameters";
/// See [`PARADIGM_MODEL`].
const PARADIGM_REF: &str = "#/definitions/GateModelParameters";
/// The member of a device-parameters document that states the paradigm parameters — the one
/// member a document cannot leave out, because it is what states the program's register.
const PARADIGM_MEMBER: &str = "paradigmParameters";
/// The member that names the model a Braket device-schema document is an instance of.
const SCHEMA_HEADER_MEMBER: &str = "braketSchemaHeader";
/// The two members a schema header carries.
const NAME_MEMBER: &str = "name";
/// See [`NAME_MEMBER`].
const VERSION_MEMBER: &str = "version";
/// The register a program declares, as the paradigm parameters state it.
const QUBIT_COUNT_MEMBER: &str = "qubitCount";
/// Whether the device may NOT rewire that register.
const REWIRING_MEMBER: &str = "disableQubitRewiring";

/// The schema of the device-parameters document published under `parameters_schema`.
///
/// The members are the document's own: the `braketSchemaHeader` that names the model, which
/// defaults to `parameters_schema` itself, and the paradigm parameters a program's register
/// is stated in — the qubit count it declares and whether the device may rewire it. Both
/// models the document is built out of are carried under `definitions` and referenced, as a
/// published Braket schema document carries them.
///
/// A published section is a schema EXPORTED from the schema package's model, not a
/// hand-authored JSON Schema document: it is titled with the model's own name, every member
/// it describes carries its own title ([`member_title`]), a member whose model carries a
/// default is published as that default beside a reference to the model, and a member
/// described by a reference alone is published as that reference and nothing else. An
/// exported schema declares no JSON Schema dialect: the dialect is the exporter's, so the
/// published document states the model, not the dialect it was written in.
pub(super) fn published_schema(parameters_schema: &str) -> ::serde_json::Value {
    ::serde_json::json!({
        "title": model_name(parameters_schema),
        "type": "object",
        "properties": {
            SCHEMA_HEADER_MEMBER: {
                "title": member_title(SCHEMA_HEADER_MEMBER),
                "default": schema_header(parameters_schema),
                "allOf": [{ "$ref": SCHEMA_HEADER_REF }],
            },
            PARADIGM_MEMBER: { "$ref": PARADIGM_REF },
        },
        "required": [PARADIGM_MEMBER],
        "definitions": {
            SCHEMA_HEADER_MODEL: {
                "title": SCHEMA_HEADER_MODEL,
                "type": "object",
                "properties": {
                    NAME_MEMBER: { "title": member_title(NAME_MEMBER), "type": "string" },
                    VERSION_MEMBER: {
                        "title": member_title(VERSION_MEMBER),
                        "type": "string",
                    },
                },
                "required": [NAME_MEMBER, VERSION_MEMBER],
            },
            PARADIGM_MODEL: {
                "title": PARADIGM_MODEL,
                "type": "object",
                "properties": {
                    SCHEMA_HEADER_MEMBER: {
                        "title": member_title(SCHEMA_HEADER_MEMBER),
                        "default": schema_header(GATE_MODEL_PARAMETERS_SCHEMA),
                        "allOf": [{ "$ref": SCHEMA_HEADER_REF }],
                    },
                    QUBIT_COUNT_MEMBER: {
                        "title": member_title(QUBIT_COUNT_MEMBER),
                        "type": "integer",
                    },
                    REWIRING_MEMBER: {
                        "title": member_title(REWIRING_MEMBER),
                        "default": DISABLE_QUBIT_REWIRING_DEFAULT,
                        "type": "boolean",
                    },
                },
                "required": [QUBIT_COUNT_MEMBER],
            },
        },
    })
}

/// How an exported schema titles a described MEMBER the model does not title itself: from
/// the member's own name, its letters run together as one capitalised word — so the
/// register a program declares is described under the title `Qubitcount`. A MODEL, by
/// contrast, is titled with its own name ([`model_name`]), which is why the two titles of
/// one schema-header member read differently.
fn member_title(member: &str) -> String {
    let mut letters = member.chars();
    match letters.next() {
        Some(first) => {
            first.to_ascii_uppercase().to_string() + &letters.as_str().to_ascii_lowercase()
        }
        None => String::new(),
    }
}

/// The schema header a document of `schema` leads with, as the header the service writes
/// into such a document.
fn schema_header(schema: &str) -> ::serde_json::Value {
    ::serde_json::json!({ "name": schema, "version": SCHEMA_VERSION })
}

/// The model a Braket device-schema name designates: the schemas are named after the model
/// they describe, with the model's words separated by underscores in the name's last
/// segment — so `...simulators.gate_model_simulator_device_parameters` is the model
/// `GateModelSimulatorDeviceParameters` and `...dwave.dwave_device_parameters` is
/// `DwaveDeviceParameters`.
fn model_name(schema: &str) -> String {
    schema
        .split('.')
        .next_back()
        .unwrap_or(schema)
        .split('_')
        .map(|word| {
            let mut letters = word.chars();
            match letters.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + letters.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::Value;
    use std::time::Duration;

    use super::super::quantum_simulation::TaskMeasurements;
    use super::super::{device_parameters, seeded_devices};

    /// The members a published schema describes, in the order it describes them.
    fn described(schema: &Value, case: &str) -> Vec<String> {
        schema["properties"]
            .as_object()
            .unwrap_or_else(|| {
                panic!("case {case}: a published schema describes its members: {schema}")
            })
            .keys()
            .cloned()
            .collect()
    }

    /// The members a document carries.
    fn carried(document: &Value, case: &str) -> Vec<String> {
        document
            .as_object()
            .unwrap_or_else(|| panic!("case {case}: expected a document, got {document}"))
            .keys()
            .cloned()
            .collect()
    }

    /// The members of `document` the published `schema` says nothing about — what a client
    /// validating against the published section could not place.
    fn undescribed(schema: &Value, document: &Value, case: &str) -> Vec<String> {
        let described = described(schema, case);
        carried(document, case)
            .into_iter()
            .filter(|member| !described.contains(member))
            .collect()
    }

    fn run_of(qubit_count: usize) -> TaskMeasurements {
        TaskMeasurements {
            qubit_count,
            measured_qubits: (0..qubit_count).collect(),
            rows: vec![vec![0; qubit_count]],
            duration: Duration::from_millis(1),
        }
    }

    /// RULE: the `deviceParameters` section of a published capability document is the schema
    /// of the device-parameters model that device's documents are instances of — it names
    /// that model, defaults its schema header to the device's own parameters-schema name,
    /// describes the members such a document carries and requires the one it cannot leave
    /// out — so the document the service reports for a task on that device satisfies it.
    ///
    /// The table is the whole published inventory, whose rows differ in device type,
    /// provider (the segment the schema name is built from, a separator in it included),
    /// action family and qubit count, and the program's register is varied per row so the
    /// document checked is not one fixed document.
    #[test]
    fn a_published_section_is_the_schema_of_the_device_s_own_parameters_document() {
        let mut models: Vec<String> = Vec::new();
        for (index, (arn, device)) in seeded_devices().iter().enumerate() {
            let case = format!("device {arn}");
            let document: Value = ::serde_json::from_str(&device.device_capabilities)
                .unwrap_or_else(|error| panic!("case {case}: not JSON ({error})"));
            let section = document
                .get("deviceParameters")
                .unwrap_or_else(|| panic!("case {case}: no deviceParameters: {document}"));
            let schema_name = device_parameters::parameters_schema(device);

            // The section names the device's own parameters model and defaults the
            // document's schema header to that device's parameters-schema name.
            assert_eq!(
                section["title"].as_str(),
                Some(model_name(&schema_name).as_str()),
                "case {case}: expected the model of {schema_name}, got {section}"
            );
            assert_eq!(
                section["properties"]["braketSchemaHeader"]["default"],
                ::serde_json::json!({ "name": schema_name, "version": SCHEMA_VERSION }),
                "case {case}: expected the device's own schema header, got {section}"
            );
            models.push(model_name(&schema_name));

            // The one member such a document cannot leave out is the paradigm parameters:
            // they are what states the program's register.
            assert_eq!(
                section["required"],
                ::serde_json::json!([PARADIGM_MEMBER]),
                "case {case}: expected the paradigm parameters to be required, got {section}"
            );

            // The document the service reports for a task on this device — the default
            // document, for a program whose register differs per row — is one the published
            // section describes: every member it carries is a member of the published
            // schema, the required one included, and so is every member of the paradigm
            // parameters it nests, which the section describes under its own definition.
            let reported = device_parameters::resolved(device, None, Some(&run_of(index + 1)));
            let reported: Value = ::serde_json::from_str(&reported)
                .unwrap_or_else(|error| panic!("case {case}: {reported} is not JSON: {error}"));
            assert!(
                undescribed(section, &reported, &case).is_empty(),
                "case {case}: expected the published schema {section} to describe every \
                 member of the reported document {reported}, got {:?}",
                undescribed(section, &reported, &case)
            );
            let paradigm = reported
                .get(PARADIGM_MEMBER)
                .unwrap_or_else(|| panic!("case {case}: no {PARADIGM_MEMBER}: {reported}"));
            let paradigm_schema = &section["definitions"][PARADIGM_MODEL];
            assert!(
                undescribed(paradigm_schema, paradigm, &case).is_empty(),
                "case {case}: expected the published {PARADIGM_MODEL} {paradigm_schema} to \
                 describe every member of {paradigm}, got {:?}",
                undescribed(paradigm_schema, paradigm, &case)
            );

            // The register the program declares is published as the integer it is, and the
            // rewiring switch as the boolean whose published default is the one the service
            // applies — so a client reads the same document the service builds.
            assert_eq!(
                paradigm_schema["properties"]["qubitCount"]["type"].as_str(),
                Some("integer"),
                "case {case}: expected the register to be an integer, got {paradigm_schema}"
            );
            assert_eq!(
                paradigm["qubitCount"].as_u64(),
                Some(index as u64 + 1),
                "case {case}: expected the program's register, got {paradigm}"
            );
            assert_eq!(
                paradigm_schema["properties"]["disableQubitRewiring"]["default"].as_bool(),
                paradigm["disableQubitRewiring"].as_bool(),
                "case {case}: expected the published default to be the one the service \
                 applies, got {paradigm_schema} and {paradigm}"
            );
        }

        // The table spans the families: a device-parameters model per provider, and the
        // simulators' own, rather than one model for the whole inventory.
        models.sort_unstable();
        models.dedup();
        assert!(
            models.len() > 1 && models.iter().any(|model| model == "DwaveDeviceParameters"),
            "case the published catalog: expected a parameters model per device family, \
             including the provider whose ARN segment carries a separator, got {models:?}"
        );
    }

    /// RULE: an exported schema titles a described member from the member's own name — its
    /// letters run together as one capitalised word — which is what makes a member's title
    /// read differently from the title of the MODEL it is an instance of.
    ///
    /// The table is the members a device-parameters document is built out of, whose names
    /// differ in word count and in where their capitals fall, so a title copied from the
    /// member name or built with the model naming rule fails on a row of it.
    #[test]
    fn an_exported_schema_titles_a_member_from_its_own_name() {
        for (member, title) in [
            (SCHEMA_HEADER_MEMBER, "Braketschemaheader"),
            // A member published as a reference alone carries no title; the row is here
            // for the derivation rule, which is the same for every member name.
            (PARADIGM_MEMBER, "Paradigmparameters"),
            (QUBIT_COUNT_MEMBER, "Qubitcount"),
            (REWIRING_MEMBER, "Disablequbitrewiring"),
            (NAME_MEMBER, "Name"),
            (VERSION_MEMBER, "Version"),
        ] {
            assert_eq!(
                member_title(member),
                title,
                "case member {member}: expected the title an exported schema derives from \
                 the member's name, got {:?}",
                member_title(member)
            );
        }
    }

    /// The title a described member carries, derived here from the member's own name rather
    /// than from the module under test: its letters run together as one capitalised word.
    fn expected_member_title(member: &str) -> String {
        member
            .chars()
            .enumerate()
            .map(|(index, letter)| {
                if index == 0 {
                    letter.to_ascii_uppercase()
                } else {
                    letter.to_ascii_lowercase()
                }
            })
            .collect()
    }

    /// RULE: the `deviceParameters` section of a published capability document is a schema
    /// EXPORTED from the device's parameters model, so it is titled with that model's name,
    /// every model it defines is titled with its own name, every member it describes carries
    /// the title the exporter derives from the member's name, a member described by a
    /// reference alone carries that reference and nothing else, and the section declares no
    /// JSON Schema dialect.
    ///
    /// The table is the whole published inventory — the rows differ in device type, provider
    /// (so the exported model's name differs per row) and action family — and it walks every
    /// described member of the section and of each model it defines, rather than one member
    /// of one device.
    #[test]
    fn a_published_section_is_an_exported_model_schema() {
        let mut checked_members = 0_usize;
        let mut referenced_members = 0_usize;
        for (arn, device) in seeded_devices() {
            let case = format!("device {arn}");
            let document: Value = ::serde_json::from_str(&device.device_capabilities)
                .unwrap_or_else(|error| panic!("case {case}: not JSON ({error})"));
            let section = document
                .get("deviceParameters")
                .unwrap_or_else(|| panic!("case {case}: no deviceParameters: {document}"))
                .clone();

            // The exported schema states the model it describes, not the dialect it was
            // written in.
            assert!(
                section.get("$schema").is_none(),
                "case {case}: an exported model schema declares no dialect, got {section}"
            );
            assert_eq!(
                section["title"].as_str(),
                Some(model_name(&device_parameters::parameters_schema(&device)).as_str()),
                "case {case}: expected the section to be titled with its model, got {section}"
            );

            // The section itself, and after it every model it defines under its own name.
            let mut schemas: Vec<(String, Value)> = vec![("the section".to_string(), section)];
            let definitions = schemas[0].1["definitions"].clone();
            for (model, schema) in definitions
                .as_object()
                .unwrap_or_else(|| panic!("case {case}: no definitions: {}", schemas[0].1))
            {
                assert_eq!(
                    schema["title"].as_str(),
                    Some(model.as_str()),
                    "case {case}: expected the model {model} to be titled with its own \
                     name, got {schema}"
                );
                schemas.push((model.clone(), schema.clone()));
            }

            for (model, schema) in &schemas {
                for member in described(schema, &case) {
                    let described = &schema["properties"][&member];
                    checked_members += 1;
                    if described.get("$ref").is_some() {
                        // A member described by a reference alone is published as that
                        // reference: there is nothing else for the exporter to state.
                        referenced_members += 1;
                        assert_eq!(
                            described.as_object().map(serde_json::Map::len),
                            Some(1),
                            "case {case}: expected {model}.{member} to carry its reference \
                             and nothing else, got {described}"
                        );
                        continue;
                    }
                    assert_eq!(
                        described["title"].as_str(),
                        Some(expected_member_title(&member).as_str()),
                        "case {case}: expected {model}.{member} to be titled \
                         {:?}, got {described}",
                        expected_member_title(&member)
                    );
                }
            }
        }

        // Both forms a member is published in are exercised by the table, so neither branch
        // of the rule goes unchecked.
        assert!(
            checked_members > 0 && referenced_members > 0,
            "case the published catalog: expected the inventory to describe members in both \
             published forms, got {checked_members} described and {referenced_members} \
             published as a reference"
        );
    }
}
