//! `jiff` <-> `SeaORM` timestamp conversion, shared by the new adapters.

use sea_orm::entity::prelude::{DateTimeUtc, DateTimeWithTimeZone};

/// Store a `jiff` instant in the column Postgres uses.
///
/// `SeaORM` maps `timestamp with time zone` to chrono's `DateTime<FixedOffset>`,
/// so the instant crosses into chrono here and nowhere else.
#[must_use]
pub fn to_db(instant: jiff::Timestamp) -> DateTimeWithTimeZone {
    let seconds = instant.as_second();
    let nanos = u32::try_from(instant.subsec_nanosecond()).unwrap_or_default();

    DateTimeUtc::from_timestamp(seconds, nanos)
        .unwrap_or_default()
        .fixed_offset()
}

/// Read a column value back into a `jiff` instant.
#[must_use]
pub fn from_db(value: DateTimeWithTimeZone) -> jiff::Timestamp {
    let nanos =
        i128::from(value.timestamp()) * 1_000_000_000 + i128::from(value.timestamp_subsec_nanos());

    jiff::Timestamp::from_nanosecond(nanos).unwrap_or_default()
}
