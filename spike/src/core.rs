use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

pub struct Concept {
    pub id: String,
    pub label: String,
    /// Markdown.
    pub notes: String,
}

pub struct RelationType {
    pub label: String,
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub struct Relation {
    pub source: usize,
    pub kind: usize,
    pub target: usize,
}

/// A concept placed on a map, at its top-left corner.
pub struct Member {
    pub concept: usize,
    pub position: [f64; 2],
    /// `#rrggbb` or a preset name.
    pub color: Option<String>,
    pub bold: bool,
    pub italic: bool,
}

/// A concept map: some of the graph's concepts, laid out by hand.
pub struct Map {
    pub id: String,
    pub name: String,
    pub members: Vec<Member>,
    /// Relation index and the curve's sideways offset, as a fraction of its length.
    pub bends: Vec<(usize, f64)>,
}

#[derive(Default)]
pub struct Graph {
    pub concepts: Vec<Concept>,
    pub types: Vec<RelationType>,
    pub relations: Vec<Relation>,
    pub maps: Vec<Map>,
}

/// An edit to the document, as Nesso's `NessoOperation` with the map made explicit.
pub enum Operation {
    /// Moves a concept on a map.
    Position {
        map: String,
        concept: String,
        at: [f64; 2],
    },
    /// Replaces a concept's note.
    Notes { concept: String, notes: String },
}

impl Graph {
    pub fn apply(&mut self, operation: Operation) -> Result<(), String> {
        match operation {
            Operation::Position { map, concept, at } => {
                let map = self
                    .maps
                    .iter_mut()
                    .find(|candidate| candidate.id == map)
                    .ok_or("Unknown map")?;
                let member = map
                    .members
                    .iter_mut()
                    .find(|member| self.concepts[member.concept].id == concept)
                    .ok_or("Concept not on the map")?;
                if !at.iter().all(|n| n.is_finite()) {
                    return Err("Invalid position".into());
                }
                member.position = at;
            }
            Operation::Notes { concept, notes } => {
                self.concepts
                    .iter_mut()
                    .find(|candidate| candidate.id == concept)
                    .ok_or("Unknown concept")?
                    .notes = notes;
            }
        }
        Ok(())
    }
}

const CONCEPT_KEYS: [&str; 3] = ["@id", "rdfs:label", "rdfs:comment"];

pub fn parse(bytes: &[u8]) -> Result<Graph, String> {
    let doc: Value = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    if doc["schemaVersion"].as_f64() != Some(4.0) {
        return Err("Expected Nesso schemaVersion 4".into());
    }
    let entries = doc["@graph"].as_array().ok_or("Expected an @graph array")?;
    let context = doc["@context"]
        .as_object()
        .ok_or("Expected an @context object")?;
    if doc.as_object().unwrap().len() != 3 {
        return Err("Unexpected document property".into());
    }

    let fixed = [
        ("rdf", json!("http://www.w3.org/1999/02/22-rdf-syntax-ns#")),
        ("rdfs", json!("http://www.w3.org/2000/01/rdf-schema#")),
        (
            "schemaVersion",
            json!({"@id": "urn:uuid:222c3bab-82c0-492c-bac4-e48272823081"}),
        ),
        (
            "position",
            json!({"@id": "urn:uuid:af4fb77d-c82c-5e04-bf5c-68588670d18b", "@type": "@json"}),
        ),
    ];
    for (term, expected) in fixed {
        let actual = &doc["@context"][term];
        let matches = if expected.is_object() {
            actual["@id"] == expected["@id"] && actual.get("@type") == expected.get("@type")
        } else {
            *actual == expected
        };
        if !matches {
            return Err(format!("Unsupported @context term: {term}"));
        }
    }

    let mut aliases = HashMap::new();
    for (term, definition) in context {
        if definition["@type"] == "@id" {
            aliases.insert(term.as_str(), iri(&definition["@id"])?);
        }
    }

    let mut graph = Graph::default();
    let mut ids = HashSet::new();
    let mut concepts = HashMap::new();
    let mut types = HashMap::new();
    for entry in entries {
        let id = iri(&entry["@id"])?;
        if !ids.insert(id) {
            return Err("Duplicate @graph IRI".into());
        }
        if entry["@type"] == "Map" {
            continue;
        }
        let label = entry["rdfs:label"]
            .as_str()
            .ok_or("Expected a text label")?
            .to_owned();
        match entry.get("@type") {
            Some(kind) if kind == "rdf:Property" => {
                if CONCEPT_KEYS.contains(&id) || entry.as_object().unwrap().len() != 3 {
                    return Err("Invalid relation type declaration".into());
                }
                types.insert(id, graph.types.len());
                graph.types.push(RelationType { label });
            }
            None => {
                concepts.insert(id, graph.concepts.len());
                graph.concepts.push(Concept {
                    id: id.into(),
                    label,
                    notes: entry["rdfs:comment"].as_str().unwrap_or_default().into(),
                });
            }
            _ => return Err("Unsupported @graph entry type".into()),
        }
    }

    let mut relations = HashSet::new();
    for entry in entries.iter().filter(|entry| entry.get("@type").is_none()) {
        let source = concepts[entry["@id"].as_str().unwrap()];
        for (term, value) in entry.as_object().unwrap() {
            if CONCEPT_KEYS.contains(&term.as_str()) {
                continue;
            }
            let predicate = aliases.get(term.as_str()).copied().unwrap_or(term);
            let kind = *types.get(predicate).ok_or("Undeclared relation type")?;
            let targets = value
                .as_array()
                .map_or_else(|| std::slice::from_ref(value), Vec::as_slice);
            for value in targets {
                let target = *concepts
                    .get(iri(&value["@id"])?)
                    .ok_or("Unknown concept in relation")?;
                let relation = Relation {
                    source,
                    kind,
                    target,
                };
                if !relations.insert(relation) {
                    return Err("Duplicate relation".into());
                }
                graph.relations.push(relation);
            }
        }
    }
    let indices: HashMap<_, _> = graph
        .relations
        .iter()
        .enumerate()
        .map(|(index, relation)| (*relation, index))
        .collect();
    for entry in entries.iter().filter(|entry| entry["@type"] == "Map") {
        let concept = |value: &Value| -> Result<usize, String> {
            concepts
                .get(iri(value)?)
                .copied()
                .ok_or_else(|| "Unknown concept on a map".into())
        };
        let mut members = Vec::new();
        for member in entry["members"].as_array().ok_or("Expected map members")? {
            let position = &member["position"];
            members.push(Member {
                concept: concept(&member["concept"]["@id"])?,
                position: [position["x"].as_f64(), position["y"].as_f64()]
                    .map(|n| n.unwrap_or_default()),
                color: member["color"].as_str().map(str::to_owned),
                bold: member["bold"] == true,
                italic: member["italic"] == true,
            });
        }
        let mut bends = Vec::new();
        for bend in entry["relationBends"].as_array().into_iter().flatten() {
            let relation = Relation {
                source: concept(&bend["source"])?,
                kind: *types
                    .get(iri(&bend["predicate"])?)
                    .ok_or("Undeclared relation type")?,
                target: concept(&bend["target"])?,
            };
            let index = *indices.get(&relation).ok_or("Unknown bent relation")?;
            bends.push((index, bend["bend"].as_f64().unwrap_or_default()));
        }
        graph.maps.push(Map {
            id: iri(&entry["@id"])?.into(),
            name: entry["rdfs:label"].as_str().unwrap_or_default().into(),
            members,
            bends,
        });
    }
    Ok(graph)
}

fn iri(value: &Value) -> Result<&str, String> {
    if let Some(iri) = value.as_str()
        && let Some((scheme, _)) = iri.split_once(':')
        && scheme
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        && scheme
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"+.-".contains(&c))
    {
        return Ok(iri);
    }
    Err("Expected an absolute IRI".into())
}

#[cfg(test)]
pub const FIXTURE: &[u8] = include_bytes!("../fixtures/nesso-understanding.jsonld");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fixture() {
        let graph = parse(FIXTURE).unwrap();
        assert_eq!(
            (
                graph.concepts.len(),
                graph.relations.len(),
                graph.types.len()
            ),
            (13, 12, 8)
        );
        assert_eq!(graph.maps.len(), 4);
        assert_eq!(graph.maps[0].members[0].position, [20.0, 0.0]);
    }

    #[test]
    fn moves_concept_on_map() {
        let mut graph = parse(FIXTURE).unwrap();
        let map = graph.maps[1].id.clone();
        let concept = graph.concepts[graph.maps[1].members[2].concept].id.clone();
        let at = [-40.0, 75.5];
        graph
            .apply(Operation::Position { map, concept, at })
            .unwrap();
        assert_eq!(graph.maps[1].members[2].position, at);
    }

    #[test]
    fn edits_note() {
        let mut graph = parse(FIXTURE).unwrap();
        let Concept { id, notes, .. } = &graph.concepts[0];
        assert!(notes.contains("**"));
        let (concept, notes) = (id.clone(), format!("{notes}\n\n- more"));
        let edited = notes.clone();
        graph.apply(Operation::Notes { concept, notes }).unwrap();
        assert_eq!(graph.concepts[0].notes, edited);
    }

    #[test]
    fn rejects_dangling_relation() {
        let mut doc: Value = serde_json::from_slice(FIXTURE).unwrap();
        let entries = doc["@graph"].as_array_mut().unwrap();
        let source = entries
            .iter()
            .position(|entry| entry.get("@type").is_none())
            .unwrap();
        let predicate = entries
            .iter()
            .find(|entry| entry["@type"] == "rdf:Property")
            .unwrap()["@id"]
            .as_str()
            .unwrap()
            .to_owned();
        entries[source][predicate] = json!({"@id": "urn:missing"});
        assert_eq!(
            parse(&serde_json::to_vec(&doc).unwrap()).err().as_deref(),
            Some("Unknown concept in relation")
        );
    }
}
