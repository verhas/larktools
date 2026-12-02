//! Time values: `ctx.now`, `doc.time`, `time.parse` (api.md §4.1, D60).
//!
//! A time value is an instant with nanosecond precision. It shows itself in UTC or in the local time
//! zone (the system's; `TZ` overrides it).

use std::fmt;

use allocative::Allocative;
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use starlark::environment::{Methods, MethodsBuilder};
use starlark::starlark_module;
use starlark::starlark_simple_value;
use starlark::values::structs::AllocStruct;
use starlark::values::{Heap, NoSerialize, ProvidesStaticType, StarlarkValue, Value, ValueLike, starlark_value};

/// 100 ns steps between 1601-01-01 and 1970-01-01, both UTC.
const FILETIME_EPOCH_OFFSET: i128 = 116_444_736_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, ProvidesStaticType, NoSerialize, Allocative)]
pub struct Time {
    #[allocative(skip)]
    pub instant: Timestamp,
}

starlark_simple_value!(Time);

impl Time {
    pub fn new(instant: Timestamp) -> Self {
        Time { instant }
    }

    /// The system clock.
    pub fn now() -> Self {
        Time::new(Timestamp::now())
    }

    /// Parses RFC 3339 text: `2026-12-02T13:42:05+01:00`, `2026-12-02T12:42:05.25Z`.
    pub fn parse(text: &str) -> Result<Self, String> {
        text.trim()
            .parse::<Timestamp>()
            .map(Time::new)
            .map_err(|e| format!("not an RFC 3339 time: {text:?} ({e})"))
    }

    /// From `SOURCE_DATE_EPOCH`: whole seconds since 1970-01-01 UTC.
    pub fn from_epoch_text(text: &str) -> Result<Self, String> {
        let secs: i64 = text.trim().parse().map_err(|_| format!("not a number of seconds: {text:?}"))?;
        Timestamp::from_second(secs).map(Time::new).map_err(|e| e.to_string())
    }

    /// Whole seconds since 1970-01-01 UTC, rounded down.
    pub fn epoch(&self) -> i64 {
        self.instant.as_second() - i64::from(self.instant.subsec_nanosecond() < 0)
    }

    /// 100 ns steps since 1601-01-01 UTC (Windows `FILETIME`).
    pub fn filetime(&self) -> i128 {
        self.instant.as_nanosecond().div_euclid(100) + FILETIME_EPOCH_OFFSET
    }

    fn zoned(&self, tz: &str) -> Result<Zoned, String> {
        match tz {
            "local" => Ok(self.instant.to_zoned(TimeZone::system())),
            "utc" | "UTC" => Ok(self.instant.to_zoned(TimeZone::UTC)),
            other => Err(format!("time zone must be \"local\" or \"utc\", got {other:?}")),
        }
    }

    /// RFC 3339 with `digits` fractional-second digits (0–9); `Z` for UTC.
    pub fn iso(&self, tz: &str, digits: i32) -> Result<String, String> {
        if !(0..=9).contains(&digits) {
            return Err(format!("digits must be 0 to 9, got {digits}"));
        }
        let z = self.zoned(tz)?;
        let mut out = z.strftime("%Y-%m-%dT%H:%M:%S").to_string();
        if digits > 0 {
            let nanos = format!("{:09}", z.subsec_nanosecond());
            out.push('.');
            out.push_str(&nanos[..digits as usize]);
        }
        if tz == "local" {
            out.push_str(&offset_text(&z));
        } else {
            out.push('Z');
        }
        Ok(out)
    }

    pub fn format(&self, fmt: &str, tz: &str) -> Result<String, String> {
        let z = self.zoned(tz)?;
        let mut out = String::new();
        jiff::fmt::strtime::format(fmt, &z)
            .map(|s| out.push_str(&s))
            .map_err(|e| format!("format {fmt:?}: {e}"))?;
        Ok(out)
    }
}

/// `+01:00` style offset.
fn offset_text(z: &Zoned) -> String {
    let secs = z.offset().seconds();
    let sign = if secs < 0 { '-' } else { '+' };
    let secs = secs.abs();
    format!("{sign}{:02}:{:02}", secs / 3600, secs % 3600 / 60)
}

/// The IANA name of the local zone, when known.
fn zone_name(z: &Zoned, utc: bool) -> String {
    if utc {
        return "UTC".to_owned();
    }
    z.time_zone().iana_name().map(str::to_owned).unwrap_or_else(|| offset_text(z))
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.iso("utc", 0).unwrap_or_default())
    }
}

#[starlark_value(type = "time")]
impl<'v> StarlarkValue<'v> for Time {
    fn get_methods() -> Option<&'static Methods> {
        Some(TIME_METHODS.methods())
    }

    fn equals(&self, other: Value<'v>) -> starlark::Result<bool> {
        Ok(other.downcast_ref::<Time>().is_some_and(|o| o == self))
    }

    fn compare(&self, other: Value<'v>) -> starlark::Result<std::cmp::Ordering> {
        match other.downcast_ref::<Time>() {
            Some(o) => Ok(self.cmp(o)),
            None => Err(starlark::Error::new_other(anyhow::anyhow!("cannot compare a time with {}", other.get_type()))),
        }
    }
}

starlark::methods_static!(TIME_METHODS = time_methods);

fn broken_down<'v>(t: &Time, utc: bool, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
    let z = t.zoned(if utc { "utc" } else { "local" }).map_err(err)?;
    let offset = if utc { "+00:00".to_owned() } else { offset_text(&z) };
    Ok(heap.alloc(AllocStruct([
        ("year", heap.alloc(z.year() as i32)),
        ("month", heap.alloc(z.month() as i32)),
        ("day", heap.alloc(z.day() as i32)),
        ("hour", heap.alloc(z.hour() as i32)),
        ("minute", heap.alloc(z.minute() as i32)),
        ("second", heap.alloc(z.second() as i32)),
        ("nanosecond", heap.alloc(z.subsec_nanosecond())),
        ("weekday", heap.alloc(z.weekday().to_monday_zero_offset() as i32)),
        ("offset", heap.alloc(offset)),
        ("zone", heap.alloc(zone_name(&z, utc))),
    ])))
}

pub(crate) fn err(message: String) -> starlark::Error {
    starlark::Error::new_other(anyhow::anyhow!(message))
}

#[starlark_module]
fn time_methods(builder: &mut MethodsBuilder) {
    /// Seconds since 1970-01-01 UTC.
    #[starlark(attribute)]
    fn epoch(this: &Time) -> starlark::Result<i64> {
        Ok(this.epoch())
    }

    /// 100 ns steps since 1601-01-01 UTC (Windows `FILETIME`).
    #[starlark(attribute)]
    fn filetime<'v>(this: &Time, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        Ok(heap.alloc(i64::try_from(this.filetime()).map_err(|e| err(e.to_string()))?))
    }

    /// Broken-down UTC time.
    #[starlark(attribute)]
    fn utc<'v>(this: &Time, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        broken_down(this, true, heap)
    }

    /// Broken-down local time.
    #[starlark(attribute)]
    fn local<'v>(this: &Time, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        broken_down(this, false, heap)
    }

    /// `strftime`-style formatting.
    fn format(
        this: &Time,
        #[starlark(require = pos)] fmt: &str,
        #[starlark(default = "local")] tz: &str,
    ) -> starlark::Result<String> {
        this.format(fmt, tz).map_err(err)
    }

    /// RFC 3339 text.
    fn iso(
        this: &Time,
        #[starlark(default = "local")] tz: &str,
        #[starlark(require = named, default = 0)] digits: i32,
    ) -> starlark::Result<String> {
        this.iso(tz, digits).map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_filetime_iso() {
        let t = Time::parse("2026-12-02T13:42:05.123456789+01:00").unwrap();
        assert_eq!(t.epoch(), 1_796_215_325);
        assert_eq!(t.filetime(), 1_796_215_325 * 10_000_000 + 1_234_567 + FILETIME_EPOCH_OFFSET);
        assert_eq!(t.iso("utc", 0).unwrap(), "2026-12-02T12:42:05Z");
        assert_eq!(t.iso("utc", 3).unwrap(), "2026-12-02T12:42:05.123Z");
        assert_eq!(t.format("%Y/%m/%d %H", "utc").unwrap(), "2026/12/02 12");
        assert_eq!(Time::from_epoch_text("0").unwrap().filetime(), FILETIME_EPOCH_OFFSET);
        assert!(Time::parse("yesterday").is_err());
        assert!(t.iso("mars", 0).is_err());
    }
}
