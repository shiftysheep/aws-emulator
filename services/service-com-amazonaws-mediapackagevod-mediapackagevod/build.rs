// SPDX-License-Identifier: CC0-1.0

/// This service's own Smithy model: the file this crate's shapes are generated from, and
/// the one `state::constraint_violations` places a violated member's path in.
const MODEL: &str = "smithy-model/com-amazonaws-mediapackagevod-mediapackagevod.json";

fn main() {
    emulator_core_build_support::generate(
        "com_amazonaws_mediapackagevod_mediapackagevod",
        MODEL,
        "src",
    );
    // The copy the crate embeds carries the model's WIRE FACTS only: the prose written for
    // a human reader of the API and the cases written for a code generator have no reader
    // here, so embedding them would put text no served request consults into every binary
    // this crate is linked into.
    smithy_model_embed::embed_wire_facts_compressed(std::path::Path::new(MODEL));
}
