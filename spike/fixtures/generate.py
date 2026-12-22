import json
import sys
from pathlib import Path

fixtures = Path(__file__).parent
context = json.loads((fixtures / "nesso-understanding.jsonld").read_text())["@context"]
predicate = "urn:synthetic:related"

for count in map(int, sys.argv[1:] or ["1000", "5000"]):
    entries = [{"@id": predicate, "@type": "rdf:Property", "rdfs:label": "relates to"}]
    for i in range(count):
        entry = {"@id": f"urn:synthetic:{i}", "rdfs:label": f"Concept {i}"}
        targets = sorted({(i + 1) % count, (i + 17) % count} - {i})
        if targets:
            entry[predicate] = [{"@id": f"urn:synthetic:{target}"} for target in targets]
        entries.append(entry)
    path = fixtures / f"synthetic-{count}.jsonld"
    path.write_text(json.dumps({"schemaVersion": 4, "@context": context, "@graph": entries}) + "\n")
    print(path)
