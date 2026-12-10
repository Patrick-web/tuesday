// Print the window number of the first on-screen window whose owner pid or name matches.
import CoreGraphics
let want = CommandLine.arguments[1].lowercased()
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as! [[String: Any]]
for w in list {
  let owner = (w[kCGWindowOwnerName as String] as? String ?? "").lowercased()
  let layer = w[kCGWindowLayer as String] as? Int ?? 1
  let pid = String(w[kCGWindowOwnerPID as String] as? Int ?? 0)
  if layer == 0 && (pid == want || owner.contains(want)) { print(w[kCGWindowNumber as String]!); break }
}
