use super::*;
use crate::{
    ErrorCode,
    commands::tests::{Nesso, agent, person},
};
use nesso_core::{Author, ErrorCode as Core, Permissions};
use serde_json::json;

impl Nesso {
    fn add(&mut self, what: &str, name: &str, group: Option<&str>) -> String {
        let mut params = json!({ "name": name });
        if let Some(group) = group {
            params["group"] = json!(group);
        }
        self.create(&format!("{what}.create"), params)
    }

    /// Writes an order, or none, as a document from elsewhere could have.
    fn set_order(&mut self, id: &str, order: Option<f64>) {
        let batch = nesso_core::Batch {
            author: Author::Person,
            command: "test".into(),
            operations: vec![Operation::Update {
                id: id.into(),
                fields: [("order".into(), order.map(Value::Number))].into(),
            }],
        };
        self.storage.apply(batch, &Permissions::All).unwrap();
    }

    /// The names of the groups, or of the projects in a group, in order.
    fn names(&self, type_name: &str, group: Option<&str>) -> String {
        let records = ordered(self.storage.document(), type_name);
        let inside = records
            .iter()
            .filter(|record| record.reference("group").map(|id| &**id) == group);
        let names = inside.map(|record| match &record.fields["name"] {
            Value::Text(name) => name.to_string(),
            name => panic!("{name:?}"),
        });
        names.collect::<Vec<_>>().join(" ")
    }

    /// How many groups the last step changed.
    fn changed(&mut self) -> usize {
        let after = ordered(self.storage.document(), "group");
        self.run("history.undo", json!({}));
        let document = self.storage.document();
        let changed = after.iter().filter(|r| document.get(&r.id) != Some(*r));
        let changed = changed.count();
        self.run("history.redo", json!({}));
        changed
    }
}

#[test]
fn new_ones_go_last_and_a_move_changes_one_record() {
    let mut nesso = Nesso::new();
    let c = nesso.add("group", "C", None);
    let b = nesso.add("group", "B", None);
    let a = nesso.add("group", "A", None);
    assert_eq!(nesso.names("group", None), "C B A");

    for (id, before, order) in [
        (&a, Some(&b), "C A B"),
        (&b, Some(&c), "B C A"),
        (&b, None, "C A B"),
    ] {
        nesso.run("group.move", json!({ "id": id, "before": before }));
        assert_eq!(nesso.names("group", None), order);
        assert_eq!(nesso.changed(), 1);
    }
    nesso.run("history.undo", json!({}));
    assert_eq!(nesso.names("group", None), "B C A");
}

#[test]
fn a_move_to_the_same_place_leaves_no_step() {
    let mut nesso = Nesso::new();
    let a = nesso.add("project", "A", None);
    let b = nesso.add("project", "B", None);
    nesso.run("project.move", json!({ "id": a, "before": b }));
    nesso.run("project.move", json!({ "id": b }));
    let step = nesso.storage.document().next_undo().unwrap();
    assert_eq!(&*step.command, "project.create");
}

#[test]
fn a_project_moves_between_groups_in_one_step() {
    let mut nesso = Nesso::new();
    let group = nesso.add("group", "Biology", None);
    let empty = nesso.add("group", "History", None);
    let cells = nesso.add("project", "Cells", Some(&group));
    nesso.add("project", "Genetics", Some(&group));
    let rome = nesso.add("project", "Rome", None);

    let place = json!({ "id": rome, "group": group, "before": cells });
    nesso.run("project.move", place);
    assert_eq!(nesso.names("project", Some(&group)), "Rome Cells Genetics");
    // Without a group it stays in its own.
    nesso.run("project.move", json!({ "id": rome }));
    assert_eq!(nesso.names("project", Some(&group)), "Cells Genetics Rome");
    nesso.run("project.move", json!({ "id": rome, "group": empty }));
    assert_eq!(nesso.names("project", Some(&empty)), "Rome");
    nesso.run("project.move", json!({ "id": rome, "group": null }));
    assert_eq!(nesso.names("project", None), "Rome");
    nesso.run("history.undo", json!({}));
    assert_eq!(nesso.names("project", Some(&empty)), "Rome");
}

#[test]
fn the_others_get_new_numbers_only_when_none_is_left() {
    let mut nesso = Nesso::new();
    let [a, b, c, d] = ["A", "B", "C", "D"].map(|name| nesso.add("group", name, None));
    // C and D have no order, so they come last, by name.
    nesso.set_order(&c, None);
    nesso.set_order(&d, None);
    assert_eq!(nesso.names("group", None), "A B C D");
    nesso.run("group.move", json!({ "id": a, "before": c }));
    assert_eq!(nesso.names("group", None), "B A C D");
    assert_eq!(nesso.changed(), 1);
    nesso.run("group.move", json!({ "id": a, "before": d }));
    assert_eq!(nesso.names("group", None), "B C A D");
    nesso.run("history.undo", json!({}));
    assert_eq!(nesso.names("group", None), "B A C D");

    // The same number, two next to each other, and one too large to add to.
    for (first, second) in [
        (1.0, 1.0),
        (1.0, 1.0_f64.next_up()),
        (1e300, 1e300),
        (f64::MAX, f64::MAX),
    ] {
        nesso.set_order(&a, Some(first));
        nesso.set_order(&b, Some(second));
        nesso.run("group.move", json!({ "id": d, "before": b }));
        assert_eq!(nesso.names("group", None), "A D B C");
        nesso.run("group.move", json!({ "id": d }));
        assert_eq!(nesso.names("group", None), "A B C D");
        nesso.set_order(&c, None);
        nesso.set_order(&d, None);
    }
}

#[test]
fn any_number_of_moves_to_the_same_place_keeps_the_order() {
    let mut nesso = Nesso::new();
    let [a, b, last] = ["A", "B", "Last"].map(|name| nesso.add("group", name, None));
    nesso.add("group", "End", None);
    for _ in 0..100 {
        nesso.run("group.move", json!({ "id": a, "before": last }));
        assert_eq!(nesso.names("group", None), "B A Last End");
        nesso.run("group.move", json!({ "id": b, "before": last }));
        assert_eq!(nesso.names("group", None), "A B Last End");
    }
}

#[test]
fn a_move_that_makes_no_sense_is_refused() {
    let mut nesso = Nesso::new();
    let group = nesso.add("group", "Biology", None);
    let cells = nesso.add("project", "Cells", Some(&group));
    let rome = nesso.add("project", "Rome", None);
    for before in [&cells, &rome] {
        let params = json!({ "id": rome, "before": before });
        let error = nesso.refused("project.move", params, &person());
        assert_eq!(error.code, ErrorCode::InvalidParameter);
        assert!(error.message.contains("before must be another project"));
    }
    let params = json!({ "id": rome, "before": cells });
    let error = nesso.refused("project.move", params, &agent("helper", &[], &["group"]));
    assert_eq!(error.code, ErrorCode::Core(Core::PermissionDenied));
}
