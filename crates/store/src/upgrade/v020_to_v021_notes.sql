
-- Labels are a JSON array of {"name", "value"} in a fixed order; absent values are left out.
INSERT INTO checks (id, record_id, name, verdict, message, author, created_at_millis, labels, invalidated, migrated)
  SELECT a.id, c.record_id, c.name, a.verdict, a.message, a.actor, a.created_at_millis,
    (SELECT json_group_array(json_object('name', label.name, 'value', label.value) ORDER BY label.position)
       FROM (SELECT 1 AS position, 'commit' AS name,
                    coalesce(CASE WHEN json_valid(a.evidence_json) THEN json_extract(a.evidence_json, '$.commit') END, a.revision) AS value
             UNION ALL SELECT 2, 'assignment', CASE WHEN a.assignment_id IS NOT a.actor THEN a.assignment_id END
             UNION ALL SELECT 3, 'invalidated-by', i.actor
             UNION ALL SELECT 4, 'invalidation', i.message
             UNION ALL SELECT 5, 'invalidated-at', CAST(i.created_at_millis AS TEXT)) AS label
      WHERE label.value IS NOT NULL),
    i.id IS NOT NULL, 1
  FROM check_assessments a
  JOIN record_checks c ON c.id = a.check_id
  LEFT JOIN check_invalidations i ON i.assessment_id = a.id;

-- A Finding's old state is its newest state-changing action: Open and AwaitingReview
-- become Open, Resolved and Dismissed become Resolved.
INSERT INTO findings (id, record_id, state, labels, migrated)
  SELECT f.id, f.record_id,
    CASE (SELECT action FROM finding_activities_old WHERE finding_id = f.id AND action NOT IN ('note', 'amend', 'assign-verification') ORDER BY id DESC LIMIT 1)
      WHEN 'raise' THEN 'open' WHEN 'reopen' THEN 'open' WHEN 'respond' THEN 'open'
      WHEN 'resolve' THEN 'resolved' WHEN 'dismiss' THEN 'resolved' END,
    json_array(
      json_object('name', 'severity', 'value', f.severity),
      json_object('name', 'blocking', 'value', CASE WHEN f.blocking THEN 'true' ELSE 'false' END),
      json_object('name', 'state', 'value',
        CASE (SELECT action FROM finding_activities_old WHERE finding_id = f.id AND action NOT IN ('note', 'amend', 'assign-verification') ORDER BY id DESC LIMIT 1)
          WHEN 'raise' THEN 'open' WHEN 'reopen' THEN 'open' WHEN 'respond' THEN 'awaiting-review'
          WHEN 'resolve' THEN 'resolved' WHEN 'dismiss' THEN 'dismissed' END)),
    1
  FROM record_findings f;

INSERT INTO finding_activities (id, finding_id, action, message, author, created_at_millis, labels)
  SELECT a.id, a.finding_id,
    CASE a.action WHEN 'raise' THEN 'raise' WHEN 'resolve' THEN 'resolve' WHEN 'dismiss' THEN 'resolve'
      WHEN 'reopen' THEN 'reopen' ELSE 'note' END,
    a.message, a.actor, a.created_at_millis,
    (SELECT json_group_array(json_object('name', label.name, 'value', label.value) ORDER BY label.position)
       FROM (SELECT 1 AS position, 'action' AS name,
                    CASE WHEN a.action IN ('raise', 'resolve', 'reopen', 'note') THEN NULL ELSE a.action END AS value
             UNION ALL SELECT 2, 'response', a.response
             UNION ALL SELECT 3, 'amendment', a.amendment
             UNION ALL SELECT 4, 'commit', a.revision
             UNION ALL SELECT 5, 'assignment', CASE WHEN a.assignment_id IS NOT a.actor THEN a.assignment_id END) AS label
      WHERE label.value IS NOT NULL)
  FROM finding_activities_old a;

-- What only served attempts, evidence, holds and templates goes; children first.
DROP TABLE finding_activities_old;
DROP TABLE record_findings;
DROP TABLE check_activities;
DROP TABLE check_invalidations;
DROP TABLE check_assessments;
DROP TABLE assignment_check_attempts;
DROP TABLE record_attempts;
DROP TABLE record_checks;
DROP TABLE record_work_invalidations;
DROP TABLE record_work;
DROP TABLE dispatch_holds;
DROP TABLE project_check_template_changes;
DROP TABLE project_check_templates;

-- Assignments and Agent Profiles go last: every table that referenced them is gone.
-- The binding triggers go with agent_assignments; the refusals read these tables
-- on the schema 20 source before the step.
DROP TABLE assignment_unknown_resource_resolutions;
DROP TABLE agent_assignment_resources;
DROP TABLE agent_assignments;
DROP TABLE workspace_dispatch_configuration;
DROP TABLE agent_profiles;
