// SPDX-License-Identifier: CC0-1.0

//! `Temporal`, the date and time API the Node release lines that carry it define as a GLOBAL.
//!
//! A managed `nodejs*` runtime is a stock Node build of its release line, and from the line
//! this emulator installs it for ([`FIRST_MAJOR`]) that build defines `Temporal` on the global
//! object — so a handler written for such a runtime reaches it without importing anything, and
//! has to here. The engine embedded here defines no such global, so the API is built in the
//! runtime's own JavaScript over the arithmetic of the proleptic Gregorian calendar.
//!
//! What is here is the calendar and clock arithmetic itself: a plain date, a plain time, the
//! two together, a duration, an instant, and the readings of the clock a run is given. Every
//! answer is computed from the fields the caller handed over — nothing is synthesised and no
//! instant is read from anywhere but the clock the host already answers the run's `Date` from.
//!
//! A line BEFORE that one defines no such global, and this runtime installs none for it: a
//! handler deployed on it reads `Temporal` as the undeclared name it is on that release, which
//! is what tells a developer the runtime they chose does not carry the API.
//!
//! Source: the Temporal API as ECMA-402's `Temporal` proposal defines it — the overflow
//! handling of `from` (`constrain` clamps a field to the range its other fields allow,
//! `reject` throws a `RangeError`), the order date arithmetic applies its units in (years,
//! then months, then weeks and days), and the ISO 8601 forms each type is written in.
//!
//! A refusal is part of that API too, so each one here is WORDED as the runtime words it: a
//! fixed reason sentence under the prefix the engine puts in front of every Temporal refusal,
//! naming the field that is out of range and never the value that was refused, and telling a
//! field read off TEXT apart from a field the caller handed over — which is what lets a
//! handler tell an unreadable date string apart from a date naming a day its month does not
//! have.

/// The first Node release line whose build defines `Temporal` as a global, by the major
/// version a `Runtime` identifier states.
pub(super) const FIRST_MAJOR: u32 = 26;

/// Whether the runtime `major` names carries `Temporal`: the line above and every line after
/// it. A `Runtime` whose line cannot be read carries nothing.
#[must_use]
pub(super) fn carried_by(major: &str) -> bool {
    major.parse::<u32>().is_ok_and(|line| line >= FIRST_MAJOR)
}

/// The source installing `Temporal`, evaluated once per execution environment of a runtime
/// that carries it.
pub(super) const TEMPORAL_SOURCE: &str = r##"
'use strict';
(function () {
    // ------------------------------------------------------------ calendar arithmetic

    function isLeapYear(year) {
        return (year % 4 === 0 && year % 100 !== 0) || year % 400 === 0;
    }

    var MONTH_LENGTHS = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

    function daysInMonth(year, month) {
        if (month === 2) {
            return isLeapYear(year) ? 29 : 28;
        }
        return MONTH_LENGTHS[month - 1];
    }

    // The day number of a date, counted from the epoch: Howard Hinnant's `days_from_civil`,
    // which is exact for every proleptic Gregorian date.
    function epochDayOf(year, month, day) {
        var shifted = month <= 2 ? year - 1 : year;
        var era = Math.floor(shifted / 400);
        var yearOfEra = shifted - era * 400;
        var dayOfYear = Math.floor((153 * (month + (month > 2 ? -3 : 9)) + 2) / 5) + day - 1;
        var dayOfEra = yearOfEra * 365 + Math.floor(yearOfEra / 4)
            - Math.floor(yearOfEra / 100) + dayOfYear;
        return era * 146097 + dayOfEra - 719468;
    }

    // ... and its inverse, `civil_from_days`.
    function dateOfEpochDay(held) {
        var shifted = held + 719468;
        var era = Math.floor(shifted / 146097);
        var dayOfEra = shifted - era * 146097;
        var yearOfEra = Math.floor(
            (dayOfEra - Math.floor(dayOfEra / 1460) + Math.floor(dayOfEra / 36524)
                - Math.floor(dayOfEra / 146096)) / 365
        );
        var year = yearOfEra + era * 400;
        var dayOfYear = dayOfEra - (365 * yearOfEra + Math.floor(yearOfEra / 4)
            - Math.floor(yearOfEra / 100));
        var shiftedMonth = Math.floor((5 * dayOfYear + 2) / 153);
        var day = dayOfYear - Math.floor((153 * shiftedMonth + 2) / 5) + 1;
        var month = shiftedMonth + (shiftedMonth < 10 ? 3 : -9);
        return { year: month <= 2 ? year + 1 : year, month: month, day: day };
    }

    function padded(value, width) {
        var text = String(Math.abs(value));
        while (text.length < width) {
            text = '0' + text;
        }
        return (value < 0 ? '-' : '') + text;
    }

    function rangeError(message) {
        return new RangeError(message);
    }

    // A refusal the Temporal implementation itself raises: the runtime words every one of them
    // as the reason sentence of the implementation behind the API, under the one prefix the
    // engine puts in front of it, and the value that was refused appears in none of them.
    function temporalError(reason) {
        return rangeError('Temporal error: ' + reason);
    }

    // The refusal a FIELD the caller handed over gets when it falls outside the range its
    // sibling fields allow, which is what `overflow: 'reject'` asks for: the field is named and
    // the range it fell outside of is not spelled out.
    function fieldRangeError(name) {
        return temporalError(name + ' value is not in a valid range.');
    }

    // ... and the refusal the same field gets when it was READ OFF TEXT: a written value whose
    // field is outside its range is refused while that text is being read, which is a refusal
    // of the parsed field and not of the text's form.
    function parsedRangeError(name) {
        return temporalError('Parsed ' + name + ' value not in a valid range.');
    }

    function typeError(message) {
        return new TypeError(message);
    }

    // The whole number a field carries, or a `RangeError` for a value that is not one: every
    // field of every type here is an integer.
    function whole(value, name) {
        var number = Number(value);
        if (!isFinite(number) || Math.floor(number) !== number) {
            throw rangeError(name + ' must be a finite integer, got ' + String(value));
        }
        return number;
    }

    // How a field outside the range its other fields allow is handled: `constrain` clamps it,
    // which is the default, and `reject` throws.
    function overflowOf(options) {
        if (options === undefined || options === null) {
            return 'constrain';
        }
        var named = options.overflow;
        if (named === undefined) {
            return 'constrain';
        }
        if (named !== 'constrain' && named !== 'reject') {
            throw rangeError('overflow must be either constrain or reject, got ' + String(named));
        }
        return named;
    }

    function clamped(value, lowest, highest) {
        return value < lowest ? lowest : (value > highest ? highest : value);
    }

    // One date's fields, with `overflow` applied: a month outside the year and a day outside
    // the month are clamped or rejected, which is the whole of what `from` decides.
    function dateFields(year, month, day, overflow) {
        if (overflow === 'reject') {
            if (month < 1 || month > 12) {
                throw fieldRangeError('month');
            }
            if (day < 1 || day > daysInMonth(year, month)) {
                throw fieldRangeError('day');
            }
            return { year: year, month: month, day: day };
        }
        var held = clamped(month, 1, 12);
        return { year: year, month: held, day: clamped(day, 1, daysInMonth(year, held)) };
    }

    function timeFields(hour, minute, second, millisecond, microsecond, nanosecond, overflow) {
        var bounds = [
            ['hour', hour, 23],
            ['minute', minute, 59],
            ['second', second, 59],
            ['millisecond', millisecond, 999],
            ['microsecond', microsecond, 999],
            ['nanosecond', nanosecond, 999]
        ];
        var held = {};
        for (var index = 0; index < bounds.length; index += 1) {
            var name = bounds[index][0];
            var value = bounds[index][1];
            var highest = bounds[index][2];
            if (overflow === 'reject' && (value < 0 || value > highest)) {
                throw fieldRangeError(name);
            }
            held[name] = clamped(value, 0, highest);
        }
        return held;
    }

    // ------------------------------------------------------------ parsing

    var DATE_TEXT = /^([+-]\d{6}|\d{4})-(\d{2})-(\d{2})$/;
    var TIME_TEXT = /^(\d{2})(?::?(\d{2}))?(?::?(\d{2}))?(?:\.(\d{1,9}))?$/;

    // A fraction of a second, as the three fields the API splits one into.
    function fractionOf(text) {
        var digits = text === undefined ? '' : String(text);
        while (digits.length < 9) {
            digits += '0';
        }
        return {
            millisecond: Number(digits.slice(0, 3)),
            microsecond: Number(digits.slice(3, 6)),
            nanosecond: Number(digits.slice(6, 9))
        };
    }

    function readDateText(text) {
        var held = DATE_TEXT.exec(text);
        if (held === null) {
            throw rangeError('cannot parse: ' + text);
        }
        var year = Number(held[1]);
        var month = Number(held[2]);
        var day = Number(held[3]);
        // A date WRITTEN out states its own fields, so one naming a month the year does not have
        // or a day the month does not have is refused whatever overflow was asked for — and it
        // is refused as the FIELD that is out of range rather than as text that could not be
        // read, because the text was read: the day of 30 February is a day the calendar does not
        // have, not a date written in some form this reader does not know.
        if (month < 1 || month > 12) {
            throw parsedRangeError('month');
        }
        if (day < 1 || day > daysInMonth(year, month)) {
            throw parsedRangeError('day');
        }
        return { year: year, month: month, day: day };
    }

    function readTimeText(text) {
        var held = TIME_TEXT.exec(text);
        if (held === null) {
            throw rangeError('cannot parse: ' + text);
        }
        var fraction = fractionOf(held[4]);
        var hour = Number(held[1]);
        var minute = held[2] === undefined ? 0 : Number(held[2]);
        var second = held[3] === undefined ? 0 : Number(held[3]);
        // As with a written date: a time whose form was read and whose field is outside the
        // clock's range is refused as that field, not as unreadable text.
        if (hour > 23) {
            throw parsedRangeError('hour');
        }
        if (minute > 59) {
            throw parsedRangeError('minute');
        }
        if (second > 59) {
            throw parsedRangeError('second');
        }
        return {
            hour: hour,
            minute: minute,
            second: second,
            millisecond: fraction.millisecond,
            microsecond: fraction.microsecond,
            nanosecond: fraction.nanosecond
        };
    }

    // A date and time written together, which the API accepts with either separator: the date
    // is what precedes that separator and the time what follows it, with the zone designator a
    // written instant ends with taken off the time rather than off the whole text — a date's
    // own `-DD` is not an offset.
    function splitDateTime(text) {
        var written = String(text).trim();
        var at = written.indexOf('T');
        if (at < 0) {
            at = written.indexOf('t');
        }
        if (at < 0) {
            at = written.indexOf(' ');
        }
        if (at < 0) {
            return { date: written, time: null, zone: null };
        }
        var timed = written.slice(at + 1);
        var zone = /(Z|z|[+-]\d{2}(?::?\d{2})?)$/.exec(timed);
        return {
            date: written.slice(0, at),
            time: zone === null ? timed : timed.slice(0, timed.length - zone[1].length),
            zone: zone === null ? null : zone[1]
        };
    }

    // ------------------------------------------------------------ Duration

    var DURATION_UNITS = ['years', 'months', 'weeks', 'days', 'hours', 'minutes', 'seconds',
        'milliseconds', 'microseconds', 'nanoseconds'];

    function Duration(years, months, weeks, days, hours, minutes, seconds, milliseconds,
        microseconds, nanoseconds) {
        var given = [years, months, weeks, days, hours, minutes, seconds, milliseconds,
            microseconds, nanoseconds];
        var sign = 0;
        for (var index = 0; index < DURATION_UNITS.length; index += 1) {
            var value = given[index] === undefined ? 0 : whole(given[index],
                DURATION_UNITS[index]);
            if (value !== 0) {
                var held = value < 0 ? -1 : 1;
                if (sign !== 0 && held !== sign) {
                    throw rangeError('mixed-sign values not allowed as duration fields');
                }
                sign = held;
            }
            this[DURATION_UNITS[index]] = value;
        }
        this.sign = sign;
        this.blank = sign === 0;
        Object.freeze(this);
    }

    Duration.from = function (item) {
        if (item instanceof Duration) {
            return item;
        }
        if (typeof item === 'string') {
            return durationOfText(item);
        }
        if (item === null || typeof item !== 'object') {
            throw typeError('invalid duration: ' + String(item));
        }
        var named = false;
        var given = [];
        for (var index = 0; index < DURATION_UNITS.length; index += 1) {
            var value = item[DURATION_UNITS[index]];
            if (value !== undefined) {
                named = true;
            }
            given.push(value === undefined ? 0 : value);
        }
        if (!named) {
            throw typeError('duration must name at least one unit');
        }
        return new Duration(given[0], given[1], given[2], given[3], given[4], given[5],
            given[6], given[7], given[8], given[9]);
    };

    var DURATION_TEXT =
        /^([+-])?P(?:(\d+)Y)?(?:(\d+)M)?(?:(\d+)W)?(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+(?:\.\d+)?)S)?)?$/;

    function durationOfText(text) {
        var held = DURATION_TEXT.exec(String(text).trim());
        if (held === null) {
            throw rangeError('cannot parse: ' + text);
        }
        var sign = held[1] === '-' ? -1 : 1;
        var number = function (at) { return held[at] === undefined ? 0 : Number(held[at]); };
        var seconds = number(8);
        var wholeSeconds = Math.floor(seconds);
        var fraction = Math.round((seconds - wholeSeconds) * 1e9);
        return new Duration(
            sign * number(2), sign * number(3), sign * number(4), sign * number(5),
            sign * number(6), sign * number(7), sign * wholeSeconds,
            sign * Math.floor(fraction / 1e6),
            sign * (Math.floor(fraction / 1e3) % 1000),
            sign * (fraction % 1000)
        );
    }

    Duration.prototype.negated = function () {
        var given = [];
        for (var index = 0; index < DURATION_UNITS.length; index += 1) {
            given.push(-this[DURATION_UNITS[index]]);
        }
        return new Duration(given[0], given[1], given[2], given[3], given[4], given[5],
            given[6], given[7], given[8], given[9]);
    };

    Duration.prototype.abs = function () {
        return this.sign < 0 ? this.negated() : this;
    };

    Duration.prototype.with = function (fields) {
        var given = [];
        for (var index = 0; index < DURATION_UNITS.length; index += 1) {
            var name = DURATION_UNITS[index];
            given.push(fields[name] === undefined ? this[name] : fields[name]);
        }
        return new Duration(given[0], given[1], given[2], given[3], given[4], given[5],
            given[6], given[7], given[8], given[9]);
    };

    Duration.prototype.toString = function () {
        if (this.blank) {
            return 'PT0S';
        }
        var sign = this.sign < 0 ? '-' : '';
        var written = sign + 'P';
        var at = function (value) { return Math.abs(value); };
        if (this.years !== 0) { written += String(at(this.years)) + 'Y'; }
        if (this.months !== 0) { written += String(at(this.months)) + 'M'; }
        if (this.weeks !== 0) { written += String(at(this.weeks)) + 'W'; }
        if (this.days !== 0) { written += String(at(this.days)) + 'D'; }
        var seconds = at(this.seconds)
            + at(this.milliseconds) / 1e3
            + at(this.microseconds) / 1e6
            + at(this.nanoseconds) / 1e9;
        var timed = this.hours !== 0 || this.minutes !== 0 || seconds !== 0;
        if (timed) {
            written += 'T';
            if (this.hours !== 0) { written += String(at(this.hours)) + 'H'; }
            if (this.minutes !== 0) { written += String(at(this.minutes)) + 'M'; }
            if (seconds !== 0) {
                written += String(Number(seconds.toFixed(9))) + 'S';
            }
        }
        return written;
    };

    Duration.prototype.toJSON = function () { return this.toString(); };
    Duration.prototype.valueOf = function () {
        throw typeError('Cannot convert a Temporal.Duration to a primitive value');
    };

    // "Returns the duration expressed in the given unit": computed for the units a duration
    // states exactly, which are the days and the time units — a duration carrying years,
    // months or weeks has no exact length without a date to count it from.
    Duration.prototype.total = function (options) {
        var unit = typeof options === 'string' ? options : (options || {}).unit;
        if (this.years !== 0 || this.months !== 0) {
            throw rangeError('a duration carrying years or months has no total without a '
                + 'date to count it from');
        }
        var nanoseconds = ((this.weeks * 7 + this.days) * 86400 + this.hours * 3600
            + this.minutes * 60 + this.seconds) * 1e9
            + this.milliseconds * 1e6 + this.microseconds * 1e3 + this.nanoseconds;
        var per = {
            weeks: 7 * 86400e9, days: 86400e9, hours: 3600e9, minutes: 60e9, seconds: 1e9,
            milliseconds: 1e6, microseconds: 1e3, nanoseconds: 1
        };
        if (!Object.prototype.hasOwnProperty.call(per, unit)) {
            throw rangeError('unit must be a unit a duration states, got ' + String(unit));
        }
        return nanoseconds / per[unit];
    };

    // ------------------------------------------------------------ PlainDate

    function PlainDate(year, month, day) {
        var held = dateFields(whole(year, 'year'), whole(month, 'month'), whole(day, 'day'),
            'reject');
        this._year = held.year;
        this._month = held.month;
        this._day = held.day;
        Object.freeze(this);
    }

    PlainDate.from = function (item, options) {
        var overflow = overflowOf(options);
        if (item instanceof PlainDate) {
            return item;
        }
        if (item instanceof PlainDateTime) {
            return new PlainDate(item.year, item.month, item.day);
        }
        if (typeof item === 'string') {
            var split = splitDateTime(item);
            var read = readDateText(split.date);
            return new PlainDate(read.year, read.month, read.day);
        }
        if (item === null || typeof item !== 'object') {
            throw typeError('invalid date: ' + String(item));
        }
        if (item.year === undefined || item.day === undefined
            || (item.month === undefined && item.monthCode === undefined)) {
            throw typeError('a date names its year, its month and its day');
        }
        var month = item.month === undefined
            ? Number(String(item.monthCode).replace(/[^0-9]/g, ''))
            : whole(item.month, 'month');
        var held = dateFields(whole(item.year, 'year'), month, whole(item.day, 'day'),
            overflow);
        return new PlainDate(held.year, held.month, held.day);
    };

    PlainDate.compare = function (first, second) {
        var left = PlainDate.from(first);
        var right = PlainDate.from(second);
        var leftDay = epochDayOf(left.year, left.month, left.day);
        var rightDay = epochDayOf(right.year, right.month, right.day);
        return leftDay < rightDay ? -1 : (leftDay > rightDay ? 1 : 0);
    };

    Object.defineProperties(PlainDate.prototype, {
        year: { get: function () { return this._year; } },
        month: { get: function () { return this._month; } },
        monthCode: { get: function () { return 'M' + padded(this._month, 2); } },
        day: { get: function () { return this._day; } },
        calendarId: { get: function () { return 'iso8601'; } },
        era: { get: function () { return undefined; } },
        eraYear: { get: function () { return undefined; } },
        dayOfWeek: {
            get: function () {
                // ISO 8601 numbers Monday 1 through Sunday 7; the epoch day 0 was a Thursday.
                var held = (epochDayOf(this._year, this._month, this._day) + 3) % 7;
                return (held < 0 ? held + 7 : held) + 1;
            }
        },
        dayOfYear: {
            get: function () {
                return epochDayOf(this._year, this._month, this._day)
                    - epochDayOf(this._year, 1, 1) + 1;
            }
        },
        daysInMonth: { get: function () { return daysInMonth(this._year, this._month); } },
        daysInYear: { get: function () { return isLeapYear(this._year) ? 366 : 365; } },
        daysInWeek: { get: function () { return 7; } },
        monthsInYear: { get: function () { return 12; } },
        inLeapYear: { get: function () { return isLeapYear(this._year); } }
    });

    // Date arithmetic, in the order the API applies it: the years and months first — the day
    // being clamped to the month they land in — and then the weeks and days, which are a count
    // of days and so are exact.
    function datePlus(date, duration, overflow) {
        var months = date._month - 1 + duration.months;
        var year = date._year + duration.years + Math.floor(months / 12);
        var month = ((months % 12) + 12) % 12 + 1;
        var held = dateFields(year, month, date._day, overflow);
        var day = epochDayOf(held.year, held.month, held.day)
            + duration.weeks * 7 + duration.days;
        var moved = dateOfEpochDay(day);
        return new PlainDate(moved.year, moved.month, moved.day);
    }

    PlainDate.prototype.add = function (item, options) {
        return datePlus(this, Duration.from(item), overflowOf(options));
    };

    PlainDate.prototype.subtract = function (item, options) {
        return datePlus(this, Duration.from(item).negated(), overflowOf(options));
    };

    PlainDate.prototype.with = function (fields, options) {
        if (fields === null || typeof fields !== 'object') {
            throw typeError('invalid fields: ' + String(fields));
        }
        var overflow = overflowOf(options);
        var month = fields.month === undefined
            ? (fields.monthCode === undefined
                ? this._month
                : Number(String(fields.monthCode).replace(/[^0-9]/g, '')))
            : whole(fields.month, 'month');
        var held = dateFields(
            fields.year === undefined ? this._year : whole(fields.year, 'year'),
            month,
            fields.day === undefined ? this._day : whole(fields.day, 'day'),
            overflow
        );
        return new PlainDate(held.year, held.month, held.day);
    };

    PlainDate.prototype.equals = function (other) {
        return PlainDate.compare(this, other) === 0;
    };

    PlainDate.prototype.until = function (other) {
        var target = PlainDate.from(other);
        return new Duration(0, 0, 0,
            epochDayOf(target.year, target.month, target.day)
                - epochDayOf(this._year, this._month, this._day));
    };

    PlainDate.prototype.since = function (other) {
        return this.until(other).negated();
    };

    PlainDate.prototype.toString = function () {
        return padded(this._year, 4) + '-' + padded(this._month, 2) + '-'
            + padded(this._day, 2);
    };

    PlainDate.prototype.toJSON = function () { return this.toString(); };
    PlainDate.prototype.valueOf = function () {
        throw typeError('Cannot convert a Temporal.PlainDate to a primitive value');
    };

    PlainDate.prototype.toPlainDateTime = function (time) {
        var held = time === undefined || time === null
            ? new PlainTime(0, 0, 0, 0, 0, 0)
            : PlainTime.from(time);
        return new PlainDateTime(this._year, this._month, this._day, held.hour, held.minute,
            held.second, held.millisecond, held.microsecond, held.nanosecond);
    };

    PlainDate.prototype.toLocaleString = function (locales, options) {
        return new Intl.DateTimeFormat(locales, options === undefined
            ? { year: 'numeric', month: 'numeric', day: 'numeric', timeZone: 'UTC' }
            : options).format(new Date(Date.UTC(this._year, this._month - 1, this._day)));
    };

    // ------------------------------------------------------------ PlainTime

    function PlainTime(hour, minute, second, millisecond, microsecond, nanosecond) {
        var given = [hour, minute, second, millisecond, microsecond, nanosecond];
        var names = ['hour', 'minute', 'second', 'millisecond', 'microsecond', 'nanosecond'];
        var read = [];
        for (var index = 0; index < names.length; index += 1) {
            read.push(given[index] === undefined ? 0 : whole(given[index], names[index]));
        }
        var held = timeFields(read[0], read[1], read[2], read[3], read[4], read[5], 'reject');
        this._hour = held.hour;
        this._minute = held.minute;
        this._second = held.second;
        this._millisecond = held.millisecond;
        this._microsecond = held.microsecond;
        this._nanosecond = held.nanosecond;
        Object.freeze(this);
    }

    PlainTime.from = function (item, options) {
        var overflow = overflowOf(options);
        if (item instanceof PlainTime) {
            return item;
        }
        if (item instanceof PlainDateTime) {
            return new PlainTime(item.hour, item.minute, item.second, item.millisecond,
                item.microsecond, item.nanosecond);
        }
        if (typeof item === 'string') {
            var split = splitDateTime(item);
            var read = readTimeText(split.time === null ? split.date : split.time);
            return new PlainTime(read.hour, read.minute, read.second, read.millisecond,
                read.microsecond, read.nanosecond);
        }
        if (item === null || typeof item !== 'object') {
            throw typeError('invalid time: ' + String(item));
        }
        var field = function (name) {
            return item[name] === undefined ? 0 : whole(item[name], name);
        };
        var held = timeFields(field('hour'), field('minute'), field('second'),
            field('millisecond'), field('microsecond'), field('nanosecond'), overflow);
        return new PlainTime(held.hour, held.minute, held.second, held.millisecond,
            held.microsecond, held.nanosecond);
    };

    Object.defineProperties(PlainTime.prototype, {
        hour: { get: function () { return this._hour; } },
        minute: { get: function () { return this._minute; } },
        second: { get: function () { return this._second; } },
        millisecond: { get: function () { return this._millisecond; } },
        microsecond: { get: function () { return this._microsecond; } },
        nanosecond: { get: function () { return this._nanosecond; } }
    });

    // The nanoseconds since midnight a time names, which is what time arithmetic is counted in.
    function nanosecondsOfTime(time) {
        return ((time._hour * 60 + time._minute) * 60 + time._second) * 1e9
            + time._millisecond * 1e6 + time._microsecond * 1e3 + time._nanosecond;
    }

    function timeOfNanoseconds(held) {
        var inDay = 86400e9;
        var within = ((held % inDay) + inDay) % inDay;
        var days = Math.floor((held - within) / inDay);
        var second = Math.floor(within / 1e9);
        var fraction = within - second * 1e9;
        return {
            days: days,
            time: new PlainTime(
                Math.floor(second / 3600),
                Math.floor(second / 60) % 60,
                second % 60,
                Math.floor(fraction / 1e6),
                Math.floor(fraction / 1e3) % 1000,
                fraction % 1000
            )
        };
    }

    // The nanoseconds a duration's TIME units carry, which is exact; its date units are
    // carried separately because their length depends on the date they are added to.
    function nanosecondsOfDuration(duration) {
        return ((duration.hours * 60 + duration.minutes) * 60 + duration.seconds) * 1e9
            + duration.milliseconds * 1e6 + duration.microseconds * 1e3
            + duration.nanoseconds;
    }

    PlainTime.prototype.add = function (item) {
        var duration = Duration.from(item);
        return timeOfNanoseconds(nanosecondsOfTime(this) + nanosecondsOfDuration(duration))
            .time;
    };

    PlainTime.prototype.subtract = function (item) {
        return this.add(Duration.from(item).negated());
    };

    PlainTime.prototype.with = function (fields, options) {
        var overflow = overflowOf(options);
        var field = function (name, held) {
            return fields[name] === undefined ? held : whole(fields[name], name);
        };
        var read = timeFields(
            field('hour', this._hour), field('minute', this._minute),
            field('second', this._second), field('millisecond', this._millisecond),
            field('microsecond', this._microsecond), field('nanosecond', this._nanosecond),
            overflow
        );
        return new PlainTime(read.hour, read.minute, read.second, read.millisecond,
            read.microsecond, read.nanosecond);
    };

    PlainTime.compare = function (first, second) {
        var left = nanosecondsOfTime(PlainTime.from(first));
        var right = nanosecondsOfTime(PlainTime.from(second));
        return left < right ? -1 : (left > right ? 1 : 0);
    };

    PlainTime.prototype.equals = function (other) {
        return PlainTime.compare(this, other) === 0;
    };

    // The fraction of a second a time is written with: three, six or nine digits, whichever
    // of the three groups carry a value, and nothing at all for a whole second.
    function writtenFraction(millisecond, microsecond, nanosecond) {
        if (millisecond === 0 && microsecond === 0 && nanosecond === 0) {
            return '';
        }
        var digits = padded(millisecond, 3) + padded(microsecond, 3) + padded(nanosecond, 3);
        if (digits.slice(6) === '000') {
            digits = digits.slice(0, 6);
            if (digits.slice(3) === '000') {
                digits = digits.slice(0, 3);
            }
        }
        return '.' + digits;
    }

    PlainTime.prototype.toString = function () {
        return padded(this._hour, 2) + ':' + padded(this._minute, 2) + ':'
            + padded(this._second, 2)
            + writtenFraction(this._millisecond, this._microsecond, this._nanosecond);
    };

    PlainTime.prototype.toJSON = function () { return this.toString(); };
    PlainTime.prototype.valueOf = function () {
        throw typeError('Cannot convert a Temporal.PlainTime to a primitive value');
    };

    // ------------------------------------------------------------ PlainDateTime

    function PlainDateTime(year, month, day, hour, minute, second, millisecond, microsecond,
        nanosecond) {
        this._date = new PlainDate(year, month, day);
        this._time = new PlainTime(hour, minute, second, millisecond, microsecond,
            nanosecond);
        Object.freeze(this);
    }

    PlainDateTime.from = function (item, options) {
        var overflow = overflowOf(options);
        if (item instanceof PlainDateTime) {
            return item;
        }
        if (item instanceof PlainDate) {
            return new PlainDateTime(item.year, item.month, item.day, 0, 0, 0, 0, 0, 0);
        }
        if (typeof item === 'string') {
            var split = splitDateTime(item);
            var date = readDateText(split.date);
            var time = split.time === null
                ? { hour: 0, minute: 0, second: 0, millisecond: 0, microsecond: 0,
                    nanosecond: 0 }
                : readTimeText(split.time);
            return new PlainDateTime(date.year, date.month, date.day, time.hour, time.minute,
                time.second, time.millisecond, time.microsecond, time.nanosecond);
        }
        if (item === null || typeof item !== 'object') {
            throw typeError('invalid date-time: ' + String(item));
        }
        var asDate = PlainDate.from(item, options);
        var field = function (name) {
            return item[name] === undefined ? 0 : whole(item[name], name);
        };
        var held = timeFields(field('hour'), field('minute'), field('second'),
            field('millisecond'), field('microsecond'), field('nanosecond'), overflow);
        return new PlainDateTime(asDate.year, asDate.month, asDate.day, held.hour,
            held.minute, held.second, held.millisecond, held.microsecond, held.nanosecond);
    };

    Object.defineProperties(PlainDateTime.prototype, {
        year: { get: function () { return this._date.year; } },
        month: { get: function () { return this._date.month; } },
        monthCode: { get: function () { return this._date.monthCode; } },
        day: { get: function () { return this._date.day; } },
        hour: { get: function () { return this._time.hour; } },
        minute: { get: function () { return this._time.minute; } },
        second: { get: function () { return this._time.second; } },
        millisecond: { get: function () { return this._time.millisecond; } },
        microsecond: { get: function () { return this._time.microsecond; } },
        nanosecond: { get: function () { return this._time.nanosecond; } },
        calendarId: { get: function () { return 'iso8601'; } },
        dayOfWeek: { get: function () { return this._date.dayOfWeek; } },
        dayOfYear: { get: function () { return this._date.dayOfYear; } },
        daysInMonth: { get: function () { return this._date.daysInMonth; } },
        daysInYear: { get: function () { return this._date.daysInYear; } },
        inLeapYear: { get: function () { return this._date.inLeapYear; } }
    });

    PlainDateTime.prototype.toPlainDate = function () { return this._date; };
    PlainDateTime.prototype.toPlainTime = function () { return this._time; };

    PlainDateTime.prototype.add = function (item, options) {
        var duration = Duration.from(item);
        var moved = timeOfNanoseconds(
            nanosecondsOfTime(this._time) + nanosecondsOfDuration(duration)
        );
        // The time units carry whole days over into the date, which is then moved by the date
        // units in the order date arithmetic applies them.
        var date = datePlus(this._date, {
            years: duration.years,
            months: duration.months,
            weeks: duration.weeks,
            days: duration.days + moved.days
        }, overflowOf(options));
        return new PlainDateTime(date.year, date.month, date.day, moved.time.hour,
            moved.time.minute, moved.time.second, moved.time.millisecond,
            moved.time.microsecond, moved.time.nanosecond);
    };

    PlainDateTime.prototype.subtract = function (item, options) {
        return this.add(Duration.from(item).negated(), options);
    };

    PlainDateTime.compare = function (first, second) {
        var left = PlainDateTime.from(first);
        var right = PlainDateTime.from(second);
        var dated = PlainDate.compare(left.toPlainDate(), right.toPlainDate());
        return dated !== 0 ? dated : PlainTime.compare(left.toPlainTime(),
            right.toPlainTime());
    };

    PlainDateTime.prototype.equals = function (other) {
        return PlainDateTime.compare(this, other) === 0;
    };

    PlainDateTime.prototype.toString = function () {
        return this._date.toString() + 'T' + this._time.toString();
    };

    PlainDateTime.prototype.toJSON = function () { return this.toString(); };
    PlainDateTime.prototype.valueOf = function () {
        throw typeError('Cannot convert a Temporal.PlainDateTime to a primitive value');
    };

    // ------------------------------------------------------------ Instant

    function Instant(epochNanoseconds) {
        this._nanoseconds = BigInt(epochNanoseconds);
        Object.freeze(this);
    }

    Instant.fromEpochMilliseconds = function (milliseconds) {
        return new Instant(BigInt(whole(milliseconds, 'epochMilliseconds')) * BigInt(1e6));
    };

    Instant.fromEpochNanoseconds = function (nanoseconds) {
        return new Instant(BigInt(nanoseconds));
    };

    Instant.from = function (item) {
        if (item instanceof Instant) {
            return item;
        }
        var written = String(item).trim();
        var split = splitDateTime(written);
        if (split.zone === null) {
            throw rangeError('cannot parse: ' + written);
        }
        var offsetMinutes = 0;
        if (split.zone !== 'Z' && split.zone !== 'z') {
            var sign = split.zone.charAt(0) === '-' ? -1 : 1;
            var digits = split.zone.slice(1).replace(':', '');
            offsetMinutes = sign * (Number(digits.slice(0, 2)) * 60
                + (digits.length > 2 ? Number(digits.slice(2)) : 0));
        }
        var date = readDateText(split.date);
        var time = readTimeText(split.time);
        var days = epochDayOf(date.year, date.month, date.day);
        var withinDay = nanosecondsOfTime(new PlainTime(time.hour, time.minute, time.second,
            time.millisecond, time.microsecond, time.nanosecond));
        var nanoseconds = BigInt(days) * BigInt(86400) * BigInt(1e9)
            + BigInt(withinDay) - BigInt(offsetMinutes) * BigInt(60) * BigInt(1e9);
        return new Instant(nanoseconds);
    };

    Instant.compare = function (first, second) {
        var left = Instant.from(first)._nanoseconds;
        var right = Instant.from(second)._nanoseconds;
        return left < right ? -1 : (left > right ? 1 : 0);
    };

    Object.defineProperties(Instant.prototype, {
        epochMilliseconds: {
            get: function () { return Number(this._nanoseconds / BigInt(1e6)); }
        },
        epochNanoseconds: { get: function () { return this._nanoseconds; } }
    });

    Instant.prototype.add = function (item) {
        var duration = Duration.from(item);
        if (duration.years !== 0 || duration.months !== 0 || duration.weeks !== 0) {
            throw rangeError('an instant is moved by exact units alone');
        }
        var exact = BigInt(duration.days) * BigInt(86400) * BigInt(1e9)
            + BigInt(nanosecondsOfDuration(duration));
        return new Instant(this._nanoseconds + exact);
    };

    Instant.prototype.subtract = function (item) {
        return this.add(Duration.from(item).negated());
    };

    Instant.prototype.until = function (other) {
        var target = Instant.from(other);
        var held = Number(target._nanoseconds - this._nanoseconds);
        return new Duration(0, 0, 0, 0, 0, 0, 0, 0, 0, held);
    };

    Instant.prototype.since = function (other) {
        return this.until(other).negated();
    };

    Instant.prototype.equals = function (other) {
        return Instant.compare(this, other) === 0;
    };

    Instant.prototype.toString = function () {
        return new Date(this.epochMilliseconds).toISOString();
    };

    Instant.prototype.toJSON = function () { return this.toString(); };
    Instant.prototype.valueOf = function () {
        throw typeError('Cannot convert a Temporal.Instant to a primitive value');
    };

    // ------------------------------------------------------------ Now

    // The zone a run reads its local clock in, which is what `TZ` names ([`super::intl`]).
    function zoneName() {
        var named = globalThis.process === undefined ? undefined : globalThis.process.env.TZ;
        if (typeof named !== 'string' || named === '') {
            return 'UTC';
        }
        return named.charAt(0) === ':' ? named.slice(1) : named;
    }

    // The calendar fields of the current instant in `zone`, read through the same clock the
    // run's own `Date` is read through — so a reading here and a reading of `Date` are
    // readings of ONE clock.
    function fieldsNow(zone) {
        var time = Date.now();
        var shifted = new Date(time);
        if (zone !== zoneName()) {
            // A zone other than the environment's own is read through a formatter of it,
            // which is the one place this runtime holds the zone database.
            var parts = new Intl.DateTimeFormat('en-US', {
                timeZone: zone, year: 'numeric', month: 'numeric', day: 'numeric',
                hour: 'numeric', minute: '2-digit', second: '2-digit', hour12: false
            }).formatToParts(new Date(time));
            var read = {};
            for (var index = 0; index < parts.length; index += 1) {
                if (parts[index].type !== 'literal') {
                    read[parts[index].type] = Number(parts[index].value);
                }
            }
            return {
                year: read.year, month: read.month, day: read.day, hour: read.hour % 24,
                minute: read.minute, second: read.second,
                millisecond: time - Math.floor(time / 1000) * 1000
            };
        }
        return {
            year: shifted.getFullYear(),
            month: shifted.getMonth() + 1,
            day: shifted.getDate(),
            hour: shifted.getHours(),
            minute: shifted.getMinutes(),
            second: shifted.getSeconds(),
            millisecond: shifted.getMilliseconds()
        };
    }

    var Now = {
        timeZoneId: function () { return zoneName(); },
        instant: function () { return Instant.fromEpochMilliseconds(Date.now()); },
        epochMilliseconds: function () { return Date.now(); },
        plainDateISO: function (zone) {
            var held = fieldsNow(zone === undefined ? zoneName() : String(zone));
            return new PlainDate(held.year, held.month, held.day);
        },
        plainTimeISO: function (zone) {
            var held = fieldsNow(zone === undefined ? zoneName() : String(zone));
            return new PlainTime(held.hour, held.minute, held.second, held.millisecond, 0, 0);
        },
        plainDateTimeISO: function (zone) {
            var held = fieldsNow(zone === undefined ? zoneName() : String(zone));
            return new PlainDateTime(held.year, held.month, held.day, held.hour, held.minute,
                held.second, held.millisecond, 0, 0);
        }
    };

    globalThis.Temporal = {
        Duration: Duration,
        PlainDate: PlainDate,
        PlainTime: PlainTime,
        PlainDateTime: PlainDateTime,
        Instant: Instant,
        Now: Now
    };
})();
"##;

#[cfg(test)]
mod tests {
    use super::*;

    /// WHICH release lines carry the global: the first one that defines it and every line
    /// after it, and no line before it — so a function deployed on an earlier runtime reads
    /// the undeclared name that runtime really has.
    #[test]
    fn the_global_is_carried_by_the_lines_that_define_it() {
        // Each row: the major version a `Runtime` identifier states, and whether that line's
        // own Node build defines `Temporal` as a global.
        let cases: &[(&str, bool)] = &[
            ("18", false),
            ("20", false),
            ("22", false),
            ("24", false),
            ("26", true),
            ("28", true),
            ("30", true),
            ("", false),
            ("x", false),
        ];
        for (major, carried) in cases {
            assert_eq!(
                carried_by(major),
                *carried,
                "case {major:?}: expected the line to carry Temporal: {carried}"
            );
        }
    }
}
