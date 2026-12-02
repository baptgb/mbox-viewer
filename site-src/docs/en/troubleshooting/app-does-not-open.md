---
title: The app does not open
description: Mbox Viewer is unsigned, so macOS and Windows block its first launch. This page lists each launch symptom and the exact fix for it.
section: troubleshooting
order: 1
updated: 2026-12-02
related:
  - getting-started/install-macos
  - getting-started/install-windows
  - getting-started/open-your-first-mbox
  - troubleshooting/report-a-problem
faq:
  - q: Why does macOS say that Mbox Viewer is damaged?
    a: >-
      macOS says this because the app is signed ad hoc only and the download carries the
      quarantine flag. The app is intact. Run `xattr -cr "/Applications/Mbox Viewer.app"` in
      Terminal, then open the app again.
  - q: Why does Windows show "Windows protected your PC"?
    a: >-
      Windows SmartScreen shows this warning because the installer has no Authenticode
      signature. Click **More info**, then **Run anyway**. The warning appears for the installer
      only.
  - q: Do I need administrator rights to install Mbox Viewer on Windows?
    a: >-
      No. The installer puts the app in your user account without administrator rights. It needs
      an Internet connection only when the WebView2 runtime is missing.
  - q: Why does nothing happen when I start Mbox Viewer a second time?
    a: >-
      Only one copy of Mbox Viewer runs at a time. A second launch brings the window of the
      running copy to the front and quits. Check the windows behind the active one, or click the
      app icon in the Dock or the taskbar.
  - q: Which systems can run Mbox Viewer?
    a: >-
      Mbox Viewer runs on macOS 10.15 Catalina or later, on Intel and Apple Silicon Macs. It also
      runs on Windows 10 and Windows 11 in their x64 editions. There is no Linux installer.
  - q: Why does a double-click on my mail file not open Mbox Viewer?
    a: >-
      The app is associated with the `.mbox` extension only. A Thunderbird folder file or the
      `mbox` file inside an Apple Mail export has no extension, so copy it and rename the copy to
      something like `Inbox.mbox`.
  - q: Where is the log file of the app?
    a: >-
      The log file is `Mbox Viewer.log` in the logs folder. That folder is
      `~/Library/Logs/com.mboxviewer.viewer/` on macOS and
      `%LOCALAPPDATA%\com.mboxviewer.viewer\logs\` on Windows.
  - q: Does reinstalling the app delete my tags and folders?
    a: >-
      No. Reinstalling replaces the app only. The indexes, the settings, the tags and the virtual
      folders stay in the data folder, which the installer does not touch.
  - q: What do I do if none of these fixes work?
    a: >-
      Open an issue on GitHub with your app version, your system version, the steps you took and
      the last lines of the log file. [Report a problem](/docs/troubleshooting/report-a-problem)
      gives the full list of details to include.
---

When Mbox Viewer does not start, the cause is almost always the operating system. The app is not
signed with an Apple Developer ID or a Windows Authenticode certificate, so macOS Gatekeeper and
Windows SmartScreen block its first launch until you allow it once. On Windows the app also needs
the WebView2 runtime to draw its window. Find your symptom in the table below and apply the fix.
Later launches work normally.

## Which symptom do I see?

| Symptom | Cause | Fix |
|---|---|---|
| macOS says that "Mbox Viewer" is damaged and can't be opened. | The download carries the quarantine flag and the app is signed ad hoc only. | Run the `xattr` command shown below. |
| macOS refuses to open the app from an unidentified developer. | Gatekeeper blocks unsigned apps on their first launch. | Allow the app once with one of the methods below. |
| Windows shows "Windows protected your PC" when you run the installer. | The installer has no Authenticode signature. | Click **More info**, then **Run anyway**. |
| The Windows installer stops while it downloads a component. | The WebView2 runtime is missing and the computer is offline. | Connect to the Internet and run the installer again. |
| A second launch shows nothing new. | Mbox Viewer is already running. | Switch to the open window. |
| A double-click on a mail file opens another program. | The file has no `.mbox` extension. | Rename a copy of the file to `Name.mbox`. |

## How do I fix "is damaged" on macOS?

Open Terminal and run this command:

```sh
xattr -cr "/Applications/Mbox Viewer.app"
```

The command removes the quarantine flag that macOS adds to downloaded files. It changes nothing
else, and the app opens normally afterwards. If you keep the app in another folder, replace the
path with the real location of `Mbox Viewer.app`.

## How do I allow the app without Terminal on macOS?

The method depends on your macOS version:

1. On macOS 14 and earlier, Control-click the app in Applications and choose **Open**. Then click
   **Open** again in the dialog.
2. On macOS 15 and later, try to open the app once and close the warning. Then open
   **System Settings › Privacy & Security** and click **Open Anyway**.

> Note: Run the app from the Applications folder and not from the disk image. A copy started from
> the `.dmg` disappears when you eject it. An AI agent configured from that copy then stops
> working until you [set up Claude Desktop](/docs/mcp/claude-desktop) again from Applications.

## How do I get past SmartScreen on Windows?

Run `Mbox Viewer_<version>_x64-setup.exe`. When SmartScreen shows "Windows protected your PC",
click **More info** and then **Run anyway**. The installer works for your account only and asks
for no administrator rights.

The installer checks for the **WebView2** runtime, which draws the window of the app. Windows 11
and most Windows 10 installations already have it. When it is missing, the installer downloads
it, so the computer needs an Internet connection during that step. If the installer failed
offline, connect the computer and run the installer again.

## Why does a second launch do nothing?

Mbox Viewer runs as a single copy. When you start it while it is already running, the new process
brings the existing window to the front, passes it any `.mbox` file you double-clicked, and quits.
Check the windows behind the active one. You can also click the app icon in the Dock on macOS or in
the taskbar on Windows.

A second safeguard protects the data folder. The app takes a lock on the `.lock` file of its data
folder at startup. If another Mbox Viewer process still holds that lock, the app stops before it
reads anything, and the log contains "is already used by another instance of Mbox Viewer". Quit
every Mbox Viewer process in Activity Monitor or Task Manager, then start the app again.

## Which files does the app open?

The app opens files with the `.mbox` or `.mbx` extension. A double-click works for `.mbox` files
on both systems because the installer associates that extension with Mbox Viewer. The app also
imports `.eml` and `.emlx` files and folders of them, as described in
[Open .eml files and folders](/docs/getting-started/open-eml-files-and-folders). A file with any
other extension is refused with a message that names the file.

Thunderbird stores each folder as an mbox file without an extension, and an Apple Mail export
contains a file named `mbox`. Copy such a file and add `.mbox` to the name of the copy. A Thunderbird
`Inbox` file becomes `Inbox.mbox`. The pages [Export from Thunderbird](/docs/getting-started/export-from-thunderbird)
and [Open your first mbox](/docs/getting-started/open-your-first-mbox) give the details.

## Where do I find the log file?

The app writes `Mbox Viewer.log` in its logs folder. The first line of each session gives the app
version and the data folder. It reads like `Mbox Viewer 0.4.1, data: …`.

| What | macOS | Windows |
|---|---|---|
| Logs folder | `~/Library/Logs/com.mboxviewer.viewer/` | `%LOCALAPPDATA%\com.mboxviewer.viewer\logs\` |
| Data folder | `~/Library/Application Support/com.mboxviewer.viewer/` | `%LOCALAPPDATA%\com.mboxviewer.viewer\` |

To open the logs folder on macOS, choose **Go › Go to Folder…** in Finder and paste the path. On
Windows, paste the path into the address bar of File Explorer.

## What if the app still does not start?

Check that your system is supported. Mbox Viewer needs macOS 10.15 Catalina or later, or Windows 10
or 11 in an x64 edition. If your system qualifies and the fixes above did not help, open an issue
as described in [Report a problem](/docs/troubleshooting/report-a-problem). Attach the last lines of
`Mbox Viewer.log`, and never attach your mail files.
