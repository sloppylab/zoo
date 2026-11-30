-- Structured results ("what works, with numbers"): one row per measured comparison A vs baseline B of an idea.
-- Filled by scripts/load_idea_results.py from library/arxiv/*/*/extract/results.v1.json (incremental by input sha), never hand-edited.
CREATE TABLE IF NOT EXISTS idea_results (
  uid text NOT NULL,                 -- stable hash of paper, source, idea, anchor, labels, values
  paper text NOT NULL,               -- arXiv id
  idea text NOT NULL,                -- idea slug at extraction time (merged slugs are mapped when read)
  idea_name text,
  source text NOT NULL,              -- table | claim
  anchor text,                       -- chunk anchor in parsed/doc.json (read view: #/read/<paper>?a=<anchor>)
  comparison text, a_label text, b_label text,
  metric text, benchmark text,
  value_a double precision NOT NULL, value_b double precision NOT NULL, unit text,
  delta double precision, delta_rel double precision,
  higher_better smallint,
  direction text NOT NULL,           -- better | worse | same (A relative to B, metric direction applied)
  scale text, params_b double precision, tokens_b double precision, setting text,
  quote text, section text, caption text, vs_slug text,
  fit text,                          -- fit | partial | nofit: Sonnet judgment that A vs B isolates the idea
  fit_reason text,
  input_sha text NOT NULL,
  PRIMARY KEY (paper, uid)
);
CREATE INDEX IF NOT EXISTS idea_results_idea ON idea_results (idea);
ALTER TABLE idea_results ADD COLUMN IF NOT EXISTS fit text;
ALTER TABLE idea_results ADD COLUMN IF NOT EXISTS fit_reason text;
