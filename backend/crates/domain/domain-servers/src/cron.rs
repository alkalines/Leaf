//! Five-field cron expressions: parsing, validation, and next-run computation
//! in a schedule's time zone.

use std::collections::BTreeSet;

use leaf_kernel::error::DomainError;

const MINUTE_NAMES: &[(&str, u16)] = &[];
const HOUR_NAMES: &[(&str, u16)] = &[];
const DAY_OF_MONTH_NAMES: &[(&str, u16)] = &[];
const MONTH_NAMES: &[(&str, u16)] = &[
    ("JAN", 1),
    ("FEB", 2),
    ("MAR", 3),
    ("APR", 4),
    ("MAY", 5),
    ("JUN", 6),
    ("JUL", 7),
    ("AUG", 8),
    ("SEP", 9),
    ("OCT", 10),
    ("NOV", 11),
    ("DEC", 12),
];
const DAY_OF_WEEK_NAMES: &[(&str, u16)] = &[
    ("SUN", 0),
    ("MON", 1),
    ("TUE", 2),
    ("WED", 3),
    ("THU", 4),
    ("FRI", 5),
    ("SAT", 6),
];

/// A parsed five-field cron expression.
///
/// Each field is a sorted set of allowed values. A day matches when its month
/// matches and either its day of month or its day of week matches; when one of
/// the two day fields is a wildcard, only the other decides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronExpression {
    minute: BTreeSet<i8>,
    hour: BTreeSet<i8>,
    day_of_month: BTreeSet<i8>,
    month: BTreeSet<i8>,
    day_of_week: BTreeSet<i8>,
    day_of_month_any: bool,
    day_of_week_any: bool,
}

impl CronExpression {
    /// Parse and validate the five cron fields.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] naming the invalid field when a
    /// field is blank, has a malformed value, falls outside its range, uses a
    /// zero step, or reverses a range.
    pub fn parse(
        minute: &str,
        hour: &str,
        day_of_month: &str,
        month: &str,
        day_of_week: &str,
    ) -> Result<Self, DomainError> {
        let (minute, _) = parse_field("minute", minute, 0, 59, MINUTE_NAMES, false)?;
        let (hour, _) = parse_field("hour", hour, 0, 23, HOUR_NAMES, false)?;
        let (day_of_month, day_of_month_any) = parse_field(
            "day_of_month",
            day_of_month,
            1,
            31,
            DAY_OF_MONTH_NAMES,
            false,
        )?;
        let (month, _) = parse_field("month", month, 1, 12, MONTH_NAMES, false)?;
        let (day_of_week, day_of_week_any) =
            parse_field("day_of_week", day_of_week, 0, 7, DAY_OF_WEEK_NAMES, true)?;

        Ok(Self {
            minute,
            hour,
            day_of_month,
            month,
            day_of_week,
            day_of_month_any,
            day_of_week_any,
        })
    }

    /// Whether the expression matches `date`'s month, day of month, and day of
    /// week.
    #[must_use]
    pub fn matches_date(&self, date: jiff::civil::Date) -> bool {
        if !self.month.contains(&date.month()) {
            return false;
        }

        let day_matches = self.day_of_month.contains(&date.day());
        let week_day_matches = self
            .day_of_week
            .contains(&date.weekday().to_sunday_zero_offset());

        if self.day_of_month_any && self.day_of_week_any {
            true
        } else if self.day_of_month_any {
            week_day_matches
        } else if self.day_of_week_any {
            day_matches
        } else {
            day_matches || week_day_matches
        }
    }

    /// The first matching instant strictly after `now` in `timezone`.
    ///
    /// A local time that falls in a daylight-saving gap resolves to the first
    /// instant after the gap, the same compatible disambiguation `jiff` uses.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when no run falls within the next
    /// eight years.
    pub fn next_run(
        &self,
        now: jiff::Timestamp,
        timezone: &jiff::tz::TimeZone,
    ) -> Result<jiff::Timestamp, DomainError> {
        let local = now.to_zoned_datetime(timezone.clone());
        let mut date = local.date();

        for _ in 0..(366 * 8) {
            if self.matches_date(date) {
                for hour in &self.hour {
                    for minute in &self.minute {
                        let civil = date.at(*hour, *minute, 0, 0);
                        let instant = timezone
                            .to_timestamp(civil)
                            .map_err(|error| DomainError::validation("cron", error.to_string()))?;
                        if instant > now {
                            return Ok(instant);
                        }
                    }
                }
            }

            date = date
                .tomorrow()
                .map_err(|error| DomainError::validation("cron", error.to_string()))?;
        }

        Err(DomainError::validation(
            "cron",
            "no run falls within the next eight years",
        ))
    }
}

fn parse_field(
    field: &'static str,
    expression: &str,
    min: u16,
    max: u16,
    names: &[(&str, u16)],
    wrap_seven: bool,
) -> Result<(BTreeSet<i8>, bool), DomainError> {
    let trimmed = expression.trim();
    if trimmed.is_empty() {
        return Err(DomainError::validation(field, "blank"));
    }

    let mut values = BTreeSet::new();
    for part in trimmed.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(DomainError::validation(
                field,
                format!("empty list item in `{trimmed}`"),
            ));
        }

        let (base, step) = match part.split_once('/') {
            Some((base, step_text)) => {
                let step_text = step_text.trim();
                if !step_text.bytes().all(|byte| byte.is_ascii_digit()) {
                    return Err(DomainError::validation(
                        field,
                        format!("step in `{part}` must be a number"),
                    ));
                }
                let step = step_text.parse::<u16>().map_err(|_| {
                    DomainError::validation(field, format!("invalid step in `{part}`"))
                })?;
                if step == 0 {
                    return Err(DomainError::validation(
                        field,
                        format!("step in `{part}` must be at least 1"),
                    ));
                }
                (base.trim(), Some(step))
            }
            None => (part, None),
        };

        let (start, end) = if base == "*" || base == "?" {
            (min, max)
        } else if let Some((start_text, end_text)) = base.split_once('-') {
            let start = parse_value(field, start_text.trim(), names)?;
            let end = parse_value(field, end_text.trim(), names)?;
            if start > end {
                return Err(DomainError::validation(
                    field,
                    format!("range `{base}` is reversed"),
                ));
            }
            (start, end)
        } else {
            let value = parse_value(field, base, names)?;
            if step.is_some() {
                (value, max)
            } else {
                (value, value)
            }
        };

        if start > end || start < min || end > max {
            return Err(DomainError::validation(
                field,
                format!("`{part}` is outside {min}-{max}"),
            ));
        }

        let step = step.unwrap_or(1);
        let mut current = start;
        while current <= end {
            let stored = if wrap_seven && current == 7 {
                0
            } else {
                current
            };
            let stored = i8::try_from(stored)
                .map_err(|_| DomainError::validation(field, "value out of range"))?;
            values.insert(stored);
            current = current.saturating_add(step);
        }
    }

    let distinct = usize::from(u8::try_from(max - min + 1).unwrap_or(u8::MAX));
    let distinct = if wrap_seven { distinct - 1 } else { distinct };
    let any = values.len() == distinct;

    Ok((values, any))
}

fn parse_value(
    field: &'static str,
    token: &str,
    names: &[(&str, u16)],
) -> Result<u16, DomainError> {
    if token.is_empty() {
        return Err(DomainError::validation(field, "blank value"));
    }
    if token.bytes().all(|byte| byte.is_ascii_digit()) {
        return token
            .parse::<u16>()
            .map_err(|_| DomainError::validation(field, format!("invalid value `{token}`")));
    }

    let upper = token.to_ascii_uppercase();
    names
        .iter()
        .find(|(name, _)| *name == upper)
        .map(|(_, value)| *value)
        .ok_or_else(|| DomainError::validation(field, format!("invalid value `{token}`")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn daily_at_four() -> CronExpression {
        CronExpression::parse("0", "4", "*", "*", "*").expect("a valid daily expression")
    }

    #[test]
    fn daily_expression_finds_the_next_morning_in_utc() {
        let now: jiff::Timestamp = "2026-12-15T10:00:00Z".parse().expect("a valid instant");
        let zone = jiff::tz::TimeZone::get("UTC").expect("UTC exists");

        let next = daily_at_four().next_run(now, &zone).expect("a next run");

        assert_eq!(next.to_string(), "2026-12-16T04:00:00Z");
    }

    #[test]
    fn a_run_already_reached_rolls_to_the_next_day() {
        let now: jiff::Timestamp = "2026-12-15T04:00:00Z".parse().expect("a valid instant");
        let zone = jiff::tz::TimeZone::get("UTC").expect("UTC exists");

        let next = daily_at_four().next_run(now, &zone).expect("a next run");

        assert_eq!(next.to_string(), "2026-12-16T04:00:00Z");
    }

    #[test]
    fn next_run_uses_the_schedule_time_zone() {
        let now: jiff::Timestamp = "2026-12-15T10:00:00Z".parse().expect("a valid instant");
        let zone = jiff::tz::TimeZone::get("America/New_York").expect("the zone exists");

        let next = daily_at_four().next_run(now, &zone).expect("a next run");

        assert_eq!(next.to_string(), "2026-12-16T09:00:00Z");
    }

    #[test]
    fn lists_ranges_steps_and_names_are_accepted() {
        let expression = CronExpression::parse("0,30", "*/2", "1-15/3", "JAN-MAR", "MON-FRI")
            .expect("a valid expression");

        assert_eq!(expression.minute.len(), 2);
        assert_eq!(expression.hour.len(), 12);
        assert_eq!(expression.day_of_month.len(), 5);
        assert_eq!(expression.month.len(), 3);
        assert_eq!(expression.day_of_week.len(), 5);
    }

    #[test]
    fn day_of_month_and_day_of_week_either_match_when_both_are_restricted() {
        // The 1st of the month or any Monday.
        let expression =
            CronExpression::parse("0", "0", "1", "*", "1").expect("a valid expression");

        assert!(expression.matches_date(jiff::civil::date(2026, 12, 1)));
        assert!(expression.matches_date(jiff::civil::date(2026, 12, 7)));
        assert!(!expression.matches_date(jiff::civil::date(2026, 12, 8)));
    }

    #[test]
    fn a_wildcard_day_field_leaves_the_other_in_charge() {
        let mondays = CronExpression::parse("0", "0", "*", "*", "1").expect("valid");
        assert!(mondays.matches_date(jiff::civil::date(2026, 12, 7)));
        assert!(!mondays.matches_date(jiff::civil::date(2026, 12, 8)));

        let firsts = CronExpression::parse("0", "0", "1", "*", "*").expect("valid");
        assert!(firsts.matches_date(jiff::civil::date(2026, 12, 1)));
        assert!(!firsts.matches_date(jiff::civil::date(2026, 12, 2)));
    }

    #[test]
    fn sunday_may_be_written_as_seven() {
        let sundays = CronExpression::parse("0", "0", "*", "*", "7").expect("valid");
        assert!(sundays.matches_date(jiff::civil::date(2026, 12, 6)));
        assert!(!sundays.matches_date(jiff::civil::date(2026, 12, 7)));
    }

    #[test]
    fn invalid_fields_are_rejected_with_the_field_name() {
        for (fields, expected) in [
            (("61", "*", "*", "*", "*"), "minute"),
            (("*", "24", "*", "*", "*"), "hour"),
            (("*", "*", "0", "*", "*"), "day_of_month"),
            (("*", "*", "*", "13", "*"), "month"),
            (("*", "*", "*", "*", "8"), "day_of_week"),
            (("abc", "*", "*", "*", "*"), "minute"),
            (("5-1", "*", "*", "*", "*"), "minute"),
            (("*/0", "*", "*", "*", "*"), "minute"),
            (("", "*", "*", "*", "*"), "minute"),
        ] {
            let error = CronExpression::parse(fields.0, fields.1, fields.2, fields.3, fields.4)
                .expect_err("the field is invalid");
            assert!(
                matches!(error, DomainError::Validation { field, .. } if field == expected),
                "expected `{expected}` to be named, got {error:?}"
            );
        }
    }
}
