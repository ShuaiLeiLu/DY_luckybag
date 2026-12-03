use std::borrow::Cow;

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::Value;
use serde_json::value::RawValue;

pub(crate) type ApiResult = Result<Reply, ApiError>;

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum ReplyData {
    Value(Value),
    Serialized(Box<RawValue>),
}

#[derive(Debug, Serialize)]
pub(crate) struct Reply {
    #[serde(skip)]
    status: StatusCode,
    code: u16,
    #[serde(skip_serializing_if = "str::is_empty")]
    message: Cow<'static, str>,
    data: ReplyData,
    #[serde(skip)]
    stopped_run: Option<i64>,
}

#[derive(Debug)]
pub(crate) struct ApiError(Reply);

impl Reply {
    pub(crate) fn new(
        status: StatusCode,
        message: impl Into<Cow<'static, str>>,
        data: Value,
    ) -> Self {
        Self {
            status,
            code: status.as_u16(),
            message: message.into(),
            data: ReplyData::Value(data),
            stopped_run: None,
        }
    }

    pub(crate) fn data(data: Value) -> Self {
        Self::ok("", data)
    }

    pub(crate) fn serialized(data: &impl Serialize) -> ApiResult {
        let raw = serde_json::value::to_raw_value(data).map_err(|_| ApiError::unavailable())?;
        Ok(Self {
            data: ReplyData::Serialized(raw),
            ..Self::data(Value::Null)
        })
    }

    pub(crate) fn ok(message: &'static str, data: Value) -> Self {
        Self::new(StatusCode::OK, message, data)
    }

    pub(crate) fn with_stopped_run(mut self, stopped_run: Option<i64>) -> Self {
        self.stopped_run = stopped_run;
        self
    }
}

impl IntoResponse for Reply {
    fn into_response(self) -> Response {
        let mut response = (
            self.status,
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            ],
            serde_json::to_vec(&self).expect("serialize the API envelope"),
        )
            .into_response();
        if let Some(id) = self.stopped_run {
            response
                .headers_mut()
                .insert("x-zhisuan-stopped-schedule-run", id.into());
        }
        response
    }
}

impl ApiError {
    pub(crate) fn with_data(mut self, data: Value) -> Self {
        self.0.data = ReplyData::Value(data);
        self
    }

    pub(crate) fn status(&self) -> StatusCode {
        self.0.status
    }

    pub(crate) fn message(&self) -> &str {
        &self.0.message
    }

    pub(crate) fn new(status: StatusCode, message: impl Into<Cow<'static, str>>) -> Self {
        Self(Reply::new(status, message, Value::Null))
    }

    pub(crate) fn bad_request(message: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    pub(crate) fn unavailable() -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "本地服务暂时不可用")
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        if let Some(database) = error.as_database_error() {
            tracing::error!(
                sqlstate = database.code().as_deref(),
                "database operation failed"
            );
        } else {
            tracing::error!(error_kind = ?std::mem::discriminant(&error), "database operation failed");
        }
        Self::unavailable()
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        self.0.into_response()
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} {}", self.0.code, self.0.message)
    }
}

impl std::error::Error for ApiError {}
