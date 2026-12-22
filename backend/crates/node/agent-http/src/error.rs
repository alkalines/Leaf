//! Mapping between the domain and file errors and the action error envelope.

use agent_api::{ActionError, ErrorCode};
use agent_core::FileError;
use leaf_kernel::error::DomainError;

/// Map a domain failure to the action envelope, keeping the provider's reason.
#[must_use]
pub fn action_error(error: &DomainError) -> ActionError {
    match error {
        DomainError::Unavailable(detail) => {
            ActionError::new(ErrorCode::Unavailable, detail.clone())
        }
        DomainError::Unsupported(operation) => {
            ActionError::new(ErrorCode::Unsupported, operation.clone())
        }
        other => ActionError::from_domain(other),
    }
}

/// Map a file failure to the action envelope.
#[must_use]
pub fn file_error(error: &FileError) -> ActionError {
    let code = match error {
        FileError::InvalidPath(_) | FileError::InvalidPermissions(_) => ErrorCode::Validation,
        FileError::NotFound(_) => ErrorCode::NotFound,
        FileError::AlreadyExists(_) | FileError::NotEditable(_) => ErrorCode::Conflict,
        FileError::TooLarge(_) => ErrorCode::NotAcceptable,
        FileError::TransferRefused(_) => ErrorCode::Forbidden,
        FileError::Unsupported(_) => ErrorCode::Unsupported,
        FileError::Provider(_) => ErrorCode::Internal,
    };
    ActionError::new(code, error.to_string())
}
