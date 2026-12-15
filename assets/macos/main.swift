// Native macOS shell for biliTickerBuy: keeps a visible Dock icon and menu bar item.
import AppKit
import Foundation

/// Supervises the bundled server launcher and exposes the Web UI from the app UI.
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var statusItem: NSStatusItem?
    private var serverURL: URL?
    private var starting = false
    private var serverStartedByThisLaunch = false

    /// Builds the visible app menu, starts the local server, and opens the browser.
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        buildMainMenu()
        buildStatusItem()
        activateApp()
        startServerAndOpenUI()
    }

    /// Reopens the Web UI when the user clicks the visible Dock icon.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        openWebUI()
        return true
    }

    /// Stops the server started by this launch when the app exits.
    func applicationWillTerminate(_ notification: Notification) {
        stopOwnedServer()
    }

    /// Brings the app to the foreground so the Dock icon and menu are visible.
    private func activateApp() {
        if #available(macOS 14.0, *) {
            NSApp.activate()
        } else {
            NSApp.activate(ignoringOtherApps: true)
        }
    }

    /// Creates the application menu with open and quit commands.
    private func buildMainMenu() {
        let mainMenu = NSMenu()
        let appItem = NSMenuItem()
        mainMenu.addItem(appItem)
        let appMenu = NSMenu()
        appMenu.addItem(withTitle: "关于 biliTickerBuy", action: #selector(NSApplication.orderFrontStandardAboutPanel(_:)), keyEquivalent: "")
        appMenu.addItem(.separator())
        let openItem = NSMenuItem(title: "打开管理页面", action: #selector(openFromMenu), keyEquivalent: "o")
        openItem.target = self
        appMenu.addItem(openItem)
        appMenu.addItem(.separator())
        let quitItem = NSMenuItem(title: "退出 biliTickerBuy", action: #selector(quitFromMenu), keyEquivalent: "q")
        quitItem.target = self
        appMenu.addItem(quitItem)
        appItem.submenu = appMenu
        NSApp.mainMenu = mainMenu
    }

    /// Creates the menu bar status item with open, logs, and quit commands.
    private func buildStatusItem() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        if let button = item.button {
            let symbol = NSImage(systemSymbolName: "ticket.fill", accessibilityDescription: "biliTickerBuy")
            let image = symbol ?? NSImage(named: NSImage.statusAvailableName)
            image?.isTemplate = true
            button.image = image
            button.toolTip = "biliTickerBuy"
        }
        let menu = NSMenu()
        menu.addItem(makeMenuItem(title: "打开管理页面", action: #selector(openFromMenu)))
        menu.addItem(makeMenuItem(title: "打开日志目录", action: #selector(openLogsFromMenu)))
        menu.addItem(.separator())
        menu.addItem(makeMenuItem(title: "退出 biliTickerBuy", action: #selector(quitFromMenu)))
        item.menu = menu
        statusItem = item
    }

    /// Builds a menu item targeted at this delegate.
    private func makeMenuItem(title: String, action: Selector) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
        item.target = self
        return item
    }

    /// Opens the Web UI from the application menu.
    @objc private func openFromMenu() {
        openWebUI()
    }

    /// Resolves the effective home directory, honoring HOME for isolated launches.
    private var homeDirectory: URL {
        if let home = ProcessInfo.processInfo.environment["HOME"], !home.isEmpty {
            return URL(fileURLWithPath: home)
        }
        return FileManager.default.homeDirectoryForCurrentUser
    }

    /// Opens the app log folder in Finder.
    @objc private func openLogsFromMenu() {
        let logDir = homeDirectory
            .appendingPathComponent("Library/Logs/biliTickerBuy", isDirectory: true)
        try? FileManager.default.createDirectory(at: logDir, withIntermediateDirectories: true)
        NSWorkspace.shared.open(logDir)
    }

    /// Terminates the app, which also stops the server started by this launch.
    @objc private func quitFromMenu() {
        NSApp.terminate(nil)
    }

    /// Starts the server through the bundled launcher when needed, then opens the UI.
    private func startServerAndOpenUI() {
        if starting {
            return
        }
        starting = true
        DispatchQueue.global(qos: .userInitiated).async {
            let outcome = self.runBundledLauncher()
            DispatchQueue.main.async {
                self.starting = false
                switch outcome {
                case .success(let result):
                    self.serverURL = result.url
                    self.serverStartedByThisLaunch = result.owned
                    self.openWebUI()
                case .failure(let error):
                    self.showAlert(message: error.localizedDescription)
                    NSApp.terminate(nil)
                }
            }
        }
    }

    /// Runs `app-launcher.sh` without opening the browser and parses its result.
    private func runBundledLauncher() -> Result<(url: URL, owned: Bool), Error> {
        guard let script = Bundle.main.url(forResource: "app-launcher", withExtension: "sh") else {
            return .failure(LauncherError(message: "缺少启动脚本 app-launcher.sh"))
        }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/bash")
        process.arguments = [script.path]
        var env = ProcessInfo.processInfo.environment
        env["BTB_NO_BROWSER"] = "1"
        process.environment = env
        let outPipe = Pipe()
        let errPipe = Pipe()
        process.standardOutput = outPipe
        process.standardError = errPipe
        do {
            try process.run()
        } catch {
            return .failure(LauncherError(message: "无法执行启动脚本：\(error.localizedDescription)"))
        }
        let outData = outPipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        let errData = errPipe.fileHandleForReading.readDataToEndOfFile()
        let stdout = String(data: outData, encoding: .utf8) ?? ""
        let stderr = String(data: errData, encoding: .utf8) ?? ""
        guard process.terminationStatus == 0 else {
            let detail = stderr.split(separator: "\n").suffix(3).joined(separator: "\n")
            return .failure(LauncherError(message: detail.isEmpty ? "服务启动失败，请查看日志。" : detail))
        }
        var resolvedURL: URL?
        var owned = false
        for line in stdout.split(separator: "\n") {
            if line.hasPrefix("URL=") {
                resolvedURL = URL(string: String(line.dropFirst(4)))
            } else if line == "OWNED=1" {
                owned = true
            }
        }
        guard let url = resolvedURL else {
            return .failure(LauncherError(message: "启动脚本未返回服务地址，请查看日志。"))
        }
        return .success((url: url, owned: owned))
    }

    /// Opens the Web UI in the default browser unless disabled for automated checks.
    private func openWebUI() {
        if ProcessInfo.processInfo.environment["BTB_NO_BROWSER"] == "1" {
            return
        }
        if let url = serverURL {
            NSWorkspace.shared.open(url)
        } else if !starting {
            startServerAndOpenUI()
        }
    }

    /// Sends SIGTERM to the server recorded in the app log directory when owned.
    private func stopOwnedServer() {
        guard serverStartedByThisLaunch else {
            return
        }
        let pidFile = homeDirectory
            .appendingPathComponent("Library/Logs/biliTickerBuy/server.pid")
        guard let text = try? String(contentsOf: pidFile, encoding: .utf8),
              let pid = Int32(text.trimmingCharacters(in: .whitespacesAndNewlines)) else {
            return
        }
        kill(pid, SIGTERM)
    }

    /// Shows a native failure alert so startup problems are visible from Finder.
    private func showAlert(message: String) {
        let alert = NSAlert()
        alert.messageText = "biliTickerBuy 启动失败"
        alert.informativeText = "\(message)\n\n日志目录：~/Library/Logs/biliTickerBuy/"
        alert.alertStyle = .critical
        alert.runModal()
    }
}

/// Error wrapper carrying a user-visible launcher failure message.
private struct LauncherError: LocalizedError {
    /// Human-readable failure description shown in the alert.
    let message: String

    /// Returns the message for `LocalizedError` consumers.
    var errorDescription: String? {
        message
    }
}

let application = NSApplication.shared
let appDelegate = AppDelegate()
application.delegate = appDelegate
application.run()
