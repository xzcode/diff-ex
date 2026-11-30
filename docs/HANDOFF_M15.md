# M15 safe-copy synchronization and 0.1.1 candidate

Base 47c753a1a0aa781b1242e1b81b93576edb5af59e (M14 complete and all desktop builds passed).

## Implemented
- SQLite copy sync: native single-use plan from owned disk result, identical same-name table schemas, actual primary key, no ignored columns, ordinary columns and no triggers/FKs involving the relation. Directional insert/update/retain counts, new target snapshot via VACUUM INTO, exact diff-set revalidation, parameterized transaction, output integrity and typed data verification; both originals preserved. No DDL, deletes or server-engine writeback.
- SFTP: select missing regular file in existing directory comparison, preview exact destination and content hash, host-pinned source and destination, stage full verified content locally, publish no-clobber local or remote copy. Revalidate absence, reject symlinks/special paths/missing parents, exclusive staged remote file and no-overwrite rename. Remote server and stable trusted paths required; connection-loss ambiguity and temp remnants possible. Single file, no overwrite/mirror/delete.
- Release checks: semver filtering, fixed HTTPS GitHub API on explicit user action, preview checkbox, manual official release page. No automatic updates. 0.1.1 package version and CI-embedded release tag, candidate v0.1.1-preview.1; old preview tag unchanged.
- Native-owned plan registries clear on close/recompare or app shutdown; credentials are not stored. 14 workspaces, five themes, 12 languages, 533 application-owned messages.

## Verification
Local TypeScript check and 58 frontend unit tests passed. Native CI includes SQLite real database copy preservation and stale-result rejection, actual loopback SFTP upload/download and destination-race/stale-source refusal, semver fixture, existing live database tests and browser smoke. Check actual CI status and release asset API before claiming publication. No user database or server file was modified in validation.

## Remaining
MySQL/MariaDB/PostgreSQL/MongoDB DDL/DML write-back, schema migration, remote bulk/overwrite/mirror operations, transaction-wide cross-host atomicity, signed updater, broader installed native GUI tests and stable-version acceptance. Existing public preview remains available until the new release actually publishes.

Additional acceptance covers reverse-direction SQLite copy with uncheckpointed WAL contents, unchanged unrelated target table, cancellation and trigger/FK refusal; two SFTP connections to distinct directory roots of the isolated daemon. Retained target-only records are verified by a streaming ordered comparison, not one DB connection per retained row. Remote preview displays authenticated endpoint names alongside paths.
