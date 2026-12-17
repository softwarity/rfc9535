"""Seeds the fuzz corpus with the queries and documents of the compliance
test suite: `query NUL document`, as the target reads them."""

import json
import os

here = os.path.dirname(os.path.abspath(__file__))
corpus = os.path.join(here, "corpus", "compile_query")
os.makedirs(corpus, exist_ok=True)
with open(os.path.join(here, "..", "tests", "cts", "cts.json"), encoding="utf-8") as f:
    tests = json.load(f)["tests"]
for i, t in enumerate(tests):
    data = t["selector"]
    if "document" in t:
        data += "\0" + json.dumps(t["document"], ensure_ascii=False)
    with open(os.path.join(corpus, f"cts-{i}"), "w", encoding="utf-8") as f:
        f.write(data)
print(f"{len(tests)} seeds in {corpus}")
