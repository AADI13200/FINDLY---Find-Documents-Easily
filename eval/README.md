# Evaluation

- `generate_corpus.py` regenerates `corpus/` (37 files plus `manifest.json` with file ages).
- `queries.json` holds 40 labelled queries and 2 negatives.
- `results_lexical.json` holds the latest `findly eval` output (keyword mode).
- `results_scale_20k.json` holds the latest `findly bench-scale --files 20000` output.

See [../docs/EVALUATION.md](../docs/EVALUATION.md) for methodology, results and caveats.
