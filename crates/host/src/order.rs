//! The order a person gives to groups, and to the projects inside each.

use nesso_core::{Document, Fields, Id, Operation, Record, Value};
use std::sync::Arc;

/// Groups, or projects, in their order; those without one come last, by name. The order of a
/// project only counts among those of its group.
pub fn ordered(document: &Document, type_name: &str) -> Vec<Arc<Record>> {
    let records = document.list(type_name, &Fields::new());
    let mut records = records.expect("the core declares Nesso's types");
    records.sort_by_cached_key(|record| record.text("name").map(str::to_lowercase));
    records.sort_by(|a, b| order(a).total_cmp(&order(b)));
    records
}

/// Infinity if it has none.
fn order(record: &Arc<Record>) -> f64 {
    match record.fields.get("order") {
        Some(Value::Number(order)) => *order,
        _ => f64::INFINITY,
    }
}

/// The order that puts `id`, new or not, before another of its `group`, or last. The others change
/// only if no number is left there. `None` if `before` isn't another of that group.
pub(crate) fn place(
    document: &Document,
    type_name: &str,
    id: &str,
    group: Option<&Value>,
    before: Option<&Id>,
    operations: &mut Vec<Operation>,
) -> Option<Option<Value>> {
    let mut others = ordered(document, type_name);
    others.retain(|record| record.fields.get("group") == group);
    if let Some(index) = others.iter().position(|record| *record.id == *id) {
        let next = others.get(index + 1).map(|record| &record.id);
        let record = others[index].clone();
        if next == before {
            return Some(record.fields.get("order").cloned());
        }
        others.remove(index);
    }
    let index = match before {
        Some(before) => others.iter().position(|record| record.id == *before)?,
        None => others.len(),
    };
    let previous = others[..index].last().map_or(f64::NEG_INFINITY, order);
    let next = others.get(index).map_or(f64::INFINITY, order);
    let free = match (previous.is_finite(), next.is_finite()) {
        (false, false) => 1.0,
        (false, true) => next - 1.0,
        (true, false) => previous + 1.0,
        (true, true) => f64::midpoint(previous, next),
    };
    if previous < free && free < next {
        return Some(Some(Value::Number(free)));
    }
    let number = |index: usize| Some(Value::Number(index as f64 + 1.0));
    operations.extend(others.iter().enumerate().map(|(i, record)| {
        let order = number(i + usize::from(i >= index));
        Operation::Update {
            id: record.id.clone(),
            fields: [("order".into(), order)].into(),
        }
    }));
    Some(number(index))
}

#[cfg(test)]
mod tests;
