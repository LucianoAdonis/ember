# Cinder for iPhone and iPad. The Xcode project is generated: edit project.yml,
# never Cinder.xcodeproj, then `make project`.
SHELL := /bin/bash
SIM ?= iPhone 17 Pro
SIM_ID ?= $(shell xcrun simctl list devices available -j | python3 -c 'import json, sys; \
	ver = lambda k: [int(p) for p in k.split(".iOS-")[1].split("-")]; \
	found = [(ver(k), d["udid"]) for k, ds in json.load(sys.stdin)["devices"].items() if ".iOS-" in k for d in ds if d["name"] == sys.argv[1]]; \
	print(max(found)[1] if found else "no-simulator-named-$(subst $() ,-,$(SIM))")' "$(SIM)")
DEST = platform=iOS Simulator,id=$(SIM_ID)
DERIVED ?= build
XB = xcodebuild -project Cinder.xcodeproj -scheme Cinder -destination '$(DEST)' -derivedDataPath $(DERIVED) \
	CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= PROVISIONING_PROFILE_SPECIFIER=
APP = $(DERIVED)/Build/Products/Debug-iphonesimulator/Cinder.app

.PHONY: project build device run clean

project:            ## generate the Xcode project from project.yml
	xcodegen generate --quiet

build: project      ## build for the simulator (interface only; models run on the CPU there)
	$(XB) build -quiet

device: project     ## build for a real iPhone or iPad, signed with the team in project.yml
	xcodebuild -project Cinder.xcodeproj -scheme Cinder -destination 'generic/platform=iOS' \
		-derivedDataPath $(DERIVED) -allowProvisioningUpdates build -quiet

run: build          ## install and launch in the simulator
	xcrun simctl boot $(SIM_ID) 2>/dev/null || true
	xcrun simctl install $(SIM_ID) $(APP)
	xcrun simctl launch $(SIM_ID) com.neorgon.cinder

clean:
	rm -rf $(DERIVED) Cinder.xcodeproj
