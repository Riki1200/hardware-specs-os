# Releasing

## Publish a release

Add a section for the new version to [`CHANGELOG.md`](../CHANGELOG.md), bump the version in `Cargo.toml`,
`Cargo.lock` and `packaging/aur/PKGBUILD`, commit, then push a tag:

```sh
git tag v0.10.0
git push origin v0.10.0
```

The release workflow builds Linux archives, `.deb` and `.rpm` packages for x86-64 and ARM, Windows installers
and `.zip` files for x86-64 and ARM, and a universal macOS disk image, and publishes them with SHA-256
checksums as a GitHub release. The release text is the version's section of the changelog, and the workflow
stops if that section is missing.

## Package managers

[`packaging/winget/`](../packaging/winget) holds the winget manifests and
[`packaging/homebrew/hardware-specs-os.rb`](../packaging/homebrew/hardware-specs-os.rb) a Homebrew cask. Once
the release is published, refresh their versions and checksums:

```sh
packaging/update-manifests.sh 0.10.0
```

Then submit the winget folder to [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) (for example
with `wingetcreate submit packaging/winget`) and put the cask in a Homebrew tap. Homebrew expects casks to be
signed and notarized, so publish a disk image built with your Developer ID first.

## Signing the macOS app

On a Mac with the Xcode command line tools and a Developer ID certificate in the keychain:

```sh
xcrun notarytool store-credentials hardware-specs-os \
    --apple-id you@example.com --team-id TEAMID --password app-specific-password

SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
NOTARY_PROFILE=hardware-specs-os \
packaging/macos/build-app.sh
```

This builds a universal binary, wraps it in `Hardware Specs OS.app`, signs it with the hardened runtime,
creates a disk image, notarizes it and staples the ticket into `target/macos/`. Without `SIGN_IDENTITY` the
app is only signed ad hoc, as in the release workflow. Set `BUNDLE_ID` to use your own bundle identifier.

## Screenshots

The README images are rendered from the real hardware. The test samples live data for about 16 seconds
first so the charts are filled in, then writes PPM files:

```sh
mkdir -p target/screens
SCREENSHOT_DIR=$PWD/target/screens cargo test --release capture_screenshots -- --ignored
cd target/screens
for n in overview overview-light processor memory storage graphics devices-map devices-categories sensors activity; do
    ffmpeg -y -i $n.ppm ../../docs/screenshots/$n.png
done
ffmpeg -y -i narrow.ppm -i narrow-processor.ppm -filter_complex hstack ../../docs/screenshots/narrow.png
```
