-- API-only / closed models: every openness component is closed by definition (no weights, proprietary terms,
-- nothing about data or training released). Human/research rows already present are kept (INSERT OR IGNORE).
INSERT OR IGNORE INTO model_openness_items(model_id, component, status, evidence, checked_at, notes)
SELECT m.id, c.name, 'closed',
       CASE c.name WHEN 'weights' THEN 'API access only; no weights released'
                   WHEN 'license' THEN 'proprietary terms of service'
                   WHEN 'tech_report' THEN 'system/model card only, no training report'
                   ELSE 'not released (closed model)' END,
       date('now'), 'rule: access_type in (api_only, closed)'
FROM models m CROSS JOIN openness_components c
WHERE m.access_type IN ('api_only', 'closed');
