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

# Releases, the way Pittari makes them (its docs/RELEASE.md): an unsigned Release
# archive, checked and signed ad hoc with its entitlements; the fleet's toolkit
# then signs it for the App Store and uploads it with yomu-ios's App Store
# Connect key (scripts/asc.mjs reads it in place). BUILD=n rises with every
# upload; each build has its package in docs/testflight/<version>-<build>/.
# Archives and exports stay in build-release/. TestFlight is the last step here.
NEORGON ?= $(HOME)/Dev/Projects/neorgon
TOOLKIT = $(NEORGON)/tooling/ios-release
VERSION = $(shell sed -n -E 's/^ *MARKETING_VERSION: "(.*)"/\1/p' project.yml)
PACKAGE = docs/testflight/$(VERSION)-$(BUILD)
RELEASE = build-release/$(VERSION)-$(BUILD)
ARCHIVE = $(RELEASE)/Cinder.xcarchive
APPDIR = $(ARCHIVE)/Products/Applications/Cinder.app
STAMP := $(shell date +%Y%m%d-%H%M%S)
NEED_BUILD = $(if $(BUILD),,$(error BUILD=n is required, and it rises with every upload))

.PHONY: ids archive upload beta-status beta

ids:                ## the bundle id, its capabilities and the app record at Apple
	NEORGON=$(NEORGON) node scripts/apple-ids.mjs plan

archive: project    ## a Release archive, checked, with its entitlements: make archive BUILD=n
	$(NEED_BUILD)
	@test -f $(PACKAGE)/release.json || { echo "$(PACKAGE)/release.json is missing: start from the last build's package"; exit 1; }
	@test ! -e $(ARCHIVE) || { echo "$(ARCHIVE) exists: a build is archived once"; exit 1; }
	xcodebuild -project Cinder.xcodeproj -scheme Cinder -configuration Release -destination 'generic/platform=iOS' \
	  -archivePath $(ARCHIVE) -derivedDataPath $(DERIVED) CODE_SIGNING_ALLOWED=NO \
	  CURRENT_PROJECT_VERSION=$(BUILD) archive -quiet
	python3 $(TOOLKIT)/verify-archive.py $(ARCHIVE) --bundle-id com.neorgon.cinder --version $(VERSION) \
	  --build $(BUILD) --family 1 --family 2
	# An unsigned archive carries no entitlements and the export would sign
	# without them: sign ad hoc with them first so the export provisions them.
	codesign --force -s - --entitlements Cinder/Cinder.entitlements $(APPDIR)
	scripts/check-release.sh $(APPDIR)

upload:             ## sign for the App Store and upload for TestFlight: make upload BUILD=n
	$(NEED_BUILD)
	@test -d $(ARCHIVE) || { echo "make archive BUILD=$(BUILD) first"; exit 1; }
	NEORGON=$(NEORGON) node scripts/testflight.mjs tool export.mjs $(PACKAGE)/release.json $(ARCHIVE) $(RELEASE)/export-$(STAMP) --upload
	scripts/check-release.sh $(RELEASE)/export-$(STAMP)/verified/Payload/Cinder.app

beta-status:        ## Apple's upload, processing and internal testing states: make beta-status BUILD=n
	$(NEED_BUILD)
	NEORGON=$(NEORGON) node scripts/testflight.mjs tool release.mjs beta-status $(PACKAGE)/release.json

beta:               ## What to Test and the internal group for a processed build: make beta BUILD=n [APPLY=1]
	$(NEED_BUILD)
	NEORGON=$(NEORGON) node scripts/testflight.mjs tool release.mjs internal-testing $(PACKAGE)/release.json $(if $(APPLY),--apply,)
