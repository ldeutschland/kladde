use super::db::{CloudDb, Failure, Modify, Record, Value};
use super::deletions::proof_bytes;
use super::fake::{FakeCloudDb, MemoryMemo, Op};
use super::names::{self, Name};
use super::pushes::update_names;
use super::{CloudRemote, Scope, account_zone, closings, rotation};
use crate::{
    Cursor, Error, Writing,
    account::{
        Access, CloudProof, KnownKeyset, cloud_devices, cloud_space_list, create_cloud_account,
        has_cloud_account, join_cloud_account, link_cloud_space, open_space, recover_cloud_account,
        rotate_cloud_keys,
    },
    engine,
    remote::{Channel, Erased, Remote},
};

use kladde_crypto as c;
use kladde_protocol::{Client, Envelope, Server, compat};
use std::time::Duration;
use uuid::Uuid;

const PASSWORD: &str = "a long enough test password";

const NEW_PASSWORD: &str = "another long enough test password";

const WRITING: Writing = Writing {
    checkpoints: true,
    format: compat::NOTEBOOK_FORMAT,
};

struct Cloud {
    db: FakeCloudDb,
    dir: tempfile::TempDir,
}

fn cloud() -> Cloud {
    let dir = tempfile::tempdir().unwrap();
    let db = FakeCloudDb::new(&dir.path().join("cloud"));

    Cloud { db, dir }
}

fn device_remote(cloud: &Cloud) -> CloudRemote<FakeCloudDb> {
    let folder = cloud.dir.path().join(Uuid::new_v4().to_string());

    CloudRemote::new(cloud.db.clone(), MemoryMemo::default(), folder)
}

async fn account(cloud: &Cloud) -> (CloudRemote<FakeCloudDb>, Access, c::Key) {
    let remote = device_remote(cloud);
    let recovery = c::key();
    let access = create_cloud_account(&remote, PASSWORD, &recovery, Uuid::new_v4())
        .await
        .unwrap();

    (remote, access, recovery)
}

fn envelope_of(request: &Client) -> Envelope {
    match request {
        Client::PushUpdate(envelope) | Client::PushSnapshot { envelope, .. } => envelope.clone(),
        _ => panic!("not a push"),
    }
}

async fn ask(channel: &mut impl Channel, request: &Client) -> Result<Server, Error> {
    channel.send(request).await?;

    channel.receive().await
}

async fn push_next(
    channel: &mut impl Channel,
    access: &Access,
    cursor: &mut Cursor,
    doc: Uuid,
    data: &[u8],
) -> i64 {
    let request = cursor.push_as(access, doc, data, WRITING).unwrap();
    let Server::Ack { seq, .. } = ask(channel, &request).await.unwrap() else {
        panic!("push was not acknowledged");
    };

    cursor
        .accept(access, doc, seq, &envelope_of(&request), &access.cert)
        .unwrap();
    seq
}

fn signed(access: &Access, message: &[u8]) -> String {
    use ed25519_dalek::{Signer, SigningKey};

    SigningKey::from_bytes(&access.device_key)
        .sign(message)
        .to_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[test]
fn record_names_are_read_strictly() {
    let doc = Uuid::new_v4();
    let device = Uuid::new_v4();
    let upper = doc.hyphenated().to_string().to_uppercase();

    assert_eq!(Name::parse(&names::head(doc)), Name::Head(doc));
    assert_eq!(Name::parse(&names::update(doc, 5)), Name::Update(doc, 5));
    assert_eq!(
        Name::parse(&names::counter(doc, device, 3)),
        Name::Counter(doc, device, 3)
    );
    assert_eq!(Name::parse(&names::closing(device)), Name::Closing(device));
    assert_eq!(Name::parse(&names::rotation_closing(&[7; 32])), Name::Other);

    for odd in [
        format!("h.{upper}"),
        format!("u.{doc}.0"),
        format!("u.{doc}.05"),
        format!("u.{doc}.+5"),
        format!("h.{doc}.1"),
        format!("c.{doc}.{device}"),
        "h.".into(),
    ] {
        assert_eq!(Name::parse(&odd), Name::Other, "{odd}");
    }
}

#[test]
fn proofs_must_be_a_lowercase_hex_signature() {
    assert_eq!(proof_bytes(&"ab".repeat(64)).unwrap(), vec![0xab; 64]);
    assert!(proof_bytes(&"AB".repeat(64)).is_err());
    assert!(proof_bytes(&"ab".repeat(63)).is_err());
    assert!(proof_bytes(&"zz".repeat(64)).is_err());
}

#[tokio::test]
async fn an_account_opens_only_with_its_password_or_recovery_phrase() {
    let cloud = cloud();
    let probe = device_remote(&cloud);

    assert!(!has_cloud_account(&probe).await.unwrap());
    assert!(matches!(
        join_cloud_account(&probe, PASSWORD, None).await,
        Err(Error::Denied)
    ));
    let (_, first, recovery) = account(&cloud).await;

    assert!(has_cloud_account(&probe).await.unwrap());
    assert!(matches!(
        join_cloud_account(&probe, "the wrong password!", None).await,
        Err(Error::Auth)
    ));
    let second = join_cloud_account(&probe, PASSWORD, None).await.unwrap();
    let recovered = recover_cloud_account(&probe, &recovery, None)
        .await
        .unwrap();

    assert_eq!(second.account, first.account);
    assert_eq!(recovered.identity, first.identity);
    assert_ne!(second.cert.device, first.cert.device);
    assert!(matches!(
        create_cloud_account(&probe, PASSWORD, &c::key(), Uuid::new_v4()).await,
        Err(Error::Conflict)
    ));
}

#[tokio::test]
async fn a_repeated_push_is_acknowledged_once_and_a_changed_one_conflicts() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let mut channel = remote.channel(&access).await.unwrap();
    let doc = Uuid::new_v4();
    let first = Cursor::default()
        .push_as(&access, doc, b"first", WRITING)
        .unwrap();

    assert!(matches!(
        ask(&mut channel, &first).await,
        Ok(Server::Ack { seq: 1, .. })
    ));
    assert!(matches!(
        ask(&mut channel, &first).await,
        Ok(Server::Ack { seq: 1, .. })
    ));
    let changed = Cursor::default()
        .push_as(&access, doc, b"other", WRITING)
        .unwrap();

    assert!(matches!(
        ask(&mut channel, &changed).await,
        Ok(Server::Conflict)
    ));
}

#[tokio::test]
async fn a_push_on_an_outdated_snapshot_conflicts() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let mut channel = remote.channel(&access).await.unwrap();
    let doc = Uuid::new_v4();
    let mut cursor = Cursor::default();

    push_next(&mut channel, &access, &mut cursor, doc, b"base").await;
    let stale = Cursor::default()
        .push_as(&access, doc, b"stale", WRITING)
        .unwrap();

    assert!(matches!(
        ask(&mut channel, &stale).await,
        Ok(Server::Conflict)
    ));
}

#[tokio::test]
async fn history_below_a_checkpoint_is_trimmed_and_served_from_it() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let mut channel = remote.channel(&access).await.unwrap();
    let doc = Uuid::new_v4();
    let mut cursor = Cursor::default();
    let mut last = 0;

    for round in 0..70 {
        last = push_next(
            &mut channel,
            &access,
            &mut cursor,
            doc,
            format!("{round}").as_bytes(),
        )
        .await;
    }

    let zone = Scope::of(&access).zone();
    let kept = cloud
        .db
        .names(&zone)
        .iter()
        .filter(|name| name.starts_with(&format!("u.{doc}.")))
        .count();

    assert_eq!(last, 70);
    assert!(kept < 70, "{kept} update records kept");
    let subscribe = Client::Subscribe {
        space: access.space,
        doc,
        last_seq: 0,
        known_snapshot: None,
    };

    let Server::Item { seq, .. } = ask(&mut channel, &subscribe).await.unwrap() else {
        panic!("no item served");
    };

    assert!(seq > 1);
}

#[tokio::test]
async fn an_erased_document_refuses_further_pushes() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let doc = Uuid::new_v4();
    let mut channel = remote.channel(&access).await.unwrap();

    push_next(
        &mut channel,
        &access,
        &mut Cursor::default(),
        doc,
        b"doomed",
    )
    .await;
    let message =
        kladde_protocol::account::purge_message(access.account, access.space, doc).unwrap();

    remote
        .erase(&access, Erased::Docs, doc, &signed(&access, &message))
        .await
        .unwrap();
    let state = engine::remote_state(&remote, &access).await.unwrap();

    assert_eq!(state.deleted, vec![doc]);
    assert!(state.docs.is_empty());
    let mut fresh = remote.channel(&access).await.unwrap();
    let again = Cursor::default()
        .push_as(&access, doc, b"again", WRITING)
        .unwrap();

    assert!(matches!(ask(&mut fresh, &again).await, Err(Error::Denied)));
}

#[tokio::test]
async fn a_tampered_envelope_is_not_served() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let doc = Uuid::new_v4();
    let mut channel = remote.channel(&access).await.unwrap();

    push_next(
        &mut channel,
        &access,
        &mut Cursor::default(),
        doc,
        b"genuine",
    )
    .await;
    let zone = Scope::of(&access).zone();

    cloud.db.tamper(
        &zone,
        &names::update(doc, 1),
        names::DIGEST,
        Value::Bytes(vec![7; 32]),
    );
    let subscribe = Client::Subscribe {
        space: access.space,
        doc,
        last_seq: 0,
        known_snapshot: None,
    };

    let mut fresh = remote.channel(&access).await.unwrap();

    assert!(matches!(
        ask(&mut fresh, &subscribe).await,
        Err(Error::Protocol(_))
    ));
}

#[tokio::test]
async fn later_states_only_carry_what_changed_and_a_lost_token_restarts() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let mut channel = remote.channel(&access).await.unwrap();
    let (old, new) = (Uuid::new_v4(), Uuid::new_v4());

    push_next(&mut channel, &access, &mut Cursor::default(), old, b"old").await;
    let first = remote.space_state(&access, 0).await.unwrap().unwrap();

    push_next(&mut channel, &access, &mut Cursor::default(), new, b"new").await;
    let mark = first.mark.unwrap();
    let later = remote.space_state(&access, mark).await.unwrap().unwrap();

    assert_eq!(later.docs, vec![(new, 1)]);
    assert!(later.mark.unwrap() > mark);
    let unknown = remote
        .space_state(&access, mark + 100)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(unknown.mark, Some(0));
}

#[tokio::test]
async fn a_throttled_cloud_pauses_further_requests() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;

    cloud.db.fail_next(Op::Changes, Failure::Busy(30));
    assert!(matches!(
        remote.space_state(&access, 0).await,
        Err(Error::Busy)
    ));
    let calls = cloud.db.calls(Op::Changes);

    assert!(matches!(
        remote.space_state(&access, 0).await,
        Err(Error::Busy)
    ));
    assert_eq!(cloud.db.calls(Op::Changes), calls);
}

#[tokio::test]
async fn a_shorter_pause_never_cuts_a_longer_one_short() {
    let remote = device_remote(&cloud());

    remote.shared().lost(Failure::Busy(30));
    remote.shared().lost(Failure::Busy(1));
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert!(matches!(remote.shared().check_ready(), Err(Error::Busy)));
}

#[tokio::test]
async fn data_deleted_in_icloud_settings_is_refused_not_recreated() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let doc = Uuid::new_v4();
    let mut channel = remote.channel(&access).await.unwrap();

    push_next(&mut channel, &access, &mut Cursor::default(), doc, b"kept").await;
    cloud.db.purge_zone(&Scope::of(&access).zone());
    let mut fresh = remote.channel(&access).await.unwrap();
    let next = Cursor::default()
        .push_as(&access, Uuid::new_v4(), b"x", WRITING)
        .unwrap();

    assert!(ask(&mut fresh, &next).await.is_err());
    assert!(remote.space_state(&access, 0).await.is_err());
}

#[tokio::test]
async fn a_removed_space_is_never_written_again() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let message =
        kladde_protocol::account::remove_space_message(access.account, access.space).unwrap();

    remote
        .remove_space(&access, access.space, &signed(&access, &message))
        .await
        .unwrap();
    let other = device_remote(&cloud);
    let mut channel = other.channel(&access).await.unwrap();
    let push = Cursor::default()
        .push_as(&access, Uuid::new_v4(), b"late", WRITING)
        .unwrap();

    assert!(matches!(ask(&mut channel, &push).await, Err(Error::Denied)));
    assert!(!cloud.db.has_zone(&Scope::of(&access).zone()));
}

#[tokio::test]
async fn large_envelopes_travel_as_assets() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let doc = Uuid::new_v4();
    let mut channel = remote.channel(&access).await.unwrap();
    let large = vec![b'x'; 200_000];

    push_next(&mut channel, &access, &mut Cursor::default(), doc, &large).await;
    let other = device_remote(&cloud);
    let mut reader = other.channel(&access).await.unwrap();
    let subscribe = Client::Subscribe {
        space: access.space,
        doc,
        last_seq: 0,
        known_snapshot: None,
    };

    let Server::Item { envelope, .. } = ask(&mut reader, &subscribe).await.unwrap() else {
        panic!("no item served");
    };

    assert!(envelope.body.len() > 200_000);
}

async fn listed_keys(
    remote: &CloudRemote<FakeCloudDb>,
    access: &Access,
    known: &[KnownKeyset],
    space: Uuid,
) -> Option<Vec<u8>> {
    cloud_space_list(remote, access, known)
        .await
        .unwrap()
        .into_iter()
        .find_map(|(listed, raw)| (listed == space).then_some(raw).flatten())
}

fn set_space_keys(cloud: &Cloud, space: Uuid, raw: Vec<u8>) {
    cloud.db.tamper(
        names::ACCOUNT_ZONE,
        &names::space(space),
        names::KEYS,
        Value::Bytes(raw),
    );
}

#[tokio::test]
async fn a_space_left_on_the_old_key_is_repaired_only_onto_keys_the_device_holds() {
    let cloud = cloud();
    let (remote, before, _) = account(&cloud).await;
    let space = Uuid::new_v4();

    link_cloud_space(&remote, &before, space, compat::NOTEBOOK_FORMAT)
        .await
        .unwrap();
    let old_raw = listed_keys(&remote, &before, &[], space).await.unwrap();
    let old_set = open_space(&before.master, &before.identity, space, &old_raw).unwrap();

    rotate_cloud_keys(&remote, CloudProof::Password(PASSWORD), PASSWORD, &c::key())
        .await
        .unwrap();
    let after = join_cloud_account(&device_remote(&cloud), PASSWORD, None)
        .await
        .unwrap();
    let known_before = [(space, old_set.clone())];
    let rotated_raw = listed_keys(&remote, &after, &known_before, space)
        .await
        .unwrap();
    let rotated_set = open_space(&after.master, &after.identity, space, &rotated_raw).unwrap();

    set_space_keys(&cloud, space, old_raw.clone());
    assert!(matches!(
        cloud_space_list(&remote, &after, &[(space, rotated_set)]).await,
        Err(Error::Unreadable)
    ));
    assert_eq!(listed_keys(&remote, &after, &[], space).await, None);
    let repaired = listed_keys(&remote, &after, &known_before, space)
        .await
        .unwrap();
    let set = open_space(&after.master, &after.identity, space, &repaired).unwrap();

    assert_ne!(repaired, old_raw);
    assert!(set.starts_with(&old_set));
    let forged = c::wrap(&before.master, space, c::Purpose::Workspace, &[9u8; 64]).unwrap();

    set_space_keys(&cloud, space, kladde_protocol::encode(&forged).unwrap());
    assert!(matches!(
        cloud_space_list(&remote, &after, &known_before).await,
        Err(Error::Unreadable)
    ));
    assert!(matches!(
        join_cloud_account(&device_remote(&cloud), "a long enough test password!", None).await,
        Err(Error::Auth)
    ));
}

async fn change_password(remote: &CloudRemote<FakeCloudDb>) -> Result<(), Error> {
    rotate_cloud_keys(
        remote,
        CloudProof::Password(PASSWORD),
        NEW_PASSWORD,
        &c::key(),
    )
    .await
}

async fn opens(cloud: &Cloud, password: &str, space: Uuid) -> bool {
    let remote = device_remote(cloud);
    let Ok(access) = join_cloud_account(&remote, password, None).await else {
        return false;
    };

    let raw = listed_keys(&remote, &access, &[], space).await.unwrap();

    open_space(&access.master, &access.identity, space, &raw).is_ok()
}

async fn stays_signed_in(cloud: &Cloud, access: &Access) -> bool {
    match account_zone::touch(device_remote(cloud).shared(), access).await {
        Ok(()) => true,
        Err(Error::Auth) => false,
        Err(other) => panic!("{other:?}"),
    }
}

async fn keeps_everything(cloud: &Cloud, access: &Access, space: Uuid) -> bool {
    let raw = listed_keys(&device_remote(cloud), access, &[], space).await;
    let readable =
        raw.is_some_and(|raw| open_space(&access.master, &access.identity, space, &raw).is_ok());

    readable && stays_signed_in(cloud, access).await
}

#[tokio::test]
async fn a_password_change_happens_as_a_whole_wherever_it_is_interrupted() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let space = Uuid::new_v4();

    link_cloud_space(&remote, &access, space, compat::NOTEBOOK_FORMAT)
        .await
        .unwrap();
    let mut interrupted = 0;

    loop {
        cloud
            .db
            .fail_after(interrupted, Op::Modify, Failure::Network);

        match change_password(&remote).await {
            Ok(()) => break,
            Err(Error::Auth | Error::Denied) => panic!("the old password no longer opens"),
            Err(_) => interrupted += 1,
        }

        assert!(keeps_everything(&cloud, &access, space).await);
    }

    assert!(interrupted > 0);
    assert!(!stays_signed_in(&cloud, &access).await);
    cloud.db.clear_faults();
    assert!(!opens(&cloud, PASSWORD, space).await);
    assert!(opens(&cloud, NEW_PASSWORD, space).await);
}

#[tokio::test]
async fn a_password_change_succeeds_when_only_its_reply_is_lost() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let space = Uuid::new_v4();

    link_cloud_space(&remote, &access, space, compat::NOTEBOOK_FORMAT)
        .await
        .unwrap();
    let mut lost = 0;

    loop {
        cloud.db.lose_reply_after(lost);

        if change_password(&remote).await.is_ok() {
            break;
        }

        assert!(!opens(&cloud, NEW_PASSWORD, space).await);
        assert!(keeps_everything(&cloud, &access, space).await);
        lost += 1;
    }

    cloud.db.clear_faults();
    assert!(!opens(&cloud, PASSWORD, space).await);
    assert!(opens(&cloud, NEW_PASSWORD, space).await);
}

#[tokio::test]
async fn an_interrupted_setup_leaves_either_nothing_or_the_first_notebook_too() {
    let mut interrupted = 0;

    loop {
        let cloud = cloud();
        let (remote, space) = (device_remote(&cloud), Uuid::new_v4());

        cloud
            .db
            .fail_after(interrupted, Op::Modify, Failure::Network);
        let created = create_cloud_account(&remote, PASSWORD, &c::key(), space).await;

        cloud.db.clear_faults();
        let stored = cloud.db.names(names::ACCOUNT_ZONE);
        let has = |name: &str| stored.iter().any(|kept| kept == name);

        assert_eq!(has(names::ACCOUNT_RECORD), has(&names::space(space)));

        if created.is_ok() {
            break;
        }

        interrupted += 1;
    }

    assert!(interrupted > 0);
}

#[tokio::test]
async fn a_device_that_a_password_change_missed_is_signed_out_all_the_same() {
    let cloud = cloud();
    let (remote, missed, _) = account(&cloud).await;

    change_password(&remote).await.unwrap();
    cloud.db.tamper(
        names::ACCOUNT_ZONE,
        &names::device(missed.cert.device),
        names::REVOKED,
        Value::Int(0),
    );
    assert!(!stays_signed_in(&cloud, &missed).await);
    let current = join_cloud_account(&device_remote(&cloud), NEW_PASSWORD, None)
        .await
        .unwrap();
    let identity = ed25519_dalek::VerifyingKey::from_bytes(&current.identity).unwrap();

    assert_eq!(cloud_devices(&remote).await.unwrap().len(), 2);
    account_zone::revoke_uncertified(remote.shared(), current.account, &identity)
        .await
        .unwrap();
    assert_eq!(cloud_devices(&remote).await.unwrap(), [current.cert.device]);
    assert!(stays_signed_in(&cloud, &current).await);
}

#[tokio::test]
async fn only_a_signed_removal_hides_a_space_and_linking_never_overwrites() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let space = Uuid::new_v4();

    link_cloud_space(&remote, &access, space, compat::NOTEBOOK_FORMAT)
        .await
        .unwrap();
    assert!(matches!(
        link_cloud_space(&remote, &access, space, compat::NOTEBOOK_FORMAT).await,
        Err(Error::Denied)
    ));
    let raw = listed_keys(&remote, &access, &[], space).await.unwrap();
    let forged = Record::new(names::removal(space), names::REMOVAL)
        .with(names::AUTHOR, names::text_of(access.cert.device))
        .with(names::PROOF, Value::Bytes(vec![1; 64]));
    let modify = Modify {
        zone: names::ACCOUNT_ZONE.into(),
        save: vec![forged],
        overwrite: true,
        ..Modify::default()
    };

    cloud.db.modify(modify).await.unwrap();
    assert_eq!(
        listed_keys(&remote, &access, &[], space).await,
        Some(raw.clone())
    );
    let message = kladde_protocol::account::remove_space_message(access.account, space).unwrap();

    remote
        .remove_space(&access, space, &signed(&access, &message))
        .await
        .unwrap();
    let kept = Record::new(names::space(space), names::SPACE)
        .with(names::KEYS, Value::Bytes(raw))
        .with(
            names::FORMAT,
            Value::Int(i64::from(compat::NOTEBOOK_FORMAT)),
        );
    let modify = Modify {
        zone: names::ACCOUNT_ZONE.into(),
        save: vec![kept],
        overwrite: true,
        ..Modify::default()
    };

    cloud.db.modify(modify).await.unwrap();
    assert_eq!(listed_keys(&remote, &access, &[], space).await, None);
}

#[tokio::test]
async fn an_unfinished_key_change_leaves_the_current_closing_list_alone() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let scope = Scope::of(&access);
    let current: (&[u8], &[u8]) = (b"current heads", b"current proof");
    let unfinished: (&[u8], &[u8]) = (b"unfinished heads", b"unfinished proof");

    closings::put_rotation(remote.shared(), &scope, &access.identity, current)
        .await
        .unwrap();
    closings::put_rotation(remote.shared(), &scope, &[3; 32], unfinished)
        .await
        .unwrap();
    let lists = closings::closings(remote.shared(), &scope, &access.identity)
        .await
        .unwrap();
    let rotations: Vec<_> = lists.iter().filter(|list| list.signer.is_none()).collect();

    assert_eq!(rotations.len(), 1);
    assert_eq!(rotations[0].heads, b"current heads");
}

#[tokio::test]
async fn a_key_change_closes_only_chains_that_readers_can_see() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let doc = Uuid::new_v4();
    let mut channel = remote.channel(&access).await.unwrap();

    push_next(&mut channel, &access, &mut Cursor::default(), doc, b"seen").await;
    let scope = Scope::of(&access);
    let claimed = |device, counter, seq, fill| {
        Record::new(names::counter(doc, device, counter), names::COUNTER)
            .with(names::SEQ, Value::Int(seq))
            .with(names::DIGEST, Value::Bytes(vec![fill; 32]))
    };

    let modify = Modify {
        zone: scope.zone(),
        save: vec![
            claimed(Uuid::new_v4(), 9, 1, 5),
            claimed(access.cert.device, 50, 99, 6),
        ],
        overwrite: true,
        ..Modify::default()
    };

    cloud.db.modify(modify).await.unwrap();
    let encoded = rotation::chain_heads(remote.shared(), &scope)
        .await
        .unwrap();
    let heads: Vec<kladde_protocol::account::ChainHead> =
        kladde_protocol::decode(&encoded).unwrap();

    assert_eq!(heads.len(), 1);
    assert_eq!(heads[0].1, access.cert.device);
    assert!(heads[0].2 < 50);
}

#[tokio::test]
async fn a_long_history_is_served_in_pages() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let doc = Uuid::new_v4();
    let mut channel = remote.channel(&access).await.unwrap();
    let mut cursor = Cursor::default();
    let mut last = 0;

    for round in 0..20 {
        let data = format!("{round}");

        last = push_next(&mut channel, &access, &mut cursor, doc, data.as_bytes()).await;
    }

    let mut reader = remote.channel(&access).await.unwrap();
    let subscribe = Client::Subscribe {
        space: access.space,
        doc,
        last_seq: 0,
        known_snapshot: None,
    };

    let before = cloud.db.calls(Op::Fetch);

    reader.send(&subscribe).await.unwrap();
    let mut seqs = Vec::new();
    let mut first_page = None;

    loop {
        match reader.receive().await.unwrap() {
            Server::Item { seq, .. } => seqs.push(seq),
            Server::Head { seq, .. } => {
                assert_eq!(seq, last);
                break;
            }
            _ => panic!("history ended without a head"),
        }

        first_page.get_or_insert(cloud.db.calls(Op::Fetch) - before);
    }

    assert_eq!(seqs, (1..=last).collect::<Vec<_>>());
    assert!(first_page.unwrap() <= 3);
    assert!(cloud.db.calls(Op::Fetch) - before > 3);
}

#[tokio::test]
async fn drive_parts_are_stored_once_and_read_back_only_when_intact() {
    use super::BlobPut;

    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let part = Uuid::new_v4();
    let body = vec![42u8; 300_000];

    assert_eq!(
        remote.put_blob(&access, part, &body).await.unwrap(),
        BlobPut::Stored
    );
    assert_eq!(
        remote.put_blob(&access, part, &body).await.unwrap(),
        BlobPut::Exists
    );
    let other = device_remote(&cloud);

    assert_eq!(
        other.get_blob(&access, part, 1 << 20).await.unwrap(),
        Some(body)
    );
    assert_eq!(
        other
            .get_blob(&access, Uuid::new_v4(), 1 << 20)
            .await
            .unwrap(),
        None
    );
    assert!(other.get_blob(&access, part, 1000).await.is_err());
    cloud.db.tamper(
        &Scope::of(&access).parts(),
        &names::blob(part),
        names::DIGEST,
        Value::Bytes(vec![1; 32]),
    );
    assert!(matches!(
        other.get_blob(&access, part, 1 << 20).await,
        Err(Error::Protocol(_))
    ));
    let listed = engine::remote_blobs(&other, &access, &[part].into())
        .await
        .unwrap();

    assert_eq!(listed, Some([part].into()));
    assert_eq!(other.stored_bytes(&access).await.unwrap(), 300_000);
    cloud.db.tamper(
        &Scope::of(&access).parts(),
        &names::blob(part),
        names::SIZE,
        Value::Int(-1),
    );
    assert!(other.stored_bytes(&access).await.is_err());
}

#[tokio::test]
async fn a_forged_head_in_icloud_is_refused_without_scanning_its_whole_range() {
    let cloud = cloud();
    let (remote, access, _) = account(&cloud).await;
    let doc = Uuid::new_v4();
    let mut channel = remote.channel(&access).await.unwrap();

    push_next(&mut channel, &access, &mut Cursor::default(), doc, b"real").await;
    let zone = Scope::of(&access).zone();

    cloud
        .db
        .tamper(&zone, &names::head(doc), names::SEQ, Value::Int(i64::MAX));
    let subscribe = Client::Subscribe {
        space: access.space,
        doc,
        last_seq: 0,
        known_snapshot: None,
    };

    let fetches = cloud.db.calls(Op::Fetch);
    let mut replies = Vec::new();

    while let Ok(reply) = ask(&mut channel, &subscribe).await {
        replies.push(reply);

        if replies.len() > 4 {
            break;
        }
    }

    assert!(cloud.db.calls(Op::Fetch) - fetches < 64);
    assert!(
        !replies
            .iter()
            .any(|reply| matches!(reply, Server::Head { .. }))
    );
    cloud
        .db
        .tamper(&zone, &names::head(doc), names::BASE, Value::Int(-3));
    assert!(remote.space_state(&access, 0).await.is_err());
}

#[tokio::test]
async fn a_retried_erase_finds_every_update_left_behind_a_long_gap() {
    let cloud = cloud();
    let remote = device_remote(&cloud);
    let doc = Uuid::new_v4();
    let author = Uuid::new_v4();
    let zone = names::space_zone(Uuid::new_v4());
    let left: Vec<Record> = (211..=450)
        .map(|seq| {
            Record::new(names::update(doc, seq), names::UPDATE)
                .with(names::AUTHOR, names::text_of(author))
                .with(names::COUNT, Value::Int(seq))
        })
        .collect();

    cloud.db.create_zone(&zone).await.unwrap();

    for chunk in left.chunks(200) {
        let modify = Modify {
            zone: zone.clone(),
            save: chunk.to_vec(),
            ..Modify::default()
        };

        cloud.db.modify(modify).await.unwrap();
    }

    let doomed = update_names(remote.shared(), &zone, doc, 1..451)
        .await
        .unwrap();

    assert_eq!(doomed.len(), 2 * left.len());
    assert!(
        update_names(remote.shared(), &zone, doc, 1..200_002)
            .await
            .is_err()
    );
}
