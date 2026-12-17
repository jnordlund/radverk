// The Rex fixture runs this as pbcopy. Use a different named board for each run.
import AppKit

guard let token = ProcessInfo.processInfo.environment["RADVERK_REX_BOARD"],
      UUID(uuidString: token) != nil else { exit(2) }

let board = NSPasteboard(name: .init("radverk.rex.\(token)"))
switch Array(CommandLine.arguments.dropFirst()) {
case []:
    let data = FileHandle.standardInput.readDataToEndOfFile()
    guard let text = String(data: data, encoding: .utf8) else { exit(1) }
    board.clearContents()
    guard board.setString(text, forType: .string) else { exit(1) }
case ["read"]:
    guard let text = board.string(forType: .string) else { exit(1) }
    FileHandle.standardOutput.write(Data(text.utf8))
case ["release"]:
    board.releaseGlobally()
default:
    exit(2)
}
