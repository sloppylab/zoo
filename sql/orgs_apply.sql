-- Organization dedup and model_orgs backfill. Idempotent: a second run changes nothing.
-- Run from the zoo repo root:  sqlite3 registry.db < sql/orgs_apply.sql
-- Inputs (human decisions): seeds/org_aliases.csv (alias,canonical), seeds/model_orgs.csv (slug,org).

DROP TABLE IF EXISTS temp.org_aliases;
DROP TABLE IF EXISTS temp.model_orgs_seed;
DROP VIEW IF EXISTS temp.org_map;
CREATE TEMP TABLE org_aliases (alias TEXT, canonical TEXT);
CREATE TEMP TABLE model_orgs_seed (slug TEXT, org TEXT);
.import --csv --skip 1 seeds/org_aliases.csv org_aliases
.import --csv --skip 1 seeds/model_orgs.csv model_orgs_seed

BEGIN;

-- (a) canonical orgs that do not exist yet
INSERT INTO organizations (name)
SELECT DISTINCT c FROM (
  SELECT canonical AS c FROM org_aliases
  UNION SELECT org FROM model_orgs_seed
) WHERE c IS NOT NULL AND c <> '' AND c NOT IN (SELECT name FROM organizations);

-- alias org id -> canonical org id (only where they differ and both exist)
CREATE TEMP VIEW org_map AS
SELECT ali.id AS old_id, canon.id AS new_id
FROM organizations ali
JOIN org_aliases a ON a.alias = ali.name
JOIN organizations canon ON canon.name = a.canonical
WHERE ali.id <> canon.id;

-- (b) repoint every table with an organization foreign key, model_orgs first (insert-or-ignore, then drop alias rows)
INSERT OR IGNORE INTO model_orgs (model_id, org_id, role)
SELECT mo.model_id, om.new_id, mo.role FROM model_orgs mo JOIN org_map om ON om.old_id = mo.org_id;
DELETE FROM model_orgs WHERE org_id IN (SELECT old_id FROM org_map);

UPDATE model_families SET org_id = (SELECT new_id FROM org_map WHERE old_id = model_families.org_id)
WHERE org_id IN (SELECT old_id FROM org_map);
UPDATE code_repos SET org_id = (SELECT new_id FROM org_map WHERE old_id = code_repos.org_id)
WHERE org_id IN (SELECT old_id FROM org_map);
UPDATE model_authors SET affiliation_org_id = (SELECT new_id FROM org_map WHERE old_id = model_authors.affiliation_org_id)
WHERE affiliation_org_id IN (SELECT old_id FROM org_map);
UPDATE datasets SET org_id = (SELECT new_id FROM org_map WHERE old_id = datasets.org_id)
WHERE org_id IN (SELECT old_id FROM org_map);

-- (c) drop alias orgs that nothing references any more
DELETE FROM organizations
WHERE id IN (SELECT old_id FROM org_map)
  AND id NOT IN (SELECT org_id FROM model_orgs WHERE org_id IS NOT NULL)
  AND id NOT IN (SELECT org_id FROM model_families WHERE org_id IS NOT NULL)
  AND id NOT IN (SELECT org_id FROM code_repos WHERE org_id IS NOT NULL)
  AND id NOT IN (SELECT affiliation_org_id FROM model_authors WHERE affiliation_org_id IS NOT NULL)
  AND id NOT IN (SELECT org_id FROM datasets WHERE org_id IS NOT NULL);

-- (d) model -> org links from the seed (role 'developer'); unknown slugs or org names are skipped
INSERT OR IGNORE INTO model_orgs (model_id, org_id, role)
SELECT m.id, o.id, 'developer'
FROM model_orgs_seed s
JOIN models m ON m.slug = s.slug
JOIN organizations o ON o.name = s.org;

COMMIT;

-- report
SELECT 'organizations', count(*) FROM organizations;
SELECT 'models_without_org', count(*) FROM models WHERE id NOT IN (SELECT model_id FROM model_orgs);
SELECT 'seed_rows_unmatched', count(*) FROM model_orgs_seed s
  WHERE s.slug NOT IN (SELECT slug FROM models) OR s.org NOT IN (SELECT name FROM organizations);
