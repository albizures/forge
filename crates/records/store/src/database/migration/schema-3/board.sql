-- A board of schema 3 with every Record Type and Relationship Kind of `default@1`, two later Scheme
-- Versions with Records of their own types, and every kind of note and Update Log entry. The release
-- that made schema 3 filled it through its CLI, except for what no release could do any more: the
-- forced completion. Times and folders were then made regular. `default@1` itself is not here, as
-- every new database has it already.
INSERT INTO projects (id, remote_url)
    VALUES ('api', 'git@example.test:api.git');
INSERT INTO projects (id)
    VALUES ('web');
INSERT INTO projects (id)
    VALUES ('unused');

INSERT INTO scheme_versions (name, version, registered_at, definition, source)
    VALUES ('default', 2, '2026-12-02T00:00:00.000Z', '{
  "scheme": "default",
  "types": {
    "bug": {
      "capabilities": [
        "findings",
        "checkout"
      ],
      "projects": "one",
      "ready": "hitl",
      "draft": false,
      "parent-required": false
    },
    "epic": {
      "capabilities": [
        "checks"
      ],
      "projects": "any",
      "ready": "planning",
      "draft": false,
      "parent-required": false
    },
    "generic": {
      "capabilities": [
        "checks",
        "findings"
      ],
      "projects": "any",
      "ready": "never",
      "draft": false,
      "parent-required": false
    }
  },
  "kinds": {
    "child-of": {
      "behaviour": "tree",
      "pairs": [
        {
          "from": "bug",
          "to": "epic",
          "relink": false
        }
      ]
    },
    "fixes": {
      "behaviour": "group",
      "pairs": [
        {
          "from": "bug",
          "to": "epic"
        }
      ]
    },
    "waits-for": {
      "behaviour": "prerequisite",
      "pairs": [
        {
          "from": "bug",
          "to": "bug",
          "scope": "within"
        }
      ]
    }
  }
}
', 'scheme = "default"

[types.generic]
capabilities = ["checks", "findings"]
ready = "never"

[types.bug]
capabilities = ["findings", "checkout"]
projects = "one"
ready = "hitl"

[types.epic]
capabilities = ["checks"]
ready = "planning"

[kinds.child-of]
behaviour = "tree"
pairs = [{ from = "bug", to = "epic" }]

[kinds.waits-for]
behaviour = "prerequisite"
pairs = [{ from = "bug", to = "bug", scope = "within" }]

[kinds.fixes]
behaviour = "group"
pairs = [{ from = "bug", to = "epic" }]
');
INSERT INTO scheme_versions (name, version, registered_at, definition, source)
    VALUES ('default', 3, '2026-12-03T00:00:00.000Z', '{
  "scheme": "default",
  "types": {
    "bug": {
      "capabilities": [
        "findings",
        "checkout"
      ],
      "projects": "one",
      "ready": "work",
      "draft": false,
      "parent-required": false
    },
    "epic": {
      "capabilities": [
        "checks"
      ],
      "projects": "any",
      "ready": "planning",
      "draft": false,
      "parent-required": false
    },
    "generic": {
      "capabilities": [
        "checks",
        "findings"
      ],
      "projects": "any",
      "ready": "never",
      "draft": false,
      "parent-required": false
    }
  },
  "kinds": {
    "child-of": {
      "behaviour": "tree",
      "pairs": [
        {
          "from": "bug",
          "to": "epic",
          "relink": false
        }
      ]
    },
    "fixes": {
      "behaviour": "group",
      "pairs": [
        {
          "from": "bug",
          "to": "epic"
        }
      ]
    },
    "waits-for": {
      "behaviour": "prerequisite",
      "pairs": [
        {
          "from": "bug",
          "to": "bug",
          "scope": "within"
        }
      ]
    }
  }
}
', 'scheme = "default"

[types.generic]
capabilities = ["checks", "findings"]
ready = "never"

[types.bug]
capabilities = ["findings", "checkout"]
projects = "one"
ready = "work"

[types.epic]
capabilities = ["checks"]
ready = "planning"

[kinds.child-of]
behaviour = "tree"
pairs = [{ from = "bug", to = "epic" }]

[kinds.waits-for]
behaviour = "prerequisite"
pairs = [{ from = "bug", to = "bug", scope = "within" }]

[kinds.fixes]
behaviour = "group"
pairs = [{ from = "bug", to = "epic" }]
');

INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status)
    VALUES (1, 'initiative', 'default', 1, 'Grow', 'open');
INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status)
    VALUES (2, 'spec', 'default', 1, 'Sign in', 'in_progress');
INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status, completion_resolution, checkout_machine, checkout_path)
    VALUES (3, 'task', 'default', 1, 'Build it

It''s "quoted" — ünïcode', 'done', 'Shipped', 'box', '/work/two');
INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status)
    VALUES (4, 'wayfinder', 'default', 1, 'Find the way', 'open');
INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status)
    VALUES (5, 'grilling', 'default', 1, 'Which one?', 'open');
INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status)
    VALUES (6, 'task', 'default', 1, 'Waits', 'open');
INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status)
    VALUES (7, 'generic', 'default', 1, 'Loose, edited', 'open');
INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status)
    VALUES (8, 'generic', 'default', 1, 'Child', 'open');
INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status)
    VALUES (9, 'epic', 'default', 2, 'Bugs', 'open');
INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status)
    VALUES (10, 'bug', 'default', 2, 'Crash', 'open');
INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status)
    VALUES (11, 'generic', 'default', 2, 'Generic on 2', 'open');
INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status)
    VALUES (12, 'bug', 'default', 3, 'Hang', 'open');
INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status)
    VALUES (13, 'bug', 'default', 3, 'Freeze', 'open');

INSERT INTO record_projects (record_id, project_id)
    VALUES (2, 'api');
INSERT INTO record_projects (record_id, project_id)
    VALUES (3, 'api');
INSERT INTO record_projects (record_id, project_id)
    VALUES (4, 'api');
INSERT INTO record_projects (record_id, project_id)
    VALUES (4, 'web');
INSERT INTO record_projects (record_id, project_id)
    VALUES (5, 'api');
INSERT INTO record_projects (record_id, project_id)
    VALUES (5, 'web');
INSERT INTO record_projects (record_id, project_id)
    VALUES (6, 'web');
INSERT INTO record_projects (record_id, project_id)
    VALUES (9, 'api');
INSERT INTO record_projects (record_id, project_id)
    VALUES (9, 'web');
INSERT INTO record_projects (record_id, project_id)
    VALUES (10, 'web');
INSERT INTO record_projects (record_id, project_id)
    VALUES (11, 'web');
INSERT INTO record_projects (record_id, project_id)
    VALUES (12, 'web');
INSERT INTO record_projects (record_id, project_id)
    VALUES (13, 'web');

INSERT INTO record_relationships (from_id, to_id, kind, behaviour)
    VALUES (2, 1, 'part-of', 'group');
INSERT INTO record_relationships (from_id, to_id, kind, behaviour)
    VALUES (3, 2, 'child-of', 'tree');
INSERT INTO record_relationships (from_id, to_id, kind, behaviour)
    VALUES (4, 1, 'part-of', 'group');
INSERT INTO record_relationships (from_id, to_id, kind, behaviour)
    VALUES (5, 4, 'child-of', 'tree');
INSERT INTO record_relationships (from_id, to_id, kind, behaviour)
    VALUES (6, 4, 'child-of', 'tree');
INSERT INTO record_relationships (from_id, to_id, kind, behaviour)
    VALUES (6, 5, 'waits-for', 'prerequisite');
INSERT INTO record_relationships (from_id, to_id, kind, behaviour)
    VALUES (8, 7, 'child-of', 'tree');
INSERT INTO record_relationships (from_id, to_id, kind, behaviour)
    VALUES (8, 5, 'generated-by', 'origin');
INSERT INTO record_relationships (from_id, to_id, kind, behaviour)
    VALUES (10, 9, 'child-of', 'tree');
INSERT INTO record_relationships (from_id, to_id, kind, behaviour)
    VALUES (10, 9, 'fixes', 'group');
INSERT INTO record_relationships (from_id, to_id, kind, behaviour)
    VALUES (13, 12, 'waits-for', 'prerequisite');

INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (1, 1, 1700000001000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (2, 2, 1700000002000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (3, 2, 1700000003000, 'relationship-added', 1, 'part-of');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (4, 1, 1700000004000, 'relationship-added', 2, 'part-of');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (5, 3, 1700000005000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (6, 3, 1700000006000, 'relationship-added', 2, 'child-of');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (7, 2, 1700000007000, 'relationship-added', 3, 'child-of');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (8, 4, 1700000008000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (9, 4, 1700000009000, 'relationship-added', 1, 'part-of');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (10, 1, 1700000010000, 'relationship-added', 4, 'part-of');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (11, 5, 1700000011000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (12, 5, 1700000012000, 'relationship-added', 4, 'child-of');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (13, 4, 1700000013000, 'relationship-added', 5, 'child-of');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (14, 6, 1700000014000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (15, 6, 1700000015000, 'relationship-added', 4, 'child-of');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (16, 4, 1700000016000, 'relationship-added', 6, 'child-of');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (17, 6, 1700000017000, 'relationship-added', 5, 'waits-for');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (18, 5, 1700000018000, 'relationship-added', 6, 'waits-for');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (19, 7, 1700000019000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (20, 8, 1700000020000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (21, 8, 1700000021000, 'relationship-added', 7, 'child-of');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (22, 7, 1700000022000, 'relationship-added', 8, 'child-of');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (23, 7, 1700000023000, 'relationship-added', 5, 'generated-by');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (24, 5, 1700000024000, 'relationship-added', 7, 'generated-by');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (25, 8, 1700000025000, 'relationship-added', 5, 'generated-by');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (26, 5, 1700000026000, 'relationship-added', 8, 'generated-by');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (27, 7, 1700000027000, 'body-edited');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_status, to_status)
    VALUES (28, 2, 1700000028000, 'status-transition', 'open', 'in_progress');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_status, to_status)
    VALUES (29, 3, 1700000029000, 'status-transition', 'open', 'in_progress');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, to_machine, to_path)
    VALUES (30, 3, 1700000030000, 'checkout', 'box', '/work/one');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_machine, from_path, to_machine, to_path)
    VALUES (31, 3, 1700000031000, 'checkout', 'box', '/work/one', 'box', '/work/two');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, comment_id)
    VALUES (32, 3, 1700000032000, 'comment-added', 1);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, comment_id)
    VALUES (33, 3, 1700000033000, 'comment-added', 2);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, comment_id)
    VALUES (34, 3, 1700000034000, 'comment-added', 3);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, comment_id)
    VALUES (35, 3, 1700000035000, 'comment-deleted', 3);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, check_id)
    VALUES (36, 3, 1700000036000, 'check-added', 1);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, check_id)
    VALUES (37, 3, 1700000037000, 'check-added', 2);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, check_id)
    VALUES (38, 3, 1700000038000, 'check-added', 3);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, check_id)
    VALUES (39, 3, 1700000039000, 'check-deleted', 3);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, finding_id)
    VALUES (40, 3, 1700000040000, 'finding-raised', 1);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, finding_id)
    VALUES (41, 3, 1700000041000, 'finding-raised', 2);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, finding_id)
    VALUES (42, 3, 1700000042000, 'finding-resolved', 1);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, finding_id)
    VALUES (43, 3, 1700000043000, 'finding-reopened', 1);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, finding_id)
    VALUES (44, 3, 1700000044000, 'finding-resolved', 2);
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_status, to_status)
    VALUES (45, 3, 1700000045000, 'status-transition', 'in_progress', 'done');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (46, 7, 1700000046000, 'relationship-removed', 5, 'generated-by');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (47, 5, 1700000047000, 'relationship-removed', 7, 'generated-by');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_status, to_status)
    VALUES (48, 5, 1700000048000, 'status-transition', 'open', 'done');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_status, to_status, message, previous_resolution)
    VALUES (49, 5, 1700000049000, 'reopened', 'done', 'open', 'Answer was wrong', 'Early answer');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (50, 9, 1700000050000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (51, 10, 1700000051000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (52, 10, 1700000052000, 'relationship-added', 9, 'child-of');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (53, 9, 1700000053000, 'relationship-added', 10, 'child-of');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (54, 10, 1700000054000, 'relationship-added', 9, 'fixes');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (55, 9, 1700000055000, 'relationship-added', 10, 'fixes');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (56, 11, 1700000056000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (57, 12, 1700000057000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind)
    VALUES (58, 13, 1700000058000, 'created');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (59, 13, 1700000059000, 'relationship-added', 12, 'waits-for');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id, relationship_kind)
    VALUES (60, 12, 1700000060000, 'relationship-added', 13, 'waits-for');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, to_machine, to_path)
    VALUES (61, 13, 1700000061000, 'checkout', 'box', '/work/one');
INSERT INTO record_updates (id, record_id, created_at_millis, kind, from_machine, from_path)
    VALUES (62, 13, 1700000062000, 'checkout', 'box', '/work/one');

INSERT INTO forced_completions (record_id, update_id, actor, resolution, bypassed_gates_json)
    SELECT 3, id, 'operator', 'Shipped', '[{"code":"checks-not-passed","message":"no Check"}]'
    FROM record_updates WHERE record_id = 3 AND to_status = 'done';

INSERT INTO record_comments (id, record_id, created_at_millis, author, body)
    VALUES (1, 3, 1700000101000, 'ann', 'By someone');
INSERT INTO record_comments (id, record_id, created_at_millis, body)
    VALUES (2, 3, 1700000102000, 'By nobody');

INSERT INTO checks (id, record_id, name, verdict, message, author, created_at_millis)
    VALUES (1, 3, 'Review', 'fail', 'Breaks', 'ann', 1700000201000);
INSERT INTO checks (id, record_id, name, verdict, message, created_at_millis)
    VALUES (2, 3, 'review', 'pass', 'Fixed', 1700000202000);
-- A deleted Check's id is never used again.
INSERT INTO checks VALUES (3, 3, 'Tests', 'pass', 'Mistake', NULL, 1700000203000);
DELETE FROM checks WHERE id = 3;

INSERT INTO findings (id, record_id, state)
    VALUES (1, 3, 'open');
INSERT INTO findings (id, record_id, state)
    VALUES (2, 3, 'resolved');

INSERT INTO finding_activities (id, finding_id, action, message, author, created_at_millis)
    VALUES (1, 1, 'raise', 'Empty input', 'ann', 1700000301000);
INSERT INTO finding_activities (id, finding_id, action, message, created_at_millis)
    VALUES (2, 2, 'raise', 'Slow', 1700000302000);
INSERT INTO finding_activities (id, finding_id, action, message, created_at_millis)
    VALUES (3, 1, 'resolve', 'Handled', 1700000303000);
INSERT INTO finding_activities (id, finding_id, action, message, created_at_millis)
    VALUES (4, 1, 'reopen', 'Not for blanks', 1700000304000);
INSERT INTO finding_activities (id, finding_id, action, message, created_at_millis)
    VALUES (5, 2, 'resolve', 'Fast now', 1700000305000);
