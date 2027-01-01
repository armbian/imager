# Contributing to Armbian Imager

Thanks for wanting to help. You don't need to write code: a clear bug report or a better translation is just as useful.

| You want to | Start here |
|:--|:--|
| Report a bug or suggest a feature | [Open an issue](https://github.com/armbian/imager/issues/new/choose) |
| Report a security problem | [Security policy](https://github.com/armbian/imager/security/policy). Please don't open a public issue |
| Fix or add a translation | [Translations](#translations) |
| Change the code | [Your first pull request](#your-first-pull-request) |
| Help Armbian in other ways | [Beyond this app](#beyond-this-app) |

## Reporting a bug

Tell us what you did, what you expected, and what happened, along with your system, the app version, and the board. If a flash failed, press **Learn more** on the error screen, upload the logs, and paste the link in the issue with the code and the reference shown there. You can also upload the log from Settings > About and support. It often holds the answer.

## Your first pull request

For anything bigger than a small fix, open an issue first. It saves you from writing something we can't merge.

1. Fork the repository and set it up with [DEVELOPMENT.md](DEVELOPMENT.md).
2. Create a branch named after the change: `feature/...`, `fix/...`, `docs/...`, or `refactor/...`.
3. Make the change and try it in the app. The [simulator](DEVELOPMENT.md#try-it-without-a-board) covers most cases without a card or a board.
4. Run the [checks](#checks).
5. Open the pull request and fill in the template. Say what was wrong and what you changed, and list only the tests you ran.

GitHub then runs the checks your change needs. If you changed the Rust code, the libraries, or how the app is built, it also builds the app for Linux and Windows on x64. A comment on your pull request shows the results and links the builds, so anyone can try them. If you changed only the interface and want a build, ask for it in a comment and a maintainer starts it.

### Commits

One logical change per commit, with a [Conventional Commits](https://www.conventionalcommits.org/) title in the imperative:

```
fix(flash): stop before writing when Windows is using the disk
```

Types: `feat`, `fix`, `docs`, `refactor`, `perf`, `test`, `chore`, `build`, `ci`.

### Checks

After changing the frontend:

```bash
npm run lint
npx tsc --noEmit -p tsconfig.app.json
npm test
node scripts/check/check-locales.mjs   # if you changed the texts
node scripts/check/check-errors.mjs    # if you changed catalog/errors.json or the error texts. The catalog needs the backend tests too
```

After changing the backend:

```bash
cd src-tauri
mkdir -p ../dist   # clippy and the tests need this folder, even empty
cargo fmt
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo test --manifest-path ../crates/armbian-write-conf/Cargo.toml   # if you changed the profiles
```

### Adding an error

Every error has one code, and the checks fail until all its parts are there:

1. The code in `src-tauri/src/errors.rs`, with a sample in `tests/backend/errors.rs`. An error that only the interface raises has `"raisedBy": "interface"` in the catalog and no Rust code.
2. Its entry in `catalog/errors.json`: what the person can do next, and whether the image is to blame.
3. Its picture and one icon for each step in `src/config/errorGuide.ts`.
4. Its words in `errors.json` of every language: `title`, `text`, `cause`, and `steps`.

### Tests

Tests live outside the code:

| Code | Its tests |
|:--|:--|
| `src/` | `tests/frontend/` |
| `src-tauri/src/cache.rs` | `tests/backend/cache.rs`, the same path as the code. Large ones are a folder, such as `tests/backend/autoconfig/` |
| `crates/armbian-write-conf/src/` | `crates/armbian-write-conf/tests/unit/` |

A Rust file ends with the link to its tests, so they can still use its private functions:

```rust
#[cfg(test)]
#[path = "../../tests/backend/cache.rs"]
mod tests;
```

`node scripts/check/check-test-layout.mjs` tells you if a test is in the wrong place or if nothing links it.

### Code that writes to disks

A mistake here can wipe someone's data, so these changes get a closer review. Keep these rules:

- Never write without the user confirming the device and its size.
- Never go around the check that protects system disks.
- Check every device path that comes from the frontend against the devices the backend found.
- Report success only after the device has been flushed.

Say in the pull request which system, board, and card you tested on.

## Translations

The texts are in [`src/locales/`](src/locales/): a folder for each of the 20 languages, each with the same seven files, such as `common.json` and `errors.json`. To fix a translation, edit the text in your language's folder and open a pull request.

If you add or remove a text, do it in all 20 languages. `node scripts/check/check-locales.mjs` tells you what is missing or not used. A text with a count needs the plural forms of its language, such as `_one`, `_few` and `_other`. Portuguese has two folders, `pt` and `pt-BR`.

For a new language, copy the `en` folder to one named after its code, translate it, and give each count the plural forms your language needs. Then add its name and flag to [`src/config/i18n.ts`](src/config/i18n.ts).

## Beyond this app

- [Maintain a board](https://docs.armbian.com/Board_Maintainers_Procedures_and_Guidelines/)
- [Help people on the forum](https://forum.armbian.com/)
- [Answer a call for help](https://forum.armbian.com/forum/37-announcements/)
- [Support Armbian](https://forum.armbian.com/subscriptions/)

By taking part you agree to our [Code of Conduct](CODE_OF_CONDUCT.md).
