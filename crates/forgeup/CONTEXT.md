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

**Operator**:
The person who runs the **Tools** on a machine and commands them directly, not as an agent. A Tool takes a caller to be the Operator only when the caller says so.
_Avoid_: user, admin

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

**Build**:
One compiled binary of a **Tool**, copied into **Forge Home** by `forgeup install` and never changed after; known by its **Build Key**.
_Avoid_: version, release, Revision

**Build Key**:
The name of a **Build**: `<version>+<commit12>`, with `.dirty-<12 hex of the binary's sha256>` for a build from a dirty tree. Commands take a full key or a prefix of exactly one.
_Avoid_: build id, hash

**Pin**:
The **Build** a **Profile** runs for a **Tool**, recorded as the Profile's stable link `forge-<Tool Name>`; pinning changes it without touching a running daemon. Unpinning a stopped **Instance** deletes the Pin and its **Previous Pin** and keeps the Tool's data, which a later Pin adopts.
_Avoid_: active version, selection

**Previous Pin**:
The **Pin** a **Profile** had before its last change, kept as `forge-<Tool Name>.previous`; it is what **Rollback** goes back to, and a cloned Profile starts without one.
_Avoid_: backup, last version

**Instance**:
One **Tool** running in one **Profile** under the platform's service manager; it can be running, restarting, failed or stopped, and enabled or not.
_Avoid_: service, daemon (for the managed unit), process

**Service Template**:
The one service-manager unit per **Tool** that the **Tool Manager** writes, with an ownership marker naming its **Forge Home**; each **Instance** is that template applied to a **Profile**.
_Avoid_: unit file, service definition

**Foreign**:
Said of a file where the **Tool Manager** would put a **Tool Shim** or **Service Template** but without its ownership marker; it is never overwritten or removed, only reported.
_Avoid_: unmanaged, third-party

### Identity

**Principal**:
Whom an **Identity Token** names: an opaque id that outlasts any one process or Session.
_Avoid_: user, account, identity

**Identity Token**:
A signed statement by an **Issuer** naming one **Principal**, valid for every **Tool**. It grants nothing by itself: each Tool decides what that Principal may do.
_Avoid_: Agent Token, credential, API key

**Issuer**:
A signing key that a **Tool** trusts to name any **Principal**, known by its public key. Each Tool keeps its own list of Issuers.
_Avoid_: authority, signer, CA
