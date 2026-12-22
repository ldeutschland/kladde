use super::{Ask, answer};
use uuid::Uuid;

fn parsed(line: &str) -> Option<Ask> {
    serde_json::from_str(line).ok()
}

#[test]
fn known_requests_are_read() {
    let id = Uuid::new_v4();
    let update = format!(
        r#"{{"op":"update","id":"{id}","name":"b.txt","moved":true,"parent":null,"modified":5,"used":false}}"#
    );

    assert!(matches!(parsed(r#"{"op":"anchor"}"#), Some(Ask::Anchor)));
    assert!(matches!(
        parsed(r#"{"op":"children","parent":null,"after":null}"#),
        Some(Ask::Children {
            parent: None,
            after: None
        })
    ));
    assert!(matches!(
        parsed(&update),
        Some(Ask::Update {
            moved: true,
            parent: None,
            file: None,
            ..
        })
    ));
}

#[test]
fn a_file_without_contents_is_looked_up_and_not_created() {
    let found = parsed(r#"{"op":"find","parent":null,"name":"a.txt"}"#);
    let created = parsed(r#"{"op":"createFile","parent":null,"name":"a.txt","merge":true}"#);

    assert!(matches!(found, Some(Ask::Find { parent: None, name }) if name == "a.txt"));
    assert!(created.is_none());
}

#[test]
fn unknown_requests_and_fields_are_refused() {
    let id = Uuid::new_v4();

    assert!(parsed(r#"{"op":"erase"}"#).is_none());
    assert!(parsed(&format!(r#"{{"op":"item","id":"{id}","path":"/etc"}}"#)).is_none());
    assert!(parsed(r#"{"op":"item","id":"../../etc/passwd"}"#).is_none());
    assert!(parsed(r#"{"op":"fetch","id":"root"}"#).is_none());
}

#[tokio::test]
async fn nothing_is_answered_before_the_integration_runs() {
    let reply = answer(br#"{"op":"anchor"}"#).await;

    assert_eq!(reply, br#"{"error":"unavailable","ok":false}"#);
}
