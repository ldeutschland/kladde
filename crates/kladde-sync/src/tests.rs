use super::{Origin, REPLY_TIMEOUT, SLOWEST_BYTES_PER_SECOND, post_limited, transfer_time};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

const CLIENT_LIMIT: Duration = Duration::from_millis(100);
const SLOW_REPLY: Duration = Duration::from_millis(400);
const REPLY: &[u8] = b"HTTP/1.1 200 OK\r\ncontent-length: 4\r\nconnection: close\r\n\r\ntrue";

async fn answer_slowly(listener: TcpListener, body: &[u8]) {
    let (mut stream, _) = listener.accept().await.unwrap();
    let mut request = Vec::new();

    while !request.ends_with(body) {
        assert!(stream.read_buf(&mut request).await.unwrap() > 0);
    }

    tokio::time::sleep(SLOW_REPLY).await;
    let _ = stream.write_all(REPLY).await;
}

#[tokio::test]
async fn a_request_may_take_as_long_as_its_size_needs() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}/", listener.local_addr().unwrap());
    let origin = Origin(url::Url::parse(&address).unwrap());
    let client = reqwest::Client::builder()
        .timeout(CLIENT_LIMIT)
        .build()
        .unwrap();
    let sent = post_limited::<bool>(&client, &origin, "v1/slow", &"keys", 16);
    let (reply, ()) = tokio::join!(sent, answer_slowly(listener, b"\"keys\""));

    assert!(reply.unwrap());
}

#[test]
fn larger_transfers_are_given_more_time() {
    assert_eq!(transfer_time(0), REPLY_TIMEOUT);
    assert_eq!(
        transfer_time(10 * SLOWEST_BYTES_PER_SECOND),
        REPLY_TIMEOUT + Duration::from_secs(10)
    );
}
