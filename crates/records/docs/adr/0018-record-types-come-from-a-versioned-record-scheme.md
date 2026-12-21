# Record Types come from a versioned Record Scheme

- **Status:** Accepted
- **Date:** 2026-12-20
- **Amends:** [ADR-003](0003-record-dependencies.md): "Waits-For is the only prerequisite kind" becomes "a Scheme Version has at most one prerequisite Kind; the Built-in Scheme names it `waits-for`".

Records had six fixed Record Types and four fixed Relationship Kinds. They were written into a Rust enum, SQL CHECKs, typed CLI commands and typed RPC methods. Every new type meant changing all of them. Configurable types had been deferred but never analysed. An earlier attempt to put behaviour in configuration had been too expensive.

A Board's types now come from its **Record Scheme**. The Scheme holds structure and Rust holds behaviour. A Scheme declares Record Types, turns on **Capabilities** (Checks, Findings, Checkout) and closed settings for each type (Project Count, Ready Group, Draft, Parent Required), and names **Relationship Kinds**. Each Kind is built on one of four fixed **Relationship Behaviours** (`tree`, `prerequisite`, `group`, `origin`) and lists the type pairs it may join. The Scheme only chooses from what Rust offers. It never expresses conditions or rules. A need for them is a need for a new Behaviour or setting in Rust.

A Scheme is registered in immutable, numbered **Scheme Versions** (`name@N`), stored in the database:

- **The stored definition is authoritative.** Registration validates the Scheme file and stores its canonical form, with every default written out. The file is never reread and its text is never reparsed, so a later parser cannot change what a registered version means. Unknown keys are refused. The original text is kept only for display.
- **Forge numbers the versions.** A file identical in canonical form to the Current Scheme Version is refused. Registering an older version's file again gives it a new number.
- **The Built-in Scheme is `default`, and `default@1` holds today's six types.** It is frozen: Forge never registers a version on a Board, and only the user does. In v1 a Board has one Scheme name, `default`, and each user registration becomes its next version.
- **Versions are never retired, withdrawn or deleted.** A mistake is fixed by registering the next version.

Every Record is pinned to one Scheme Version when it opens and is never re-pinned:

- **New Records pin to the Current Scheme Version.** The one exception is a child opened under a Record whose type or link the current version no longer allows: it pins to its parent's version.
- **A Record's Capabilities come from its own version.**
- **The later version judges a link across versions.** A new link between Records on different versions is allowed only if the later of the two versions declares the Kind for both types.
- **A Kind name keeps its Behaviour on a Board forever,** and a type name is the same Record Type in every version.
- **The Scheme name is stored on every Record,** although v1 has only `default`. That way, Schemes chosen per Project can come later without converting Records.

## Considered Options

- **A full engine, with conditions and rules in configuration**: rejected. It is the direction that made the earlier attempt too expensive. Behaviour stays in Rust.
- **One live definition, changed in place and migrating Records at change time** (Jira, Taiga): rejected. Changes destroy or rewrite data, and every change needs a migration wizard. Immutable versions with pinning need neither.
- **Hiding retired types instead of versioning** (GitHub, YouTrack): rejected. It cannot change a type's Capabilities or allowed links without changing them for existing Records.
- **Reparsing the stored file text at every start**: rejected. A parser change would quietly change registered versions.
- **Normalised tables for types, Kinds and pairs**: rejected. They need more schema to migrate, and no SQL rule needs them.
- **Allowing a link across versions if either version allows it**: rejected. A rule a later version removed would stay usable forever through old Records.
- **Re-pinning Records to a newer version**: deferred. Versions are cheap and Records are short-lived. It can be added later without breaking anything.
- **Profiles as the way to get different types**: rejected. A Profile switches every Forge Tool and is chosen by hand.
- **Several prerequisite Kinds per version**: rejected. `ready` and `start` would have to choose between prerequisite meanings, which ADR-003 avoided.

## Consequences

- Typed commands and typed RPC methods give way to one generic open, `record open --type`. Error words stop naming fixed types and name the deciding Scheme Version instead.
- Every Board migrates once (`to-schema-3`). Every Record is pinned to `default@1`, and the CHECKs on type, Kind and Task-only Checkout are dropped. The stored `parent-child` Kind becomes `child-of`, and `initiative` becomes `part-of`.
- Under `default@1`, three rules loosen: a Generic child's scope may be any subset of its parent's, a Generic may open under a Generic or a Task, and a Generic may be detached from a Task. A Done Record never gains a child on any `tree` Kind, which closes a gap under Wayfinders and Generics.
- Skills that assume `spec` and `task` keep working on every version that still declares those type names. Skills for custom types are the user's to write.
- Old Scheme Versions accumulate on a Board. That is cheap, and they stay readable through `scheme list` and `scheme show`.
