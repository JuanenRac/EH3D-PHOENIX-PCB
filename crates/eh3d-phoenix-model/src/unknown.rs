// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-model/src/unknown.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The members of a JSON record that this program does not know.
//!
//! A newer program may add members to any object of a record. They are ignored when the record is
//! read and written back when it is saved (chapter 6.3 of the specification of the `.eh3d` format).
//! [`Unknown::read`] notes what the record read from a file holds that the model does not, and
//! [`Unknown::write`] puts it back into what the model writes.
//!
//! Where a member belongs is told by the names of the members that lead to it. An entry of a list
//! is found again by what names it (`component` and `pad`, `part` and `pin`) or else by its own
//! value, so an entry that was changed or removed takes its unknown members with it. A list of
//! lists (the cutouts, the groups of a net tie) is followed by place while its length stays.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Map, Value};

/// What a record holds that the model does not. Empty for a record made by this program.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unknown(Option<Box<Node>>);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Object {
        /// The members the model does not write.
        added: BTreeMap<String, Value>,
        /// The known members that hold unknown ones further down.
        inner: BTreeMap<String, Node>,
    },
    Array {
        /// The length of the list when it was read.
        len: usize,
        items: Vec<Item>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Item {
    /// The place of the entry when it was read.
    at: usize,
    /// What the entry is found again by.
    identity: Value,
    node: Node,
}

impl Unknown {
    /// What `bytes` holds that `model`, read from them, does not write.
    ///
    /// A member that the model leaves out because it has its default value is noted too; putting
    /// it back says the same as leaving it out, and it is never put over a value of the model.
    pub fn read<T: Serialize>(bytes: &[u8], model: &T) -> Result<Unknown, serde_json::Error> {
        let original: Value = serde_json::from_slice(bytes)?;
        let known = serde_json::to_value(model)?;
        Ok(Unknown(difference(&original, &known).map(Box::new)))
    }

    /// Whether there is nothing to put back.
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// The value of `model` with the unknown members put back.
    pub fn write<T: Serialize>(&self, model: &T) -> Result<Value, serde_json::Error> {
        let mut value = serde_json::to_value(model)?;
        if let Some(node) = &self.0 {
            put_back(&mut value, node);
        }
        Ok(value)
    }
}

fn difference(original: &Value, known: &Value) -> Option<Node> {
    match (original, known) {
        (Value::Object(original), Value::Object(known)) => object_difference(original, known),
        (Value::Array(original), Value::Array(known)) if original.len() == known.len() => {
            let items: Vec<Item> = original
                .iter()
                .zip(known)
                .enumerate()
                .filter_map(|(at, (original, known))| {
                    difference(original, known).map(|node| Item {
                        at,
                        identity: identity(known),
                        node,
                    })
                })
                .collect();
            (!items.is_empty()).then_some(Node::Array {
                len: known.len(),
                items,
            })
        }
        _ => None,
    }
}

fn object_difference(original: &Map<String, Value>, known: &Map<String, Value>) -> Option<Node> {
    let mut added = BTreeMap::new();
    let mut inner = BTreeMap::new();
    for (name, value) in original {
        match known.get(name) {
            None => {
                added.insert(name.clone(), value.clone());
            }
            Some(known) => {
                if let Some(node) = difference(value, known) {
                    inner.insert(name.clone(), node);
                }
            }
        }
    }
    (!added.is_empty() || !inner.is_empty()).then_some(Node::Object { added, inner })
}

/// What an entry of a list is found again by.
fn identity(entry: &Value) -> Value {
    for names in [["component", "pad"], ["part", "pin"]] {
        if let (Some(first), Some(second)) = (entry.get(names[0]), entry.get(names[1])) {
            return Value::Array(vec![first.clone(), second.clone()]);
        }
    }
    entry.clone()
}

fn put_back(value: &mut Value, node: &Node) {
    match (value, node) {
        (Value::Object(object), Node::Object { added, inner }) => {
            for (name, node) in inner {
                if let Some(value) = object.get_mut(name) {
                    put_back(value, node);
                }
            }
            for (name, value) in added {
                object.entry(name.clone()).or_insert_with(|| value.clone());
            }
        }
        (Value::Array(entries), Node::Array { len, items }) => {
            // every entry is found before any of them is changed
            let identities: Vec<Value> = entries.iter().map(identity).collect();
            let mut taken = vec![false; entries.len()];
            let mut places: Vec<Option<usize>> = items
                .iter()
                .map(|item| {
                    let fits = |at: usize, taken: &[bool]| {
                        identities.get(at) == Some(&item.identity) && !taken[at]
                    };
                    let place = if item.at < taken.len() && fits(item.at, &taken) {
                        Some(item.at)
                    } else {
                        (0..taken.len()).find(|at| fits(*at, &taken))
                    };
                    if let Some(at) = place {
                        taken[at] = true;
                    }
                    place
                })
                .collect();
            if entries.len() == *len {
                for (place, item) in places.iter_mut().zip(items) {
                    if place.is_none()
                        && item.identity.is_array()
                        && taken.get(item.at) == Some(&false)
                    {
                        taken[item.at] = true;
                        *place = Some(item.at);
                    }
                }
            }
            for (place, item) in places.into_iter().zip(items) {
                if let Some(entry) = place.and_then(|at| entries.get_mut(at)) {
                    put_back(entry, &item.node);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

    #[derive(Serialize, Deserialize)]
    struct Pair {
        component: String,
        pad: String,
        net: String,
    }

    #[derive(Serialize, Deserialize)]
    struct Record {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        flag: bool,
        pairs: Vec<Pair>,
        rings: Vec<Vec<BTreeMap<String, i64>>>,
    }

    fn read(value: &Value) -> (Record, Unknown) {
        let bytes = serde_json::to_vec(value).unwrap();
        let record: Record = serde_json::from_slice(&bytes).unwrap();
        let unknown = Unknown::read(&bytes, &record).unwrap();
        (record, unknown)
    }

    fn sample() -> Value {
        json!({
            "later": {"deep": [1, 2]},
            "pairs": [
                {"component": "a", "pad": "1", "net": "n", "note": "first"},
                {"component": "b", "pad": "1", "net": "n"}
            ],
            "rings": [[{"x": 1}]]
        })
    }

    #[test]
    fn what_is_not_known_is_written_back() {
        let (record, unknown) = read(&sample());
        assert!(!unknown.is_empty());
        assert_eq!(unknown.write(&record).unwrap(), sample());
    }

    #[test]
    fn nothing_is_noted_of_a_record_with_known_members_only() {
        let (record, _) = read(&sample());
        let written = serde_json::to_value(&record).unwrap();
        let (_, unknown) = read(&written);
        assert!(unknown.is_empty());
    }

    #[test]
    fn an_entry_is_followed_by_its_name_when_the_list_changes() {
        let (mut record, unknown) = read(&sample());
        record.pairs.swap(0, 1);
        record.pairs[1].net = "other".into();
        let written = unknown.write(&record).unwrap();
        assert_eq!(written["pairs"][1]["note"], "first");
        assert_eq!(written["pairs"][0].get("note"), None);
        record.pairs.remove(1);
        let written = unknown.write(&record).unwrap();
        assert_eq!(written["pairs"][0].get("note"), None);
    }

    #[test]
    fn a_default_given_in_the_file_never_covers_a_value_of_the_model() {
        let mut value = sample();
        value["flag"] = json!(false);
        let (mut record, unknown) = read(&value);
        record.flag = true;
        assert_eq!(unknown.write(&record).unwrap()["flag"], true);
    }

    #[test]
    fn a_list_of_lists_is_followed_by_place() {
        #[derive(Serialize, Deserialize)]
        struct Point {
            x: i64,
        }
        #[derive(Serialize, Deserialize)]
        struct Rings {
            rings: Vec<Vec<Point>>,
        }
        let bytes = br#"{"rings":[[{"x":1},{"x":2,"tag":"t"}]]}"#;
        let mut rings: Rings = serde_json::from_slice(bytes).unwrap();
        let unknown = Unknown::read(bytes, &rings).unwrap();
        rings.rings[0][0].x = 5;
        assert_eq!(unknown.write(&rings).unwrap()["rings"][0][1]["tag"], "t");
    }
}
