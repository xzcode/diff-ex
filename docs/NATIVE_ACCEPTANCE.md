# Installed application acceptance

The existing release workflow tests Linux DEB installation. This independent diagnostic workflow consumes already-built Windows NSIS and macOS application ZIP artifacts so a packaging change does not require another compiler build just to inspect behavior.

- Windows: install the NSIS installer silently on a disposable GitHub runner, open a real text pair, forward binary and batch paths from another process, confirm manifest registration, install and remove the optional Explorer menu. The test refuses an existing workspace or pre-existing menu.
- macOS: extract the signed universal app archive, verify signature and both architectures, check manifest declaration, open text and binary pairs, send a LaunchServices manifest-open event.
- The workflow is not a release gate until the installed GUI checks are confirmed working on the hosted runners. These runners may lack an interactive desktop. It never touches user-owned computers or credentials.

For the first diagnostic Windows run the workflow consumes build artifact run 46221877376. For subsequent runs use the workflow_dispatch run_id input with a build containing both desktop artifacts. A successful build alone is not evidence of a successful installed GUI test.
