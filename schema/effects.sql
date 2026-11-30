-- "Does it work?" ledger: one row per measured comparison baseline vs baseline+change from ablation tables (all parsed papers).
-- Filled by scripts/load_effects.py from library/arxiv/*/*/extract/effects.v1.json (scripts/extract_effects.py) and the concept map
-- library/_effects_concepts.json (scripts/consolidate_effects.py), never hand-edited. Independent of idea_results (labelled-paper evidence).
CREATE TABLE IF NOT EXISTS effects (
  paper text NOT NULL,               -- arXiv id
  uid text NOT NULL,
  concept text NOT NULL,             -- registry idea slug, else c:<normalised canonical change name>
  concept_name text NOT NULL,
  registry text,                     -- idea slug when the concept is a registry idea (page #/idea/<slug>)
  change text,                       -- the change as named by the extractor for this row
  anchor text,                       -- table chunk anchor in parsed/doc.json (#/read/<paper>?a=<anchor>)
  a_label text, b_label text,        -- A = baseline + change, B = baseline
  benchmark text, metric text,
  value_a double precision NOT NULL, value_b double precision NOT NULL, unit text,
  delta double precision, delta_rel double precision,
  higher_better smallint, direction text NOT NULL,   -- better | worse | same (A relative to B, metric direction applied)
  gain double precision,             -- relative change in %, metric direction applied (positive = the change helped)
  scale text, params_b double precision, tokens_b double precision, setting text,
  quote text, section text, caption text,
  fit text, fit_reason text,        -- Haiku judgment: does A vs B isolate the change? fit | partial | nofit (counted: fit only)
  PRIMARY KEY (paper, uid)
);
CREATE INDEX IF NOT EXISTS effects_concept ON effects (concept);
ALTER TABLE effects ADD COLUMN IF NOT EXISTS fit text;
ALTER TABLE effects ADD COLUMN IF NOT EXISTS fit_reason text;
