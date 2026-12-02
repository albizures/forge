//! Workspace dispatch configuration tables kept in the schema 20 contract; nothing reads
//! or writes them.
use super::storage_error;
use forge_app::RegistrationError;
use rusqlite::Connection;

pub(super) fn initialize(connection: &Connection) -> Result<(), RegistrationError> {
    let columns = connection
        .prepare("PRAGMA table_info(agent_assignments)")
        .map_err(storage_error)?
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(storage_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(storage_error)?;
    if !columns
        .iter()
        .any(|column| column == "dispatch_workspace_id")
    {
        connection
            .execute_batch("ALTER TABLE agent_assignments ADD COLUMN dispatch_workspace_id TEXT;")
            .map_err(storage_error)?;
    }
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS dispatch_provider_generation (
            singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
            generation INTEGER NOT NULL CHECK(generation >= 0)
         );
         CREATE TABLE IF NOT EXISTS workspace_dispatch_configuration (
            workspace_id TEXT PRIMARY KEY NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            task_profile_type TEXT NOT NULL DEFAULT 'task' CHECK(task_profile_type = 'task'),
            task_profile_revision INTEGER CHECK(task_profile_revision > 0),
            grilling_profile_type TEXT NOT NULL DEFAULT 'grilling' CHECK(grilling_profile_type = 'grilling'),
            grilling_profile_revision INTEGER CHECK(grilling_profile_revision > 0),
            herdr_workspace_id TEXT UNIQUE CHECK(herdr_workspace_id IS NULL OR length(trim(herdr_workspace_id)) > 0),
            verified_generation INTEGER CHECK(verified_generation >= 0),
            FOREIGN KEY(task_profile_type, task_profile_revision) REFERENCES agent_profiles(record_type, revision),
            FOREIGN KEY(grilling_profile_type, grilling_profile_revision) REFERENCES agent_profiles(record_type, revision)
         );
         CREATE TABLE IF NOT EXISTS workspace_profile_preflight_blockers (
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            record_type TEXT NOT NULL CHECK(record_type IN ('task', 'grilling')),
            profile_revision INTEGER NOT NULL CHECK(profile_revision > 0),
            PRIMARY KEY(workspace_id, record_type)
         );
         CREATE TRIGGER IF NOT EXISTS assignment_workspace_binding
         AFTER INSERT ON agent_assignments
         BEGIN UPDATE agent_assignments SET workspace_id = (SELECT workspace_id FROM records WHERE id = NEW.record_id),
           dispatch_workspace_id = (SELECT herdr_workspace_id FROM workspace_dispatch_configuration WHERE workspace_id = (SELECT workspace_id FROM records WHERE id = NEW.record_id))
           WHERE id = NEW.id; END;
         CREATE TRIGGER IF NOT EXISTS assignment_workspace_binding_immutable
         BEFORE UPDATE OF workspace_id, dispatch_workspace_id ON agent_assignments
         WHEN OLD.workspace_id IS NOT NULL
         BEGIN SELECT RAISE(ABORT, 'Assignment Workspace and provider binding are immutable'); END;
         CREATE TRIGGER IF NOT EXISTS dispatch_socket_insert_generation
         AFTER INSERT ON agent_dispatch_configuration WHEN NEW.herdr_socket_path IS NOT NULL
         BEGIN UPDATE dispatch_provider_generation SET generation = generation + 1 WHERE singleton = 1; END;
         CREATE TRIGGER IF NOT EXISTS dispatch_socket_update_generation
         AFTER UPDATE OF herdr_socket_path ON agent_dispatch_configuration
         WHEN OLD.herdr_socket_path IS NOT NEW.herdr_socket_path
         BEGIN UPDATE dispatch_provider_generation SET generation = generation + 1 WHERE singleton = 1; END;"
    ).map_err(storage_error)
}
