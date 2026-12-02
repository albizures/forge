-- The 20 to 21 step. Drops what nothing reads any more; children before parents.
DROP TABLE assignment_prompt_intents;
DROP TABLE assignment_nudges;
DROP TABLE assignment_sessions;
DROP TABLE assignment_authorization_audits;
DROP TABLE assignment_context_bootstrap;
DROP TABLE assignment_execution_bindings;
DROP TABLE retained_work_recoveries;
DROP TABLE workspace_profile_preflight_blockers;
DROP TABLE project_agent_dispatch_configuration;
DROP TABLE agent_dispatch_configuration;
DROP TABLE dispatch_provider_generation;
DROP TABLE task_progress_resets;
DROP TABLE task_progress;
DROP TABLE task_retry_counts;

-- records loses Execution Mode.
ALTER TABLE records DROP COLUMN execution_mode;

-- record_updates takes the reopen kind, with its explanation and the cleared
-- resolution. forced_completions references it and foreign keys are on, so its
-- rows step aside while the table is rebuilt and come back unchanged.
CREATE TEMP TABLE forced_completions_kept AS SELECT * FROM forced_completions;
DELETE FROM forced_completions;
CREATE TABLE record_updates_next (
                id INTEGER PRIMARY KEY NOT NULL,
                record_id INTEGER NOT NULL REFERENCES records(id),
                created_at_millis INTEGER NOT NULL,
                kind TEXT NOT NULL CHECK (kind IN ('created', 'body-edited', 'status-transition', 'relationship-added', 'relationship-removed', 'comment-added', 'comment-deleted', 'check-assessed', 'check-invalidated', 'finding-activity', 'execution-mode-changed', 'reopened')),
                from_mode TEXT,
                to_mode TEXT,
                mode_actor TEXT,
                mode_message TEXT,
                assessment_id INTEGER,
                finding_activity_id INTEGER,
                from_status TEXT,
                to_status TEXT,
                related_record_id INTEGER REFERENCES records(id),
                comment_id INTEGER,
                relationship_kind TEXT CHECK (relationship_kind IN ('parent-child', 'depends-on', 'generated-by', 'initiative')),
                message TEXT,
                previous_resolution TEXT
            );
INSERT INTO record_updates_next (id, record_id, created_at_millis, kind, from_mode, to_mode, mode_actor, mode_message, assessment_id, finding_activity_id, from_status, to_status, related_record_id, comment_id, relationship_kind)
  SELECT id, record_id, created_at_millis, kind, from_mode, to_mode, mode_actor, mode_message, assessment_id, finding_activity_id, from_status, to_status, related_record_id, comment_id, relationship_kind FROM record_updates;
DROP TABLE record_updates;
ALTER TABLE record_updates_next RENAME TO record_updates;
INSERT INTO forced_completions SELECT * FROM forced_completions_kept;
DROP TABLE forced_completions_kept;
