//! The Scheme Versions registered on the Board, read from `scheme_versions`. A version never
//! changes once registered, so its parsed definition is cached by `(name, version)`. Which
//! version is current is read from the database every time and never cached.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use forge_records_app::{
    RecordType, RegistrationError,
    scheme::{ProjectCount, RecordTypeDef, SCHEME_NAME, SchemeDefinition, SchemeVersionId},
};
use rusqlite::{Connection, params};

use super::storage_error;

/// Parsed Scheme Versions of one Board, by `(name, version)`.
#[derive(Default)]
pub(crate) struct Schemes {
    parsed: Mutex<HashMap<SchemeVersionId, Arc<SchemeDefinition>>>,
}

impl Schemes {
    /// The definition of a registered Scheme Version.
    pub(crate) fn definition(
        &self,
        connection: &Connection,
        id: &SchemeVersionId,
    ) -> Result<Arc<SchemeDefinition>, RegistrationError> {
        if let Some(definition) = self.parsed()?.get(id) {
            return Ok(Arc::clone(definition));
        }
        let text: String = connection
            .query_row(
                "SELECT definition FROM scheme_versions WHERE name = ?1 AND version = ?2",
                params![id.name, id.version],
                |row| row.get(0),
            )
            .map_err(storage_error)?;
        let definition = Arc::new(SchemeDefinition::from_canonical_json(&text).map_err(
            |error| {
                RegistrationError::new(
                    "storage",
                    format!("stored Scheme Version {id} is not a canonical definition: {error}"),
                )
            },
        )?);
        self.parsed()?.insert(id.clone(), Arc::clone(&definition));
        Ok(definition)
    }

    /// The Current Scheme Version, read now, and its definition.
    pub(crate) fn current(
        &self,
        connection: &Connection,
    ) -> Result<(SchemeVersionId, Arc<SchemeDefinition>), RegistrationError> {
        let version: u32 = connection
            .query_row(
                "SELECT max(version) FROM scheme_versions WHERE name = ?1",
                [SCHEME_NAME],
                |row| row.get(0),
            )
            .map_err(storage_error)?;
        let id = SchemeVersionId {
            name: SCHEME_NAME.into(),
            version,
        };
        let definition = self.definition(connection, &id)?;
        Ok((id, definition))
    }

    /// The type a new Record of `record_type` takes from the Current Scheme Version, which it
    /// pins to.
    ///
    /// # Errors
    ///
    /// `unknown-record-type`, naming the version and its types, when it has no such type.
    pub(crate) fn current_type(
        &self,
        connection: &Connection,
        record_type: &RecordType,
    ) -> Result<(SchemeVersionId, RecordTypeDef), RegistrationError> {
        let (id, definition) = self.current(connection)?;
        let declared = definition
            .record_type(record_type.as_str())
            .cloned()
            .ok_or_else(|| {
                RegistrationError::new(
                    "unknown-record-type",
                    format!(
                        "{id} has no type {record_type}; its types are {}",
                        definition.type_names().collect::<Vec<_>>().join(", ")
                    ),
                )
            })?;
        Ok((id, declared))
    }

    /// Whether any Scheme Version on the Board declares `record_type`.
    pub(crate) fn any_declares(
        &self,
        connection: &Connection,
        record_type: &RecordType,
    ) -> Result<bool, RegistrationError> {
        let versions = connection
            .prepare("SELECT name, version FROM scheme_versions ORDER BY name, version")
            .map_err(storage_error)?
            .query_map([], |row| {
                Ok(SchemeVersionId {
                    name: row.get(0)?,
                    version: row.get(1)?,
                })
            })
            .map_err(storage_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(storage_error)?;
        for id in versions {
            if self
                .definition(connection, &id)?
                .record_type(record_type.as_str())
                .is_some()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn parsed(
        &self,
    ) -> Result<
        std::sync::MutexGuard<'_, HashMap<SchemeVersionId, Arc<SchemeDefinition>>>,
        RegistrationError,
    > {
        self.parsed
            .lock()
            .map_err(|_| RegistrationError::new("storage", "Scheme cache lock is poisoned"))
    }
}

/// Refuses a Project Scope of the wrong size for its type's Project Count.
///
/// # Errors
///
/// `project-count`, naming the type and the deciding version.
pub(crate) fn check_project_count(
    record_type: &RecordType,
    version: &SchemeVersionId,
    declared: &RecordTypeDef,
    projects: usize,
) -> Result<(), RegistrationError> {
    let takes = match declared.projects() {
        ProjectCount::Any => return Ok(()),
        ProjectCount::One if projects == 1 => return Ok(()),
        ProjectCount::AtMostOne if projects <= 1 => return Ok(()),
        ProjectCount::One => "exactly one Project",
        ProjectCount::AtMostOne => "at most one Project",
    };
    Err(RegistrationError::new(
        "project-count",
        format!("a {record_type} on {version} takes {takes}; name it with --project"),
    ))
}

/// Refuses opening a Parent Required type without a parent.
///
/// # Errors
///
/// `parent-required`, naming the type and the deciding version.
pub(crate) fn check_no_parent_needed(
    record_type: &RecordType,
    version: &SchemeVersionId,
    declared: &RecordTypeDef,
) -> Result<(), RegistrationError> {
    if declared.parent_required() {
        return Err(RegistrationError::new(
            "parent-required",
            format!("a {record_type} on {version} opens only with --under"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SqliteStore;
    use forge_records_app::{
        Application, NewTypedRecord, Project, ProjectRepository, Record, RecordListFilter,
        RecordRepository,
        checkout::{Checkout, CheckoutChange},
        checks::{NewCheck, Verdict},
        findings::FindingNote,
        scheme::{Capability, parse},
    };

    /// `default@2`: a Task that takes Checks only and exactly one Project, and new types.
    const DEFAULT_2: &str = r#"
scheme = "default"

[types.generic]

[types.task]
capabilities = ["checks"]
projects = "one"

[types.bug]
capabilities = ["findings"]
ready = "hitl"

[types.note]
ready = "never"

[types.epic]
draft = true
ready = "planning"

[types.step]
parent-required = true

[kinds.child-of]
behaviour = "tree"
pairs = [{ from = "bug", to = "epic" }, { from = "step", to = "epic" }]
"#;

    fn store() -> SqliteStore {
        let store = SqliteStore::in_memory().unwrap();
        store
            .add_project(&Project {
                id: "api".parse().unwrap(),
                remote_url: None,
            })
            .unwrap();
        store
    }

    /// Registers `text` as the next version, as `scheme register` will.
    fn register(store: &SqliteStore, text: &str) {
        let definition = parse(text).unwrap();
        store
            .connection
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO scheme_versions (name, version, registered_at, definition, source)
                 SELECT 'default', max(version) + 1, '2026-12-20T00:00:00.000Z', ?1, ?2
                 FROM scheme_versions WHERE name = 'default'",
                params![definition.to_canonical_json(), text],
            )
            .unwrap();
    }

    fn open(store: &SqliteStore, record_type: &str, projects: &[&str]) -> Record {
        try_open(store, record_type, projects).unwrap()
    }

    fn try_open(
        store: &SqliteStore,
        record_type: &str,
        projects: &[&str],
    ) -> Result<Record, RegistrationError> {
        store.open_typed_record(&NewTypedRecord {
            record_type: RecordType::new(record_type).unwrap(),
            body: "work".into(),
            project_scope: projects.iter().map(|id| id.parse().unwrap()).collect(),
            generated_by_ids: vec![],
        })
    }

    fn check() -> NewCheck {
        NewCheck {
            name: "Review".into(),
            verdict: Verdict::Pass,
            message: "Read it".into(),
            author: None,
        }
    }

    fn finding() -> FindingNote {
        FindingNote {
            message: "Breaks".into(),
            author: None,
        }
    }

    #[test]
    fn a_new_record_pins_to_the_version_current_when_it_opens_and_keeps_its_capabilities() {
        let store = store();
        let before = open(&store, "task", &[]);
        register(&store, DEFAULT_2);
        let after = open(&store, "task", &["api"]);

        assert_eq!(before.scheme.to_string(), "default@1");
        assert_eq!(after.scheme.to_string(), "default@2");
        let reread = store.show_record(before.id).unwrap();
        assert_eq!(reread.scheme.to_string(), "default@1");
        assert!(reread.type_def.has(Capability::Checkout));
        assert!(!after.type_def.has(Capability::Checkout));
        let set = CheckoutChange {
            to: Some(Checkout {
                machine: "m".into(),
                path: "/a".into(),
            }),
            replace: false,
        };
        assert!(store.change_checkout(before.id, &set).unwrap().changed);
        let refused = store.change_checkout(after.id, &set).unwrap_err();
        assert_eq!(refused.code, "capability-not-enabled");
        assert!(
            refused
                .message
                .starts_with("a task on default@2 has no Checkout"),
            "{}",
            refused.message
        );
    }

    #[test]
    fn a_write_to_a_disabled_capability_is_refused_naming_the_type_and_version() {
        let store = store();
        register(&store, DEFAULT_2);
        let bug = open(&store, "bug", &[]);
        let note = open(&store, "note", &[]);

        let refused = store.add_check(bug.id, &check()).unwrap_err();
        assert_eq!(refused.code, "capability-not-enabled");
        assert!(
            refused
                .message
                .starts_with("a bug on default@2 has no Checks"),
            "{}",
            refused.message
        );
        assert!(store.list_checks(bug.id).unwrap().is_empty());
        let raised = store.raise_finding(bug.id, &finding()).unwrap();
        assert_eq!(
            store.raise_finding(note.id, &finding()).unwrap_err().code,
            "capability-not-enabled"
        );
        assert_eq!(
            store.add_check(note.id, &check()).unwrap_err().code,
            "capability-not-enabled"
        );
        store
            .change_finding(
                raised.id,
                forge_records_app::findings::FindingState::Resolved,
                &finding(),
            )
            .unwrap();
    }

    #[test]
    fn opening_reads_the_type_project_count_and_parent_required_of_the_current_version() {
        let store = store();
        assert!(open(&store, "task", &[]).project_scope.is_empty());
        register(&store, DEFAULT_2);

        let refused = try_open(&store, "task", &[]).unwrap_err();
        assert_eq!(refused.code, "project-count");
        assert_eq!(
            refused.message,
            "a task on default@2 takes exactly one Project; name it with --project"
        );
        let refused = try_open(&store, "step", &[]).unwrap_err();
        assert_eq!(refused.code, "parent-required");
        assert_eq!(
            refused.message,
            "a step on default@2 opens only with --under"
        );
        let refused = try_open(&store, "spec", &["api"]).unwrap_err();
        assert_eq!(refused.code, "unknown-record-type");
        assert_eq!(
            refused.message,
            "default@2 has no type spec; its types are bug, epic, generic, note, step, task"
        );
    }

    #[test]
    fn list_by_type_matches_the_name_on_every_version() {
        let store = store();
        let old_task = open(&store, "task", &[]);
        open(&store, "spec", &["api"]);
        register(&store, DEFAULT_2);
        let new_task = open(&store, "task", &["api"]);
        let bug = open(&store, "bug", &[]);
        let listed = |name: &str| {
            store
                .list_records(&RecordListFilter {
                    scope: None,
                    status: None,
                    record_type: Some(RecordType::new(name).unwrap()),
                })
                .map(|records| records.iter().map(|record| record.id).collect::<Vec<_>>())
        };

        assert_eq!(listed("task").unwrap(), [new_task.id, old_task.id]);
        assert_eq!(listed("bug").unwrap(), [bug.id]);
        // No current version declares `wayfinder`, but `default@1` did.
        assert_eq!(listed("wayfinder").unwrap(), Vec::<u64>::new());
        let refused = listed("epics").unwrap_err();
        assert_eq!(refused.code, "unknown-record-type");
        assert_eq!(
            refused.message,
            "no Scheme Version on this Board declares epics"
        );
    }

    #[test]
    fn ready_and_start_read_the_ready_group_and_the_draft_type_of_each_version() {
        let store = store();
        register(&store, DEFAULT_2);
        let epic = open(&store, "epic", &[]);
        let bug = open(&store, "bug", &[]);
        let note = open(&store, "note", &[]);
        // Opening under a parent is ticket 13's; link the pair as `record open --under` will.
        store
            .connection
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO record_relationships (from_id, to_id, kind, behaviour) VALUES (?1, ?2, 'child-of', 'tree')",
                params![bug.id.cast_signed(), epic.id.cast_signed()],
            )
            .unwrap();

        let readiness = store.readiness(bug.id).unwrap();
        let parent = readiness.open_draft_parent.unwrap();
        assert_eq!((parent.id, parent.record_type.as_str()), (epic.id, "epic"));
        let refused = store.start_record(bug.id).unwrap_err();
        assert_eq!(refused.code, "parent-draft-open");
        assert_eq!(
            refused.message,
            format!(
                "epic {} is a Draft type and still Open; start it first",
                epic.id
            )
        );

        let application = Application::new(Box::new(store.clone()));
        let ready = |planning, include_hitl| {
            application
                .ready_records(None, planning, include_hitl, true)
                .unwrap()
                .into_iter()
                .map(|item| item.record.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ready(false, false), Vec::<u64>::new());
        assert_eq!(ready(false, true), [bug.id]);
        assert_eq!(ready(true, false), [epic.id]);
        assert!(!ready(true, true).contains(&note.id));
        store.start_record(epic.id).unwrap();
        store.start_record(bug.id).unwrap();
    }

    #[test]
    fn a_version_is_parsed_once_but_the_current_one_is_read_every_time() {
        let store = store();
        let connection = store.connection.lock().unwrap();
        let schemes = Schemes::default();
        let (first, definition) = schemes.current(&connection).unwrap();
        let (_, again) = schemes.current(&connection).unwrap();
        assert!(Arc::ptr_eq(&definition, &again));
        drop(connection);
        register(&store, DEFAULT_2);
        let connection = store.connection.lock().unwrap();
        let (second, _) = schemes.current(&connection).unwrap();
        assert_eq!((first.version, second.version), (1, 2));
        assert!(Arc::ptr_eq(
            &definition,
            &schemes.definition(&connection, &first).unwrap()
        ));
    }
}
