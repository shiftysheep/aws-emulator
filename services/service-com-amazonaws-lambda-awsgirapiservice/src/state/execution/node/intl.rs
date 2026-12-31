// SPDX-License-Identifier: CC0-1.0

//! `Intl` and the LOCAL TIME ZONE a run reads its clock in.
//!
//! A managed Node runtime defines `Intl` and honours `TZ`: a handler reads the local time
//! of the zone its configuration names, and formats dates and numbers through `Intl`. The
//! engine here has neither — it has no locale data and no zone database of its own, and its
//! `Date` reads whatever zone the host process is in, which is not the function's.
//!
//! So both are served from facts this emulator holds. The zone offsets are the IANA
//! database's, looked up by the host ([`super::zone_offset_ms`], which is `chrono-tz`), so a
//! named zone's offset — including its daylight-saving transitions — is that database's
//! answer and not a guess. The LOCALE data is the catalog this runtime carries
//! ([`super::locale_data`]): a formatter asked for a locale the catalog holds RESOLVES to that
//! locale and renders with its own conventions — its separators, the order it writes a numeric
//! date in, its calendar's names and where a currency's symbol sits — and a request no entry
//! answers resolves to the catalog's default, which is what a Node build reports for a locale
//! its data does not cover. A tag naming no REGION of its own is answered by the catalog's
//! locale of that language; one naming a region the catalog does not carry is not, because that
//! region's conventions are not another region's.

/// The source installing `Intl` and the local-zone reading of `Date`, evaluated once per
/// invocation after the runtime's own source, with the locale catalog read into it.
#[must_use]
pub(super) fn intl_source() -> String {
    INTL_SOURCE
        .replace("__LOCALE_CATALOG__", super::locale_data::CATALOG)
        .replace("__CURRENCIES__", super::locale_data::CURRENCIES)
        .replace("__DEFAULT_LOCALE__", super::locale_data::DEFAULT_LOCALE)
}

/// The source itself, carrying the catalog's three placeholders ([`intl_source`]).
const INTL_SOURCE: &str = r##"
'use strict';
(function () {
    var host = globalThis.__lambdaRuntime;

    // The locale data this runtime carries ([`super::locale_data`]) and the currencies beside
    // it, and the locale a request none of them answers resolves to.
    var LOCALES = __LOCALE_CATALOG__;
    var CURRENCIES = __CURRENCIES__;
    var DEFAULT_LOCALE = '__DEFAULT_LOCALE__';

    // A tag as the locale repository writes one: the language lower cased, a script with its
    // first letter capitalised, and a region upper cased.
    function canonical(tag) {
        var parts = String(tag).replace(/_/g, '-').split('-');
        var written = [];
        for (var index = 0; index < parts.length; index += 1) {
            var part = parts[index];
            if (index === 0) {
                written.push(part.toLowerCase());
            } else if (part.length === 4) {
                written.push(part.charAt(0).toUpperCase() + part.slice(1).toLowerCase());
            } else if (part.length === 2 || part.length === 3) {
                written.push(part.toUpperCase());
            } else {
                written.push(part.toLowerCase());
            }
        }
        return written.join('-');
    }

    // WHICH entry of the catalog answers `tag`, or `null` for a tag no entry answers: the tag
    // itself where the catalog holds it, and the catalog's entry for a bare LANGUAGE — a tag
    // naming no region of its own — where it holds one of that language. A tag naming a REGION
    // the catalog does not carry is answered by nothing: that region's conventions are not this
    // one's, so rendering it under another region's would be formatting a locale this runtime
    // has no data for.
    function matched(tag) {
        var named = canonical(tag);
        if (Object.prototype.hasOwnProperty.call(LOCALES, named)) {
            return named;
        }
        if (named.indexOf('-') >= 0) {
            return null;
        }
        var tags = Object.keys(LOCALES);
        for (var index = 0; index < tags.length; index += 1) {
            if (tags[index].split('-')[0] === named) {
                return tags[index];
            }
        }
        return null;
    }

    // The locale ONE request resolves to: the first of the requested tags the catalog answers,
    // and the default for a request naming none it does.
    function resolvedLocale(locales) {
        var asked = locales === undefined || locales === null
            ? []
            : (Array.isArray(locales) ? locales : [locales]);
        for (var index = 0; index < asked.length; index += 1) {
            var held = matched(asked[index]);
            if (held !== null) {
                // A request for a tag the catalog holds resolves to THAT tag, written as the
                // repository writes it.
                return { locale: canonical(asked[index]), data: LOCALES[held] };
            }
        }
        return { locale: DEFAULT_LOCALE, data: LOCALES[DEFAULT_LOCALE] };
    }

    // "Returns an array containing those of the provided locales that are supported ... without
    // having to fall back to the runtime's default locale": the requested tags this runtime
    // carries data for.
    function supportedLocalesOf(locales) {
        var asked = locales === undefined || locales === null
            ? []
            : (Array.isArray(locales) ? locales : [locales]);
        var held = [];
        for (var index = 0; index < asked.length; index += 1) {
            if (matched(asked[index]) !== null) {
                held.push(canonical(asked[index]));
            }
        }
        return held;
    }

    // The zone a run reads its local clock in: what `TZ` names, in the form a managed
    // runtime sets it (`:UTC` is the zone `UTC`), and `UTC` when it names none.
    function defaultZone() {
        var named = globalThis.process === undefined ? undefined : globalThis.process.env.TZ;
        if (typeof named !== 'string' || named === '') {
            return 'UTC';
        }
        return named.charAt(0) === ':' ? named.slice(1) : named;
    }

    // A zone written as a fixed offset from UTC, which `Intl` accepts beside a named zone.
    var FIXED_OFFSET = /^(?:GMT|UTC)?([+-])([0-9]{1,2})(?::?([0-9]{2}))?$/;

    // The offset of `zone` at the instant `time`, in milliseconds, or `null` when no zone
    // of that name exists. A named zone's offset is the IANA database's answer for that
    // instant, so a zone's daylight-saving rules are applied rather than assumed away.
    function zoneOffsetMs(zone, time) {
        if (zone === 'UTC' || zone === 'Etc/UTC' || zone === 'GMT' || zone === 'Z') {
            return 0;
        }
        var fixed = FIXED_OFFSET.exec(zone);
        if (fixed !== null) {
            var minutes = (Number(fixed[2]) * 60) + Number(fixed[3] === undefined ? 0 : fixed[3]);
            return (fixed[1] === '-' ? -minutes : minutes) * 60000;
        }
        return host.zoneOffsetMs(zone, time);
    }

    function invalidZone(zone) {
        var error = new RangeError('Invalid time zone specified: ' + zone);
        return error;
    }

    // The calendar fields of `time` in `zone`, read off the UTC fields of the instant the
    // offset shifts it to — which is what reading a clock in that zone is.
    function fieldsOf(time, zone) {
        var offset = zoneOffsetMs(zone, time);
        if (offset === null || offset === undefined) {
            throw invalidZone(zone);
        }
        var shifted = new Date(time + offset);
        return {
            year: shifted.getUTCFullYear(),
            month: shifted.getUTCMonth(),
            day: shifted.getUTCDate(),
            weekday: shifted.getUTCDay(),
            hour: shifted.getUTCHours(),
            minute: shifted.getUTCMinutes(),
            second: shifted.getUTCSeconds(),
            millisecond: shifted.getUTCMilliseconds(),
            offsetMinutes: offset / 60000
        };
    }

    function padded(value, width) {
        var text = String(Math.abs(value));
        while (text.length < width) {
            text = '0' + text;
        }
        return value < 0 ? '-' + text : text;
    }

    function hour12(hour) {
        var held = hour % 12;
        return held === 0 ? 12 : held;
    }

    function offsetName(minutes) {
        var sign = minutes < 0 ? '-' : '+';
        var held = Math.abs(minutes);
        return 'GMT' + sign + padded(Math.floor(held / 60), 1)
            + (held % 60 === 0 ? '' : ':' + padded(held % 60, 2));
    }

    // Which fields a format carries. With no option at all a date format carries the three
    // numeric date fields, which is what `Intl.DateTimeFormat` resolves an empty request to.
    function resolvedFields(options) {
        var held = options === undefined || options === null ? {} : options;
        var named = ['weekday', 'era', 'year', 'month', 'day', 'hour', 'minute', 'second',
            'timeZoneName'];
        var wanted = {};
        var any = false;
        for (var index = 0; index < named.length; index += 1) {
            if (held[named[index]] !== undefined) {
                wanted[named[index]] = held[named[index]];
                any = true;
            }
        }
        if (held.dateStyle !== undefined) {
            wanted.year = held.dateStyle === 'short' ? '2-digit' : 'numeric';
            wanted.month = held.dateStyle === 'long' || held.dateStyle === 'full'
                ? 'long'
                : 'numeric';
            wanted.day = 'numeric';
            if (held.dateStyle === 'full') {
                wanted.weekday = 'long';
            }
            any = true;
        }
        if (held.timeStyle !== undefined) {
            wanted.hour = 'numeric';
            wanted.minute = '2-digit';
            if (held.timeStyle !== 'short') {
                wanted.second = '2-digit';
            }
            any = true;
        }
        if (!any) {
            wanted.year = 'numeric';
            wanted.month = 'numeric';
            wanted.day = 'numeric';
        }
        return wanted;
    }

    function DateTimeFormat(locales, options) {
        if (!(this instanceof DateTimeFormat)) {
            return new DateTimeFormat(locales, options);
        }
        var held = options === undefined || options === null ? {} : options;
        var zone = held.timeZone === undefined || held.timeZone === null
            ? defaultZone()
            : String(held.timeZone);
        // A zone with no entry in the database is not a zone, which is what `Intl` reports
        // for one: the check happens here, where the format is built, as it does there.
        if (zoneOffsetMs(zone, Date.now()) === null) {
            throw invalidZone(zone);
        }
        var resolved = resolvedLocale(locales);
        this._locale = resolved.locale;
        this._data = resolved.data;
        this._zone = zone;
        this._fields = resolvedFields(held);
        this._hour12 = held.hour12 === undefined
            ? (held.hourCycle === undefined ? true : held.hourCycle === 'h11' || held.hourCycle === 'h12')
            : held.hour12 === true;
        this._requested = locales;
    }

    // The parts of `date` in this format's zone, in the order this format's LOCALE writes
    // them: the numeric date fields in the order its own short pattern states, with its own
    // separators, and the named fields from its own calendar.
    DateTimeFormat.prototype.formatToParts = function (date) {
        var time = date === undefined ? Date.now()
            : (date instanceof Date ? date.getTime() : Number(date));
        var fields = fieldsOf(time, this._zone);
        var data = this._data;
        var wanted = this._fields;
        var parts = [];
        var push = function (type, value) { parts.push({ type: type, value: value }); };
        if (wanted.weekday !== undefined) {
            push('weekday', wanted.weekday === 'short' || wanted.weekday === 'narrow'
                ? data.daysShort[fields.weekday]
                : data.days[fields.weekday]);
        }
        var dated = wanted.year !== undefined || wanted.month !== undefined
            || wanted.day !== undefined;
        if (dated) {
            if (parts.length > 0) {
                push('literal', ', ');
            }
            var textualMonth = wanted.month === 'long' || wanted.month === 'short';
            if (textualMonth) {
                // A month written by NAME is written in the order the locale's own long date
                // puts it; the catalog states the short numeric order alone, so the named
                // forms are written month, day, year with the separators a name takes.
                push('month', wanted.month === 'short'
                    ? data.monthsShort[fields.month]
                    : data.months[fields.month]);
                if (wanted.day !== undefined) {
                    push('literal', ' ');
                    push('day', String(fields.day));
                }
                if (wanted.year !== undefined) {
                    push('literal', ', ');
                }
            } else {
                // The locale's own short numeric pattern: the fields in its order, with the
                // literals it writes between them. A field this format does not carry is left
                // out, and so is the punctuation that would then stand on its own — which is
                // why the date's parts are collected here and trimmed before they join the
                // rest.
                var pattern = data.date;
                var dateParts = [];
                var write = function (type, value) {
                    dateParts.push({ type: type, value: value });
                };
                var at = 0;
                while (at < pattern.length) {
                    var opened = pattern.indexOf('{', at);
                    if (opened < 0) {
                        if (at < pattern.length) {
                            write('literal', pattern.slice(at));
                        }
                        break;
                    }
                    if (opened > at) {
                        write('literal', pattern.slice(at, opened));
                    }
                    var closed = pattern.indexOf('}', opened);
                    var field = pattern.slice(opened + 1, closed);
                    at = closed + 1;
                    if (field === 'y' && wanted.year !== undefined) {
                        write('year', wanted.year === '2-digit'
                            ? padded(fields.year % 100, 2)
                            : String(fields.year));
                    } else if (field === 'm' && wanted.month !== undefined) {
                        write('month', wanted.month === '2-digit'
                            ? padded(fields.month + 1, 2)
                            : String(fields.month + 1));
                    } else if (field === 'd' && wanted.day !== undefined) {
                        write('day', wanted.day === '2-digit'
                            ? padded(fields.day, 2)
                            : String(fields.day));
                    } else if (dateParts.length > 0
                        && dateParts[dateParts.length - 1].type === 'literal') {
                        // The separator that would have preceded the field goes with it.
                        dateParts.pop();
                    }
                }
                while (dateParts.length > 0 && dateParts[0].type === 'literal') {
                    dateParts.shift();
                }
                for (var kept = 0; kept < dateParts.length; kept += 1) {
                    parts.push(dateParts[kept]);
                }
            }
            if (textualMonth && wanted.year !== undefined) {
                push('year', wanted.year === '2-digit'
                    ? padded(fields.year % 100, 2)
                    : String(fields.year));
            }
        }
        var timed = wanted.hour !== undefined || wanted.minute !== undefined
            || wanted.second !== undefined;
        if (timed) {
            if (parts.length > 0) {
                push('literal', ', ');
            }
            if (wanted.hour !== undefined) {
                var shown = this._hour12 ? hour12(fields.hour) : fields.hour;
                push('hour', wanted.hour === '2-digit' && !this._hour12
                    ? padded(shown, 2)
                    : String(shown));
            }
            if (wanted.minute !== undefined) {
                if (wanted.hour !== undefined) {
                    push('literal', ':');
                }
                push('minute', padded(fields.minute, 2));
            }
            if (wanted.second !== undefined) {
                if (wanted.hour !== undefined || wanted.minute !== undefined) {
                    push('literal', ':');
                }
                push('second', padded(fields.second, 2));
            }
            if (this._hour12 && wanted.hour !== undefined) {
                push('literal', ' ');
                push('dayPeriod', fields.hour < 12
                    ? data.dayPeriods[0]
                    : data.dayPeriods[1]);
            }
        }
        if (wanted.timeZoneName !== undefined) {
            push('literal', ' ');
            push('timeZoneName', offsetName(fields.offsetMinutes));
        }
        return parts;
    };

    DateTimeFormat.prototype.format = function (date) {
        return this.formatToParts(date)
            .map(function (part) { return part.value; })
            .join('');
    };

    DateTimeFormat.prototype.resolvedOptions = function () {
        var resolved = {
            locale: this._locale,
            calendar: 'gregory',
            numberingSystem: 'latn',
            timeZone: this._zone
        };
        var names = Object.keys(this._fields);
        for (var index = 0; index < names.length; index += 1) {
            resolved[names[index]] = this._fields[names[index]];
        }
        if (this._fields.hour !== undefined) {
            resolved.hour12 = this._hour12;
            resolved.hourCycle = this._hour12 ? 'h12' : 'h23';
        }
        return resolved;
    };

    DateTimeFormat.prototype.formatRange = function (from, to) {
        return this.format(from) + ' – ' + this.format(to);
    };

    DateTimeFormat.supportedLocalesOf = supportedLocalesOf;

    // What ONE currency is written with in this locale: the symbol the locale itself states
    // for it where it states one, the currency's own symbol where the locale does not, and the
    // code itself for a currency this runtime carries no symbol for — which is what a locale
    // with no symbol of its own for a currency writes.
    function currencySymbol(data, code) {
        var named = String(code).toUpperCase();
        if (data.currencySymbols !== undefined
            && Object.prototype.hasOwnProperty.call(data.currencySymbols, named)) {
            return data.currencySymbols[named];
        }
        if (Object.prototype.hasOwnProperty.call(CURRENCIES, named)) {
            return CURRENCIES[named].symbol;
        }
        return named;
    }

    // How many fraction digits an amount in `code` is written with: the minor units of that
    // currency, and two for a currency this runtime carries no entry for.
    function currencyDigits(code) {
        var named = String(code).toUpperCase();
        return Object.prototype.hasOwnProperty.call(CURRENCIES, named)
            ? CURRENCIES[named].digits
            : 2;
    }

    function NumberFormat(locales, options) {
        if (!(this instanceof NumberFormat)) {
            return new NumberFormat(locales, options);
        }
        var held = options === undefined || options === null ? {} : options;
        var resolved = resolvedLocale(locales);
        this._locale = resolved.locale;
        this._data = resolved.data;
        this._style = held.style === undefined ? 'decimal' : held.style;
        this._currency = held.currency;
        // "Currency code is required with currency style": an amount in no currency has no
        // symbol and no minor unit to be written with, so the request is refused rather than
        // answered with a bare number under a currency format.
        if (this._style === 'currency' && this._currency === undefined) {
            var missing = new TypeError('Currency code is required with currency style.');
            throw missing;
        }
        // "The number of fraction digits to use": a currency amount is written with the
        // minor units of its own currency unless the request states otherwise, which is what
        // makes an amount in a currency with no minor unit carry no fraction digits.
        var currencyFraction = this._style === 'currency' && this._currency !== undefined
            ? currencyDigits(this._currency)
            : null;
        this._minimumFractionDigits = held.minimumFractionDigits === undefined
            ? (currencyFraction === null ? 0 : currencyFraction)
            : Number(held.minimumFractionDigits);
        this._maximumFractionDigits = held.maximumFractionDigits === undefined
            ? (currencyFraction === null
                ? Math.max(3, this._minimumFractionDigits)
                : Math.max(currencyFraction, this._minimumFractionDigits))
            : Number(held.maximumFractionDigits);
        this._useGrouping = held.useGrouping !== false;
        this._currencyDisplay = held.currencyDisplay === undefined
            ? 'symbol'
            : held.currencyDisplay;
    }

    // `whole` with this locale's own grouping applied: its primary group nearest the decimal
    // separator and its secondary group above that, which is what writes the South Asian
    // grouping as well as the three-digit one.
    function grouped(whole, data) {
        var primary = data.groups[0];
        var secondary = data.groups.length > 1 ? data.groups[1] : primary;
        if (whole.length <= primary) {
            return whole;
        }
        var parts = [whole.slice(whole.length - primary)];
        var left = whole.slice(0, whole.length - primary);
        while (left.length > secondary) {
            parts.unshift(left.slice(left.length - secondary));
            left = left.slice(0, left.length - secondary);
        }
        parts.unshift(left);
        return parts.join(data.group);
    }

    NumberFormat.prototype.format = function (value) {
        var number = Number(value);
        var data = this._data;
        if (!isFinite(number)) {
            return String(number);
        }
        var scaled = this._style === 'percent' ? number * 100 : number;
        var text = Math.abs(scaled).toFixed(this._maximumFractionDigits);
        var split = text.split('.');
        var fraction = split.length > 1 ? split[1].replace(/0+$/, '') : '';
        while (fraction.length < this._minimumFractionDigits) {
            fraction += '0';
        }
        var whole = split[0];
        if (this._useGrouping) {
            whole = grouped(whole, data);
        }
        var body = whole + (fraction === '' ? '' : data.decimal + fraction);
        var sign = scaled < 0 ? '-' : '';
        if (this._style === 'percent') {
            return sign + body + '%';
        }
        if (this._style !== 'currency' || this._currency === undefined) {
            return sign + body;
        }
        var symbol = this._currencyDisplay === 'code'
            ? String(this._currency).toUpperCase()
            : currencySymbol(data, this._currency);
        if (this._currencyDisplay === 'none') {
            return sign + body;
        }
        var placement = data.currency;
        if (placement === 'after') {
            return sign + body + symbol;
        }
        if (placement === 'afterSpace') {
            return sign + body + '\u00a0' + symbol;
        }
        if (placement === 'beforeSpace') {
            return sign + symbol + '\u00a0' + body;
        }
        // A negative amount is written with its sign in front of the symbol, which is where
        // the locales' own patterns put it.
        return sign + symbol + body;
    };

    // The PARTS of one formatted number, each under the type the formatter gives it: the sign,
    // the integer's own digits split at the locale's groups, its separators, the fraction and
    // the currency symbol where one is written. What `format` joins, this hands over whole, so
    // a program reading one part of a number reads the part this locale wrote.
    NumberFormat.prototype.formatToParts = function (value) {
        var number = Number(value);
        var data = this._data;
        if (!isFinite(number)) {
            return [{ type: Number.isNaN(number) ? 'nan' : 'infinity', value: String(number) }];
        }
        var scaled = this._style === 'percent' ? number * 100 : number;
        var split = Math.abs(scaled).toFixed(this._maximumFractionDigits).split('.');
        var fraction = split.length > 1 ? split[1].replace(/0+$/, '') : '';
        while (fraction.length < this._minimumFractionDigits) {
            fraction += '0';
        }
        var parts = [];
        if (scaled < 0) {
            parts.push({ type: 'minusSign', value: '-' });
        }
        // The integer's groups, written as the digits of each group with this locale's own
        // group separator between them.
        var grouping = this._useGrouping ? grouped(split[0], data) : split[0];
        var digits = grouping.split(data.group);
        for (var index = 0; index < digits.length; index += 1) {
            if (index > 0) {
                parts.push({ type: 'group', value: data.group });
            }
            parts.push({ type: 'integer', value: digits[index] });
        }
        if (fraction !== '') {
            parts.push({ type: 'decimal', value: data.decimal });
            parts.push({ type: 'fraction', value: fraction });
        }
        if (this._style === 'percent') {
            parts.push({ type: 'percentSign', value: '%' });
            return parts;
        }
        if (this._style !== 'currency' || this._currency === undefined
            || this._currencyDisplay === 'none') {
            return parts;
        }
        var symbol = {
            type: 'currency',
            value: this._currencyDisplay === 'code'
                ? String(this._currency).toUpperCase()
                : currencySymbol(data, this._currency)
        };
        var placement = data.currency;
        if (placement === 'after' || placement === 'afterSpace') {
            if (placement === 'afterSpace') {
                parts.push({ type: 'literal', value: '\u00a0' });
            }
            parts.push(symbol);
            return parts;
        }
        // The symbol stands in front of the amount and behind its sign, which is where the
        // locales' own patterns put it.
        var at = parts.length > 0 && parts[0].type === 'minusSign' ? 1 : 0;
        if (placement === 'beforeSpace') {
            parts.splice(at, 0, symbol, { type: 'literal', value: '\u00a0' });
        } else {
            parts.splice(at, 0, symbol);
        }
        return parts;
    };

    NumberFormat.prototype.resolvedOptions = function () {
        return {
            locale: this._locale,
            numberingSystem: 'latn',
            style: this._style,
            currency: this._currency,
            minimumIntegerDigits: 1,
            minimumFractionDigits: this._minimumFractionDigits,
            maximumFractionDigits: this._maximumFractionDigits,
            useGrouping: this._useGrouping
        };
    };

    NumberFormat.supportedLocalesOf = supportedLocalesOf;

    function Collator(locales, options) {
        if (!(this instanceof Collator)) {
            return new Collator(locales, options);
        }
        var held = options === undefined || options === null ? {} : options;
        var resolved = resolvedLocale(locales);
        this._locale = resolved.locale;
        this._numeric = held.numeric === true;
        this._caseless = held.sensitivity === 'base' || held.sensitivity === 'accent';
    }

    Collator.prototype.compare = function (first, second) {
        var left = this._caseless ? String(first).toLowerCase() : String(first);
        var right = this._caseless ? String(second).toLowerCase() : String(second);
        if (this._numeric) {
            var leftNumber = Number(left);
            var rightNumber = Number(right);
            if (isFinite(leftNumber) && isFinite(rightNumber) && leftNumber !== rightNumber) {
                return leftNumber < rightNumber ? -1 : 1;
            }
        }
        if (left === right) {
            return 0;
        }
        return left < right ? -1 : 1;
    };

    Collator.prototype.resolvedOptions = function () {
        return {
            locale: this._locale,
            usage: 'sort',
            sensitivity: this._caseless ? 'base' : 'variant',
            numeric: this._numeric
        };
    };

    Collator.supportedLocalesOf = supportedLocalesOf;

    globalThis.Intl = {
        DateTimeFormat: DateTimeFormat,
        NumberFormat: NumberFormat,
        Collator: Collator,
        getCanonicalLocales: function (locales) {
            var asked = locales === undefined || locales === null
                ? []
                : (Array.isArray(locales) ? locales : [locales]);
            return asked.map(canonical);
        },
        // "Returns an array containing the supported calendar, collation, currency, numbering
        // system, or unit values supported by this implementation": what this runtime's own
        // data carries of each.
        supportedValuesOf: function (key) {
            if (key === 'currency') {
                return Object.keys(CURRENCIES).sort();
            }
            if (key === 'calendar') {
                return ['gregory'];
            }
            if (key === 'numberingSystem') {
                return ['latn'];
            }
            if (key === 'collation') {
                return ['default'];
            }
            if (key === 'timeZone' || key === 'unit') {
                return [];
            }
            var error = new RangeError('invalid key : ' + String(key));
            throw error;
        }
    };

    // The LOCAL clock a run reads. The engine's own local time is the host process's, which
    // is not the function's: every reading below is the zone `TZ` names, so a handler that
    // reads a local field sees the zone its configuration sets.
    var local = function (time) {
        var offset = zoneOffsetMs(defaultZone(), time);
        return new Date(time + (offset === null ? 0 : offset));
    };
    var readings = [
        ['getFullYear', 'getUTCFullYear'],
        ['getMonth', 'getUTCMonth'],
        ['getDate', 'getUTCDate'],
        ['getDay', 'getUTCDay'],
        ['getHours', 'getUTCHours'],
        ['getMinutes', 'getUTCMinutes'],
        ['getSeconds', 'getUTCSeconds'],
        ['getMilliseconds', 'getUTCMilliseconds']
    ];
    for (var reading = 0; reading < readings.length; reading += 1) {
        (function (pair) {
            Date.prototype[pair[0]] = function () {
                return local(this.getTime())[pair[1]]();
            };
        })(readings[reading]);
    }
    Date.prototype.getTimezoneOffset = function () {
        var offset = zoneOffsetMs(defaultZone(), this.getTime());
        return -(offset === null ? 0 : offset) / 60000;
    };
    // The STAMPED readings, re-based the same way: a date, a time and the two together are
    // read in the zone `TZ` names, with that zone's offset at that instant and the zone's
    // own name — which is what the reading names a zone by here, the display names of the
    // locale data a managed runtime carries not being part of the zone database.
    function offsetStamp(minutes) {
        var sign = minutes < 0 ? '-' : '+';
        var held = Math.abs(minutes);
        return 'GMT' + sign + padded(Math.floor(held / 60), 2) + padded(held % 60, 2);
    }
    // The English names `Date`'s own stamped readings are written with, which are the
    // language of those readings rather than of a locale: "toDateString ... in English".
    var STAMP_MONTHS = LOCALES[DEFAULT_LOCALE].monthsShort;
    var STAMP_DAYS = LOCALES[DEFAULT_LOCALE].daysShort;
    Date.prototype.toDateString = function () {
        if (Number.isNaN(this.getTime())) {
            return 'Invalid Date';
        }
        var fields = fieldsOf(this.getTime(), defaultZone());
        return STAMP_DAYS[fields.weekday] + ' ' + STAMP_MONTHS[fields.month]
            + ' ' + padded(fields.day, 2) + ' ' + padded(fields.year, 4);
    };
    Date.prototype.toTimeString = function () {
        if (Number.isNaN(this.getTime())) {
            return 'Invalid Date';
        }
        var fields = fieldsOf(this.getTime(), defaultZone());
        return padded(fields.hour, 2) + ':' + padded(fields.minute, 2) + ':'
            + padded(fields.second, 2) + ' ' + offsetStamp(fields.offsetMinutes)
            + ' (' + defaultZone() + ')';
    };
    Date.prototype.toString = function () {
        if (Number.isNaN(this.getTime())) {
            return 'Invalid Date';
        }
        return this.toDateString() + ' ' + this.toTimeString();
    };
    Date.prototype.toLocaleDateString = function (locales, options) {
        return new DateTimeFormat(locales, options === undefined
            ? { year: 'numeric', month: 'numeric', day: 'numeric' }
            : options).format(this);
    };
    Date.prototype.toLocaleTimeString = function (locales, options) {
        return new DateTimeFormat(locales, options === undefined
            ? { hour: 'numeric', minute: '2-digit', second: '2-digit' }
            : options).format(this);
    };
    Date.prototype.toLocaleString = function (locales, options) {
        return new DateTimeFormat(locales, options === undefined
            ? {
                year: 'numeric', month: 'numeric', day: 'numeric',
                hour: 'numeric', minute: '2-digit', second: '2-digit'
            }
            : options).format(this);
    };
    // "Returns a string with a language-sensitive representation of this number", which is the
    // locale's own number formatting.
    Number.prototype.toLocaleString = function (locales, options) {
        return new NumberFormat(locales, options).format(Number(this));
    };
})();
"##;
