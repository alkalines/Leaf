//! Five-field cron expressions for backup plan schedules.

use std::collections::BTreeSet;

use leaf_kernel::error::DomainError;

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
    /// Parse and validate a five-field cron expression.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the expression does not have
    /// exactly five fields or a field is malformed, out of range, uses a zero
    /// step, or reverses a range.
    pub fn parse(expression: &str) -> Result<Self, DomainError> {
        let fields: Vec<&str> = expression.split_whitespace().collect();
        if fields.len() != 5 {
            return Err(DomainError::validation(
                "frequency_cron",
                "a cron field needs five parts",
            ));
        }

        let (minute, _) = parse_field("minute", fields[0], 0, 59, &[], false)?;
        let (hour, _) = parse_field("hour", fields[1], 0, 23, &[], false)?;
        let (day_of_month, day_of_month_any) =
            parse_field("day_of_month", fields[2], 1, 31, &[], false)?;
        let (month, _) = parse_field("month", fields[3], 1, 12, MONTH_NAMES, false)?;
        let (day_of_week, day_of_week_any) =
            parse_field("day_of_week", fields[4], 0, 7, DAY_OF_WEEK_NAMES, true)?;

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

    /// Whether the expression matches `now`'s UTC minute.
    #[must_use]
    pub fn matches(&self, now: jiff::Timestamp) -> bool {
        let local = now.to_zoned_datetime(jiff::tz::TimeZone::UTC);
        let datetime = local.datetime();
        let date = datetime.date();
        if !self.month.contains(&date.month()) {
            return false;
        }
        if !self.hour.contains(&datetime.hour()) || !self.minute.contains(&datetime.minute()) {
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

        let (start, end) = if base == "*" {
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

    #[test]
    fn parses_valid_expressions_and_rejects_malformed_fields() {
        let parsed = CronExpression::parse("0 2 * * *").expect("valid cron");
        let at: jiff::Timestamp = "2026-12-17T02:00:30Z".parse().expect("valid instant");
        assert!(parsed.matches(at));
        let later: jiff::Timestamp = "2026-12-17T02:01:00Z".parse().expect("valid instant");
        assert!(!parsed.matches(later));

        for bad in [
            "daily",
            "0 2 * *",
            "0 2 * * * *",
            "60 2 * * *",
            "0 24 * * *",
            "0 2 32 * *",
            "0 2 * 13 *",
            "0 2 * * 8",
            "0 2 * * */0",
            "0 2 * * 5-2",
            "0 2 * * ?",
        ] {
            assert!(
                CronExpression::parse(bad).is_err(),
                "`{bad}` must be rejected"
            );
        }
    }
}
