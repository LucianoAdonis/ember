#!/usr/bin/env python3
"""Proves the tests guard what they claim to: removes one protection at a time in a
temporary copy and expects `swift test` to fail. Changes nothing here and needs no network.

    scripts/check-protections.py            # all of them
    scripts/check-protections.py chat key   # those whose name contains a word
"""
import pathlib, re, shutil, subprocess, sys, tempfile

SESSION, TRANSPORT = "Cinder/Store/ChatSession.swift", "Cinder/Remote/RemoteTransport.swift"
CONNECTION, KEY = "Cinder/Remote/ComputerConnection.swift", "Cinder/Remote/RemoteKey.swift"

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
     "            takeChat(as: .device(model.url))\n", "",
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
     "if pendingRemote?.baseURL == baseURL { pendingRemote?.key = key }", "",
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
     "if newValue.isEmpty, let url,", "if false, let url,",
     "testAClearedKeyStaysAway"),
    ("used key cleared with its address", KEY,
     "if let origin, origin != url.map(RemoteAddress.origin) {", "if false {",
     "testUsedKeyIsClearedWhenTheAddressChanges"),
]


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
            run = subprocess.run(["swift", "test", "--scratch-path", build], cwd=copy, capture_output=True, text=True)
            output = run.stdout + run.stderr
            if "error:" in output and "Executed" not in output:
                sys.exit("It doesn't build:\n" + output[-2000:])
            return run.returncode, set(re.findall(r"Test Case '.*?(test\w+)\]?' failed", output))

        code, failed = failing_tests()
        if code:
            sys.exit(f"The tests must pass before anything is removed: {sorted(failed)}")
        for name, file, protection, without, test in chosen:
            path = copy / file
            original = path.read_text()
            if original.count(protection) != 1:
                sys.exit(f"{name}: {file} changed; update this script.")
            path.write_text(original.replace(protection, without))
            _, failed = failing_tests()
            path.write_text(original)
            noticed = test in failed
            failures += not noticed
            print(f"{'noticed' if noticed else 'NOT NOTICED'}  {name}  ({len(failed)} tests fail)", flush=True)
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
