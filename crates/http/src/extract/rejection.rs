use axum::{
    Json,
    extract::{
        FromRequest, FromRequestParts, Path, Query,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

// axum の既定の拒否は plain text なので、ドメインエラーと同じ {"error": ...} にそろえる
#[derive(FromRequest)]
#[from_request(via(Json), rejection(RejectionBody))]
pub struct JsonBody<T>(pub T);

#[derive(FromRequestParts)]
#[from_request(via(Path), rejection(RejectionBody))]
pub struct PathParam<T>(pub T);

#[derive(FromRequestParts)]
#[from_request(via(Query), rejection(RejectionBody))]
pub struct QueryParams<T>(pub T);

pub struct RejectionBody {
    status: StatusCode,
    message: String,
}

impl From<JsonRejection> for RejectionBody {
    fn from(rejection: JsonRejection) -> Self {
        Self {
            status: rejection.status(),
            message: rejection.body_text(),
        }
    }
}

impl From<PathRejection> for RejectionBody {
    fn from(rejection: PathRejection) -> Self {
        Self {
            status: rejection.status(),
            message: rejection.body_text(),
        }
    }
}

impl From<QueryRejection> for RejectionBody {
    fn from(rejection: QueryRejection) -> Self {
        Self {
            status: rejection.status(),
            message: rejection.body_text(),
        }
    }
}

impl IntoResponse for RejectionBody {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}
