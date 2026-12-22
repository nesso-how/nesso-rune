//! The order a person gives to groups, and to the projects inside each.

use nesso_core::{Document, Fields, Id, Operation, Record, Value};
use std::sync::Arc;

/// Groups, or projects, in their order; those without one come last, by name. The order of a
/// project only counts among those of its group.
pub fn ordered(document: &Document, type_name: &str) -> Vec<Arc<Record>> {
    let records = document.list(type_name, &Fields::new());
    let mut records = records.expect("the core declares Nesso's types");
    records.sort_by_cached_key(|record| match record.fields.get("name") {
        Some(Value::Text(name)) => name.to_lowercase(),
        _ => String::new(),
    });
    let order = |record: &Arc<Record>| order(record).unwrap_or(f64::INFINITY);
    records.sort_by(|a, b| order(a).total_cmp(&order(b)));
    records
}

fn order(record: &Arc<Record>) -> Option<f64> {
    match record.fields.get("order") {
        Some(Value::Number(order)) => Some(*order),
        _ => None,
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
    let previous = others[..index].last().map(order);
    let next = others.get(index).and_then(order);
    let free = match (previous, next) {
        (None, None) => Some(1.0),
        (None, Some(next)) => Some(next - 1.0),
        (Some(previous), None) => previous.map(|previous| previous + 1.0),
        (Some(previous), Some(next)) => previous.map(|previous| f64::midpoint(previous, next)),
    };
    let free = free.filter(|free| {
        previous.flatten().is_none_or(|previous| previous < *free)
            && next.is_none_or(|next| *free < next)
    });
    let number = |index: usize| Value::Number(index as f64 + 1.0);
    if free.is_none() {
        operations.extend(others.iter().enumerate().map(|(i, record)| {
            let order = number(i + usize::from(i >= index));
            Operation::Update {
                id: record.id.clone(),
                fields: [("order".into(), Some(order))].into(),
            }
        }));
    }
    Some(Some(free.map_or(number(index), Value::Number)))
}

#[cfg(test)]
mod tests;
