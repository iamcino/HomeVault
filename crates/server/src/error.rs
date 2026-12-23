use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use vault_api::StoredItem;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("not logged in, or the name or password is wrong")]
    Unauthorized,
    #[error("not allowed")]
    Forbidden,
    #[error("not found")]
    NotFound,
    #[error("already taken")]
    Taken,
    /// Someone else changed the item first. Carries what is stored now.
    #[error("the item was changed by another device")]
    Conflict(Box<StoredItem>),
    #[error("too many attempts, try again later")]
    TooManyAttempts,
    #[error("this server only answers over HTTPS")]
    InsecureConnection,
    #[error("the system random number generator failed")]
    Random,
    #[error("{0}")]
    Internal(String),
    #[error("database: {0}")]
    Database(#[from] rusqlite::Error),
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = match &self {
            Error::Conflict(current) => {
                return (StatusCode::CONFLICT, Json(current)).into_response()
            }
            Error::Invalid(_) => StatusCode::BAD_REQUEST,
            Error::Unauthorized => StatusCode::UNAUTHORIZED,
            Error::Forbidden | Error::InsecureConnection => StatusCode::FORBIDDEN,
            Error::NotFound => StatusCode::NOT_FOUND,
            Error::Taken => StatusCode::CONFLICT,
            Error::TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
            Error::Random | Error::Internal(_) | Error::Database(_) => {
                eprintln!("error: {self}");
                return (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response();
            }
        };
        (status, self.to_string()).into_response()
    }
}
