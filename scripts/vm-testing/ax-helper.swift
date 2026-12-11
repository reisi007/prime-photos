// Standalone macOS accessibility/screenshot test helper.
// Successful commands write one JSON object to stdout. Failures write a JSON
// object with an "error" field to stderr and exit non-zero.
// AppKit is used only for NSRunningApplication; AX access is via
// ApplicationServices and the remaining CLI support is Foundation.

import AppKit
import ApplicationServices
import Foundation

private func emitJSON(_ object: [String: Any], to handle: FileHandle) {
    do {
        let data = try JSONSerialization.data(
            withJSONObject: object,
            options: [.prettyPrinted, .sortedKeys]
        )
        handle.write(data)
        handle.write(Data([0x0A]))
    } catch {
        let fallback = "{\"error\":\"json_encoding_failed\"}\n"
        handle.write(Data(fallback.utf8))
        exit(EXIT_FAILURE)
    }
}

private func fail(_ error: String, message: String, details: [String: Any] = [:]) -> Never {
    var result: [String: Any] = ["error": error, "message": message]
    for (key, value) in details {
        result[key] = value
    }
    emitJSON(result, to: .standardError)
    exit(EXIT_FAILURE)
}

private func parseOptions(_ arguments: [String]) -> [String: String] {
    var options: [String: String] = [:]
    var index = 0
    while index < arguments.count {
        let key = arguments[index]
        guard key.hasPrefix("--"), index + 1 < arguments.count else {
            fail("invalid_arguments", message: "Expected options in --name value form.")
        }
        guard options[key] == nil else {
            fail("invalid_arguments", message: "Option \(key) was provided more than once.")
        }
        options[key] = arguments[index + 1]
        index += 2
    }
    return options
}

private func copyAttribute(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
    var value: CFTypeRef?
    let error = AXUIElementCopyAttributeValue(element, name as CFString, &value)
    return error == .success ? value : nil
}

private func stringAttribute(_ element: AXUIElement, _ name: String) -> String? {
    guard let value = copyAttribute(element, name) else {
        return nil
    }
    if let string = value as? String {
        return string
    }
    if let number = value as? NSNumber {
        return number.stringValue
    }
    return nil
}

private func nullableJSONValue(_ value: Any?) -> Any {
    guard let value else {
        return NSNull()
    }
    return value
}

private func geometryJSON(_ value: CFTypeRef?) -> [String: Double]? {
    guard
        let value,
        CFGetTypeID(value) == AXValueGetTypeID()
    else {
        return nil
    }

    let axValue = unsafeBitCast(value, to: AXValue.self)
    switch AXValueGetType(axValue) {
    case .cgPoint:
        var point = CGPoint.zero
        guard AXValueGetValue(axValue, .cgPoint, &point) else {
            return nil
        }
        return ["x": Double(point.x), "y": Double(point.y)]
    case .cgSize:
        var size = CGSize.zero
        guard AXValueGetValue(axValue, .cgSize, &size) else {
            return nil
        }
        return ["width": Double(size.width), "height": Double(size.height)]
    default:
        return nil
    }
}

private func jsonValue(_ value: CFTypeRef?) -> Any {
    guard let value else {
        return NSNull()
    }
    if let geometry = geometryJSON(value) {
        return geometry
    }
    if let string = value as? String {
        return string
    }
    if let number = value as? NSNumber {
        if CFGetTypeID(value) == CFBooleanGetTypeID() {
            return number.boolValue
        }
        return number
    }
    if let array = value as? [Any] {
        return array.map { item -> Any in
            if let string = item as? String {
                return string
            }
            if let number = item as? NSNumber {
                return number
            }
            return String(describing: item)
        }
    }
    return String(describing: value)
}

private func children(of element: AXUIElement) -> [AXUIElement] {
    guard let rawChildren = copyAttribute(element, kAXChildrenAttribute as String) else {
        return []
    }
    return rawChildren as? [AXUIElement] ?? []
}

private func treeNode(_ element: AXUIElement, depth: Int, maxDepth: Int) -> [String: Any] {
    let role = stringAttribute(element, kAXRoleAttribute as String)
    let title = stringAttribute(element, kAXTitleAttribute as String)
    let identifier = stringAttribute(element, kAXIdentifierAttribute as String)
    let enabled = copyAttribute(element, kAXEnabledAttribute as String) as? NSNumber
    let nodeChildren = depth < maxDepth ? children(of: element) : []

    var result: [String: Any] = [
        "role": nullableJSONValue(role),
        "title": nullableJSONValue(title),
        "identifier": nullableJSONValue(identifier),
        "value": jsonValue(copyAttribute(element, kAXValueAttribute as String)),
        "help": jsonValue(copyAttribute(element, kAXHelpAttribute as String)),
        "enabled": nullableJSONValue(enabled?.boolValue),
        "position": nullableJSONValue(geometryJSON(copyAttribute(element, kAXPositionAttribute as String))),
        "size": nullableJSONValue(geometryJSON(copyAttribute(element, kAXSizeAttribute as String))),
        "children": nodeChildren.map { treeNode($0, depth: depth + 1, maxDepth: maxDepth) },
    ]
    if depth == maxDepth, !children(of: element).isEmpty {
        result["childrenTruncated"] = true
    }
    return result
}

private func runningApplication(bundleID: String) -> NSRunningApplication? {
    NSRunningApplication
        .runningApplications(withBundleIdentifier: bundleID)
        .first { !$0.isTerminated }
}

private func applicationElement(bundleID: String) -> (NSRunningApplication, AXUIElement)? {
    guard let application = runningApplication(bundleID: bundleID) else {
        return nil
    }
    return (application, AXUIElementCreateApplication(application.processIdentifier))
}

private func findElement(
    in root: AXUIElement,
    query: String,
    roleFilter: String?,
    identifierFilter: String?
) -> AXUIElement? {
    let needle = query.localizedLowercase
    var queue = [root]
    var index = 0
    while index < queue.count {
        let element = queue[index]
        index += 1

        let role = stringAttribute(element, kAXRoleAttribute as String)
        let identifier = stringAttribute(element, kAXIdentifierAttribute as String)
        let matchesRole = roleFilter == nil || role == roleFilter
        let matchesIdentifier = identifierFilter == nil || identifier == identifierFilter
        let searchableAttributes = [
            kAXTitleAttribute as String,
            kAXIdentifierAttribute as String,
            kAXValueAttribute as String,
            kAXHelpAttribute as String,
        ]
        let matchesQuery = searchableAttributes.contains { attribute in
            guard let text = stringAttribute(element, attribute) else {
                return false
            }
            return text.localizedLowercase.contains(needle)
        }

        if matchesRole && matchesIdentifier && matchesQuery {
            return element
        }
        queue.append(contentsOf: children(of: element))
    }
    return nil
}

private func runScreenCapture(to path: String) -> Int32? {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    process.arguments = ["-x", path]
    process.standardOutput = FileHandle.nullDevice
    process.standardError = FileHandle.nullDevice
    do {
        try process.run()
        process.waitUntilExit()
        return process.terminationStatus
    } catch {
        return nil
    }
}

private func expandedPath(_ path: String) -> String {
    (path as NSString).expandingTildeInPath
}

private func checkPermissions() {
    let accessibility = AXIsProcessTrusted()
    let testPath = expandedPath("/tmp/ax-selftest-\(getpid()).png")
    defer {
        try? FileManager.default.removeItem(atPath: testPath)
    }

    let captureStatus = runScreenCapture(to: testPath)
    let attributes = try? FileManager.default.attributesOfItem(atPath: testPath)
    let fileSize = (attributes?[.size] as? NSNumber)?.intValue ?? 0
    let readable = FileManager.default.isReadableFile(atPath: testPath)
    let hasPNGSignature: Bool
    if let data = try? Data(contentsOf: URL(fileURLWithPath: testPath)), data.count >= 8 {
        hasPNGSignature = data.prefix(8).elementsEqual([137, 80, 78, 71, 13, 10, 26, 10])
    } else {
        hasPNGSignature = false
    }
    let screenRecording = captureStatus == 0 && readable && fileSize > 8 && hasPNGSignature

    emitJSON(
        [
            "accessibility": accessibility,
            "accessibilityExplanation": accessibility
                ? "AXIsProcessTrusted() reports that this helper may use Accessibility APIs."
                : "AXIsProcessTrusted() reports that this helper is not trusted for Accessibility APIs.",
            "screenRecording": screenRecording,
            "screenRecordingMethod": "Heuristic: screencapture -x must exit successfully and produce a readable, non-empty PNG with a valid PNG signature.",
            "screenRecordingExplanation": screenRecording
                ? "The test screenshot was readable and had a valid PNG signature."
                : "The screenshot test did not produce a readable, valid PNG (capture status: \(captureStatus.map { String($0) } ?? "launch failed"), file size: \(fileSize) bytes).",
        ],
        to: .standardOutput
    )
}

private func printTree(options: [String: String]) {
    guard let bundleID = options["--bundle-id"], !bundleID.isEmpty else {
        fail("invalid_arguments", message: "tree requires --bundle-id <id>.")
    }
    let maxDepth: Int
    if let value = options["--max-depth"] {
        guard let parsed = Int(value), parsed >= 0 else {
            fail("invalid_arguments", message: "--max-depth must be a non-negative integer.")
        }
        maxDepth = parsed
    } else {
        maxDepth = 12
    }
    guard let (application, element) = applicationElement(bundleID: bundleID) else {
        fail("app_not_running", message: "No running application has bundle ID \(bundleID).")
    }
    emitJSON(
        [
            "bundleID": bundleID,
            "pid": Int(application.processIdentifier),
            "tree": treeNode(element, depth: 0, maxDepth: maxDepth),
        ],
        to: .standardOutput
    )
}

private func performAction(options: [String: String]) {
    guard
        let bundleID = options["--bundle-id"], !bundleID.isEmpty,
        let query = options["--query"], !query.isEmpty,
        let action = options["--action"]
    else {
        fail("invalid_arguments", message: "action requires --bundle-id, --query, and --action.")
    }
    guard ["AXPress", "setValue"].contains(action) else {
        fail("invalid_arguments", message: "--action must be AXPress or setValue.")
    }
    if action == "setValue", options["--value"] == nil {
        fail("invalid_arguments", message: "setValue requires --value <text>.")
    }
    guard let (_, root) = applicationElement(bundleID: bundleID) else {
        fail("app_not_running", message: "No running application has bundle ID \(bundleID).")
    }

    guard let element = findElement(
        in: root,
        query: query,
        roleFilter: options["--role"],
        identifierFilter: options["--identifier"]
    ) else {
        fail(
            "element_not_found",
            message: "No accessibility element matched the query and filters.",
            details: ["bundleID": bundleID, "query": query]
        )
    }

    let error: AXError
    if action == "setValue", let value = options["--value"] {
        error = AXUIElementSetAttributeValue(
            element,
            kAXValueAttribute as CFString,
            value as CFString
        )
    } else {
        error = AXUIElementPerformAction(element, action as CFString)
    }
    emitJSON(
        [
            "success": error == .success,
            "action": action,
            "axError": Int(error.rawValue),
            "role": nullableJSONValue(stringAttribute(element, kAXRoleAttribute as String)),
            "title": nullableJSONValue(stringAttribute(element, kAXTitleAttribute as String)),
            "identifier": nullableJSONValue(stringAttribute(element, kAXIdentifierAttribute as String)),
        ],
        to: .standardOutput
    )
    if error != .success {
        exit(EXIT_FAILURE)
    }
}

private func takeScreenshot(options: [String: String]) {
    guard let outputPath = options["--out"], !outputPath.isEmpty else {
        fail("invalid_arguments", message: "screenshot requires --out <path>.")
    }
    let path = expandedPath(outputPath)
    guard runScreenCapture(to: path) == 0 else {
        fail("screenshot_failed", message: "screencapture -x failed for \(path).")
    }
    let attributes = try? FileManager.default.attributesOfItem(atPath: path)
    let fileSize = (attributes?[.size] as? NSNumber)?.intValue ?? 0
    guard fileSize > 0 else {
        fail("screenshot_failed", message: "screencapture produced an empty or missing file at \(path).")
    }
    emitJSON(["path": path, "sizeBytes": fileSize], to: .standardOutput)
}

private func main() {
    let arguments = Array(CommandLine.arguments.dropFirst())
    guard let command = arguments.first else {
        fail("invalid_arguments", message: "Expected check-permissions, tree, action, or screenshot.")
    }

    let options = parseOptions(Array(arguments.dropFirst()))
    switch command {
    case "check-permissions":
        checkPermissions()
    case "tree":
        printTree(options: options)
    case "action":
        performAction(options: options)
    case "screenshot":
        takeScreenshot(options: options)
    default:
        fail("invalid_command", message: "Unknown command \(command).")
    }
}

main()
