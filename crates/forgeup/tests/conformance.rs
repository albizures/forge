//! The fixture Tool follows the Tool Contract: the conformance helper's self-test and the
//! fixture's proof.

mod support;

use std::path::Path;

use forge_tool_contract::conformance::{Conformance, Scenarios, Store};
use support::fixture::{Build, FIXTURE, fixture_build, write_backup, write_store};

/// The fixture's store states, for a build of `schema`.
struct FixtureStore {
    schema: u32,
    /// Whether the build fails its migrations, so an older store sets one up.
    fails_migration: bool,
}

impl Scenarios for FixtureStore {
    fn newer_store(&self, dir: &Path) {
        write_store(dir, self.schema + 1);
        write_backup(dir, 1, self.schema + 1);
    }

    fn newer_store_with_backup(&self, dir: &Path) {
        write_store(dir, self.schema + 2);
        write_backup(dir, 1, self.schema);
        write_backup(dir, 2, self.schema + 1);
    }

    fn failing_migration(&self, dir: &Path) -> bool {
        if self.fails_migration {
            write_store(dir, self.schema - 1);
        }
        self.fails_migration
    }
}

#[test]
fn the_fixture_follows_the_tool_contract() {
    let store = FixtureStore {
        schema: Build::default().schema,
        fails_migration: false,
    };

    Conformance::new(FIXTURE, Store::With(&store))
        .run()
        .expect("forge-fixture follows the Tool Contract");
}

#[test]
fn a_fixture_build_that_fails_its_migrations_follows_the_tool_contract() {
    let build = Build {
        schema: 2,
        fail_migration: true,
        ..Build::default()
    };
    let fixture = fixture_build(&build);
    let store = FixtureStore {
        schema: build.schema,
        fails_migration: true,
    };

    Conformance::new(fixture.path(), Store::With(&store))
        .run()
        .expect("a forge-fixture build failing its migrations follows the Tool Contract");
}
