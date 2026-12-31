// SPDX-License-Identifier: CC0-1.0

//! The LOCALE DATA this runtime's `Intl` formats with, and the currency facts beside it.
//!
//! A managed `nodejs*` runtime is a stock Node build carrying the whole locale repository, so a
//! formatter asked for a locale resolves to THAT locale and renders with its own conventions —
//! its decimal and grouping separators, the order its numeric dates are written in, its month
//! and weekday names, and where a currency's symbol sits relative to the amount. The engine
//! embedded here carries no such repository, so the conventions of each locale this runtime
//! carries are stated here and the formatters read them ([`super::intl`]).
//!
//! Source: the Common Locale Data Repository's own entries for each locale — `decimal` and
//! `group` of its number symbols, its `standard` currency pattern, the short numeric date
//! pattern of its Gregorian calendar, and the wide and abbreviated month, weekday and
//! day-period names of that calendar — with the currency symbols each locale states for the
//! currencies it names its own symbol for, and the minor-unit digits of ISO 4217.
//!
//! A locale the catalog does not carry is not a locale this runtime has data for: a formatter
//! asked for one resolves to the runtime's default ([`DEFAULT_LOCALE`]) rather than rendering
//! another locale's conventions under its name, and `supportedLocalesOf` leaves it out — which
//! is what a Node build reports for a locale its data does not cover. A tag naming no REGION of
//! its own is answered by the entry of that language the catalog holds.

/// The locale a request no entry of the catalog answers resolves to.
pub(super) const DEFAULT_LOCALE: &str = "en-US";

/// The catalog itself, as the JSON document [`super::intl`] reads it from.
///
/// Each entry is one locale tag against the conventions that locale states:
///
/// * `decimal` and `group`: the separators its numbers are written with, and `groups` the
///   sizes of its integer groups — the primary group nearest the decimal separator and the
///   size of every group above it, which differ in the South Asian grouping.
/// * `date`: its SHORT numeric date, as the pattern the fields are written into.
/// * `months`, `monthsShort`, `days`, `daysShort`, `dayPeriods`: the wide and abbreviated
///   names of its Gregorian calendar, the weekdays beginning at Sunday as `Date` numbers one.
/// * `currency`: where the symbol sits — `before`, `beforeSpace`, `after` or `afterSpace`,
///   the four shapes the locales' own currency patterns take, the spaced ones carrying the
///   no-break space those patterns are written with.
/// * `currencySymbols`: the symbol this locale states for a currency it names one for; a
///   currency it names none for is written with the symbol the currency itself carries
///   ([`CURRENCIES`]).
pub(super) const CATALOG: &str = r##"{
  "en-US": {
    "decimal": ".", "group": ",", "groups": [3, 3],
    "date": "{m}/{d}/{y}",
    "months": ["January", "February", "March", "April", "May", "June", "July", "August",
      "September", "October", "November", "December"],
    "monthsShort": ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct",
      "Nov", "Dec"],
    "days": ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
    "daysShort": ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    "dayPeriods": ["AM", "PM"],
    "currency": "before",
    "currencySymbols": { "USD": "$" }
  },
  "en-GB": {
    "decimal": ".", "group": ",", "groups": [3, 3],
    "date": "{d}/{m}/{y}",
    "months": ["January", "February", "March", "April", "May", "June", "July", "August",
      "September", "October", "November", "December"],
    "monthsShort": ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct",
      "Nov", "Dec"],
    "days": ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
    "daysShort": ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    "dayPeriods": ["am", "pm"],
    "currency": "before",
    "currencySymbols": { "GBP": "£", "USD": "US$" }
  },
  "en-IN": {
    "decimal": ".", "group": ",", "groups": [3, 2],
    "date": "{d}/{m}/{y}",
    "months": ["January", "February", "March", "April", "May", "June", "July", "August",
      "September", "October", "November", "December"],
    "monthsShort": ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct",
      "Nov", "Dec"],
    "days": ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
    "daysShort": ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    "dayPeriods": ["am", "pm"],
    "currency": "before",
    "currencySymbols": { "INR": "₹" }
  },
  "ja-JP": {
    "decimal": ".", "group": ",", "groups": [3, 3],
    "date": "{y}/{m}/{d}",
    "months": ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月",
      "12月"],
    "monthsShort": ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月",
      "11月", "12月"],
    "days": ["日曜日", "月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日"],
    "daysShort": ["日", "月", "火", "水", "木", "金", "土"],
    "dayPeriods": ["午前", "午後"],
    "currency": "before",
    "currencySymbols": { "JPY": "￥" }
  },
  "ko-KR": {
    "decimal": ".", "group": ",", "groups": [3, 3],
    "date": "{y}. {m}. {d}.",
    "months": ["1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월",
      "12월"],
    "monthsShort": ["1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월",
      "11월", "12월"],
    "days": ["일요일", "월요일", "화요일", "수요일", "목요일", "금요일", "토요일"],
    "daysShort": ["일", "월", "화", "수", "목", "금", "토"],
    "dayPeriods": ["오전", "오후"],
    "currency": "before",
    "currencySymbols": { "KRW": "₩" }
  },
  "zh-CN": {
    "decimal": ".", "group": ",", "groups": [3, 3],
    "date": "{y}/{m}/{d}",
    "months": ["一月", "二月", "三月", "四月", "五月", "六月", "七月", "八月", "九月", "十月",
      "十一月", "十二月"],
    "monthsShort": ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月",
      "11月", "12月"],
    "days": ["星期日", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六"],
    "daysShort": ["周日", "周一", "周二", "周三", "周四", "周五", "周六"],
    "dayPeriods": ["上午", "下午"],
    "currency": "before",
    "currencySymbols": { "CNY": "¥" }
  },
  "de-DE": {
    "decimal": ",", "group": ".", "groups": [3, 3],
    "date": "{d}.{m}.{y}",
    "months": ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August",
      "September", "Oktober", "November", "Dezember"],
    "monthsShort": ["Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt",
      "Nov", "Dez"],
    "days": ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag",
      "Samstag"],
    "daysShort": ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"],
    "dayPeriods": ["AM", "PM"],
    "currency": "afterSpace",
    "currencySymbols": { "EUR": "€" }
  },
  "fr-FR": {
    "decimal": ",", "group": "\u202f", "groups": [3, 3],
    "date": "{d}/{m}/{y}",
    "months": ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août",
      "septembre", "octobre", "novembre", "décembre"],
    "monthsShort": ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août",
      "sept.", "oct.", "nov.", "déc."],
    "days": ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"],
    "daysShort": ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."],
    "dayPeriods": ["AM", "PM"],
    "currency": "afterSpace",
    "currencySymbols": { "EUR": "€" }
  },
  "es-ES": {
    "decimal": ",", "group": ".", "groups": [3, 3],
    "date": "{d}/{m}/{y}",
    "months": ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto",
      "septiembre", "octubre", "noviembre", "diciembre"],
    "monthsShort": ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct",
      "nov", "dic"],
    "days": ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"],
    "daysShort": ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"],
    "dayPeriods": ["a. m.", "p. m."],
    "currency": "afterSpace",
    "currencySymbols": { "EUR": "€" }
  },
  "it-IT": {
    "decimal": ",", "group": ".", "groups": [3, 3],
    "date": "{d}/{m}/{y}",
    "months": ["gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio",
      "agosto", "settembre", "ottobre", "novembre", "dicembre"],
    "monthsShort": ["gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott",
      "nov", "dic"],
    "days": ["domenica", "lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato"],
    "daysShort": ["dom", "lun", "mar", "mer", "gio", "ven", "sab"],
    "dayPeriods": ["AM", "PM"],
    "currency": "afterSpace",
    "currencySymbols": { "EUR": "€" }
  },
  "pt-BR": {
    "decimal": ",", "group": ".", "groups": [3, 3],
    "date": "{d}/{m}/{y}",
    "months": ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto",
      "setembro", "outubro", "novembro", "dezembro"],
    "monthsShort": ["jan.", "fev.", "mar.", "abr.", "mai.", "jun.", "jul.", "ago.", "set.",
      "out.", "nov.", "dez."],
    "days": ["domingo", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira",
      "sexta-feira", "sábado"],
    "daysShort": ["dom.", "seg.", "ter.", "qua.", "qui.", "sex.", "sáb."],
    "dayPeriods": ["AM", "PM"],
    "currency": "beforeSpace",
    "currencySymbols": { "BRL": "R$" }
  },
  "nl-NL": {
    "decimal": ",", "group": ".", "groups": [3, 3],
    "date": "{d}-{m}-{y}",
    "months": ["januari", "februari", "maart", "april", "mei", "juni", "juli", "augustus",
      "september", "oktober", "november", "december"],
    "monthsShort": ["jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt",
      "nov", "dec"],
    "days": ["zondag", "maandag", "dinsdag", "woensdag", "donderdag", "vrijdag", "zaterdag"],
    "daysShort": ["zo", "ma", "di", "wo", "do", "vr", "za"],
    "dayPeriods": ["a.m.", "p.m."],
    "currency": "beforeSpace",
    "currencySymbols": { "EUR": "€" }
  },
  "ru-RU": {
    "decimal": ",", "group": "\u00a0", "groups": [3, 3],
    "date": "{d}.{m}.{y}",
    "months": ["январь", "февраль", "март", "апрель", "май", "июнь", "июль", "август",
      "сентябрь", "октябрь", "ноябрь", "декабрь"],
    "monthsShort": ["янв.", "февр.", "март", "апр.", "май", "июнь", "июль", "авг.",
      "сент.", "окт.", "нояб.", "дек."],
    "days": ["воскресенье", "понедельник", "вторник", "среда", "четверг", "пятница",
      "суббота"],
    "daysShort": ["вс", "пн", "вт", "ср", "чт", "пт", "сб"],
    "dayPeriods": ["AM", "PM"],
    "currency": "afterSpace",
    "currencySymbols": { "RUB": "₽" }
  },
  "pl-PL": {
    "decimal": ",", "group": "\u00a0", "groups": [3, 3],
    "date": "{d}.{m}.{y}",
    "months": ["styczeń", "luty", "marzec", "kwiecień", "maj", "czerwiec", "lipiec",
      "sierpień", "wrzesień", "październik", "listopad", "grudzień"],
    "monthsShort": ["sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź",
      "lis", "gru"],
    "days": ["niedziela", "poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota"],
    "daysShort": ["niedz.", "pon.", "wt.", "śr.", "czw.", "pt.", "sob."],
    "dayPeriods": ["AM", "PM"],
    "currency": "afterSpace",
    "currencySymbols": { "PLN": "zł" }
  },
  "sv-SE": {
    "decimal": ",", "group": "\u00a0", "groups": [3, 3],
    "date": "{y}-{m}-{d}",
    "months": ["januari", "februari", "mars", "april", "maj", "juni", "juli", "augusti",
      "september", "oktober", "november", "december"],
    "monthsShort": ["jan.", "feb.", "mars", "apr.", "maj", "juni", "juli", "aug.", "sep.",
      "okt.", "nov.", "dec."],
    "days": ["söndag", "måndag", "tisdag", "onsdag", "torsdag", "fredag", "lördag"],
    "daysShort": ["sön", "mån", "tis", "ons", "tors", "fre", "lör"],
    "dayPeriods": ["fm", "em"],
    "currency": "afterSpace",
    "currencySymbols": { "SEK": "kr" }
  },
  "tr-TR": {
    "decimal": ",", "group": ".", "groups": [3, 3],
    "date": "{d}.{m}.{y}",
    "months": ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos",
      "Eylül", "Ekim", "Kasım", "Aralık"],
    "monthsShort": ["Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki",
      "Kas", "Ara"],
    "days": ["Pazar", "Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi"],
    "daysShort": ["Paz", "Pzt", "Sal", "Çar", "Per", "Cum", "Cmt"],
    "dayPeriods": ["ÖÖ", "ÖS"],
    "currency": "afterSpace",
    "currencySymbols": { "TRY": "₺" }
  },
  "hi-IN": {
    "decimal": ".", "group": ",", "groups": [3, 2],
    "date": "{d}/{m}/{y}",
    "months": ["जनवरी", "फ़रवरी", "मार्च", "अप्रैल", "मई", "जून", "जुलाई", "अगस्त", "सितंबर",
      "अक्तूबर", "नवंबर", "दिसंबर"],
    "monthsShort": ["जन॰", "फ़र॰", "मार्च", "अप्रैल", "मई", "जून", "जुल॰", "अग॰", "सित॰",
      "अक्तू॰", "नव॰", "दिस॰"],
    "days": ["रविवार", "सोमवार", "मंगलवार", "बुधवार", "गुरुवार", "शुक्रवार", "शनिवार"],
    "daysShort": ["रवि", "सोम", "मंगल", "बुध", "गुरु", "शुक्र", "शनि"],
    "dayPeriods": ["am", "pm"],
    "currency": "before",
    "currencySymbols": { "INR": "₹" }
  }
}"##;

/// The symbol and the minor-unit digits each currency carries of its own, for the currencies a
/// locale states no symbol of its own for.
///
/// `symbol` is the currency's own sign and `digits` the minor units ISO 4217 states for it,
/// which is how many fraction digits an amount in it is written with — two for most, none for
/// the currencies whose minor unit is not used.
pub(super) const CURRENCIES: &str = r##"{
  "USD": { "symbol": "$", "digits": 2 },
  "EUR": { "symbol": "€", "digits": 2 },
  "GBP": { "symbol": "£", "digits": 2 },
  "JPY": { "symbol": "¥", "digits": 0 },
  "KRW": { "symbol": "₩", "digits": 0 },
  "CNY": { "symbol": "CN¥", "digits": 2 },
  "INR": { "symbol": "₹", "digits": 2 },
  "RUB": { "symbol": "₽", "digits": 2 },
  "BRL": { "symbol": "R$", "digits": 2 },
  "CAD": { "symbol": "CA$", "digits": 2 },
  "AUD": { "symbol": "A$", "digits": 2 },
  "NZD": { "symbol": "NZ$", "digits": 2 },
  "CHF": { "symbol": "CHF", "digits": 2 },
  "SEK": { "symbol": "SEK", "digits": 2 },
  "NOK": { "symbol": "NOK", "digits": 2 },
  "DKK": { "symbol": "DKK", "digits": 2 },
  "PLN": { "symbol": "PLN", "digits": 2 },
  "TRY": { "symbol": "TRY", "digits": 2 },
  "MXN": { "symbol": "MX$", "digits": 2 },
  "ZAR": { "symbol": "ZAR", "digits": 2 },
  "SGD": { "symbol": "SGD", "digits": 2 },
  "HKD": { "symbol": "HK$", "digits": 2 },
  "TWD": { "symbol": "NT$", "digits": 2 },
  "THB": { "symbol": "THB", "digits": 2 },
  "IDR": { "symbol": "IDR", "digits": 2 },
  "ILS": { "symbol": "₪", "digits": 2 },
  "VND": { "symbol": "₫", "digits": 0 },
  "CLP": { "symbol": "CLP", "digits": 0 },
  "ISK": { "symbol": "ISK", "digits": 0 },
  "HUF": { "symbol": "HUF", "digits": 2 },
  "CZK": { "symbol": "CZK", "digits": 2 },
  "AED": { "symbol": "AED", "digits": 2 },
  "SAR": { "symbol": "SAR", "digits": 2 },
  "BHD": { "symbol": "BHD", "digits": 3 },
  "KWD": { "symbol": "KWD", "digits": 3 },
  "JOD": { "symbol": "JOD", "digits": 3 },
  "TND": { "symbol": "TND", "digits": 3 }
}"##;

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry of the catalog states the whole set of conventions a formatter reads off
    /// one, and the names of its calendar are as many as the calendar has — so no locale is
    /// carried half-stated, and none can be resolved to and then rendered with another's.
    #[test]
    fn every_carried_locale_states_its_whole_conventions() {
        let catalog: ::serde_json::Map<String, ::serde_json::Value> =
            ::serde_json::from_str(CATALOG).expect("the catalog is a JSON object");
        assert!(
            catalog.contains_key(DEFAULT_LOCALE),
            "the default locale {DEFAULT_LOCALE:?} must be carried, got {:?}",
            catalog.keys().collect::<Vec<&String>>()
        );
        for (tag, entry) in &catalog {
            for named in ["decimal", "group", "date", "currency"] {
                assert!(
                    entry.get(named).and_then(::serde_json::Value::as_str).is_some(),
                    "case {tag:?}: expected {named:?} to be stated, got {entry}"
                );
            }
            for (named, owed) in [
                ("groups", 2),
                ("months", 12),
                ("monthsShort", 12),
                ("days", 7),
                ("daysShort", 7),
                ("dayPeriods", 2),
            ] {
                let held = entry
                    .get(named)
                    .and_then(::serde_json::Value::as_array)
                    .map(Vec::len);
                assert_eq!(
                    held,
                    Some(owed),
                    "case {tag:?}: expected {owed} entries of {named:?}, got {held:?}"
                );
            }
            let date = entry
                .get("date")
                .and_then(::serde_json::Value::as_str)
                .unwrap_or_default();
            for field in ["{y}", "{m}", "{d}"] {
                assert!(
                    date.contains(field),
                    "case {tag:?}: the numeric date pattern must write {field}, got {date:?}"
                );
            }
            let placement = entry
                .get("currency")
                .and_then(::serde_json::Value::as_str)
                .unwrap_or_default();
            assert!(
                ["before", "beforeSpace", "after", "afterSpace"].contains(&placement),
                "case {tag:?}: {placement:?} is not one of the four currency placements"
            );
        }
    }

    /// Every currency states a symbol and the fraction digits its minor unit gives it, so an
    /// amount in one is written with the digits that currency is written with.
    #[test]
    fn every_currency_states_its_symbol_and_digits() {
        let currencies: ::serde_json::Map<String, ::serde_json::Value> =
            ::serde_json::from_str(CURRENCIES).expect("the currencies are a JSON object");
        for (code, entry) in &currencies {
            assert_eq!(
                code.len(),
                3,
                "case {code:?}: a currency is named by its three-letter code"
            );
            let symbol = entry.get("symbol").and_then(::serde_json::Value::as_str);
            assert!(
                symbol.is_some_and(|held| !held.is_empty()),
                "case {code:?}: expected a symbol, got {entry}"
            );
            let digits = entry.get("digits").and_then(::serde_json::Value::as_u64);
            assert!(
                digits.is_some_and(|held| held <= 3),
                "case {code:?}: expected the minor-unit digits, got {entry}"
            );
        }
    }
}
