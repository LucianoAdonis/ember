# Cinder for iPhone and iPad. The Xcode project is generated: edit project.yml,
# never Cinder.xcodeproj, then `make project`.
#
# There is no simulator target: llama.cpp's release xcframework ships only device
# (ios-arm64) and macOS slices, and the simulator would run models on the CPU anyway.
SHELL := /bin/bash
DERIVED ?= build
XB = xcodebuild -project Cinder.xcodeproj -scheme Cinder -destination 'generic/platform=iOS' -derivedDataPath $(DERIVED)

.PHONY: project build device clean

project:            ## generate the Xcode project from project.yml
	xcodegen generate --quiet

build: project      ## compile for iPhone and iPad without signing (a quick check)
	$(XB) CODE_SIGNING_ALLOWED=NO build -quiet

device: project     ## build signed with the team in project.yml, ready to run from Xcode
	$(XB) -allowProvisioningUpdates build -quiet

clean:
	rm -rf $(DERIVED) Cinder.xcodeproj
