-- f9 dataset methods: data-mixing evidence, synthetic-data ledger, reproducibility score. Loaded by scripts/load_datamethods.py from data/datamethods/ + seeds/dm_*.csv, never hand-edited.
DROP TABLE IF EXISTS dm_mix_evidence; DROP TABLE IF EXISTS dm_methods; DROP TABLE IF EXISTS dm_generators; DROP TABLE IF EXISTS dm_ledger; DROP TABLE IF EXISTS dm_repro;
CREATE TABLE dm_methods (method text PRIMARY KEY, family text, arxiv_id text, year integer, what text, parsed integer, chunks integer, paper_id bigint);
CREATE TABLE dm_mix_evidence (id integer PRIMARY KEY, arxiv_id text NOT NULL, paper_title text, source text, role text, method text, family text, gain text, gain_value double precision, gain_unit text,
  baseline text, benchmark text, scale_params double precision, scale_tokens double precision, method_cost text, open_code integer, quote text, anchor text, verdict text);
CREATE TABLE dm_ledger (dataset_id bigint PRIMARY KEY, synthetic text, share double precision, methods text, quote text, quote_ok integer, flag text, worst text);
CREATE TABLE dm_generators (dataset_id bigint NOT NULL, generator text NOT NULL, role text, family text, licence text, restricts text, openness text, true_oss integer, note text, url text, PRIMARY KEY (dataset_id, generator));
CREATE TABLE dm_repro (dataset_id bigint PRIMARY KEY, score integer NOT NULL, code integer, code_ev text, code_url text, raw integer, raw_ev text, config integer, config_ev text, rebuild integer, rebuild_ev text);
