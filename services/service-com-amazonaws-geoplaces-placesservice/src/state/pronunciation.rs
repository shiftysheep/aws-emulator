// SPDX-License-Identifier: CC0-1.0

//! How a place's own name and the components of its address are PRONOUNCED: the
//! place data the `Phonemes` additional feature asks for.
//!
//! "How the various components of the result's address are pronounced in various
//! languages" (`SearchNearbyResultItem$Phonemes`) comes back as a `PhonemeDetails`
//! holding the transcriptions of the result's own name (`PhonemeDetails$Title`)
//! and of each component of its address (`AddressComponentPhonemes`), each
//! transcription carrying the notation, the language it is the pronunciation in
//! and whether it is the preferred one (`PhonemeTranscription`).
//!
//! A pronunciation belongs to a NAME rather than to a place: every place whose
//! address names the same locality says that locality alike. The catalog therefore
//! records the transcriptions once per name ([`PRONUNCIATIONS`]), and a result
//! looks up the names IT reports — the place's own name and each component of the
//! address it answers with, in the rendering that result is composed under, so a
//! request naming a `Language` or a `PoliticalView` is answered with the
//! pronunciations of the names it is served.
//!
//! A name the catalog records no pronunciation of is reported without
//! transcriptions rather than transcribed by rule: how a name is said does not
//! follow from how it is spelled, so there is nothing to derive it from, and a
//! place the catalog records no pronunciation for at all reports no `Phonemes` the
//! way it reports no `Contacts` when it records no contact method.
//!
//! The transcriptions are written in the International Phonetic Alphabet, the
//! notation `PhonemeTranscription$Value` ("value which indicates how to pronounce
//! the value") carries, each tagged with the BCP 47 language tag
//! `PhonemeTranscription$Language` names it under.

use super::*;
use crate::ops::types::{AddressComponentPhonemes, PhonemeDetails, PhonemeTranscription};

/// One transcription of a name: `(value, BCP 47 language, preferred)` — the
/// notation, the language this is the pronunciation in, and
/// `PhonemeTranscription$Preferred`, "boolean which indicates if it the preferred
/// pronunciation", which the pronunciation in the name's OWN language carries.
type Transcription = (&'static str, &'static str, bool);

/// The pronunciations the catalog records, keyed by the name they transcribe: the
/// titles of its places and the names its addresses give their components.
///
/// The names are matched against the text a result reports without regard to
/// ASCII case, so a record whose data writes a brand name in its upper-case form is
/// still recognized; a name spelled any other way is a name of its own and the
/// catalog records no pronunciation of it.
///
/// Coverage follows the catalog's own: the names of the entries written in English
/// and in French. The entries over the disputed territory are recorded without
/// pronunciations, so a catalog gap — a name nothing says how to say — is part of
/// the data every operation answers from.
const PRONUNCIATIONS: &[(&str, &[Transcription])] = &[
    // --- Countries -------------------------------------------------------
    ("United States", &[("juˌnaɪtɪd ˈsteɪts", "en", true)]),
    (
        "France",
        &[("fʁɑ̃s", "fr", true), ("fɹæns", "en", false)],
    ),
    // --- Regions ---------------------------------------------------------
    ("Washington", &[("ˈwɒʃɪŋtən", "en", true)]),
    (
        "District of Columbia",
        &[("ˈdɪstɹɪkt əv kəˈlʌmbiə", "en", true)],
    ),
    ("California", &[("ˌkæləˈfɔːɹnjə", "en", true)]),
    ("New York", &[("njuː ˈjɔːɹk", "en", true)]),
    ("Texas", &[("ˈtɛksəs", "en", true)]),
    ("Colorado", &[("ˌkɒləˈɹɑːdoʊ", "en", true)]),
    ("Oregon", &[("ˈɔːɹɪɡən", "en", true)]),
    (
        "Ile-de-France",
        &[("il də fʁɑ̃s", "fr", true), ("iːl də ˈfɹɑːns", "en", false)],
    ),
    // --- Sub-regions: the bare name the `SubRegion` component reports, and the
    // --- display name it reports under administrative naming and a county's own
    // --- record is titled with ([`AddressNaming`]).
    ("King", &[("kɪŋ", "en", true)]),
    ("King County", &[("kɪŋ ˈkaʊnti", "en", true)]),
    ("New York County", &[("njuː ˈjɔːɹk ˈkaʊnti", "en", true)]),
    (
        "San Francisco County",
        &[("ˌsæn fɹənˈsɪskoʊ ˈkaʊnti", "en", true)],
    ),
    ("Lamar", &[("ləˈmɑːɹ", "en", true)]),
    ("Lamar County", &[("ləˈmɑːɹ ˈkaʊnti", "en", true)]),
    ("Thurston", &[("ˈθɜːɹstən", "en", true)]),
    ("Thurston County", &[("ˈθɜːɹstən ˈkaʊnti", "en", true)]),
    ("Pierce", &[("pɪəɹs", "en", true)]),
    ("Pierce County", &[("pɪəɹs ˈkaʊnti", "en", true)]),
    ("Multnomah", &[("mʌltˈnoʊmə", "en", true)]),
    ("Multnomah County", &[("mʌltˈnoʊmə ˈkaʊnti", "en", true)]),
    (
        "Los Angeles County",
        &[("lɔs ˈændʒələs ˈkaʊnti", "en", true)],
    ),
    // Spokane is both the city and the county around it, and Denver a consolidated
    // city and county, so one recorded name answers for the locality and for the
    // sub-region that carries it.
    ("Spokane County", &[("spoʊˈkæn ˈkaʊnti", "en", true)]),
    // --- Localities ------------------------------------------------------
    ("Seattle", &[("siˈætəl", "en", true)]),
    ("San Francisco", &[("ˌsæn fɹənˈsɪskoʊ", "en", true)]),
    ("Olympia", &[("oʊˈlɪmpiə", "en", true)]),
    ("Spokane", &[("spoʊˈkæn", "en", true)]),
    ("Tacoma", &[("təˈkoʊmə", "en", true)]),
    ("Denver", &[("ˈdɛnvəɹ", "en", true)]),
    ("Portland", &[("ˈpɔːɹtlənd", "en", true)]),
    ("Los Angeles", &[("lɔs ˈændʒələs", "en", true)]),
    (
        "Paris",
        &[("paʁi", "fr", true), ("ˈpæɹɪs", "en", false)],
    ),
    // --- Districts -------------------------------------------------------
    ("Capitol Hill", &[("ˈkæpɪtəl hɪl", "en", true)]),
    ("Lower Queen Anne", &[("ˈloʊəɹ kwiːn æn", "en", true)]),
    ("Downtown", &[("ˈdaʊntaʊn", "en", true)]),
    ("Shaw", &[("ʃɔː", "en", true)]),
    ("1er Arrondissement", &[("pʁəmje aʁɔ̃dismɑ̃", "fr", true)]),
    ("6e Arrondissement", &[("sizjɛm aʁɔ̃dismɑ̃", "fr", true)]),
    ("7e Arrondissement", &[("sɛtjɛm aʁɔ̃dismɑ̃", "fr", true)]),
    // --- Streets, as the addresses write them ----------------------------
    ("Broad St", &[("bɹɔːd stɹiːt", "en", true)]),
    ("Pike St", &[("paɪk stɹiːt", "en", true)]),
    (
        "Pennsylvania Ave NW",
        &[("ˌpɛnsɪlˈveɪnjə ˈævənjuː", "en", true)],
    ),
    ("Independence Ave SW", &[("ˌɪndɪˈpɛndəns ˈævənjuː", "en", true)]),
    ("Rue de Rivoli", &[("ʁy də ʁivɔli", "fr", true)]),
    ("Av. Anatole France", &[("avəny anatɔl fʁɑ̃s", "fr", true)]),
    ("Bd Saint-Germain", &[("bulvaʁ sɛ̃ ʒɛʁmɛ̃", "fr", true)]),
    // --- The places' own names -------------------------------------------
    ("White House", &[("ˈwaɪt ˈhaʊs", "en", true)]),
    (
        "National Air and Space Museum",
        &[("ˈnæʃənəl ɛəɹ ənd speɪs mjuˈziəm", "en", true)],
    ),
    ("Lincoln Memorial", &[("ˈlɪŋkən məˈmɔːɹiəl", "en", true)]),
    ("Founding Farmers", &[("ˈfaʊndɪŋ ˈfɑːɹməɹz", "en", true)]),
    ("Space Needle", &[("speɪs ˈniːdəl", "en", true)]),
    ("Pike Place Market", &[("paɪk pleɪs ˈmɑːɹkɪt", "en", true)]),
    (
        "Starbucks Reserve Roastery",
        &[("ˈstɑːɹbʌks ɹɪˈzɜːv ˈɹoʊstəɹi", "en", true)],
    ),
    ("Compass Coffee", &[("ˈkʌmpəs ˈkɒfi", "en", true)]),
    ("Tour Eiffel", &[("tuʁ ɛfɛl", "fr", true)]),
    ("Eiffel Tower", &[("ˈaɪfəl ˈtaʊəɹ", "en", true)]),
    ("Eiffelturm", &[("ˈaɪfl̩tʊʁm", "de", true)]),
    ("Torre Eiffel", &[("ˈtore eiˈfel", "es", true)]),
    ("Musee du Louvre", &[("myze dy luvʁ", "fr", true)]),
    ("Louvre Museum", &[("ˈluːvɹə mjuˈziəm", "en", true)]),
    ("Cafe de Flore", &[("kafe də flɔʁ", "fr", true)]),
    ("Golden Gate Bridge", &[("ˈɡoʊldən ɡeɪt bɹɪdʒ", "en", true)]),
    ("Statue of Liberty", &[("ˈstætʃuː əv ˈlɪbəɹti", "en", true)]),
    ("Empire State Building", &[("ˈɛmpaɪəɹ steɪt ˈbɪldɪŋ", "en", true)]),
];

/// The transcriptions the catalog records for one name, as the modeled
/// `PhonemeTranscriptionList`, or `None` where it records none of it — which is
/// also the answer for a component an address does not name at all.
fn transcriptions_of(name: &str) -> Option<Vec<PhonemeTranscription>> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let (_, recorded) = PRONUNCIATIONS
        .iter()
        .find(|(spelling, _)| spelling.eq_ignore_ascii_case(name))?;
    Some(
        recorded
            .iter()
            .map(|(value, language, preferred)| PhonemeTranscription {
                value: Some((*value).to_string()),
                language: Some((*language).to_string()),
                preferred: Some(*preferred),
            })
            .collect(),
    )
}

impl AddressComponentPhonemes {
    /// Does this structure transcribe any component at all? A rendering that
    /// transcribes none of them is not reported, the way a place with no
    /// transcription at all reports no `Phonemes`.
    fn transcribes_any(&self) -> bool {
        [
            &self.country,
            &self.region,
            &self.sub_region,
            &self.locality,
            &self.district,
            &self.sub_district,
            &self.block,
            &self.sub_block,
            &self.street,
        ]
        .iter()
        .any(|component| component.is_some())
    }
}

impl PlaceRecord {
    /// `Phonemes` for this place as ONE request renders it: the pronunciations the
    /// catalog records for the place's own name and for each component of the
    /// address this request is answered with, or `None` where it records none of
    /// them.
    ///
    /// The names looked up are the names REPORTED — the place's own name in the
    /// language the request resolves to ([`PlaceRecord::title_rendered_in`]) and
    /// the components of the address under the request's political view and
    /// language ([`PlaceRecord::address_rendered_in`]) — so the transcriptions
    /// pronounce the text the same response carries and no other.
    pub fn phonemes_modeled_in(
        &self,
        political_view: Option<&str>,
        language: ResultLanguage<'_>,
    ) -> Option<PhonemeDetails> {
        let address = self.address_rendered_in(political_view, language);
        let components = AddressComponentPhonemes {
            country: transcriptions_of(&address.country_name),
            region: transcriptions_of(&address.region_name),
            // The component reports the sub-region's BARE name, so that is the
            // name whose pronunciation it carries ([`AddressRecord::sub_region_name`]).
            sub_region: transcriptions_of(&address.sub_region_name),
            locality: transcriptions_of(&address.locality),
            district: address.district.as_deref().and_then(transcriptions_of),
            street: address.street.as_deref().and_then(transcriptions_of),
            // The catalog holds no sub-district or block divisions, so no address
            // of it names one to pronounce.
            sub_district: None,
            block: None,
            sub_block: None,
        };
        let details = PhonemeDetails {
            title: transcriptions_of(self.title_rendered_in(language)),
            address: components.transcribes_any().then_some(components),
        };
        (details.title.is_some() || details.address.is_some()).then_some(details)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name is recorded ONCE, so a lookup has one answer: a second entry for the
    /// same name would hide the first and leave which one a result reports to the
    /// order of the table.
    #[test]
    fn every_recorded_name_is_recorded_once() {
        let mut seen: Vec<String> = Vec::new();
        for (name, _) in PRONUNCIATIONS {
            let folded = name.to_ascii_uppercase();
            assert!(
                !seen.contains(&folded),
                "case {name:?}: a name must be recorded once, and this one is recorded \
                 again"
            );
            seen.push(folded);
        }
    }

    /// Every recorded transcription is a value the model can carry, and each name
    /// has exactly one preferred pronunciation.
    ///
    /// `PhonemeTranscription$Value` targets `SensitiveString` under
    /// `@length(min: 0, max: 50)` and `$Language` a `LanguageTag` under
    /// `@length(min: 2, max: 35)` (`smithy_query` query="shape"
    /// shape="PhonemeTranscription"), and `$Preferred` says which pronunciation is
    /// "the preferred" one — THE one, so a name that recorded two of them would be
    /// reporting a contradiction.
    #[test]
    fn every_recorded_transcription_is_a_value_the_model_carries() {
        for (name, recorded) in PRONUNCIATIONS {
            assert!(
                !recorded.is_empty(),
                "case {name:?}: a recorded name carries at least one transcription"
            );
            let preferred = recorded
                .iter()
                .filter(|(_, _, preferred)| *preferred)
                .count();
            assert_eq!(
                preferred, 1,
                "case {name:?}: expected exactly one preferred pronunciation, got \
                 {preferred}"
            );
            for (value, language, _) in *recorded {
                let length = value.chars().count();
                assert!(
                    (1..=50).contains(&length),
                    "case {name:?}: expected a transcription of 1 to 50 characters, got \
                     {value:?} of {length}"
                );
                let tag = language.chars().count();
                assert!(
                    (2..=35).contains(&tag),
                    "case {name:?}: expected a BCP 47 tag of 2 to 35 characters, got \
                     {language:?} of {tag}"
                );
            }
        }
    }

    /// Every ADMINISTRATIVE name the catalog's English- and French-written
    /// entries report is a name the catalog records a pronunciation of.
    ///
    /// A pronunciation belongs to a name rather than to a place, so the
    /// administrative hierarchy an address names — its country, its region, the
    /// sub-region under both the bare name the component reports and the display
    /// name administrative naming reports ([`AddressRecord::sub_region_display`]),
    /// and its locality — is shared by every place inside it and recorded once.
    /// A settlement the catalog holds whose names it records none of answers the
    /// `Phonemes` feature with nothing for them, which is the gap this table
    /// closes; the entries over the disputed territory are the documented
    /// exception, told apart by the country they are in rather than by name.
    #[test]
    fn every_administrative_name_the_catalog_reports_is_recorded() {
        /// The countries whose names this catalog records pronunciations for, by
        /// `Address$Country$Code3`.
        const PRONOUNCED_COUNTRIES: [&str; 2] = ["USA", "FRA"];

        let state = ComAmazonawsGeoplacesPlacesserviceState::default();
        let mut checked = 0_usize;
        for place in &state.places {
            let address = &place.address;
            if !PRONOUNCED_COUNTRIES.contains(&address.country_code3.as_str()) {
                continue;
            }
            for (component, name) in [
                ("Country", address.country_name.clone()),
                ("Region", address.region_name.clone()),
                ("SubRegion", address.sub_region_name.clone()),
                ("SubRegion (administrative)", address.sub_region_display()),
                ("Locality", address.locality.clone()),
            ] {
                if name.trim().is_empty() {
                    continue;
                }
                assert!(
                    transcriptions_of(&name).is_some(),
                    "case {:?}/{component}: expected the catalog to record how {name:?} \
                     is pronounced, got none",
                    place.title
                );
                checked += 1;
            }
        }
        assert!(
            checked > 0,
            "expected the catalog to report administrative names to check, got none"
        );
    }
}
