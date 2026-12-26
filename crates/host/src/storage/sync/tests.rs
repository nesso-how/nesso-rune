//! Documents on several computers, each with its own copy of the shared folder, which a service
//! keeps the same when and as it likes. Time is passed in, and nothing sleeps.

mod cases;
mod hostile;
mod remove;

use super::{
    super::tests::{text, *},
    exchange::*,
    *,
};
use crate::{commands::create, storage::backups};
use nesso_core::{
    Author, Document, Fields, Operation, Permissions, RecordType, Transaction, Value,
};
use proptest::{collection::vec, prelude::*};
use std::{
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicI64, Ordering},
    },
};

const SECOND: i64 = 1_000;
const MINUTE: i64 = 60 * SECOND;

/// One computer, whose thread runs when the test says.
struct Machine {
    // In the order in which they must go.
    exchange: Option<(Exchange, Receiver<Event>)>,
    storage: Option<Storage>,
    data: Folder,
    shared: Folder,
    clock: Arc<AtomicI64>,
    now: i64,
    status: Arc<Mutex<Status>>,
    /// The folders it wrote.
    own: BTreeSet<String>,
    part: usize,
    returned: Vec<(Id, Computer)>,
}

impl Machine {
    fn new() -> Self {
        let mut machine = Self {
            data: Folder::new(),
            shared: Folder::new(),
            storage: None,
            exchange: None,
            clock: Arc::new(AtomicI64::new(NOW)),
            now: 0,
            status: Arc::default(),
            own: BTreeSet::new(),
            part: PART,
            returned: Vec::new(),
        };
        machine.open();
        machine
    }

    fn linked() -> Self {
        let mut machine = Self::new();
        assert_eq!(machine.link(None), Ok(None));
        machine
    }

    fn open(&mut self) {
        let clock = self.clock.clone();
        let clock = move || clock.load(Ordering::Relaxed);
        self.storage = Some(Storage::open(&self.data.0, clock, |_| {}).unwrap());
        self.start();
    }

    fn start(&mut self) {
        let status = self.status.clone();
        let tell = Arc::new(move |now: &Status| *status.lock().unwrap() = now.clone());
        let (mut exchange, inbox) = self.storage().prepare(tell);
        exchange.name = "Studio".into();
        let part = self.part;
        self.storage().exchange.as_mut().unwrap().part = part;
        self.exchange = Some((exchange, inbox));
    }

    fn close(&mut self) {
        self.exchange = None;
        self.storage().limit(1_000_000);
        self.storage.take().unwrap().close_well();
    }

    fn reopen(&mut self) {
        self.close();
        self.open();
    }

    /// As in a crash, which doesn't take in the rest of a file.
    fn stop(&mut self) {
        self.storage().exchange = None;
        self.reopen();
    }

    /// Dropped as in a crash, but what was saved is on disk.
    fn storage(&mut self) -> &mut Storage {
        self.storage.as_mut().unwrap()
    }

    fn document(&self) -> &Document {
        self.storage.as_ref().unwrap().document()
    }

    fn link(&mut self, choice: Option<Choice>) -> Result<Option<Vec<String>>, ErrorCode> {
        let folder = self.shared.0.clone();
        self.exchange = None;
        let result = self.storage().link(&folder, choice);
        self.start();
        result.map_err(|error| error.code)
    }

    fn write_again(&mut self) -> Result<(), ErrorCode> {
        self.exchange = None;
        let result = self.storage().write_again();
        self.start();
        result.map_err(|error| error.code)
    }

    fn apply(&mut self, operations: Vec<Operation>) {
        apply(self.storage(), operations).unwrap();
    }

    /// Closes as a person does, with the thread told first.
    fn finish(&mut self) {
        let (mut exchange, inbox) = self.exchange.take().unwrap();
        while let Ok(event) = inbox.try_recv() {
            exchange.step(Some(event), self.now);
        }
        exchange.finish();
        self.reopen();
    }

    /// Lets this time pass, and its thread do what is due.
    fn wait(&mut self, time: i64) {
        let (exchange, inbox) = self.exchange.as_mut().unwrap();
        while let Ok(event) = inbox.try_recv() {
            exchange.step(Some(event), self.now);
        }
        self.now += time;
        self.clock.fetch_add(time, Ordering::Relaxed);
        let now = self.now;
        if exchange.due() <= now {
            exchange.step(None, now);
        }
        let computer = self.document().computer().to_string();
        self.own.insert(computer);
    }

    /// Takes in one part.
    fn receive(&mut self) -> bool {
        let returned = self.storage().receive();
        let any = returned.is_some();
        self.returned.extend(returned.into_iter().flatten());
        any
    }

    /// Long enough to write and read everything.
    fn round(&mut self) {
        self.wait(MINUTE);
        while self.receive() {
            self.wait(0);
        }
        self.wait(QUIET);
        self.wait(0);
    }

    fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    fn trouble(&self) -> Option<Trouble> {
        self.status().trouble
    }

    fn delay(&self) -> Option<Delay> {
        let status = self.status();
        assert_eq!(status.computers.len(), 1);
        status.computers[0].delay.clone()
    }

    /// The names of its files, oldest first.
    fn files(&self) -> Vec<String> {
        files(&self.own_folder())
    }

    fn own_folder(&self) -> PathBuf {
        self.shared.0.join(&**self.document().computer())
    }

    /// The place, here, of the folder of another.
    fn folder_of(&self, other: &Self) -> PathBuf {
        self.shared.0.join(&**other.document().computer())
    }

    fn waiting(&mut self) -> Vec<(String, String)> {
        self.storage().run_on_writer(|db| {
            let mut query = db
                .prepare("SELECT * FROM waiting ORDER BY 1, 2, 3, 4, 5")
                .unwrap();
            let rows = query.query_map([], |row| Ok((row.get(4)?, row.get(5)?)));
            rows.unwrap().collect::<Result<_, _>>().unwrap()
        })
    }
}

fn files(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten();
    let names = entries.map(|it| it.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<_> = names.collect();
    let number = |name: &String| {
        let digits = name.trim_start_matches(['.', '~']);
        let digits: String = digits.chars().take_while(char::is_ascii_digit).collect();
        digits.parse::<i64>().unwrap_or_default()
    };
    names.sort_by_key(number);
    names
}

/// How a file arrives.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    None,
    Late,
    Partial,
    Placeholder,
    Copied,
    KeptLonger,
}

/// Gives a computer what another wrote.
fn carry(from: &Machine, to: &Machine, mut fault: impl FnMut() -> Fault) {
    for own in &from.own {
        let (source, target) = (from.shared.0.join(own), to.shared.0.join(own));
        let there = files(&source);
        for name in files(&target) {
            if !there.contains(&name) && fault() != Fault::KeptLonger {
                fs::remove_file(target.join(name)).unwrap();
            }
        }
        if !source.exists() {
            fs::remove_dir_all(target).ok();
            continue;
        }
        fs::create_dir_all(&target).unwrap();
        for name in there {
            let bytes = fs::read(source.join(&name)).unwrap();
            let path = target.join(&name);
            if fs::read(&path).is_ok_and(|known| known == bytes) {
                continue;
            }
            match fault() {
                Fault::Late => {}
                Fault::Partial => fs::write(path, &bytes[..bytes.len() / 2]).unwrap(),
                Fault::Placeholder if !path.exists() => {
                    fs::write(target.join(format!(".{name}.icloud")), "bplist").unwrap();
                }
                Fault::Copied => {
                    let copy = name.replace(".json", " 2.json");
                    fs::write(target.join(copy), &bytes).unwrap();
                    let copy = name.replace(".json", " (conflicted copy).json");
                    fs::write(target.join(copy), &bytes[1..]).unwrap();
                }
                _ => fs::write(path, bytes).unwrap(),
            }
        }
    }
}

fn carry_all(machines: &[Machine]) {
    for (at, from) in machines.iter().enumerate() {
        for (_, to) in machines.iter().enumerate().filter(|it| it.0 != at) {
            carry(from, to, || Fault::None);
        }
    }
}

/// Until nothing new is written.
fn settle(machines: &mut [Machine]) {
    let written = |machines: &[Machine]| {
        let files = machines.iter().map(|it| (it.own.clone(), it.files()));
        files.collect::<Vec<_>>()
    };
    for _ in 0..12 {
        let before = written(machines);
        machines.iter_mut().for_each(Machine::round);
        carry_all(machines);
        machines.iter_mut().for_each(Machine::round);
        if written(machines) == before {
            return;
        }
    }
    panic!("they never stop writing: {:?}", written(machines));
}

/// Computers that share a document with concepts a, b, c, d and e in project f.
fn sharing(count: usize) -> Vec<Machine> {
    let mut first = Machine::linked();
    first
        .storage()
        .declare("test.node".into(), node_type())
        .unwrap();
    let mut start = vec![create("project", id('f'), fields([("name", text(""))]))];
    start.extend("abcde".chars().map(|at| concept(id(at), "")));
    first.apply(start);
    first.round();
    let mut machines = vec![first];
    for _ in 1..count {
        let mut next = Machine::new();
        let nodes = node_type();
        next.storage().declare("test.node".into(), nodes).unwrap();
        carry(&machines[0], &next, || Fault::None);
        assert_eq!(next.link(None), Ok(None));
        machines.push(next);
    }
    settle(&mut machines);
    machines
}

/// What all of them wrote, joined without any file.
fn joined(machines: &[Machine]) -> Contents {
    let types = [("test.node".into(), node_type())];
    let mut all = Document::open("all".into(), types).unwrap();
    for machine in machines {
        let document = machine.document();
        all.merge(None, document.seen(), document.marked().clone())
            .unwrap();
    }
    shown(content(&all))
}

type Contents = (Vec<Arc<nesso_core::Record>>, Option<RecordType>);

/// Without who wrote what of a note: a computer can have changed its id.
fn shown((mut records, declared): Contents) -> Contents {
    for record in &mut records {
        let record = Arc::make_mut(record);
        let originals = std::mem::take(&mut record.originals);
        let texts: BTreeSet<_> = originals.into_values().collect();
        record
            .fields
            .insert("originals".into(), text(&format!("{texts:?}")));
    }
    (records, declared)
}

#[derive(Clone, Debug)]
enum Action {
    Change(Vec<Operation>),
    Undo,
    Redo,
    /// Lets this many seconds pass, and takes in up to this many parts.
    Wait(i64, usize),
    /// Brings what another one wrote, with these faults, over and over.
    Carry(usize, Vec<Fault>),
    Reopen,
    Copy,
    /// Writes the last copy over the document, as whoever puts a whole disk back.
    PutBack,
    SendAll,
    /// Its own files disappear.
    Vanish,
    /// Until it closes, what doesn't fit in this many pages more can't be saved.
    Fill(i64),
}

fn action() -> impl Strategy<Value = Action> {
    let fault = || {
        prop_oneof![
            6 => Just(Fault::None),
            2 => Just(Fault::Late),
            1 => Just(Fault::Partial),
            1 => Just(Fault::Placeholder),
            1 => Just(Fault::Copied),
            1 => Just(Fault::KeptLonger),
        ]
    };
    prop_oneof![
        10 => vec(super::super::properties::operation(), 1..4).prop_map(Action::Change),
        2 => Just(Action::Undo),
        1 => Just(Action::Redo),
        8 => (0..70_i64, 0..3_usize).prop_map(|(time, parts)| Action::Wait(time, parts)),
        8 => (1..3_usize, vec(fault(), 1..5)).prop_map(|(from, it)| Action::Carry(from, it)),
        1 => Just(Action::Reopen),
        1 => Just(Action::Copy),
        1 => Just(Action::PutBack),
        1 => Just(Action::SendAll),
        1 => Just(Action::Vanish),
        1 => (0..3_i64).prop_map(Action::Fill),
    ]
}

/// Later than all that this computer has or is taking in, and a millisecond that no other uses.
fn own_time(all: &[Machine], who: usize) -> i64 {
    let known = if all[who].status().arrived {
        all
    } else {
        &all[who..=who]
    };
    let known = known.iter().flat_map(|it| it.document().seen().values());
    let clock = all[who].clock.load(Ordering::Relaxed);
    let last = known.copied().fold(clock, i64::max);
    let (count, who) = (all.len() as i64, who as i64);
    (last / count + 1) * count + who
}

/// With `versions`, the last computer has another version of the plugin until the end.
fn run(versions: bool, story: Vec<(usize, Action)>) {
    let mut all = sharing(3);
    for machine in &mut all {
        machine.part = 2;
        machine.reopen();
    }
    if versions {
        let declared = RecordType {
            version: 4,
            ..node_type()
        };
        all[2]
            .storage()
            .declare("test.node".into(), declared)
            .unwrap();
    }
    let mut copies: [Option<Vec<u8>>; 3] = [None, None, None];
    // Of two changes in the same millisecond the higher id wins, so with a new id it can be the
    // other one. Without new ids they can be in the same.
    let has_new_ids = story.iter().any(|it| matches!(it.1, Action::Vanish));
    for (who, action) in story {
        if has_new_ids {
            let time = own_time(&all, who);
            all[who].clock.store(time, Ordering::Relaxed);
        }
        let machine = &mut all[who];
        match action {
            Action::Change(batch) => {
                let change = |mut it: Transaction| {
                    let result = it.apply(batch, &Permissions::All);
                    (it, result)
                };
                let storage = machine.storage();
                storage
                    .change(Author::Person, "test".into(), None, change)
                    .ok();
            }
            Action::Undo => drop(machine.storage().undo()),
            Action::Redo => drop(machine.storage().redo()),
            Action::Wait(seconds, parts) => {
                machine.wait(seconds * SECOND);
                for _ in 0..parts {
                    machine.receive();
                    machine.wait(0);
                }
            }
            Action::Carry(from, faults) => {
                let mut faults = faults.into_iter().cycle();
                let from = &all[(who + from) % 3];
                carry(from, &all[who], || faults.next().unwrap());
            }
            Action::Reopen => machine.reopen(),
            Action::Copy => {
                machine.close();
                copies[who] = Some(fs::read(machine.data.0.join("nesso.db")).unwrap());
                machine.open();
            }
            Action::PutBack => {
                if let Some(copy) = &copies[who] {
                    // What wasn't sent is lost with the disk, and nothing can bring it back.
                    machine.reopen();
                    machine.round();
                    machine.close();
                    fs::write(machine.data.0.join("nesso.db"), copy).unwrap();
                    machine.open();
                }
            }
            Action::SendAll => machine.storage().send_everything(),
            // Once an older copy is back, nobody else might have passed on what was in them.
            Action::Vanish if copies[who].is_some() => {}
            Action::Vanish => drop(fs::remove_dir_all(machine.own_folder())),
            Action::Fill(pages) => machine.storage().limit(pages),
        }
    }
    let put_back = copies.iter().any(Option::is_some);
    let expected = (!versions && !put_back).then(|| joined(&all));
    for machine in &mut all {
        machine.storage().limit(1_000_000);
        machine.storage().retry();
    }
    settle(&mut all);
    if versions {
        let nodes = |machine: &Machine| content(machine.document()).0;
        assert_eq!(nodes(&all[0]), nodes(&all[1]));
        assert_eq!(all[0].waiting(), all[1].waiting());
        for machine in &mut all[..2] {
            let declared = RecordType {
                version: 4,
                ..node_type()
            };
            let of_type = machine
                .document()
                .list("test.node", &Fields::new())
                .unwrap();
            let gone = of_type
                .iter()
                .map(|it| Operation::Delete { id: it.id.clone() });
            machine.apply(gone.collect());
            machine
                .storage()
                .declare("test.node".into(), declared)
                .unwrap();
        }
        settle(&mut all);
        assert!(all[0].waiting().is_empty() && all[1].waiting().is_empty());
    }
    let ends = all.iter().map(|it| content(it.document()));
    let ends: Vec<_> = ends.collect();
    assert_eq!(ends[0], ends[1]);
    assert_eq!(ends[0], ends[2]);
    if let Some(expected) = expected {
        assert_eq!(shown(ends[0].clone()), expected);
    }
    for machine in &mut all {
        assert_eq!((machine.trouble(), machine.status().rejected), (None, None));
        assert!(!machine.status().sending && !machine.status().arrived);
        assert!(
            machine
                .status()
                .computers
                .iter()
                .all(|it| it.delay.is_none())
        );
        let before = content(machine.document());
        let seen = machine.document().seen().clone();
        machine.reopen();
        assert_eq!(content(machine.document()), before);
        assert_eq!(*machine.document().seen(), seen);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn whatever_the_service_does_all_end_with_everything(
        versions in prop::bool::weighted(0.3),
        story in vec((0..3_usize, action()), 1..60),
    ) {
        run(versions, story);
    }
}
