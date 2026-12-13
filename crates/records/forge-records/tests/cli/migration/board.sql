-- A board of schema 1 with every kind of Record, Project Scope, Relationship, Checkout, note and
-- Update Log entry, in two Workspaces that hold Records and one that is empty. The release that
-- made schema 1 filled it through its CLI, except for what no release could do any more: the gap
-- in the Record ids, the deleted Comment, the forced completion, and the round times. board.json
-- holds what that release then showed of it, with Projects named by their Slugs alone.

INSERT INTO workspaces (id)
    VALUES ('factory');
INSERT INTO workspaces (id)
    VALUES ('personal');
INSERT INTO workspaces (id)
    VALUES ('spare');

INSERT INTO projects (workspace_id, slug, remote_url)
    VALUES ('factory', 'forge', 'git@example.test:forge.git');
INSERT INTO projects (workspace_id, slug)
    VALUES ('factory', 'life-engine');
INSERT INTO projects (workspace_id, slug)
    VALUES ('personal', 'Forge');
INSERT INTO projects (workspace_id, slug, remote_url)
    VALUES ('personal', 'notes', 'git@example.test:forge.git');

INSERT INTO records (id, record_type, workspace_id, body, status)
    VALUES (1, 'initiative', 'factory', 'Initiative of two Projects', 'open');
INSERT INTO records (id, record_type, workspace_id, body, status)
    VALUES (2, 'wayfinder', 'factory', 'Wayfinder', 'open');
INSERT INTO records (id, record_type, workspace_id, body, status, completion_resolution)
    VALUES (3, 'grilling', 'factory', 'Which way?', 'done', 'This way');
INSERT INTO records (id, record_type, workspace_id, body, status)
    VALUES (4, 'task', 'factory', 'Explore', 'open');
INSERT INTO records (id, record_type, workspace_id, body, status)
    VALUES (5, 'spec', 'factory', '# Spec

A Body of "several" lines, it''s said: naïve — ✓', 'in_progress');
INSERT INTO records (id, record_type, workspace_id, body, status, completion_resolution, checkout_machine, checkout_path)
    VALUES (6, 'task', 'factory', 'First step', 'done', 'Built', 'box', '/work/two');
INSERT INTO records (id, record_type, workspace_id, body, status)
    VALUES (7, 'task', 'factory', 'Second step, longer', 'open');
INSERT INTO records (id, record_type, workspace_id, body, status)
    VALUES (8, 'task', 'factory', 'Projectless research', 'open');
INSERT INTO records (id, record_type, workspace_id, body, status)
    VALUES (41, 'generic', 'personal', 'Generic parent', 'open');
INSERT INTO records (id, record_type, workspace_id, body, status)
    VALUES (42, 'generic', 'personal', 'Generic child', 'open');
INSERT INTO records (id, record_type, workspace_id, body, status, completion_resolution)
    VALUES (43, 'generic', 'personal', 'Projectless generic', 'done', 'Obsolete');
INSERT INTO records (id, record_type, workspace_id, body, status)
    VALUES (44, 'task', 'personal', 'Standalone', 'in_progress');

INSERT INTO record_projects (record_id, workspace_id, project_slug)
    VALUES (1, 'factory', 'forge');
INSERT INTO record_projects (record_id, workspace_id, project_slug)
    VALUES (1, 'factory', 'life-engine');
INSERT INTO record_projects (record_id, workspace_id, project_slug)
    VALUES (2, 'factory', 'forge');
INSERT INTO record_projects (record_id, workspace_id, project_slug)
    VALUES (2, 'factory', 'life-engine');
INSERT INTO record_projects (record_id, workspace_id, project_slug)
    VALUES (3, 'factory', 'forge');
INSERT INTO record_projects (record_id, workspace_id, project_slug)
    VALUES (4, 'factory', 'life-engine');
INSERT INTO record_projects (record_id, workspace_id, project_slug)
    VALUES (5, 'factory', 'forge');
INSERT INTO record_projects (record_id, workspace_id, project_slug)
    VALUES (6, 'factory', 'forge');
INSERT INTO record_projects (record_id, workspace_id, project_slug)
    VALUES (7, 'factory', 'forge');
INSERT INTO record_projects (record_id, workspace_id, project_slug)
    VALUES (41, 'personal', 'Forge');
INSERT INTO record_projects (record_id, workspace_id, project_slug)
    VALUES (41, 'personal', 'notes');
INSERT INTO record_projects (record_id, workspace_id, project_slug)
    VALUES (42, 'personal', 'Forge');
INSERT INTO record_projects (record_id, workspace_id, project_slug)
    VALUES (42, 'personal', 'notes');
INSERT INTO record_projects (record_id, workspace_id, project_slug)
    VALUES (44, 'personal', 'notes');

INSERT INTO record_relationships (from_id, to_id, kind)
    VALUES (2, 1, 'initiative');
INSERT INTO record_relationships (from_id, to_id, parent_id, child_id, kind)
    VALUES (3, 2, 2, 3, 'parent-child');
INSERT INTO record_relationships (from_id, to_id, parent_id, child_id, kind)
    VALUES (4, 2, 2, 4, 'parent-child');
INSERT INTO record_relationships (from_id, to_id, kind)
    VALUES (5, 1, 'initiative');
INSERT INTO record_relationships (from_id, to_id, kind)
    VALUES (5, 2, 'generated-by');
INSERT INTO record_relationships (from_id, to_id, kind)
    VALUES (6, 3, 'waits-for');
INSERT INTO record_relationships (from_id, to_id, parent_id, child_id, kind)
    VALUES (6, 5, 5, 6, 'parent-child');
INSERT INTO record_relationships (from_id, to_id, parent_id, child_id, kind)
    VALUES (7, 5, 5, 7, 'parent-child');
INSERT INTO record_relationships (from_id, to_id, kind)
    VALUES (7, 6, 'waits-for');
INSERT INTO record_relationships (from_id, to_id, parent_id, child_id, kind)
    VALUES (42, 41, 41, 42, 'parent-child');

INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (1, 1, 1700000001000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (2, 2, 1700000002000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (3, 2, 1700000003000, 'relationship-added', 1, 'initiative');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (4, 1, 1700000004000, 'relationship-added', 2, 'initiative');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (5, 3, 1700000005000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (6, 3, 1700000006000, 'relationship-added', 2, 'parent-child');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (7, 2, 1700000007000, 'relationship-added', 3, 'parent-child');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (8, 4, 1700000008000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (9, 4, 1700000009000, 'relationship-added', 2, 'parent-child');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (10, 2, 1700000010000, 'relationship-added', 4, 'parent-child');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (11, 5, 1700000011000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (12, 5, 1700000012000, 'relationship-added', 2, 'generated-by');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (13, 2, 1700000013000, 'relationship-added', 5, 'generated-by');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (14, 5, 1700000014000, 'relationship-added', 1, 'initiative');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (15, 1, 1700000015000, 'relationship-added', 5, 'initiative');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (16, 6, 1700000016000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (17, 6, 1700000017000, 'relationship-added', 5, 'parent-child');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (18, 5, 1700000018000, 'relationship-added', 6, 'parent-child');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (19, 7, 1700000019000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (20, 7, 1700000020000, 'relationship-added', 5, 'parent-child');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (21, 5, 1700000021000, 'relationship-added', 7, 'parent-child');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (22, 7, 1700000022000, 'relationship-added', 6, 'waits-for');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (23, 6, 1700000023000, 'relationship-added', 7, 'waits-for');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (24, 6, 1700000024000, 'relationship-added', 3, 'waits-for');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (25, 3, 1700000025000, 'relationship-added', 6, 'waits-for');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_status, to_status)
    VALUES (26, 3, 1700000026000, 'status-transition', 'open', 'done');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_status, to_status)
    VALUES (27, 5, 1700000027000, 'status-transition', 'open', 'in_progress');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_status, to_status)
    VALUES (28, 6, 1700000028000, 'status-transition', 'open', 'in_progress');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, to_machine, to_path)
    VALUES (29, 6, 1700000029000, 'checkout', 'al', '/work/one');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_machine, from_path, to_machine, to_path)
    VALUES (30, 6, 1700000030000, 'checkout', 'al', '/work/one', 'box', '/work/two');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, comment_id)
    VALUES (31, 6, 1700000031000, 'comment-added', 1);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, comment_id)
    VALUES (32, 6, 1700000032000, 'comment-added', 2);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, check_id)
    VALUES (33, 6, 1700000033000, 'check-added', 1);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, check_id)
    VALUES (34, 6, 1700000034000, 'check-added', 2);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, check_id)
    VALUES (35, 6, 1700000035000, 'check-added', 3);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, check_id)
    VALUES (36, 6, 1700000036000, 'check-deleted', 3);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, finding_id)
    VALUES (37, 6, 1700000037000, 'finding-raised', 1);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, finding_id)
    VALUES (38, 6, 1700000038000, 'finding-raised', 2);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, finding_id)
    VALUES (39, 6, 1700000039000, 'finding-resolved', 1);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, finding_id)
    VALUES (40, 6, 1700000040000, 'finding-reopened', 1);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, finding_id)
    VALUES (41, 6, 1700000041000, 'finding-resolved', 2);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_status, to_status)
    VALUES (42, 6, 1700000042000, 'status-transition', 'in_progress', 'done');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (43, 7, 1700000043000, 'body-edited');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, to_machine, to_path)
    VALUES (44, 7, 1700000044000, 'checkout', 'al', '/work/one');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_machine, from_path)
    VALUES (45, 7, 1700000045000, 'checkout', 'al', '/work/one');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (46, 8, 1700000046000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_status, to_status)
    VALUES (47, 8, 1700000047000, 'status-transition', 'open', 'done');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_status, to_status, message, previous_resolution)
    VALUES (48, 8, 1700000048000, 'reopened', 'done', 'open', 'Answer was wrong', 'Early answer');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (49, 7, 1700000049000, 'relationship-added', 8, 'generated-by');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (50, 8, 1700000050000, 'relationship-added', 7, 'generated-by');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (51, 7, 1700000051000, 'relationship-removed', 8, 'generated-by');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (52, 8, 1700000052000, 'relationship-removed', 7, 'generated-by');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (53, 41, 1700000053000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (54, 42, 1700000054000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (55, 42, 1700000055000, 'relationship-added', 41, 'parent-child');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (56, 41, 1700000056000, 'relationship-added', 42, 'parent-child');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (57, 43, 1700000057000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (58, 44, 1700000058000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_status, to_status)
    VALUES (59, 44, 1700000059000, 'status-transition', 'open', 'in_progress');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, comment_id)
    VALUES (60, 44, 1700000060000, 'comment-added', 3);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_status, to_status)
    VALUES (61, 43, 1700000061000, 'status-transition', 'open', 'in_progress');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_status, to_status)
    VALUES (62, 43, 1700000062000, 'status-transition', 'in_progress', 'done');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, comment_id)
    VALUES (63, 44, 1700000063000, 'comment-deleted', 3);

INSERT INTO forced_completions (record_id, update_id, actor, resolution, bypassed_gates_json)
    VALUES (43, 62, 'operator', 'Obsolete', '[{"code":"children-not-done","message":"a child is not Done"}]');

INSERT INTO record_comments (id, record_id, created_at_millis, author, body)
    VALUES (1, 6, 1700000101000, 'operator', 'Reproduced');
INSERT INTO record_comments (id, record_id, created_at_millis, body)
    VALUES (2, 6, 1700000102000, 'No author');

INSERT INTO checks (id, record_id, name, verdict, message, author, created_at_millis)
    VALUES (1, 6, 'Review', 'fail', 'Breaks', 'reviewer', 1700000201000);
INSERT INTO checks (id, record_id, name, verdict, message, created_at_millis)
    VALUES (2, 6, 'review', 'pass', 'Fixed', 1700000202000);
-- A deleted Check's id is never used again.
INSERT INTO checks VALUES (3, 6, 'Tests', 'pass', 'Added by mistake', NULL, 1700000203000);
DELETE FROM checks WHERE id = 3;

INSERT INTO findings (id, record_id, state)
    VALUES (1, 6, 'open');
INSERT INTO findings (id, record_id, state)
    VALUES (2, 6, 'resolved');

INSERT INTO finding_activities (id, finding_id, action, message, author, created_at_millis)
    VALUES (1, 1, 'raise', 'Empty input', 'reviewer', 1700000301000);
INSERT INTO finding_activities (id, finding_id, action, message, created_at_millis)
    VALUES (2, 2, 'raise', 'Slow', 1700000302000);
INSERT INTO finding_activities (id, finding_id, action, message, author, created_at_millis)
    VALUES (3, 1, 'resolve', 'Handled', 'coder', 1700000303000);
INSERT INTO finding_activities (id, finding_id, action, message, created_at_millis)
    VALUES (4, 1, 'reopen', 'Not for blanks', 1700000304000);
INSERT INTO finding_activities (id, finding_id, action, message, created_at_millis)
    VALUES (5, 2, 'resolve', 'Fast now', 1700000305000);
