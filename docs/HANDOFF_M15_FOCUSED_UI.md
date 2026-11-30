# M15 focused workspace and scope correction

Base: M14 master 47c753a1a0aa781b1242e1b81b93576edb5af59e. The previous database/SFTP synchronization candidate 02343b017cb1aa1956d6b3e0d62ea27912d97480 is intentionally superseded, not merged as product functionality.

- Database and SSH/SFTP remain read-only comparison workspaces; no SQLite write-back/copy-sync plans, remote copy plans, sync IPC, or their UI/locale entries from the withdrawn candidate.
- Keep the established fourteen workspaces, local folder difference sync and explicit local merge, five themes and twelve languages.
- Compact overview with prominent new comparison and example actions, four-to-two-column cards, independently scrollable sidebar navigation and stable saved-session area, clearer active tabs and restrained shared toolbar styling.
- Release-branch builds are verification only; explicit version tags publish releases.
- Do not add more unrelated functions. Focus on usability and stability.
- CI and native visual acceptance remain required; no claim of a published new version until verified.
