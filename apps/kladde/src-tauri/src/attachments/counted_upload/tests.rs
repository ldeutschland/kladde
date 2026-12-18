use super::send_part;
use crate::attachments::transfers::{self, Direction, Watched};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};

use uuid::Uuid;

const BODY_BYTES: usize = 200 * 1024 + 7;
const HEAD_LIMIT: usize = 16 * 1024;
const CREATED: u16 = 201;
const BUSY: u16 = 429;

struct Received {
    length: Option<usize>,
    chunked: bool,
    body: Vec<u8>,
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;

        key.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

async fn read_head(stream: &mut TcpStream) -> String {
    let mut head = Vec::new();
    let mut byte = [0; 1];

    while !head.ends_with(b"\r\n\r\n") && head.len() < HEAD_LIMIT {
        stream.read_exact(&mut byte).await.unwrap();
        head.push(byte[0]);
    }

    String::from_utf8(head).unwrap()
}

async fn answer(stream: &mut TcpStream, status: u16) -> Received {
    let head = read_head(stream).await;
    let length = header(&head, "content-length").and_then(|v| v.parse().ok());
    let chunked = header(&head, "transfer-encoding").is_some();
    let mut body = vec![0; length.unwrap_or(0)];

    stream.read_exact(&mut body).await.unwrap();
    let reply = format!("HTTP/1.1 {status} X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");

    stream.write_all(reply.as_bytes()).await.unwrap();

    Received {
        length,
        chunked,
        body,
    }
}

async fn relay(statuses: Vec<u16>) -> (url::Url, JoinHandle<Vec<Received>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/blob", listener.local_addr().unwrap());
    let served = tokio::spawn(async move {
        let mut received = Vec::new();

        for status in statuses {
            let (mut stream, _) = listener.accept().await.unwrap();

            received.push(answer(&mut stream, status).await);
        }

        received
    });

    (url.parse().unwrap(), served)
}

fn body() -> Vec<u8> {
    (0..BODY_BYTES).map(|n| (n % 251) as u8).collect()
}

fn watched(doc: Uuid) -> Watched {
    Watched::new(
        Direction::Up,
        Uuid::new_v4(),
        doc,
        Uuid::new_v4(),
        BODY_BYTES as u64,
    )
}

fn done_for(doc: Uuid) -> Option<u64> {
    transfers::overview()
        .files
        .into_iter()
        .find(|file| file.doc == doc)
        .map(|file| file.done)
}

#[tokio::test]
async fn a_part_goes_out_whole_with_its_length_and_counts_its_bytes() {
    let doc = Uuid::new_v4();
    let watched = watched(doc);
    let (url, served) = relay(vec![CREATED]).await;
    let client = reqwest::Client::new();
    let status = send_part(&client, url, "token", body(), &watched)
        .await
        .unwrap();
    let received = served.await.unwrap();

    assert_eq!(status.as_u16(), CREATED);
    assert_eq!(received[0].length, Some(BODY_BYTES));
    assert!(!received[0].chunked);
    assert_eq!(received[0].body, body());
    assert_eq!(done_for(doc), Some(BODY_BYTES as u64));
    watched.finish();
    assert_eq!(done_for(doc), None);
}

#[tokio::test]
async fn a_busy_relay_is_asked_again_shortly() {
    let doc = Uuid::new_v4();
    let watched = watched(doc);
    let (url, served) = relay(vec![BUSY, CREATED]).await;
    let client = reqwest::Client::new();
    let status = send_part(&client, url, "token", body(), &watched)
        .await
        .unwrap();
    let received = served.await.unwrap();

    assert_eq!(status.as_u16(), CREATED);
    assert_eq!(received.len(), 2);
    assert!(received.iter().all(|request| request.body == body()));
}

#[tokio::test]
async fn an_interrupted_part_leaves_the_list() {
    let doc = Uuid::new_v4();

    drop(watched(doc));

    assert_eq!(done_for(doc), None);
}
