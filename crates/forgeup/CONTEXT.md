# Forgeup

The Forgeup context covers Forge as a family of independent Tools and how they are installed, run and isolated together. It owns the family-wide terms every Tool context refers to.

## Language

**Forge**:
The family of independent **Tools** and the **Tool Manager** that manages them; never a single Tool.
_Avoid_: Forge Runtime, the forge CLI

**Tool**:
One independent, single-purpose member of **Forge** with its own command-line interface, daemon, store and migrations, usable without the **Tool Manager**. Tools never call one another or share data.
_Avoid_: component, service, plugin, product

**Tool Name**:
The short name a **Tool** is known by, such as `broker`; its program is `forge-<Tool Name>`.
_Avoid_: binary name, tool id

**Tool Manager**:
The optional `forgeup` program that installs **Tools**, runs them and keeps them in **Profiles**; it is not a **Tool** and never migrates a Tool's data.
_Avoid_: launcher, version manager, forge CLI

**Tool Contract**:
The versioned interface every **Tool** provides so the **Tool Manager** can identify, start, stop and check it.
_Avoid_: Management Protocol, daemon API

**Profile**:
A named, isolated home holding a pinned version of each **Tool** it contains and that Tool's data, created empty or cloned from another Profile. A Profile may contain any subset of Tools.
_Avoid_: environment, revision state, sandbox

**Default Profile**:
The **Profile** used when none is selected; it always exists.
_Avoid_: active revision, main profile

**Forge Home**:
The root directory under which every **Profile** lives.
_Avoid_: forgeup home, data dir

**Rollback**:
Re-pinning the version of a **Tool** a **Profile** pinned before, after that version restores the Tool's store to the last state it can open; later writes leave the live store.
_Avoid_: downgrade, revert

**Tool Shim**:
The `forge-<Tool Name>` command the **Tool Manager** puts on PATH; it runs the version of that **Tool** pinned in the selected **Profile**, pointed at that Profile's directory.
_Avoid_: proxy, wrapper
