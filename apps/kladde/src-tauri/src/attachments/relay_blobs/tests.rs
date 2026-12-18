use super::{Refusal, refusal_of};
use reqwest::StatusCode;

#[test]
fn server_errors_and_throttling_are_tried_again_and_client_errors_keep_their_meaning() {
    let expected = [
        (StatusCode::TOO_MANY_REQUESTS, Refusal::Busy),
        (StatusCode::INTERNAL_SERVER_ERROR, Refusal::Busy),
        (StatusCode::BAD_GATEWAY, Refusal::Busy),
        (StatusCode::SERVICE_UNAVAILABLE, Refusal::Busy),
        (StatusCode::GATEWAY_TIMEOUT, Refusal::Busy),
        (StatusCode::NOT_FOUND, Refusal::Missing),
        (StatusCode::UNAUTHORIZED, Refusal::Expired),
        (StatusCode::FORBIDDEN, Refusal::Denied),
        (StatusCode::BAD_REQUEST, Refusal::Denied),
    ];

    for (status, refusal) in expected {
        assert_eq!(refusal_of(status), refusal, "{status}");
    }
}
