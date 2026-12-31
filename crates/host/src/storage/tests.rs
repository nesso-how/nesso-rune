use super::*;
use crate::{commands::create, storage::backup::database_path};
use nesso_core::{
    Author, Field, FieldKind, Fields, Id, Mark, Marked, Note, Operation, Permissions, Record, Seen,
    Value, nesso_types,
};
use rusqlite::{Connection, OpenFlags};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicI64, AtomicU32, Ordering},
        mpsc::Receiver,
    },
    time::{Duration, Instant},
};

const DAY: i64 = 86_400_000;
/// 2026-12-22 at 09:15 UTC.
pub(super) const NOW: i64 = 1_797_930_900_000;
/// Long enough for anything expected, so that a mistake fails instead of hanging.
pub(super) const SOON: Duration = Duration::from_secs(20);

/// A new folder, deleted at the end.
pub(crate) struct Folder(pub(crate) PathBuf);

impl Folder {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("nesso-host-{}-{next}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn database(&self) -> PathBuf {
        database_path(&self.0)
    }

    pub(crate) fn open(&self) -> Result<Storage, Error> {
        Storage::open(&self.0, || NOW, |_| {})
    }

    /// Also returns what it tells about its problems.
    fn open_and_listen(&self) -> (Storage, Receiver<Problems>) {
        let (told, heard) = channel();
        let tell = move |problems: &Problems| told.send(problems.clone()).unwrap();
        (Storage::open(&self.0, || NOW, tell).unwrap(), heard)
    }

    /// The days with a backup, counted from `NOW`, latest first.
    fn backup_days(&self) -> Vec<i64> {
        let backups = backups(&self.0).unwrap().into_iter();
        backups.map(|backup| (backup.date - NOW) / DAY).collect()
    }

    fn refused(&self) -> ErrorCode {
        self.open().err().expect("it must not open").code
    }

    /// Also checks that nothing on disk changed.
    fn refused_untouched(&self) -> ErrorCode {
        let before = self.files();
        let code = self.refused();
        assert_eq!(self.files(), before);
        code
    }

    /// Without the lock or anything else the host does.
    fn sqlite(&self) -> Connection {
        Connection::open(self.database()).unwrap()
    }

    /// Every file with its content, except an empty `-wal`, which SQLite can leave and ignores.
    pub(super) fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut files = BTreeMap::new();
        let mut folders = vec![self.0.clone()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                #[cfg(windows)]
                if path == self.0.join("nesso.lock") {
                    continue;
                }
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                let content = fs::read(&path).unwrap();
                if !(content.is_empty() && path.to_string_lossy().ends_with("-wal")) {
                    files.insert(path, content);
                }
            }
        }
        files
    }
}

pub(crate) fn link_dir(to: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, link).unwrap();
    #[cfg(windows)]
    {
        let path = |path: &Path| {
            path.to_str()
                .unwrap()
                .trim_start_matches(r"\\?\")
                .to_owned()
        };
        let made = Command::new("cmd")
            .args(["/d", "/c", "mklink", "/j", &path(link), &path(to)])
            .output()
            .unwrap();
        assert!(
            made.status.success(),
            "{}",
            String::from_utf8_lossy(&made.stderr)
        );
    }
}

pub(crate) fn unlink_dir(link: &Path) {
    #[cfg(unix)]
    fs::remove_file(link).unwrap();
    #[cfg(windows)]
    fs::remove_dir(link).unwrap();
}

impl Drop for Folder {
    /// Waits for the lock first: a dropped storage may still be making a backup, which would bring
    /// the deleted folder back.
    fn drop(&mut self) {
        let limit = Instant::now() + SOON;
        let in_use = || backup::own(&self.0).is_err_and(|error| error.code == ErrorCode::InUse);
        while in_use() && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(1));
        }
        fs::remove_dir_all(&self.0).ok();
    }
}

impl Storage {
    /// Waits until everything is written and backed up.
    pub(crate) fn settle(&self) {
        self.finish().unwrap();
        self.run_on_writer(|_| {});
    }

    fn finish(&self) -> Result<(), Error> {
        self.saved().recv().unwrap()
    }

    /// Runs on the thread that writes, after what it is doing.
    pub(super) fn run_on_writer<T: Send + 'static>(
        &self,
        run: impl FnOnce(&Connection) -> T + Send + 'static,
    ) -> T {
        let (answer, result) = channel();
        let run = move |db: &Connection, _| answer.send(run(db)).unwrap();
        self.send(Message::Do(Box::new(run)));
        result.recv().unwrap()
    }

    /// Lets the file grow by this many pages, as if the disk were almost full.
    pub(crate) fn limit(&self, pages: i64) {
        self.run_on_writer(move |db| {
            let used: i64 = db
                .pragma_query_value(None, "page_count", |row| row.get(0))
                .unwrap();
            db.pragma_update_and_check(None, "max_page_count", used + pages, |_| Ok(()))
                .unwrap();
        });
    }

    pub(super) fn close_well(self) {
        self.close().map_err(|(_, error)| error).unwrap();
    }
}

pub(crate) fn id(digit: char) -> Id {
    format!("{digit}0000000-0000-4000-8000-000000000000").into()
}

pub(crate) fn text(value: &str) -> Value {
    Value::Text(value.into())
}

pub(crate) fn fields<const N: usize>(fields: [(&str, Value); N]) -> Fields {
    fields.map(|(name, value)| (name.into(), value)).into()
}

pub(super) fn concept(id: Id, name: &str) -> Operation {
    create("concept", id, fields([("name", text(name))]))
}

pub(super) fn rename(id: Id, name: &str) -> Operation {
    let fields = [("name".into(), Some(text(name)))].into();
    Operation::Update { id, fields }
}

pub(crate) fn apply(
    storage: &mut Storage,
    operations: Vec<Operation>,
) -> Result<(), nesso_core::Error> {
    storage.change(Author::Person, "test".into(), None, |mut transaction| {
        let result = transaction.apply(operations, &Permissions::All);
        (transaction, result)
    })
}

#[cfg(unix)]
#[test]
fn only_a_new_folder_is_made_private() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    fs::set_permissions(&folder.0, fs::Permissions::from_mode(0o755)).unwrap();
    let new = folder.0.join("parent/data");
    drop(Storage::open(&new, || NOW, |_| {}).unwrap());
    assert_eq!([mode(&new), mode(new.parent().unwrap())], [0o700; 2]);
    drop(folder.open().unwrap());
    assert_eq!(mode(&folder.0), 0o755);
}

#[test]
fn accepting_a_note_needs_write_permission_and_undo_restores_the_originals() {
    use crate::{commands::tests::agent, person};
    use serde_json::json;

    for kind in ["concept", "project"] {
        let folder = Folder::new();
        let mut storage = folder.open().unwrap();
        let id = id('a');
        let command = format!("{kind}.accept-note");
        let params = json!({ "id": *id });
        apply(
            &mut storage,
            vec![create(kind, id.clone(), fields([("name", text("Study"))]))],
        )
        .unwrap();
        let mut other = Document::open("other".into(), []).unwrap();
        let local = storage.document();
        other
            .merge(None, local.seen(), local.marked().clone())
            .unwrap();

        let write = |note| Operation::Update {
            id: id.clone(),
            fields: [("note".into(), Some(text(note)))].into(),
        };
        apply(&mut storage, vec![write("local")]).unwrap();
        other
            .transaction(NOW, Author::Person, "write".into(), None, |mut change| {
                let done = change.apply(vec![write("remote")], &Permissions::All);
                (change, done)
            })
            .unwrap();
        let merged = storage
            .document_mut()
            .merge(None, other.seen(), other.marked().clone())
            .unwrap();
        storage.write(merged.ids);

        let merged = storage.document().get(&id).unwrap().clone();
        assert_eq!(merged.originals.len(), 2);
        let error = storage
            .run(&command, params.clone(), &agent("reader", &[kind], &[]))
            .unwrap_err();
        assert_eq!(
            error.code,
            ErrorCode::Core(nesso_core::ErrorCode::PermissionDenied)
        );
        storage
            .run(&command, params, &agent("writer", &[], &[kind]))
            .unwrap();
        let local = storage.document();
        let accepted = local.get(&id).unwrap();
        assert_eq!(accepted.fields, merged.fields);
        assert!(accepted.originals.is_empty());
        other
            .merge(None, local.seen(), local.marked().clone())
            .unwrap();
        assert_eq!(other.get(&id), Some(accepted));
        assert_eq!(
            storage.run("history.undo", json!({}), &person()).unwrap()["command"],
            command
        );
        assert_eq!(storage.document().get(&id), Some(&merged));
    }
}

pub(super) fn node_type() -> RecordType {
    let field = |name: &str, kind, required| (name.into(), Field { kind, required });
    RecordType {
        version: 3,
        fields: BTreeMap::from([
            field("membership", FieldKind::Ref("membership".into()), true),
            field("about", FieldKind::Ref("concept".into()), false),
            field("x", FieldKind::Number, true),
            field("bold", FieldKind::Bool, false),
            field("color", FieldKind::Text, false),
            field("at", FieldKind::Date, false),
        ]),
        key: vec!["membership".into()],
    }
}

/// Every record and declaration.
pub(crate) fn content(document: &Document) -> (Vec<Arc<Record>>, Option<RecordType>) {
    let node = document.record_type("test.node").ok().cloned();
    let plugin = node.is_some().then(|| "test.node".into());
    let types = nesso_types().into_keys().chain(plugin);
    let records = types.flat_map(|name| document.list(&name, &Fields::new()).unwrap());
    (records.collect(), node)
}

fn names(document: &Document) -> Vec<String> {
    let concepts = document.list("concept", &Fields::new()).unwrap();
    let names = concepts.iter().map(|concept| concept.text("name").unwrap());
    names.map(str::to_owned).collect()
}

/// A closed document with one concept, "saved", and no backup.
fn saved(folder: &Folder) {
    let mut storage = folder.open().unwrap();
    apply(&mut storage, vec![concept(id('a'), "saved")]).unwrap();
    storage.close_well();
    fs::remove_dir_all(folder.0.join("backups")).unwrap();
}

/// Writes one more concept and leaves it in the `-wal`, as a crash does.
fn crash_after_saving(folder: &Folder) {
    let mut db = database::connect(&folder.database(), OpenFlags::default()).unwrap();
    let changed: Seen = [("one".into(), NOW)].into();
    let mark = Mark {
        time: NOW,
        computer: "one".into(),
    };
    let marked = Marked {
        type_name: "concept".into(),
        fields: [("name".into(), (Some(text("in the log")), mark))].into(),
        note: Note::default(),
        changed,
        deleted: Seen::new(),
        restored: Seen::new(),
    };
    database::write(&mut db, &[Change::Put(id('b'), marked)]).unwrap();
    drop(db);
    assert!(folder.0.join("nesso.db-wal").metadata().unwrap().len() > 0);
}

#[test]
fn the_format_is_the_documented_one() {
    let folder = Folder::new();
    let mut storage = folder.open().unwrap();
    storage.declare("test.node".into(), node_type()).unwrap();
    let membership: Id = format!("membership:{}:{}", id('d'), id('a')).into();
    let node = format!("test.node:{membership}");
    let ends = [("project", id('d')), ("concept", id('a'))];
    let ends = ends.map(|(name, id)| (name, Value::Ref(id)));
    let of_node = fields([
        ("membership", Value::Ref(membership.clone())),
        ("x", Value::Number(5.0)),
        ("bold", Value::Bool(true)),
        ("color", text("\"red\"")),
        ("at", Value::Date(NOW)),
    ]);
    let batch = vec![
        concept(id('a'), "Memoria"),
        create("project", id('d'), fields([("name", text(""))])),
        create("membership", membership.clone(), fields(ends)),
        create("test.node", node.as_str().into(), of_node),
    ];
    apply(&mut storage, batch).unwrap();
    storage.close_well();

    let db = folder.sqlite();
    let version: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 2);
    let row = db.query_row("SELECT * FROM records WHERE id = ?1", [&node], |row| {
        assert_eq!(row.get::<_, Option<String>>(4)?, None);
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    });
    let expected = format!(
        r#"{{"at":1797930900000,"bold":true,"color":"\"red\"","membership":{{"@id":"{membership}"}},"x":5.0}}"#
    );
    assert_eq!(row, Ok((node, "test.node".to_string(), expected)));
    let row = db.query_row("SELECT * FROM record_types", [], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    });
    let expected = concat!(
        r#"{"about":{"optional":true,"ref":"concept"},"at":{"optional":true,"type":"date"},"#,
        r#""bold":{"optional":true,"type":"boolean"},"color":{"optional":true,"type":"text"},"#,
        r#""membership":{"ref":"membership"},"x":"number"}"#
    );
    let key = r#"["membership"]"#.to_string();
    assert_eq!(
        row,
        Ok(("test.node".to_string(), 3, expected.to_string(), key))
    );
}

#[test]
fn a_declaration_has_no_unknown_parts() {
    let read = |field: &str| json::read_declaration(1, &format!(r#"{{"x":{field}}}"#), "[]");
    let long = read(r#"{"type":"number","optional":false}"#);
    assert_eq!(long, read(r#""number""#));
    assert!(long.is_ok());
    for field in [
        r#""list""#,
        r#"{"type":"list"}"#,
        r#"{"type":"text","ref":"concept"}"#,
        r#"{"type":"text","required":true}"#,
        r#"{"type":"text","optional":1}"#,
        r#"{"optional":true}"#,
        "null",
    ] {
        assert!(read(field).is_err(), "{field}");
    }
}

#[test]
fn the_settings_are_in_effect() {
    let folder = Folder::new();
    let storage = folder.open().unwrap();
    for (name, value) in [
        ("journal_mode", "wal"),
        ("locking_mode", "exclusive"),
        ("synchronous", "2"),
        ("fullfsync", "1"),
        ("checkpoint_fullfsync", "1"),
    ] {
        let found = storage.run_on_writer(move |db| {
            db.query_row(
                &format!("SELECT CAST({name} AS TEXT) FROM pragma_{name}"),
                [],
                |row| row.get::<_, String>(0),
            )
        });
        assert_eq!(found.as_deref(), Ok(value), "{name}");
    }
}

#[test]
fn a_transaction_is_written_only_when_complete() {
    let folder = Folder::new();
    let mut storage = folder.open().unwrap();
    let queue = storage.queue.clone();
    let on_disk = move || {
        let (answer, saved) = channel();
        queue.send(Message::Save(answer)).unwrap();
        saved.recv().unwrap().unwrap();
        let (answer, found) = channel();
        let read =
            move |db: &Connection, _| answer.send(names(&database::read(db).unwrap())).unwrap();
        queue.send(Message::Do(Box::new(read))).unwrap();
        found.recv().unwrap()
    };
    let change = |mut transaction: Transaction| {
        let first = transaction.apply(vec![concept(id('a'), "first")], &Permissions::All);
        assert!(on_disk().is_empty());
        let second = transaction.apply(vec![concept(id('b'), "second")], &Permissions::All);
        (transaction, first.and(second))
    };
    storage
        .change(Author::Person, "test".into(), None, change)
        .unwrap();
    assert_eq!(on_disk(), ["first", "second"]);
}

#[test]
fn a_failed_write_is_tried_again() {
    let folder = Folder::new();
    let (mut storage, heard) = folder.open_and_listen();
    apply(&mut storage, vec![concept(id('a'), "first")]).unwrap();
    storage.finish().unwrap();

    storage.limit(2);
    let long = "x".repeat(100_000);
    apply(
        &mut storage,
        vec![rename(id('a'), "lost?"), concept(id('b'), &long)],
    )
    .unwrap();
    let problems = heard.recv_timeout(SOON).unwrap();
    assert_eq!(problems.save.as_ref().unwrap().code, ErrorCode::Disk);

    // The document still works, and the disk has the state before.
    apply(&mut storage, vec![rename(id('b'), &format!("{long}2"))]).unwrap();
    storage.undo().unwrap();
    assert!(storage.finish().is_err());
    let on_disk = storage.run_on_writer(|db| names(&database::read(db).unwrap()));
    assert_eq!(on_disk, ["first"]);

    // Closing gives it back instead of losing changes.
    let Err((mut storage, error)) = storage.close() else {
        panic!("it can't have been saved");
    };
    assert_eq!(Some(error), problems.save);

    // Room again, and the next change saves everything.
    storage.limit(1_000);
    apply(&mut storage, vec![Operation::Delete { id: id('a') }]).unwrap();
    assert_eq!(heard.recv_timeout(SOON).unwrap(), Problems::default());

    // Or the caller asks.
    storage.limit(0);
    apply(&mut storage, vec![concept(id('c'), &long)]).unwrap();
    assert!(heard.recv_timeout(SOON).unwrap().save.is_some());
    storage.limit(1_000);
    storage.retry();
    assert_eq!(heard.recv_timeout(SOON).unwrap(), Problems::default());

    // Or what didn't fit is made shorter.
    storage.limit(0);
    apply(&mut storage, vec![rename(id('c'), &long.repeat(2))]).unwrap();
    assert!(heard.recv_timeout(SOON).unwrap().save.is_some());
    apply(&mut storage, vec![rename(id('c'), "short")]).unwrap();
    assert_eq!(heard.recv_timeout(SOON).unwrap(), Problems::default());

    let before = content(storage.document());
    storage.close_well();
    assert!(heard.recv().is_err(), "told only when something changes");
    assert_eq!(content(folder.open().unwrap().document()), before);
}

#[test]
fn a_document_has_one_owner() {
    let folder = Folder::new();
    let storage = folder.open().unwrap();
    assert_eq!(folder.refused(), ErrorCode::InUse);
    storage.settle();
    let backup = &backups(&folder.0).unwrap()[0].path;
    let error = restore(&folder.0, backup, NOW).unwrap_err();
    assert_eq!(error.code, ErrorCode::InUse);
    storage.close_well();

    let mut other = Child::start("a_child_writes", &folder);
    other.line().expect("the child must save a batch");
    assert_eq!(folder.refused(), ErrorCode::InUse);
    other.kill();
    folder.open().unwrap().close_well();

    // As during a restore, when for a moment there is no document.
    let owned = backup::own(&folder.0).unwrap();
    fs::remove_file(folder.database()).unwrap();
    assert_eq!(folder.refused(), ErrorCode::InUse);
    // As a process that is just being started.
    let _shared = owned.0.try_clone().unwrap();
    drop(owned);
    assert_eq!(folder.refused(), ErrorCode::Missing);
}

#[test]
fn a_damaged_document_does_not_open_and_stays_as_it_is() {
    /// Overwrites part of the page where the ids are indexed.
    fn damage_the_index(folder: &Folder) {
        let page: u32 = folder
            .sqlite()
            .query_row(
                "SELECT rootpage FROM sqlite_schema WHERE type = 'index' AND tbl_name = 'records'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let mut bytes = fs::read(folder.database()).unwrap();
        // The last bytes of the page belong to its first entry.
        bytes[page as usize * 4096 - 10] ^= 1;
        fs::write(folder.database(), bytes).unwrap();
    }
    fn sql(folder: &Folder, sql: &str) {
        folder.sqlite().execute_batch(sql).unwrap();
    }
    let damages: [fn(&Folder); 13] = [
        |folder| {
            fs::write(
                folder.database(),
                "not a database, but long enough to be one".repeat(20),
            )
            .unwrap()
        },
        |folder| {
            let bytes = fs::read(folder.database()).unwrap();
            fs::write(folder.database(), &bytes[..bytes.len() / 2]).unwrap();
        },
        damage_the_index,
        |folder| sql(folder, "PRAGMA user_version = 0"),
        |folder| sql(folder, "DROP TABLE record_types"),
        |folder| sql(folder, "UPDATE records SET fields = '{'"),
        |folder| sql(folder, r#"UPDATE records SET fields = '{"name":null}'"#),
        |folder| {
            sql(
                folder,
                r#"UPDATE records SET fields = '{"name":"a","new":1}'"#,
            )
        },
        |folder| sql(folder, "UPDATE records SET type = 'other'"),
        |folder| sql(folder, "UPDATE records SET changed = '{}'"),
        |folder| sql(folder, "UPDATE records SET marks = '[1]'"),
        |folder| sql(folder, "UPDATE records SET note = '{}'"),
        |folder| sql(folder, "DELETE FROM document"),
    ];
    for (at, damage) in damages.into_iter().enumerate() {
        let folder = Folder::new();
        saved(&folder);
        damage(&folder);
        assert_eq!(folder.refused_untouched(), ErrorCode::Damaged, "{at}");
    }
}

#[test]
fn a_newer_document_stays_as_it_is() {
    let folder = Folder::new();
    saved(&folder);
    folder
        .sqlite()
        .execute_batch("PRAGMA user_version = 3; PRAGMA writable_schema = ON; \
             UPDATE sqlite_schema SET sql = 'CREATE TABLE records IN A NEW WAY' WHERE name = 'records'",
        )
        .unwrap();
    assert_eq!(folder.refused_untouched(), ErrorCode::NewerFormat);

    // With a log left by a crash, and the newer version only in there.
    let folder = Folder::new();
    saved(&folder);
    crash_after_saving(&folder);
    let db = database::connect(&folder.database(), OpenFlags::default()).unwrap();
    db.pragma_update(None, "user_version", 3).unwrap();
    drop(db);
    assert_eq!(folder.files().len(), 2, "the document and its log");
    assert_eq!(folder.refused_untouched(), ErrorCode::NewerFormat);
}

/// As the versions up to 0.1.2 left it.
fn older() -> Folder {
    let folder = Folder::new();
    let tables = "CREATE TABLE records (id TEXT PRIMARY KEY, type TEXT NOT NULL,
          version INTEGER NOT NULL, fields TEXT NOT NULL) STRICT;
        CREATE TABLE record_types (name TEXT PRIMARY KEY, version INTEGER NOT NULL,
          fields TEXT NOT NULL, key TEXT NOT NULL) STRICT;
        INSERT INTO records VALUES
          ('a0000000-0000-4000-8000-000000000000', 'concept', 1, '{\"name\":\"old\"}');
        PRAGMA user_version = 1;";
    folder.sqlite().execute_batch(tables).unwrap();
    folder
}

#[test]
fn an_older_document_stays_until_the_person_starts_from_empty() {
    let folder = older();
    assert_eq!(folder.refused_untouched(), ErrorCode::OlderFormat);
    let before = fs::read(folder.database()).unwrap();
    // Its backups are of the same format.
    fs::create_dir(folder.0.join("backups")).unwrap();
    let backup = folder.0.join("backups/nesso-2026-12-20T091500Z.db");
    fs::write(&backup, &before).unwrap();
    let error = folder.open().err().unwrap();
    let recovery = recovery(&folder.0, &error).unwrap().unwrap();
    assert!(recovery.backup.is_none());

    start_from_empty(&folder.0, NOW).unwrap();
    let storage = folder.open().unwrap();
    assert!(names(storage.document()).is_empty());
    storage.close_well();
    let files = folder.files();
    assert_eq!(files.values().filter(|it| **it == before).count(), 2);
}

#[test]
fn a_restored_backup_replaces_the_document() {
    let folder = Folder::new();
    saved(&folder);
    // The day's first opening makes the backup.
    folder.open().unwrap().close_well();
    crash_after_saving(&folder);
    let mut bytes = fs::read(folder.database()).unwrap();
    bytes[..16].fill(0);
    fs::write(folder.database(), bytes).unwrap();
    let before = folder.files();
    assert_eq!(folder.refused_untouched(), ErrorCode::Damaged);

    let backup = backups(&folder.0).unwrap().remove(0);
    assert_eq!(backup.date, NOW);
    let invalid = folder.0.join("backups/invalid");
    fs::write(&invalid, "nothing").unwrap();
    let error = restore(&folder.0, &invalid, NOW).unwrap_err();
    assert_eq!(error.code, ErrorCode::UnusableBackup);
    fs::remove_file(invalid).unwrap();
    fs::remove_file(folder.0.join("nesso.part")).unwrap();
    assert_eq!(folder.files(), before, "nothing was set aside");

    restore(&folder.0, &backup.path, NOW + 1_000).unwrap();
    let after = folder.files();
    for suffix in ["", "-wal"] {
        let aside = format!("nesso-unreadable-2026-12-22T091501Z.db{suffix}");
        let document = folder.0.join(format!("nesso.db{suffix}"));
        assert_eq!(after[&folder.0.join(aside)], before[&document]);
    }
    assert!(!after.contains_key(&folder.0.join("nesso.db-wal")));
    let storage = folder.open().unwrap();
    assert_eq!(names(storage.document()), ["saved"]);
}

#[test]
fn a_missing_document_is_not_replaced_by_an_empty_one() {
    let folder = Folder::new();
    saved(&folder);
    folder.open().unwrap().close_well();
    // Also what is left if the computer stops halfway through a restore.
    for empty in [false, true] {
        fs::remove_file(folder.database()).unwrap();
        if empty {
            fs::write(folder.database(), "").unwrap();
        }
        assert_eq!(folder.refused_untouched(), ErrorCode::Missing);
        let backup = backups(&folder.0).unwrap().remove(0);
        restore(&folder.0, &backup.path, NOW + i64::from(empty) * 1_000).unwrap();
        let storage = folder.open().unwrap();
        assert_eq!(names(storage.document()), ["saved"]);
        storage.close_well();
    }

    // SQLite would delete a log without its database.
    fs::remove_dir_all(folder.0.join("backups")).unwrap();
    crash_after_saving(&folder);
    fs::remove_file(folder.database()).unwrap();
    assert_eq!(folder.refused_untouched(), ErrorCode::Missing);
}

#[test]
fn the_last_seven_daily_backups_are_kept() {
    let folder = Folder::new();
    let now = Arc::new(AtomicI64::new(NOW));
    let clock = now.clone();
    let clock = move || clock.load(Ordering::Relaxed);
    let mut storage = Storage::open(&folder.0, clock, |_| {}).unwrap();
    apply(&mut storage, vec![concept(id('a'), "day 0")]).unwrap();
    storage.settle();
    for day in 1..10 {
        now.fetch_add(DAY, Ordering::Relaxed);
        // Reading isn't a reason for another one.
        storage.settle();
        assert_eq!(folder.backup_days().first(), Some(&(day - 1)));
        for change in ["first", "second"] {
            let name = format!("day {day}, {change}");
            apply(&mut storage, vec![rename(id('a'), &name)]).unwrap();
            storage.settle();
        }
    }
    assert_eq!(folder.backup_days(), [9, 8, 7, 6, 5, 4, 3]);
    storage.close_well();

    let latest = backups(&folder.0).unwrap().remove(0).path;
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY;
    let backup = database::read(&database::connect(&latest, flags).unwrap()).unwrap();
    assert_eq!(names(&backup), ["day 9, first"]);
}

#[test]
fn a_day_without_changes_has_no_backup() {
    let folder = Folder::new();
    saved(&folder);
    // Opens the document on this day, and returns the days with a backup.
    let open = |day: i64, change: fn(&mut Storage)| {
        let clock = move || NOW + day * DAY;
        let mut storage = Storage::open(&folder.0, clock, |told| panic!("{told:?}")).unwrap();
        storage.settle();
        change(&mut storage);
        storage.settle();
        storage.close_well();
        assert!(!folder.0.join("backups/nesso.part").exists());
        folder.backup_days()
    };
    for day in 0..9 {
        assert_eq!(open(day, |_| {}), [0]);
    }
    // The document is the same again, even if its file isn't.
    let change = |storage: &mut Storage| {
        apply(storage, vec![rename(id('a'), "changed")]).unwrap();
        storage.undo().unwrap();
    };
    assert_eq!(open(9, change), [0]);
    assert_eq!(open(10, |_| {}), [0]);

    // A change after the day's opening is in the next backup, whenever that is.
    let change = |storage: &mut Storage| {
        apply(storage, vec![rename(id('a'), "late")]).unwrap();
    };
    assert_eq!(open(11, change), [0]);
    assert_eq!(open(20, |_| {}), [20, 0]);
    let declare = |storage: &mut Storage| {
        storage.declare("test.node".into(), node_type()).unwrap();
    };
    assert_eq!(open(21, declare), [20, 0]);
    assert_eq!(open(22, |_| {}), [22, 20, 0]);

    // The same as the document, but no longer good.
    let latest = backups(&folder.0).unwrap().remove(0).path;
    fs::write(latest, "damaged").unwrap();
    assert_eq!(open(23, |_| {}), [23, 22, 20, 0]);
}

#[test]
fn a_failed_backup_leaves_the_older_ones() {
    let folder = Folder::new();
    saved(&folder);
    let backup_folder = folder.0.join("backups");
    fs::create_dir(&backup_folder).unwrap();
    for day in 10..17 {
        fs::write(
            backup_folder.join(format!("nesso-2026-12-{day}T000000Z.db")),
            "",
        )
        .unwrap();
    }
    // This one can't be deleted, and the copy can't be made.
    let oldest = backup_folder.join("nesso-2026-12-09T000000Z.db");
    fs::create_dir(&oldest).unwrap();
    fs::create_dir(backup_folder.join("nesso.part")).unwrap();
    let (mut storage, heard) = folder.open_and_listen();
    let problems = heard.recv_timeout(SOON).unwrap();
    assert!(problems.backup.is_some());
    assert_eq!(problems.save, None);
    assert_eq!(backups(&folder.0).unwrap().len(), 8);
    apply(&mut storage, vec![rename(id('a'), "still saved")]).unwrap();
    storage.finish().unwrap();

    fs::remove_dir(backup_folder.join("nesso.part")).unwrap();
    // What a crash can leave there doesn't end up in the backup.
    fs::write(backup_folder.join("nesso.part"), "half a copy").unwrap();
    fs::write(backup_folder.join("nesso.part-journal"), "old").unwrap();
    for _ in 0..2 {
        storage.retry();
        storage.settle();
        assert!(heard.try_recv().is_err(), "still one too many");
        assert_eq!(backups(&folder.0).unwrap()[0].date, NOW);
    }

    fs::remove_dir(&oldest).unwrap();
    fs::write(&oldest, "").unwrap();
    storage.retry();
    assert_eq!(heard.recv_timeout(SOON).unwrap(), Problems::default());
    let backups = backups(&folder.0).unwrap();
    assert_eq!((backups.len(), backups[0].date), (7, NOW));
    assert!(!backup_folder.join("nesso.part").exists());
}

mod backups;
mod identity;
mod recovery;

/// Another process, which runs one ignored test on a folder.
struct Child(std::process::Child, BufReader<std::process::ChildStdout>);

impl Child {
    fn start(test: &str, folder: &Folder) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "--nocapture"])
            .arg(format!("storage::tests::{test}"))
            .env("NESSO_TEST_FOLDER", &folder.0)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Self(child, out)
    }

    /// The next batch it says is saved.
    fn line(&mut self) -> Option<u32> {
        let mut line = String::new();
        while self.1.read_line(&mut line).unwrap() > 0 {
            if let Some(batch) = line.strip_prefix("saved ") {
                return Some(batch.trim().parse().unwrap());
            }
            line.clear();
        }
        None
    }

    /// Returns the last batch it said was saved, if it wasn't read already.
    fn kill(mut self) -> Option<u32> {
        self.0.kill().unwrap();
        self.0.wait().unwrap();
        std::iter::from_fn(|| self.line()).last()
    }
}

/// Batch n renames 200 concepts to n and adds one named after itself.
#[test]
#[ignore = "run by other tests, in another process"]
fn a_child_writes() {
    let folder = std::env::var_os("NESSO_TEST_FOLDER").expect("run by other tests");
    let mut storage = Storage::open(Path::new(&folder), || NOW, |_| {}).unwrap();
    let first = names(storage.document()).len().saturating_sub(200);
    let fixed = |at| -> Id { format!("{at:08x}-0000-4000-8000-000000000000").into() };
    if first == 0 {
        let concepts = (0..200).map(|at| concept(fixed(at), "0")).collect();
        apply(&mut storage, concepts).unwrap();
    }
    for batch in first + 1..first + 10_000 {
        let mut operations: Vec<_> = (0..200)
            .map(|at| rename(fixed(at), &batch.to_string()))
            .collect();
        operations.insert(100, concept(fixed(1_000 + batch), &format!("log {batch}")));
        apply(&mut storage, operations).unwrap();
        // The others leave batches waiting.
        if batch % 8 == 0 {
            storage.finish().unwrap();
            // Not `println!`, which panics when nobody reads.
            let mut out = std::io::stdout();
            writeln!(out, "\nsaved {batch}")
                .and_then(|()| out.flush())
                .ok();
        }
    }
}

#[test]
fn a_killed_process_leaves_whole_batches_in_order() {
    let folder = Folder::new();
    let mut batches = 0;
    for round in 0..10 {
        let mut child = Child::start("a_child_writes", &folder);
        let first = child.line().unwrap();
        std::thread::sleep(Duration::from_millis(round * 7));
        let said = child.kill().unwrap_or(first);

        let storage = folder.open().unwrap();
        let mut names = names(storage.document());
        let logs = names.split_off(200);
        let last = logs.len() as u32;
        assert!(
            last >= said,
            "batch {said} was saved, but only {last} are there"
        );
        assert!(last > batches);
        batches = last;
        assert!(
            names.iter().all(|name| *name == last.to_string()),
            "half a batch"
        );
        let expected = (1..=last).map(|batch| format!("log {batch}"));
        assert!(logs.into_iter().eq(expected), "a batch is missing");
        storage.close_well();
    }
}
