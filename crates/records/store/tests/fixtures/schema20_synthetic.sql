-- Synthetic schema 20 data for the 20 to 21 step. Load it after the frozen
-- schema 20 contract (crates/records/store/src/upgrade/schema20.sql). Every table has
-- rows, and the spec's edge cases are present: an invalidated newest Check,
-- a never-assessed Check, every Finding state, an Assignment ID different from
-- the actor, a legacy and an ordering-only link, a Builds-On link, non-active
-- claims, a forced completion, an open attempt, a hold and unfinished Tasks.
-- Nothing here refuses the step: Assignments are closed, resources retired and
-- the scan lease expired.
PRAGMA foreign_keys = ON;

INSERT INTO workspaces VALUES
  ('main', 'Main', '/srv/main'),
  ('side', 'Side', '/srv/side');

INSERT INTO projects VALUES
  ('alpha', '/srv/main/alpha', 'git@example.com:alpha.git', 'main', 'alpha'),
  ('beta', '/srv/side/beta', 'https://example.com/beta.git', 'side', 'beta');

INSERT INTO records VALUES
  (1, 'spec', 'main', '# Spec' || char(10) || 'Body with a newline', 'in_progress', NULL, 'manual'),
  (2, 'task', 'main', 'Task with work', 'in_progress', NULL, 'dispatched'),
  (3, 'task', 'main', 'Forced task', 'done', 'Shipped by hand', 'manual'),
  (4, 'task', 'main', 'Waits on 2 (legacy link)', 'open', NULL, 'manual'),
  (5, 'task', 'main', 'Waits on 3 (ordering-only)', 'open', NULL, 'manual'),
  (6, 'task', 'main', 'Builds on 2', 'open', NULL, 'dispatched'),
  (7, 'generic', 'main', 'Generic note', 'done', NULL, 'manual'),
  (8, 'initiative', 'main', 'Initiative', 'open', NULL, 'manual'),
  (9, 'generic', 'side', 'Other Workspace', 'open', NULL, 'manual'),
  (10, 'task', 'main', 'Task with an open attempt and a hold', 'in_progress', NULL, 'dispatched'),
  (11, 'grilling', 'main', 'Grilling', 'open', NULL, 'manual'),
  (12, 'wayfinder', 'main', 'Wayfinder', 'done', '', 'manual');

INSERT INTO record_projects VALUES
  (2, 'alpha'), (3, 'alpha'), (4, 'alpha'), (5, 'alpha'), (6, 'alpha'),
  (10, 'alpha'), (9, 'beta');

INSERT INTO record_relationships VALUES
  (2, 1, 1, 2, 'parent-child'),
  (3, 1, 1, 3, 'parent-child'),
  (4, 2, NULL, NULL, 'depends-on'),
  (5, 3, NULL, NULL, 'depends-on'),
  (6, 2, NULL, NULL, 'depends-on'),
  (1, 7, NULL, NULL, 'generated-by'),
  (7, 8, NULL, NULL, 'initiative');
INSERT INTO ordering_only_dependencies VALUES (5, 3, 'depends-on');
INSERT INTO builds_on_dependencies VALUES (6, 2, 'depends-on');

INSERT INTO record_comments VALUES
  (1, 2, 1000, 'operator', 'Started by hand'),
  (2, 2, 1001, NULL, 'Anonymous note'),
  (5, 3, 1002, 'agent', 'Gap in comment ids is kept');

INSERT INTO record_updates
  (id, record_id, created_at_millis, kind, from_mode, to_mode, mode_actor, mode_message,
   assessment_id, finding_activity_id, from_status, to_status, related_record_id,
   comment_id, relationship_kind)
VALUES
  (1, 1, 100, 'created', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
  (2, 2, 101, 'relationship-added', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 1, NULL, 'parent-child'),
  (3, 4, 102, 'relationship-added', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 2, NULL, 'depends-on'),
  (4, 2, 103, 'execution-mode-changed', 'manual', 'dispatched', 'operator', 'Dispatch it', NULL, NULL, NULL, NULL, NULL, NULL, NULL),
  (5, 2, 104, 'status-transition', NULL, NULL, NULL, NULL, NULL, NULL, 'open', 'in_progress', NULL, NULL, NULL),
  (6, 2, 105, 'check-assessed', NULL, NULL, NULL, NULL, 1, NULL, NULL, NULL, NULL, NULL, NULL),
  (7, 2, 106, 'check-invalidated', NULL, NULL, NULL, NULL, 2, NULL, NULL, NULL, NULL, NULL, NULL),
  (8, 2, 107, 'finding-activity', NULL, NULL, NULL, NULL, NULL, 1, NULL, NULL, NULL, NULL, NULL),
  (9, 2, 108, 'comment-added', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 1, NULL),
  (10, 2, 109, 'comment-deleted', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 3, NULL),
  (11, 3, 110, 'status-transition', NULL, NULL, NULL, NULL, NULL, NULL, 'open', 'done', NULL, NULL, NULL),
  (12, 1, 111, 'body-edited', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
  (14, 4, 112, 'relationship-removed', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 6, NULL, 'generated-by');

INSERT INTO forced_completions VALUES
  (3, 11, 'operator', 'Shipped by hand', '[{"code":"checks-not-passed","message":"pending or failed Check IDs: [3]"}]');

INSERT INTO project_managed_worktree_configuration VALUES ('alpha', 'scripts/setup.sh');

INSERT INTO worktree_claims VALUES
  (2, 'alpha', '/srv/main/alpha/.forge/worktrees/2', 'active'),
  (10, 'alpha', '/srv/main/alpha/.forge/worktrees/10', 'reserving'),
  (4, 'alpha', '/srv/main/alpha/.forge/worktrees/4', 'cleanup-required');

-- Dispatch configuration. The provider generation row must exist before the
-- socket trigger on agent_dispatch_configuration fires. The scan lease expired.
INSERT INTO dispatch_provider_generation VALUES (1, 0);
INSERT INTO agent_dispatch_configuration VALUES
  (1, '/run/herdr.sock', 'herdr-main', '/srv/main', 'old-daemon', 1);
INSERT INTO project_agent_dispatch_configuration VALUES ('alpha', 2);

INSERT INTO agent_profiles VALUES
  ('task', 1, 'herdr', 'pi', 'model', 'Prompt', 3, 1000, 2000, 3000, 300000, 0, NULL),
  ('grilling', 1, 'herdr', 'pi', 'model', 'Grill', 3, 1000, 2000, 3000, 300000, 0, '{}');
INSERT INTO workspace_dispatch_configuration VALUES
  ('main', 'task', 1, 'grilling', 1, 'herdr-main', 1);
INSERT INTO workspace_profile_preflight_blockers VALUES ('side', 'task', 1);

-- Closed Assignments with retired resources. asg-2 acts as a different actor
-- from the one recorded on its assessment.
INSERT INTO agent_assignments
  (id, record_id, project_slug, profile_record_type, profile_revision, attempt_number,
   claimed_at_millis, state, state_changed_at_millis, next_retry_at_millis, retry_count,
   closed_at_millis, closure_reason, launch_started_at_millis,
   acknowledgement_deadline_millis, safe_dispatch_generation, acknowledged_at_millis)
VALUES
  ('asg-1', 10, 'alpha', 'task', 1, 1, 200, 'idle', 201, 0, 0, 300, 'retired', 200, 250, 1, 210),
  ('asg-2', 2, 'alpha', 'task', 1, 1, 150, 'blocked', 151, 0, 1, 160, 'lost', NULL, NULL, 0, NULL);
INSERT INTO agent_assignment_resources VALUES
  ('asg-1', 'worktree', '/srv/main/alpha/.forge/worktrees/10', 200, 299),
  ('asg-1', 'pane', 'pane-7', 200, 298);
INSERT INTO assignment_execution_bindings VALUES ('asg-1', '/srv/main/alpha/.forge/worktrees/10');
INSERT INTO assignment_context_bootstrap VALUES ('asg-1');
INSERT INTO assignment_unknown_resource_resolutions VALUES ('asg-2', 170, 'operator', 'gone');
INSERT INTO assignment_authorization_audits VALUES
  (1, 'asg-1', 'cap-1', 205, 'read-context', 10, 'allowed', 'ok', 'corr-1');
INSERT INTO assignment_sessions VALUES ('asg-1', 'session-1', 205, 206);
INSERT INTO assignment_nudges VALUES ('asg-1', 2, 3, 1, 'abc123', NULL);
INSERT INTO assignment_prompt_intents VALUES ('asg-1', 1, 2, 1, 'abc123', 207, 208, 'confirmed');
INSERT INTO retained_work_recoveries VALUES ('asg-1', 10, '{"kind":"clean"}');

-- Checks: record 2 has an Implementation Check assessed twice, the newest
-- invalidated, and a Review Check never assessed. Record 10 has an open attempt.
INSERT INTO record_checks VALUES
  (1, 2, 'Implementation', 'Builds and passes', 0, 1, 1),
  (2, 2, 'Review', 'Reviewed', 1, 1, NULL),
  (3, 10, 'Implementation', 'Builds and passes', 0, 2, 1);
INSERT INTO record_attempts VALUES
  ('att-1', 2, 1, '{"recovery":null}', 1, '{"verdict":"pass"}', '{"ok":true}'),
  ('att-2', 2, 1, '{"recovery":null}', 1, '{"verdict":"fail"}', '{"ok":false}'),
  ('att-3', 10, 3, '{"recovery":null}', 0, NULL, NULL);
INSERT INTO assignment_check_attempts VALUES ('asg-2', 'att-1');
INSERT INTO check_assessments VALUES
  (1, 1, 'pass', 'agent', 'Looks good', 120, 'abc123', 0, 'asg-2', 'att-1', 1, '{"kind":"repository","repository":"example/alpha","commit":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}'),
  (2, 1, 'fail', 'operator', 'Broken', 130, 'def456', 1, NULL, 'att-2', 2, '{"kind":"repository","repository":"example/alpha","commit":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}');
INSERT INTO check_invalidations VALUES (1, 2, 'operator', 'Wrong commit', 140, 'def456', 0, NULL);
INSERT INTO check_activities VALUES (1, 1, 1, NULL), (2, 1, 2, NULL), (3, 1, 2, 1);
INSERT INTO task_retry_counts VALUES (1, 2);

-- Findings in every state: open, resolved, dismissed, reopened and responded.
INSERT INTO record_findings VALUES
  (1, 2, 'major', 1, 1, 1, NULL),
  (2, 2, 'minor', 0, NULL, NULL, NULL),
  (3, 2, 'critical', 1, 1, 2, 2),
  (4, 10, 'minor', 0, NULL, NULL, NULL),
  (5, 2, 'major', 0, NULL, NULL, NULL);
INSERT INTO finding_activities VALUES
  (1, 1, 'raise', 'agent', 'asg-2', NULL, NULL, 'Open finding', 'abc123', 0, 121),
  (2, 2, 'raise', 'operator', NULL, NULL, NULL, 'To resolve', NULL, NULL, 122),
  (3, 2, 'resolve', 'operator', NULL, NULL, NULL, 'Resolved', NULL, NULL, 123),
  (4, 3, 'raise', 'agent', 'asg-2', NULL, NULL, 'To dismiss', NULL, NULL, 124),
  (5, 3, 'dismiss', 'operator', NULL, NULL, NULL, 'Not a problem', NULL, NULL, 125),
  (6, 4, 'raise', 'operator', NULL, NULL, NULL, 'To reopen', NULL, NULL, 126),
  (7, 4, 'resolve', 'operator', NULL, NULL, NULL, 'Fixed', NULL, NULL, 127),
  (8, 4, 'reopen', 'operator', NULL, NULL, NULL, 'Not fixed', NULL, NULL, 128),
  (9, 5, 'raise', 'operator', NULL, NULL, NULL, 'To respond', NULL, NULL, 129),
  (10, 5, 'respond', 'agent', 'asg-2', 'fixed', NULL, 'Done', 'fed789', 1, 130),
  (11, 5, 'amend', 'operator', NULL, NULL, '{"old_severity":"major","new_severity":"minor","old_blocking":false,"new_blocking":false}', 'Amended', NULL, NULL, 131),
  (12, 5, 'note', 'operator', NULL, NULL, NULL, 'A note', NULL, NULL, 132),
  (13, 3, 'assign-verification', 'operator', NULL, NULL, NULL, 'Verify with Review', NULL, NULL, 133);

INSERT INTO record_work VALUES (2, 2, '{"base":"abc"}', '{"head":"def"}');
INSERT INTO record_work_invalidations VALUES (1, 2, 1, 'operator', 'Redo', 141);
INSERT INTO task_progress VALUES (2, 1, 'abc123', 1, 1, NULL);
INSERT INTO task_progress_resets VALUES (1, 2, 'operator', 'Reset', 142);
INSERT INTO dispatch_holds VALUES (10, 'Waiting for the operator');
INSERT INTO task_base_commits VALUES (2, 'abc123');
INSERT INTO task_stacks VALUES
  (2, NULL, '{"kind":"root","destination":{"repository":"example/alpha","remote":"origin","branch":"main"}}', 'abc123', NULL),
  (6, NULL, '{}', NULL, NULL);
INSERT INTO task_unchanged_results VALUES
  (6, '{"evidence":{"kind":"repository","repository":"repo","commit":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"generation":1}');
INSERT INTO project_check_templates VALUES ('alpha', 2, '[{"name":"Implementation"}]');
INSERT INTO project_check_template_changes VALUES
  (1, 'alpha', 1, '[]', 'operator', 'Initial', 90),
  (2, 'alpha', 2, '[{"name":"Implementation"}]', 'operator', 'Add Implementation', 91);

PRAGMA application_id = 1179603527;
PRAGMA user_version = 20;
