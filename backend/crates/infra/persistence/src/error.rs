//! Translation of `SeaORM` failures into domain errors.

use leaf_kernel::error::DomainError;
use sea_orm::DbErr;

/// Map a database failure onto the domain error the caller can act on.
///
/// A unique-constraint violation means the caller tried to store a duplicate,
/// which is a conflict; everything else is reported as an unavailable database,
/// because the domain has no finer distinction to offer.
/// `error` is taken by value because the message it builds needs the error, and
/// every caller hands it over through `map_err`.
#[must_use]
#[expect(
    clippy::needless_pass_by_value,
    reason = "the message is built from the error, so the error is consumed"
)]
pub fn from_db_err(error: DbErr) -> DomainError {
    if is_unique_violation(&error) {
        DomainError::conflict("record already exists")
    } else {
        DomainError::unavailable(format!("database: {error}"))
    }
}

fn is_unique_violation(error: &DbErr) -> bool {
    match error {
        DbErr::Query(sea_orm::RuntimeErr::SqlxError(inner)) => inner
            .as_database_error()
            .is_some_and(sea_orm::sqlx::error::DatabaseError::is_unique_violation),
        _ => false,
    }
}
