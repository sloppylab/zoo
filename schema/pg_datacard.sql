-- Dataset nutrition label (#/dataset, #/dlabels): one row per (dataset, field) with its source; a missing row means "unknown". Loaded by py/datacard_build.py.
create table if not exists dataset_card (
  dataset_id bigint not null references datasets(id) on delete cascade,
  field text not null,            -- tokens languages domains dates cc_dumps dedup filter_heuristic filter_classifier pii toxicity synthetic decontam license_data license_code
  value text not null,            -- short display value (domains: JSON [{d,pct}])
  num double precision,           -- numeric where it makes sense (tokens, synthetic percent)
  kind text not null,             -- registry | step | component | paper | card
  source_ref text,                -- URL (paper abs page, HF card) or #/route inside the catalogue
  anchor text,                    -- paper chunk anchor or step id
  evidence text,                  -- verbatim quote
  extractor text not null,        -- sql | haiku
  primary key (dataset_id, field)
);
-- True-OSS audit per dataset: state per criterion open|partial|closed|unknown, a tier and the NeuroSlop verdict.
create table if not exists dataset_openness (
  dataset_id bigint primary key references datasets(id) on delete cascade,
  data_state text not null, license_state text not null, code_state text not null, recipe_state text not null, teacher_state text not null,
  tier text not null,             -- true_open | open_data | restricted | unknown | not_training
  usable_neuroslop boolean not null,
  reasons text not null           -- JSON list of {c, s, why}
);
