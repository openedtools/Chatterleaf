# App Store pictures

Every picture is a real screen over a made-up library, with a headline above it.

1. Build the tests for the simulator, then photograph the screens with `TEST_RUNNER_STORE_SHOTS=1` and `-only-testing:QuireUITests/StoreShots`, on an iPhone 17 Pro Max and an iPad Pro 13-inch. Export the attachments as `summary.png`, `person.png` and so on.
2. Draw them: `node ios/store/pictures.mjs <screens> <output>`, with `--ipad` for the iPad set.

Every claim has to be true in the app that ships. If a screen or a promise changes, the picture changes too. The finished pictures are not kept in the repository.
