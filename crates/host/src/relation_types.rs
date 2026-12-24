//! The ready-made relation types. A document has only those its relations use, under the name they
//! were chosen by.

use std::collections::BTreeSet;

/// The id and the name the previous Nesso saved each with, for the import, and its names in English,
/// Italian, and Chinese, in lowercase.
#[rustfmt::skip]
pub const READY_MADE: [(&str, &str, [&str; 3]); 9] = [
    ("urn:uuid:6e17da14-65d3-5752-a73b-c9be499e7dc1", "partOf", ["is part of", "è parte di", "属于"]),
    ("urn:uuid:d0804bfa-37bc-507b-a469-8e0c4d694314", "causes", ["causes", "causa", "导致"]),
    ("urn:uuid:5fc5360c-cc6d-5f1b-919b-460f1aebb2c1", "kindOf", ["is a kind of", "è un tipo di", "是一种"]),
    ("urn:uuid:c397889b-cd8c-5ecb-ace8-2c64eb08b68e", "dependsOn", ["depends on", "dipende da", "依赖于"]),
    ("urn:uuid:5dc6fba9-f6d9-5c8a-b8b0-4c2cab405d7a", "exampleOf", ["is an example of", "è un esempio di", "是…的例子"]),
    ("urn:uuid:3370d2fa-93d4-546f-a673-40fecc6ece5c", "contradicts", ["contradicts", "contraddice", "与…矛盾"]),
    ("urn:uuid:5c410d1e-66bf-5b83-ae3f-ee6b1516dd16", "defines", ["defines", "definisce", "定义"]),
    ("urn:uuid:d0b446ba-f3c9-514b-a046-9611c1af18b5", "enables", ["enables", "rende possibile", "促成"]),
    ("urn:uuid:2f232a4b-1ea4-55fc-a2df-eafad150c655", "precedes", ["precedes", "precede", "先于"]),
];

pub fn in_language(names: &[&'static str; 3], language: Option<&str>) -> &'static str {
    match language {
        Some("it") => names[1],
        Some("zh-CN") => names[2],
        _ => names[0],
    }
}

/// The names of those to suggest next to the ones in use, leaving out what one of these already
/// says in any language.
pub fn suggested(used: &BTreeSet<String>, language: &str) -> impl Iterator<Item = &'static str> {
    let used: BTreeSet<_> = used.iter().map(|name| name.to_lowercase()).collect();
    let names = READY_MADE.iter().map(|(_, _, names)| names);
    names
        .filter(move |names| !names.iter().any(|name| used.contains(*name)))
        .map(move |names| in_language(names, Some(language)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_in_use_in_any_language_is_not_suggested() {
        let used = ["Causa", "is part of", "feeds"].map(str::to_owned).into();
        let names: Vec<_> = suggested(&used, "it").collect();
        assert_eq!(names.len(), 7);
        assert!(names.contains(&"è un tipo di"));
        assert!(!names.contains(&"causa") && !names.contains(&"è parte di"));
    }
}
