# System integration / 系统集成

EX Diff only registers its own `.diffexbatch` task manifest. It does not replace your default editor, PDF reader, or archive application. Opening a manifest loads tasks without executing them. The CLI and desktop resolve relative source paths against the manifest directory; browser import keeps supplied paths. Do not run a task manifest from an untrusted sender without reviewing the paths and options.

## Open paths

Windows or Linux: `diff-ex --compare -- "left.txt" "right.txt"` (use the installed executable path if not on PATH). One path opens a new comparison with the left source selected. Compatible consecutive pairs are grouped; mixed types open separate tabs. Existing sessions and drafts are preserved. Files with unknown extensions containing NUL bytes go to binary comparison; unsupported legacy text encodings can be opened explicitly in the text workspace. Existing instance receives new arguments including the sender's working directory.

macOS: launch EX Diff normally, or invoke `/Applications/EX\ Diff.app/Contents/MacOS/diff-ex --compare -- ...`. The dedicated manifest association also accepts Finder open events.

## Optional right-click integration

- Windows Explorer: inspect and run [Compare-Menu.ps1](../integrations/windows/Compare-Menu.ps1) in PowerShell with `-Action Install -Executable "C:\path\diff-ex.exe"`; remove with `-Action Uninstall`. HKCU only; one selected file/folder opens the left side, choose the other inside EX Diff. On Windows 11 it may appear under Show more options. No forced file defaults.
- Linux: `python3 integrations/linux/context-menu.py install --executable /usr/bin/diff-ex`; use the actual installed executable or AppImage path. Adds Nautilus Scripts and KDE Dolphin service menus under your XDG data directory. Uninstall: `python3 integrations/linux/context-menu.py uninstall`. File manager refresh may be necessary.
- macOS: in Automator create a Quick Action receiving files or folders in Finder, add Run Shell Script, set Pass input to as arguments, paste [compare-selection.sh](../integrations/macos/compare-selection.sh), save as Compare with EX Diff. Remove that Quick Action using Automator/Finder if no longer needed.

## 中文说明

- 系统只自动关联 EX Diff 自有的 `.diffexbatch` 文件，不抢占常用文件默认应用。双击任务清单只导入任务，不自动执行。桌面与 CLI 支持清单相对路径，浏览器需使用清单提供的路径。
- 拖放、命令行打开或文件管理器菜单会按文件类型创建工作区；同类型相邻文件可组成左右比较。重复启动转发给现有实例，不覆盖已打开标签。
- Windows/Linux 右键菜单为可选的当前用户安装脚本，支持移除；macOS 通过 Automator 快速操作手动启用。安装脚本均不要求修改系统默认程序。
- 安装包使用 macOS ad-hoc 签名，未公证；Windows 安装包未签名。公开预览版请校验 SHA256SUMS.txt，按系统正常安全流程使用，不需要关闭全局安全保护。

## Upgrade from Diff EX 0.1.0

Close the old app before installing EX Diff. The renamed Linux DEB declares `Conflicts`, `Replaces`, and `Provides` for `diff-ex`, preserving the executable and workspace location. The app identifier and file association are unchanged on all platforms. On macOS replace the old bundle rather than keeping both running; the Finder helper can still find the old app. Back up the local workspace before upgrading. Windows installers are unsigned and macOS is not notarized. MSI and DMG installation paths are not covered by the targeted upgrade smoke test.
