#!/usr/bin/env python3
"""Proves the tests guard what they claim to: removes one protection at a time in a
temporary copy and expects `swift test` to fail. Changes nothing here and needs no network.

    scripts/check-protections.py            # all of them
    scripts/check-protections.py chat key   # those whose name contains a word
"""
import os, pathlib, re, shutil, signal, subprocess, sys, tempfile

SESSION, TRANSPORT = "Cinder/Store/ChatSession.swift", "Cinder/Remote/RemoteTransport.swift"
CONNECTION, KEY = "Cinder/Remote/ComputerConnection.swift", "Cinder/Remote/RemoteKey.swift"
HTTP, GATE = "Cinder/Remote/HTTPTransport.swift", "Cinder/Remote/RemoteGate.swift"

# Seconds for one run of the tests; one that hangs is stopped and reported.
LIMIT = 300

# name, file, the protection, what is left without it, a test that must notice
PROTECTIONS = [
    ("chat rule: another model starts empty", SESSION,
     "if chatOwner != owner { messages.removeAll() }", "",
     "testNoRouteSendsAChatToAnotherModel"),
    ("chat rule: the address counts", SESSION,
     "takeChat(as: .computer(model.baseURL, model: model.name))",
     'takeChat(as: .computer(URL(string: "http://any")!, model: model.name))',
     "testNoRouteSendsAChatToAnotherModel"),
    ("chat rule: the model's name counts", SESSION,
     "takeChat(as: .computer(model.baseURL, model: model.name))",
     'takeChat(as: .computer(model.baseURL, model: ""))',
     "testNoRouteSendsAChatToAnotherModel"),
    ("chat rule: models on the device take part", SESSION,
     "            takeChat(as: .device(model.url, same ? file : .unknown))\n", "",
     "testNoRouteSendsAChatToAnotherModel"),
    ("crash: cancelling doesn't close the session", TRANSPORT,
     """        defer { close() }
        try Task.checkCancellation()
        let (stream, cancel) = try await open()
        try await withTaskCancellationHandler { try await read(stream) } onCancel: { cancel() }
""",
     """        defer { close() }
        try await withoutActuallyEscaping(close) { close in
            nonisolated(unsafe) let close = close
            try await withTaskCancellationHandler { try await read(try await open().stream) } onCancel: { close() }
        }
""",
     "testCancelledBeforeOpeningOpensNothing"),
    ("key accepted during a switch", SESSION,
     "if let pending = pendingRemote, RemoteAddress.origin(of: pending.baseURL) == origin { pendingRemote?.key = key }", "",
     "testAKeyAcceptedDuringASwitchIsTheOneUsed"),
    ("failed load keeps the chat", SESSION,
     "        dropModel() // free", "        dropModel(); messages.removeAll() // free",
     "testAFailedLoadKeepsTheComputersChat"),
    ("switch: only the newest one installs", SESSION,
     "        guard id == switches else { return }\n        // Read again", "        // Read again",
     "testTurningOffDuringASwitchLeavesTheComputerUnused"),
    ("old Stop forgotten", SESSION,
     "        stoppedByPerson = false\n", "",
     "testAnOldStopDoesNotCountForTheNextReply"),
    ("cleared key stays away", CONNECTION,
     "if keys.load()?.belongs(to: url) == true { keys.save(nil) }", "",
     "testAClearedKeyStaysAway"),
    ("used key cleared with its address", KEY,
     "if let origin, origin != url.map(RemoteAddress.origin) {", "if false {",
     "testUsedKeyIsClearedWhenTheAddressChanges"),
    ("chat rule: a replaced file is another model", SESSION,
     "takeChat(as: .device(model.url, same ? file : .unknown))",
     'takeChat(as: .device(model.url, FileIdentity(of: URL(fileURLWithPath: "/"))))',
     "testAReplacedFileDoesNotGetTheOldFilesChat"),
    ("crash: the real transport uses StreamLifetime", HTTP,
     """        try await StreamLifetime.run {
            let (bytes, response) = try await session.bytes(for: request)
            let task = bytes.task
            return (((response as? HTTPURLResponse)?.statusCode ?? 0, bytes), { task.cancel() })
        } read: { status, bytes in
            try await read(status, bytes)
        } close: {
            session.invalidateAndCancel()
        }
""",
     """        try await withTaskCancellationHandler {
            let (bytes, response) = try await session.bytes(for: request)
            try await read((response as? HTTPURLResponse)?.statusCode ?? 0, bytes)
        } onCancel: { session.invalidateAndCancel() }
""",
     "testTheRealTransportNeverOpensOnAClosedSession"),
    ("cleared key leaves the model in use", CONNECTION,
     "                onKeyChanged(url, nil)\n", "",
     "testClearingTheKeyReachesTheModelInUse"),
    ("key of another address leaves the active one alone", SESSION,
     "guard let remote, RemoteAddress.origin(of: remote.model.baseURL) == origin else", "guard let remote else",
     "testANewKeyReachesTheActiveModel"),
    ("late success of an old attempt", CONNECTION,
     "guard id == attempts else { return } // edited", "if false { return } // edited",
     "testASuccessThatArrivesAfterAnEditIsIgnored"),
    ("chat rule: a file replaced during the load is another model", SESSION,
     "same ? file : .unknown", "file",
     "testAFileReplacedDuringTheLoadDoesNotGetTheChat"),
    ("an unused key takes nothing with it", CONNECTION,
     "if newValue.isEmpty, let url, origin == RemoteAddress.origin(of: url) {", "if newValue.isEmpty, let url {",
     "testEmptyingAnUnusedKeyLeavesTheSavedOneAlone"),
    ("connecting asks for the block count at once", CONNECTION,
     "listModels(url, used, transport, blocks)", "listModels(url, used, transport, AppSettings.computerBlocks)",
     "testAnOfflineBlinkRightAfterConnectSendsNothing"),
    ("redirects: the real session has the delegate that refuses them", HTTP,
     "delegate: NoRedirects()", "delegate: nil",
     "testTheRealTransportRefusesRedirectsAndSkipsProxies"),
    ("another address's key survives a connect without one", CONNECTION,
     "                if let used {\n                    keys.save(used)", "                keys.save(used)\n                if let used {",
     "testConnectingWithoutAKeyKeepsAnotherAddressesKey"),
    ("refused connect doesn't tie the key", CONNECTION,
     "if let block = AppSettings.computerBlock {", "if let block = AppSettings.computerBlock, false {",
     "testARefusedConnectDoesNotTieTheKey"),
    ("switch: an older disconnect gives up", SESSION,
     "        guard id == switches else { return }\n        remote = nil", "        remote = nil",
     "testAnOlderDisconnectDoesNotUndoANewerUse"),
    ("switch: an older unload gives up", SESSION,
     "        guard id == switches else { return }\n        dropModel()\n        messages", "        dropModel()\n        messages",
     "testAnOlderUnloadDoesNotUndoANewerUse"),
    ("switch: one load at a time", SESSION,
     "    func load(_ model: ModelFile) async {\n        guard loadingModel == nil else { return }", "    func load(_ model: ModelFile) async {",
     "testASecondLoadIsRefusedDuringALoad"),
    ("switch: nothing is sent meanwhile", SESSION,
     "!isGenerating, !isSwitching, !isBlocked()", "!isGenerating, !isBlocked()",
     "testNothingIsSentWhileASwitchWaits"),
    ("block already lifted still counts", GATE,
     "        if AppSettings.computerBlocks != blocks { throw RemoteError.interrupted }\n", "",
     "testABlockAlreadyLiftedStillCounts"),
    ("template notice comes once, before the chat", SESSION,
     "                messages.removeAll { $0.role == .notice }\n", "",
     "testReloadingShowsTheNoticeOnceAndStillRegenerates"),
    ("reasoning alone keeps the old answer", SESSION,
     "if let old, !hasAnswer ||", "if let old, isBlank ||",
     "testReasoningAloneDoesNotReplaceAnAnswer"),
    ("notices stay out of what is sent", SESSION,
     "for message in messages where message.role != .notice {", "for message in messages {",
     "testReloadingShowsTheNoticeOnceAndStillRegenerates"),
    ("reasoning stays out of what is sent", SESSION,
     "message.role == .assistant ? Self.stripReasoning(message.text) : message.text", "message.text",
     "testReasoningIsNotSentBack"),
    ("unloading ends the chat", SESSION,
     "        dropModel()\n        messages.removeAll()\n", "        dropModel()\n",
     "testUnloadingEndsTheReplyAndTheChat"),
]


# Tests that only Linux builds, over the stand-in for `URLSession.bytes(for:)`.
LINUX_ONLY = {"testTheRealTransportNeverOpensOnAClosedSession"}


def descendants(pid):
    """swift runs the tests in a process group of their own, so they are found by parent."""
    table = subprocess.run(["ps", "-A", "-o", "pid=,ppid="], capture_output=True, text=True).stdout
    children = {}
    for line in table.splitlines():
        child, parent = map(int, line.split())
        children.setdefault(parent, []).append(child)
    found = [pid]
    for parent in found:
        found += children.get(parent, [])
    return found[1:]


def main():
    words = [w.lower() for w in sys.argv[1:]]
    chosen = [p for p in PROTECTIONS if not words or any(w in p[0].lower() for w in words)]
    if not chosen:
        sys.exit("No protection has a name like that.")
    ios = pathlib.Path(__file__).resolve().parent.parent
    failures = 0
    with tempfile.TemporaryDirectory() as temporary:
        copy, build = pathlib.Path(temporary, "ios"), pathlib.Path(temporary, "build")
        copy.mkdir()
        shutil.copy(ios / "Package.swift", copy)
        for folder in ("Cinder", "Tests"):
            shutil.copytree(ios / folder, copy / folder)

        def failing_tests():
            run = subprocess.Popen(["swift", "test", "--scratch-path", build], cwd=copy, text=True,
                                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            try:
                output, _ = run.communicate(timeout=LIMIT)
            except subprocess.TimeoutExpired:
                for pid in [run.pid, *descendants(run.pid)]:  # only this run and what it started
                    try:
                        os.kill(pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                run.communicate()
                return 1, {f"nothing ended in {LIMIT} s"}
            if "Test Suite" not in output:
                sys.exit("It doesn't build:\n" + output[-2000:])
            failed = set(re.findall(r"Test Case '.*?(test\w+)\]?' failed", output))
            started = re.findall(r"Test Case '.*?(test\w+)\]?' started", output)
            if run.returncode and "Executed" not in output[-2000:]:
                failed.update(started[-1:])  # the process ended in the middle of this one
            return run.returncode, failed

        code, failed = failing_tests()
        if code:
            sys.exit(f"The tests must pass before anything is removed: {sorted(failed)}")
        for name, file, protection, without, test in chosen:
            if test in LINUX_ONLY and sys.platform != "linux":
                print(f"skipped  {name}  (only Linux builds its test)", flush=True)
                continue
            path = copy / file
            original = path.read_text()
            if original.count(protection) != 1:
                sys.exit(f"{name}: {file} changed; update this script.")
            path.write_text(original.replace(protection, without))
            _, failed = failing_tests()
            path.write_text(original)
            noticed = test in failed
            failures += not noticed
            print(f"{'noticed' if noticed else 'NOT NOTICED'}  {name}  ({', '.join(sorted(failed)) or 'every test passes'})", flush=True)
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
