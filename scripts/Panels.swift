import AppKit
import XCTest

final class Panels: XCTestCase {
    @MainActor func testSelection() throws {
        continueAfterFailure = false
        let base = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        let out = base.appendingPathComponent("mac-probe")
        let data = base.appendingPathComponent("data/qa/089/文件 测试")
        guard FileManager.default.fileExists(atPath: out.appendingPathComponent("hosted").path),
              NSRunningApplication.runningApplications(withBundleIdentifier: "org.gnsscope.workbench").isEmpty else {
            XCTFail("An isolated hosted desktop is required")
            return
        }
        let app = XCUIApplication(url: out.appendingPathComponent("GNSScope.app"))
        app.launchEnvironment = ["GNSSCOPE_RUNE_LIBRARY": out.appendingPathComponent("isolated.sqlite3").path,
                                 "GNSSCOPE_SPLASH":"0"]
        app.launchArguments = ["-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        app.launch()
        func snapshot(_ label: String) throws -> String {
            let tree = app.debugDescription
            for (type, evidence) in [("txt",XCTAttachment(string: tree)), ("png",XCTAttachment(screenshot: app.screenshot()))] {
                evidence.name = label+"."+type
                evidence.lifetime = .keepAlways
                add(evidence)
            }
            print("stage", label, tree.count)
            return tree
        }
        func stage(_ label: String, _ expect: [String], absent: [String] = []) throws {
            let end = Date().addingTimeInterval(16)
            repeat {
                let text = app.debugDescription
                if expect.allSatisfy({text.contains($0)}) && !absent.contains(where: {text.contains($0)}) { break }
                Thread.sleep(forTimeInterval: 0.25)
            } while Date() < end
            let text = try snapshot(label)
            for key in expect { XCTAssertTrue(text.contains(key), "\(label) missing \(key)") }
            for key in absent { XCTAssertFalse(text.contains(key), "\(label) retains \(key)") }
        }
        func paste(_ string: String) {
            NSPasteboard.general.clearContents()
            XCTAssertTrue(NSPasteboard.general.setString(string, forType: .string))
            app.typeKey("v", modifierFlags: .command)
        }
        func choose(_ label: String, _ file: String? = nil) throws {
            app.typeKey("o", modifierFlags: .command)
            let open = app.buttons["OKButton"].firstMatch
            let shown = open.waitForExistence(timeout: 12)
            _ = try snapshot(label+"-open")
            XCTAssertTrue(shown)
            if let file = file {
                app.typeKey("g", modifierFlags: [.command,.shift])
                Thread.sleep(forTimeInterval: 0.5)
                paste(data.appendingPathComponent(file).path)
                Thread.sleep(forTimeInterval: 0.8)
                _ = try snapshot(label+"-location")
                app.typeKey(.return, modifierFlags: [])
                Thread.sleep(forTimeInterval: 0.6)
                if open.exists {
                    let tree = try snapshot(label+"-selected")
                    XCTAssertTrue(tree.contains(file+", Selected") || tree.contains("value: "+file))
                    XCTAssertTrue(open.isEnabled)
                    app.typeKey(.return, modifierFlags: [])
                }
            } else { app.typeKey(.escape, modifierFlags: []) }
            XCTAssertTrue(open.waitForNonExistence(timeout: 10))
            XCTAssertTrue(app.wait(for: .runningForeground, timeout: 5))
        }
        func verifyTabs(_ label: String, _ group: [String], _ selected: String) throws {
            // AX can return the new window's empty content group on the first query.
            // Query without moving the pointer or clicking a second time.
            let start = Date()
            var samples = 0
            repeat {
                let current = app.debugDescription
                samples += 1
                if group.allSatisfy({ current.contains("identifier: '\($0)'") }) { break }
                if samples == 1 { _ = try snapshot(label+"-pending") }
                Thread.sleep(forTimeInterval: 0.25)
            } while Date().timeIntervalSince(start) < 12
            print("TAB-QUERY", label, samples, Date().timeIntervalSince(start))
            let tree = try snapshot(label)
            for key in group {
                let tabs = tree.components(separatedBy: "\n").filter {
                    $0.contains("Tab, ") && $0.contains("identifier: '\(key)'")
                }
                guard tabs.count == 1, let tab = tabs.first else {
                    XCTFail("\(label) \(key) found \(tabs.count) tabs")
                    return
                }
                XCTAssertTrue(tab.contains("value: " + (key == selected ? "1" : "0")), tab)
            }
            print("TAB-VALUES", label, selected, group.count)
        }
        func select(_ key: String) {
            let control = app.descendants(matching: .any).matching(identifier: key).firstMatch
            XCTAssertTrue(control.waitForExistence(timeout: 10), key)
            control.click()
            Thread.sleep(forTimeInterval: 0.5)
        }
        try stage("replay", ["T + 4.000 s"])
        let pages = ["overview", "iq", "acquisition", "tracking", "navigation", "observations", "position", "compare"].map { "view-" + $0 }
        try verifyTabs("initial-tabs", pages, "view-overview")
        for id in ["view-tracking", "view-overview"] {
            select(id)
            try verifyTabs(id, pages, id)
        }
        try choose("replay-cancel")
        try stage("cancelled", ["T + 4.000 s"])
        let saveButton = app.buttons["OKButton"].firstMatch
        app.typeKey("e", modifierFlags: .command)
        XCTAssertTrue(saveButton.waitForExistence(timeout: 12))
        try stage("save-cancel-panel", ["title: 'Save'", "CancelButton"])
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(saveButton.waitForNonExistence(timeout: 10))
        try stage("save-cancel", ["T + 4.000 s"], absent: ["CSV saved", "Could not save CSV"])
        let target = out.appendingPathComponent("导出 目录")
        let files = FileManager.default
        func waitForTestFolder(_ mode: Int) throws {
            // Only the fixture owner changes the permissions of its empty test folder.
            print("FIXTURE-MODE-\(mode)")
            fflush(stdout)
            let deadline = Date().addingTimeInterval(14)
            repeat {
                let attrs = try files.attributesOfItem(atPath: target.path)
                XCTAssertEqual(attrs[.type] as? FileAttributeType, .typeDirectory)
                if (attrs[.posixPermissions] as? NSNumber)?.intValue == mode { return }
                Thread.sleep(forTimeInterval: 0.1)
            } while Date() < deadline
            XCTFail("Fixture did not reach mode \(mode)")
        }
        func saveToTestFolder(_ prefix: String) throws {
            app.typeKey("e", modifierFlags: .command)
            XCTAssertTrue(saveButton.waitForExistence(timeout: 12))
            try stage(prefix+"-panel", ["identifier: 'save-panel'", "CancelButton"])
            app.typeKey("a", modifierFlags: .command)
            paste("观测 数据.csv")
            app.typeKey("g", modifierFlags: [.command,.shift])
            Thread.sleep(forTimeInterval: 0.5)
            paste(target.path+"/")
            Thread.sleep(forTimeInterval: 0.8)
            _ = try snapshot(prefix+"-location")
            app.typeKey(.return, modifierFlags: [])
            Thread.sleep(forTimeInterval: 0.6)
            try stage(prefix+"-ready", ["value: 导出 目录", "value: 观测 数据", "identifier: 'OKButton', title: 'Save'"])
            XCTAssertTrue(saveButton.isEnabled)
        }
        XCTAssertTrue(try files.contentsOfDirectory(atPath: target.path).isEmpty)
        try saveToTestFolder("blocked")
        do {
            try waitForTestFolder(0o555)
            saveButton.click()
            if saveButton.waitForNonExistence(timeout: 5) {
                try stage("blocked-result", ["T + 4.000 s", "Could not save CSV", "观测 数据.csv", "os error 13"], absent: ["CSV saved"])
                print("REFUSED-BY-WORKBENCH")
            } else {
                let alert = try snapshot("blocked-result")
                XCTAssertTrue(alert.localizedCaseInsensitiveContains("permission") || alert.contains("not allowed"))
                app.typeKey(.return, modifierFlags: [])
                Thread.sleep(forTimeInterval: 0.6)
                app.typeKey(.escape, modifierFlags: [])
                XCTAssertTrue(saveButton.waitForNonExistence(timeout: 10))
                print("REFUSED-BY-PANEL")
            }
            XCTAssertTrue(try files.contentsOfDirectory(atPath: target.path).isEmpty)
            XCTAssertTrue(app.wait(for: .runningForeground, timeout: 5))
        }
        try waitForTestFolder(0o755)
        try saveToTestFolder("save")
        saveButton.click()
        XCTAssertTrue(saveButton.waitForNonExistence(timeout: 10))
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 5))
        try stage("saved", ["T + 4.000 s", "CSV saved", "观测 数据.csv"], absent: ["Could not save CSV"])
        print("PASS-NSSAVEPANEL")
        app.typeKey("n", modifierFlags: .command)
        try stage("blank", ["Choose recording"], absent: ["Clear draft"])
        try choose("blank-cancel")
        try stage("blank-return", ["Choose recording"], absent: ["Clear draft"])
        let l2 = "实测界面 L2C.dat", l5 = "文件 L5.dat"
        let valid = [l2, "GPS-L2C", "LabSat 4 INI", "CM diagnostic", "Clear draft"]
        try choose("first",l2)
        try stage("first",valid)
        try choose("change-cancel")
        try stage("retained",valid)
        try choose("replace",l5)
        try stage("replace",[l5,"GPS-L5","Strict"],absent:["CM diagnostic"])
        try choose("odd","奇数 L2C.dat")
        try stage("odd",["complete IQ pairs"])
        try choose("wrong","实测界面 L2C.ini")
        try stage("wrong",["beside the INI"])
        try choose("recover",l2)
        try stage("recovered",valid)
        app.buttons["clear-draft"].firstMatch.click()
        try stage("confirm",["Clear this draft?"])
        app.typeKey(.escape, modifierFlags: [])
        try stage("clear-cancel",valid)
        app.buttons["clear-draft"].firstMatch.click()
        try stage("confirm-again",["Clear this draft?"])
        app.buttons["clear-draft-confirm"].firstMatch.click()
        try stage("cleared",["Choose recording"],absent:["Clear draft"])
        print("PASS-NSOPENPANEL")
        let helper = XCUIApplication(url: out.appendingPathComponent("FileSource.app"))
        helper.launchArguments = [data.path]
        helper.launch()
        defer { if helper.state != .notRunning { helper.terminate() } }
        let source = helper.windows.firstMatch
        XCTAssertTrue(source.waitForExistence(timeout: 10))
        func drop(_ label: String, y: CGFloat) throws {
            let from = source.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: y))
            let to = app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.47,dy: 0.46))
            print("drag",label,from.screenPoint,to.screenPoint)
            from.click(forDuration: 0.45, thenDragTo: to, withVelocity: .slow, thenHoldForDuration: 0.4)
            Thread.sleep(forTimeInterval: 0.6)
            let log = helper.debugDescription
            let evidence = XCTAttachment(string: log)
            evidence.name = label+"-source.txt"
            evidence.lifetime = .keepAlways
            add(evidence)
            XCTAssertTrue(log.contains("Copied "+label),log)
        }
        try drop("pair",y: 0.4)
        try stage("drop-pair",valid)
        try drop("single",y: 0.8)
        try stage("drop-replace",[l5,"GPS-L5","Strict"],absent:["CM diagnostic"])
        helper.terminate()
        app.activate()
        select("open-settings")
        let sections = ["general", "appearance", "updates", "about"].map { "settings-" + $0 }
        try verifyTabs("initial-settings", sections, "settings-general")
        for id in Array(sections.dropFirst()) + ["settings-general"] {
            select(id)
            try verifyTabs(id, sections, id)
        }
        print("PASS-AX-TAB-VALUES")
        app.typeKey("q",modifierFlags: .command)
        XCTAssertTrue(app.wait(for: .notRunning, timeout: 12))
        print("PASS-NSOPENPANEL-AND-QUIT")
    }
}
