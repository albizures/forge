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
DROP TABLE task_unchanged_results;
DROP TABLE task_stacks;
DROP TABLE task_base_commits;
DROP TABLE builds_on_dependencies;
DROP TABLE ordering_only_dependencies;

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
                kind TEXT NOT NULL CHECK (kind IN ('created', 'body-edited', 'status-transition', 'relationship-added', 'relationship-removed', 'comment-added', 'comment-deleted', 'check-assessed', 'check-invalidated', 'finding-activity', 'execution-mode-changed', 'reopened', 'check-added', 'check-deleted', 'finding-raised', 'finding-resolved', 'finding-reopened')),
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
                relationship_kind TEXT CHECK (relationship_kind IN ('parent-child', 'depends-on', 'waits-for', 'generated-by', 'initiative')),
                message TEXT,
                previous_resolution TEXT,
                check_id INTEGER,
                finding_id INTEGER
            );
INSERT INTO record_updates_next (id, record_id, created_at_millis, kind, from_mode, to_mode, mode_actor, mode_message, assessment_id, finding_activity_id, from_status, to_status, related_record_id, comment_id, relationship_kind)
  SELECT id, record_id, created_at_millis, kind, from_mode, to_mode, mode_actor, mode_message, assessment_id, finding_activity_id, from_status, to_status, related_record_id, comment_id, relationship_kind FROM record_updates;
DROP TABLE record_updates;
ALTER TABLE record_updates_next RENAME TO record_updates;
INSERT INTO forced_completions SELECT * FROM forced_completions_kept;
DROP TABLE forced_completions_kept;

-- Waits-For is the only prerequisite link. Builds-On, legacy and ordering-only links
-- were all stored as depends-on, and all become waits-for. The table's index and
-- triggers go with the old table and come back unchanged.
CREATE TABLE record_relationships_next (
                from_id INTEGER NOT NULL REFERENCES records(id),
                to_id INTEGER NOT NULL REFERENCES records(id),
                parent_id INTEGER REFERENCES records(id),
                child_id INTEGER REFERENCES records(id) UNIQUE,
                kind TEXT NOT NULL CHECK (kind IN ('parent-child', 'waits-for', 'generated-by', 'initiative')),
                PRIMARY KEY (from_id, to_id, kind)
            );
INSERT INTO record_relationships_next (from_id, to_id, parent_id, child_id, kind)
  SELECT from_id, to_id, parent_id, child_id, CASE kind WHEN 'depends-on' THEN 'waits-for' ELSE kind END FROM record_relationships;
DROP TABLE record_relationships;
ALTER TABLE record_relationships_next RENAME TO record_relationships;
CREATE UNIQUE INDEX record_initiative_membership ON record_relationships(from_id) WHERE kind = 'initiative';
CREATE TRIGGER record_relationship_workspace
         BEFORE INSERT ON record_relationships
         WHEN (SELECT workspace_id FROM records WHERE id = NEW.from_id) !=
              (SELECT workspace_id FROM records WHERE id = NEW.to_id)
         BEGIN SELECT RAISE(ABORT, 'cross-Workspace Record relationship'); END;
CREATE TRIGGER record_relationship_endpoints_immutable
         BEFORE UPDATE ON record_relationships
         BEGIN SELECT RAISE(ABORT, 'Record relationship endpoints are immutable'); END;

-- Checks and Findings become notes. Every Assessment becomes one Check with the
-- Assessment's ID, the old Check's name, its text, actor as author, time and, as
-- labels, its commit and an Assignment ID that differs from the actor. An
-- invalidation marks the Check it cancelled. Never-assessed Checks are dropped.
-- Findings keep their IDs and activities; their old details become labels.
-- The new tables come from the same DDL as a fresh store (schema/notes.sql), run
-- here after the old finding_activities steps aside.
ALTER TABLE finding_activities RENAME TO finding_activities_old;
